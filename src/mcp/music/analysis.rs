//! On-device analysis of a single recording. A beat must have a local attack
//! and a repeating pulse around it. Never extend a metronome across silence.
use crate::{
    media::{self, Progress},
    model::{Media, Ms},
};
use anyhow::Result;
use serde::Serialize;
use std::{
    io::{BufReader, Read},
    ops::Range,
    sync::atomic::Ordering,
};

const TICK: Ms = 10;
const SECOND: usize = 100;
const FLOOR_DB: f32 = -60.;

#[derive(Clone, Copy, Debug)]
struct Attack {
    tick: usize,
    weight: f32,
}

#[derive(Clone, Copy, Default)]
struct Level {
    power: f32,
    bass: f32,
}

#[derive(Default)]
struct Detector {
    low: [f32; 2],
    slow: [f32; 2],
    average: [f32; 3],
}

impl Detector {
    // Keep the channels separate so opposite phases do not cancel. Two
    // one-pole filters distinguish a kick or cymbal from a sustained note.
    fn measure(&mut self, pcm: &[u8]) -> (Level, f32) {
        let mut sum = [0.; 3];
        for frame in pcm.chunks_exact(4) {
            for (ch, bytes) in frame.chunks_exact(2).enumerate() {
                let x = i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32768.;
                self.low[ch] += 0.02 * (x - self.low[ch]);
                self.slow[ch] += 0.25 * (x - self.slow[ch]);
                let high = x - self.slow[ch];
                sum[0] += x * x;
                sum[1] += self.low[ch] * self.low[ch];
                sum[2] += high * high;
            }
        }
        let mut rise = 0.;
        for (power, avg) in sum.iter_mut().zip(&mut self.average) {
            *power /= (pcm.len() / 2) as f32;
            let amplitude = power.sqrt();
            rise += (amplitude - 1.18 * *avg - 0.001).max(0.);
            *avg += if amplitude > *avg { 0.65 } else { 0.08 } * (amplitude - *avg);
        }
        (
            Level {
                power: sum[0],
                bass: sum[1],
            },
            rise,
        )
    }
}

// Keep 100 ms energy totals and isolated transients. Raw samples and the
// 10 ms filter state are discarded as the stream advances.
fn read(input: impl Read, duration: Ms, progress: &Progress) -> Result<(Vec<Level>, Vec<Attack>)> {
    let mut reader = BufReader::new(input);
    let mut block = [0; 48 * 4 * TICK as usize];
    let mut detector = Detector::default();
    let mut attacks = Vec::<Attack>::new();
    let mut levels = Vec::new();
    for (tick, start) in (0..duration).step_by(TICK as usize).enumerate() {
        if tick % SECOND == 0 {
            progress.check()?;
            progress
                .permille
                .store((850 * start / duration) as u32, Ordering::Relaxed);
        }
        let size = (duration - start).min(TICK) as usize * 48 * 4;
        reader.read_exact(&mut block[..size])?;
        let (level, rise) = detector.measure(&block[..size]);
        if tick % 10 == 0 {
            levels.push(Level::default());
        }
        let bin = levels.last_mut().unwrap();
        let fraction = size as f32 / (block.len() * 10) as f32;
        bin.power += level.power * fraction;
        bin.bass += level.bass * fraction;
        if rise > 0.003 {
            let attack = Attack {
                tick,
                weight: rise.sqrt(),
            };
            if let Some(last) = attacks.last_mut()
                && tick - last.tick < 7
            {
                if attack.weight > last.weight {
                    *last = attack;
                }
            } else {
                attacks.push(attack);
            }
        }
    }
    Ok((levels, attacks))
}

/// Vote for the local period using weighted pairs of attacks, then pick
/// the phase that explains the strongest recurring accents. A soft shoulder
/// on the votes accommodates non-integral periods and small timing variations.
fn pulse(window: &[Attack]) -> Option<(usize, usize)> {
    if window.len() < 4 {
        return None;
    }
    let mut votes = [0_f32; 105];
    for (i, a) in window.iter().enumerate() {
        for b in &window[i + 1..] {
            let lag = b.tick - a.tick;
            if lag >= votes.len() {
                break;
            }
            votes[lag] += a.weight * b.weight;
        }
    }
    let mut peak = 0;
    let mut best = 0.;
    for lag in 30..=100 {
        let score = votes[lag]
            + 0.9 * (votes[lag - 1] + votes[lag + 1])
            + 0.7 * (votes[lag - 2] + votes[lag + 2])
            + 0.4 * (votes[lag - 3] + votes[lag + 3]);
        // A repeating accent pattern can put the best correlation on
        // every second or third beat. Keep the shorter pulse if comparable.
        let multiple = peak > 0 && [2, 3].iter().any(|n| lag.abs_diff(peak * n) <= 3);
        if score > best && (!multiple || score > best * 1.3) {
            best = score;
            peak = lag;
        }
    }
    if peak == 0 {
        return None;
    }
    // Keep millisecond precision in the period. Rounding each interval
    // to a whole tick would accumulate drift even in this short window.
    let mut weight = 0.;
    let mut total_ms = 0.;
    for (lag, &v) in votes.iter().enumerate().take(peak + 5).skip(peak - 4) {
        weight += v;
        total_ms += (lag * TICK as usize) as f32 * v;
    }
    let period = (total_ms / weight).round() as usize;
    let mut phase = 0;
    let mut support = 0.;
    let total = window.iter().map(|a| a.weight).sum::<f32>();
    for origin in window {
        let mut count = 0;
        let mut pairs = 0;
        let mut previous: Option<usize> = None;
        let mut weight = 0.;
        for a in window {
            let delta = distance(origin.tick, a.tick, period);
            if delta <= 40 {
                count += 1;
                if let Some(prev) = previous
                    && ((a.tick - prev) * TICK as usize).abs_diff(period) <= 80
                {
                    pairs += 1;
                }
                previous = Some(a.tick);
                weight += a.weight * (1. - delta as f32 * 0.012);
            }
        }
        // Scattered noises can fall on a grid by chance. Require the
        // one-beat interval itself to repeat among the matching attacks.
        if count >= 4 && pairs >= 2 && weight > support {
            phase = origin.tick;
            support = weight;
        }
    }
    (support >= 0.3 * total).then_some((period, phase))
}

fn distance(a: usize, b: usize, period: usize) -> usize {
    let phase = (a.abs_diff(b) * TICK as usize) % period;
    phase.min(period - phase)
}

// Re-evaluate the pulse every second using nearby material only. Return
// observed times, not multiples of the estimated period.
fn track(attacks: &[Attack], progress: &Progress) -> Result<Vec<Attack>> {
    let mut beats = Vec::<Attack>::new();
    let mut i = 0;
    while i < attacks.len() {
        progress.check()?;
        let start = attacks[i].tick / SECOND * SECOND;
        let from = attacks.partition_point(|a| a.tick < start.saturating_sub(3 * SECOND));
        let end = attacks.partition_point(|a| a.tick < start + SECOND);
        let to = attacks.partition_point(|a| a.tick < start + 4 * SECOND);
        if let Some((period, phase)) = pulse(&attacks[from..to]) {
            for &a in &attacks[i..end] {
                if distance(a.tick, phase, period) > 40 {
                    continue;
                }
                if let Some(last) = beats.last_mut()
                    && a.tick - last.tick < 25
                {
                    if a.weight > last.weight {
                        *last = a;
                    }
                } else {
                    beats.push(a);
                }
            }
        }
        i = end;
    }
    Ok(beats)
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    BuildUp,
    Drop,
    Break,
    Transition,
}

#[derive(Serialize, Debug, Clone, Copy)]
pub(super) struct Event {
    pub at_ms: Ms,
    kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    end_ms: Option<Ms>,
    #[serde(skip)]
    score: f32,
}

fn sum(levels: &[Level]) -> Level {
    levels.iter().fold(Level::default(), |mut acc, level| {
        acc.power += level.power;
        acc.bass += level.bass;
        acc
    })
}

fn db(power: f32) -> f32 {
    10. * power.max(1e-8).log10()
}

// Compare sustained energy and bass balance across a potential boundary.
// Use a shorter window to distinguish a sudden change from a gradual ramp.
fn transitions(
    levels: &[Level],
    attacks: &[Attack],
    seconds: &[f32],
    reference: f32,
) -> Vec<Event> {
    let mut events = Vec::<Event>::new();
    let mut last_anchored = false;
    for (i, window) in levels.windows(40).enumerate() {
        let before = sum(&window[..20]);
        let after = sum(&window[20..]);
        let left = db(before.power / 20.);
        let right = db(after.power / 20.);
        // A shifted window can collect several faint bursts. Require
        // audible energy on the same one-second grid reported to clients.
        let nearby = &seconds[i / 10..(i + window.len()).div_ceil(10)];
        if left.max(right) <= (reference - 24.).max(FLOOR_DB)
            || nearby.iter().all(|&db| db <= FLOOR_DB)
        {
            continue;
        }
        let change = right - left;
        let bass = |v: Level| v.bass / v.power.max(1e-8);
        let color = bass(after) - bass(before);
        let step = db(sum(&window[20..30]).power) - db(sum(&window[10..20]).power);
        let kind = if change >= 6. && step >= 4. && right > reference - 12. {
            Kind::Drop
        } else if change <= -6. && step <= -4. {
            Kind::Break
        } else if change.abs() >= 4. && step.abs() >= 3.
            || color.abs() >= 0.35 && left.min(right) > reference - 24.
        {
            Kind::Transition
        } else {
            continue;
        };
        let mut tick = (i + 20) * 10;
        let anchor = if change > 0. {
            // Near a trimmed ending the last complete window may start
            // well before the new sound. Locate its leading edge inside
            // the second that supplied the rise, then refine to an attack.
            let threshold = if kind == Kind::Drop {
                (left + 3.).max(FLOOR_DB)
            } else {
                FLOOR_DB
            };
            let Some(first) = window[20..30].iter().position(|b| db(b.power) > threshold) else {
                continue;
            };
            tick += first * 10;
            let index = attacks.partition_point(|a| a.tick + 5 < tick);
            attacks[index..]
                .iter()
                .take_while(|a| a.tick <= tick + 50)
                .max_by(|a, b| {
                    a.weight
                        .total_cmp(&b.weight)
                        .then_with(|| b.tick.cmp(&a.tick))
                })
        } else {
            None
        };
        let at_ms = anchor.map_or(tick, |a| a.tick) as Ms * TICK;
        let score = change.abs() + step.abs().min(12.) * 0.5 + color.abs() * 10.;
        let event = Event {
            at_ms,
            kind,
            end_ms: None,
            score,
        };
        if let Some(last) = events.last_mut()
            && at_ms - last.at_ms < 2000
        {
            // Slow entrances can score equally for nearly a second.
            // Prefer the first position tied to a real attack over silence.
            if score < last.score || score == last.score && (last_anchored || anchor.is_none()) {
                continue;
            }
            *last = event;
        } else {
            events.push(event);
        }
        last_anchored = anchor.is_some();
    }
    events
}

fn builds(seconds: &[f32], reference: f32) -> Vec<Event> {
    let mut events = Vec::new();
    let mut start = 0;
    let mut rises = 0;
    let mut last = 0;
    for end in 1..=seconds.len() {
        if end < seconds.len()
            && seconds[end - 1] > (reference - 35.).max(FLOOR_DB)
            && (-0.8..=5.).contains(&(seconds[end] - seconds[end - 1]))
        {
            if seconds[end] - seconds[end - 1] > 0.6 {
                if rises == 0 {
                    start = end - 1;
                }
                last = end;
                rises += 1;
                continue;
            }
            if end <= last + 1 {
                continue;
            }
        }
        let gain = seconds[last] - seconds[start];
        if rises >= 3 && gain >= 5. {
            events.push(Event {
                at_ms: start as Ms * 1000,
                kind: Kind::BuildUp,
                end_ms: Some((last + 1) as Ms * 1000),
                score: gain,
            });
        }
        rises = 0;
    }
    events
}

pub(in crate::mcp) struct Analysis {
    pub(super) span: Range<Ms>,
    pub(super) beats: Vec<Ms>,
    pub(super) cuts: Vec<Ms>,
    pub(super) events: Vec<Event>,
    pub(super) highlights: Vec<Event>,
    pub(super) energy: Vec<u8>,
    pub(super) bpm: Option<f64>,
}

impl Analysis {
    /// Never pull a cut into a song from outside its placement. Prefer a
    /// nearby transition, then an observed beat. No snapping over a long gap.
    pub fn snap(&self, boundary: Ms, preferred: Ms, low: Ms, high: Ms) -> Option<Ms> {
        if !self.span.contains(&boundary) {
            return None;
        }
        let from = low.max(preferred - 650);
        let to = high.min(preferred + 650);
        let first = self.events.partition_point(|e| e.at_ms < from);
        if let Some(event) = self.events[first..]
            .iter()
            .take_while(|e| e.at_ms <= to)
            .filter(|e| e.kind != Kind::BuildUp)
            .min_by_key(|e| e.at_ms.abs_diff(preferred))
        {
            return Some(event.at_ms);
        }
        let first = self.beats.partition_point(|&t| t < from);
        self.beats[first..]
            .iter()
            .copied()
            .take_while(|&t| t <= to)
            .min_by_key(|t| t.abs_diff(preferred))
    }

    pub fn run(m: &Media, range: Range<Ms>, at: Ms, progress: &Progress) -> Result<Self> {
        let duration = range.end - range.start;
        let (levels, attacks) = if m.freetouse.is_some() {
            crate::music::catalog::read_audio(m, range, progress, |input| {
                read(input, duration, progress)
            })?
        } else {
            media::read_audio(m, range, progress, |input| read(input, duration, progress))?
        };
        Self::from_levels(levels, attacks, duration, at, progress)
    }

    fn from_levels(
        levels: Vec<Level>,
        mut attacks: Vec<Attack>,
        duration: Ms,
        at: Ms,
        progress: &Progress,
    ) -> Result<Self> {
        let seconds = levels
            .chunks(10)
            .enumerate()
            .map(|(i, bins)| {
                let ms = (duration - i as Ms * 1000).min(1000);
                db(sum(bins).power * 100. / ms as f32)
            })
            .collect::<Vec<_>>();
        attacks.retain(|a| seconds[a.tick / SECOND] > FLOOR_DB);
        let pulses = track(&attacks, progress)?;
        progress.permille.store(950, Ordering::Relaxed);
        let beats = pulses
            .iter()
            .map(|a| at + a.tick as Ms * TICK)
            .collect::<Vec<_>>();
        let mut intervals = beats
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|d| (300..=1000).contains(d))
            .collect::<Vec<_>>();
        let middle = intervals.len() / 2;
        let bpm = (intervals.len() >= 3).then(|| {
            let period = *intervals.select_nth_unstable(middle).1;
            (600_000. / period as f64).round() / 10.
        });
        let reference = seconds.iter().copied().fold(FLOOR_DB, f32::max);
        let energy = seconds
            .iter()
            .map(|v| {
                if *v <= FLOOR_DB {
                    0
                } else {
                    ((v - reference + 40.) * 2.5).round().clamp(0., 100.) as u8
                }
            })
            .collect();
        let mut events = transitions(&levels, &attacks, &seconds, reference);
        events.extend(builds(&seconds[..duration as usize / 1000], reference));
        for e in &mut events {
            e.at_ms += at;
            e.end_ms = e.end_ms.map(|t| t + at);
        }
        events.sort_by_key(|e| e.at_ms);
        let mut highlights = events.clone();
        highlights.sort_by(|a, b| b.score.total_cmp(&a.score));
        highlights.truncate(8);
        highlights.sort_by_key(|e| e.at_ms);

        // Offer a sparse set of editorial choices in addition to the full
        // beat map. Prefer section changes and the strongest nearby accents.
        let mut cuts = events.iter().map(|e| e.at_ms).collect::<Vec<_>>();
        let mut rest = pulses.as_slice();
        while let Some(first) = rest.first() {
            let n = rest.partition_point(|a| a.tick < first.tick + 2 * SECOND);
            let best = rest[..n]
                .iter()
                .max_by(|a, b| {
                    a.weight
                        .total_cmp(&b.weight)
                        .then_with(|| b.tick.cmp(&a.tick))
                })
                .unwrap();
            let time = at + best.tick as Ms * TICK;
            let idx = events.partition_point(|e| e.at_ms < time - 1000);
            if events.get(idx).is_none_or(|e| e.at_ms > time + 1000) {
                cuts.push(time);
            }
            rest = &rest[n..];
        }
        cuts.sort_unstable();
        cuts.dedup();
        Ok(Self {
            span: at..at + duration,
            beats,
            cuts,
            events,
            highlights,
            energy,
            bpm,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syncopation_and_small_timing_variations_keep_the_main_pulse() -> Result<()> {
        for bpm in [
            65., 71., 90., 100., 112.5, 120., 123., 128., 147., 166., 180., 190.,
        ] {
            let mut attacks = Vec::new();
            let mut expected = Vec::new();
            let period = 6000_f64 / bpm;
            let mut t: f64 = 13.;
            while t < 3000. {
                let tick = t.round() as usize + expected.len() % 3;
                expected.push(tick);
                attacks.push(Attack { tick, weight: 1. });
                attacks.push(Attack {
                    tick: tick + (period * 0.5).round() as usize,
                    weight: 0.24,
                });
                t += period;
            }
            let actual = track(&attacks, &Progress::default())?
                .into_iter()
                .map(|a| a.tick)
                .collect::<Vec<_>>();
            assert!(
                actual.iter().all(|t| expected.contains(t)),
                "{bpm}: {actual:?}"
            );
            assert!(
                actual.len() * 100 >= expected.len() * 95,
                "{bpm}: {}/{}",
                actual.len(),
                expected.len()
            );
        }
        Ok(())
    }

    #[test]
    fn a_transition_can_guide_a_cut_but_never_break_the_legal_range() -> Result<()> {
        let mut levels = vec![
            Level {
                power: 0.2,
                bass: 0.01
            };
            100
        ];
        for level in &mut levels[50..] {
            level.bass = 0.18;
        }
        let attacks = (13..1000)
            .step_by(50)
            .map(|tick| Attack { tick, weight: 1. })
            .collect();
        let data = Analysis::from_levels(levels, attacks, 10000, 2000, &Progress::default())?;
        assert_eq!(data.events.len(), 1);
        assert_eq!(data.events[0].kind, Kind::Transition);
        assert_eq!(data.events[0].at_ms, 7000);
        assert_eq!(data.snap(7100, 7120, 6700, 7300), Some(7000));
        assert_eq!(data.snap(7100, 7120, 7100, 7300), Some(7130));
        assert_eq!(data.snap(7100, 7120, 7100, 7125), None);
        assert_eq!(data.snap(1900, 1900, 1500, 2300), None);
        assert_eq!(data.snap(12000, 12000, 11500, 12500), None);
        Ok(())
    }

    #[test]
    fn a_slow_entrance_cuts_on_the_first_hit_after_silence() -> Result<()> {
        // Include a trimmed ending with only two hits, and an entrance
        // over quiet sustained sound where several windows score equally.
        for (bins, power) in [(130, 0.), (62, 0.), (130, 1e-5), (62, 1e-5)] {
            let mut levels = vec![Level { power, bass: 0. }; bins];
            let mut attacks = vec![];
            for i in (50..bins).step_by(10) {
                levels[i].power = 0.03;
                attacks.push(Attack {
                    tick: i * 10,
                    weight: 1.,
                });
            }
            let duration = bins as Ms * 100;
            let data = Analysis::from_levels(levels, attacks, duration, 0, &Progress::default())?;
            if bins == 130 {
                assert_eq!(data.beats[0], 5000);
            }
            assert_eq!(data.events[0].kind, Kind::Drop);
            assert_eq!(data.events[0].at_ms, 5000, "bins={bins}, power={power}");
            assert_eq!(data.cuts[0], 5000);
            assert_eq!(data.snap(4600, 4600, 3950, 5250), Some(5000));
        }
        Ok(())
    }

    #[test]
    fn no_beats_or_cuts_for_silence_and_isolated_noise() -> Result<()> {
        let quiet = vec![0u8; 48 * 4 * 5001];
        let progress = Progress::default();
        let (levels, attacks) = read(&quiet[..], 5001, &progress)?;
        let data = Analysis::from_levels(levels, attacks, 5001, 0, &progress)?;
        assert!(data.beats.is_empty() && data.cuts.is_empty() && data.events.is_empty());
        assert_eq!(data.energy, [0; 6]);
        assert_eq!(data.bpm, None);
        let isolated = [8, 145, 204, 450, 738, 930, 1222].map(|tick| Attack { tick, weight: 1. });
        assert!(track(&isolated, &progress)?.is_empty());
        // Scattered accents in the waterfall example occasionally land on
        // the same grid but only a single pair is one beat apart.
        let sparse = [4, 154, 304, 354].map(|tick| Attack { tick, weight: 1. });
        assert!(track(&sparse, &progress)?.is_empty());
        Ok(())
    }

    #[test]
    fn noise_below_the_energy_floor_cannot_create_a_drop() -> Result<()> {
        let mut levels = vec![Level::default(); 60];
        for level in &mut levels[30..] {
            level.power = 0.5 * (24_f32 / 32768.).powi(2);
        }
        let data = Analysis::from_levels(levels, vec![], 6000, 0, &Progress::default())?;
        assert_eq!(data.energy, [0; 6]);
        assert!(data.events.is_empty() && data.cuts.is_empty());
        assert_eq!(data.snap(3000, 3000, 2700, 3300), None);
        Ok(())
    }

    #[test]
    fn shifted_windows_cannot_promote_inaudible_seconds_to_a_drop() -> Result<()> {
        // Two bursts spanning second boundaries can exceed the threshold
        // in a shifted two-second window, though no single second does.
        for with_louder_ending in [false, true] {
            let mut levels = vec![Level::default(); if with_louder_ending { 140 } else { 70 }];
            for i in (25..35).chain(40..45) {
                levels[i].power = 1.6e-6;
            }
            if with_louder_ending {
                for level in &mut levels[100..] {
                    level.power = 1.6e-5;
                }
            }
            let duration = levels.len() as Ms * 100;
            let data = Analysis::from_levels(levels, vec![], duration, 0, &Progress::default())?;
            assert_eq!(data.energy[..7], [0; 7]);
            assert!(data.events.iter().all(|e| e.at_ms >= 7000));
            assert!(data.cuts.iter().all(|&t| t >= 7000));
            assert_eq!(data.snap(2500, 2500, 2300, 2700), None);
            if with_louder_ending {
                assert_eq!(data.snap(10000, 10000, 9800, 10200), Some(10000));
            }
        }
        Ok(())
    }

    #[test]
    fn short_faint_ticks_with_zero_energy_cannot_drive_a_cut() -> Result<()> {
        let mut pcm = vec![0; 6 * 48000 * 4];
        for half_second in pcm.chunks_exact_mut(24000 * 4) {
            for sample in half_second[..480 * 4].chunks_exact_mut(2) {
                sample.copy_from_slice(&220_i16.to_le_bytes());
            }
        }
        let progress = Progress::default();
        let (levels, attacks) = read(&pcm[..], 6000, &progress)?;
        let data = Analysis::from_levels(levels, attacks, 6000, 0, &progress)?;
        assert_eq!(data.energy, [0; 6]);
        assert!(data.beats.is_empty() && data.cuts.is_empty());
        Ok(())
    }
}
