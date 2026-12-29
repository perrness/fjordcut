//! Duration-constrained editing. All times refer to immutable source windows.
use super::footage::{Candidate, difference};
use crate::model::{DAY, Id, Ms};
use anyhow::{Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::Arc};

#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct Pick {
    /// Stable ID printed on a scan's contact sheet, starting at one.
    pub sample_id: usize,
    /// Optional fixed length. Other shots share the remaining time.
    pub duration_ms: Option<Ms>,
    /// Optional source time within this sample to center the excerpt on.
    pub focus_ms: Option<Ms>,
    /// Fill the frame and centre this point [x,y] in the original image (0..1 from top left).
    pub subject: Option<[f64; 2]>,
}

#[derive(Serialize, Debug)]
pub(super) struct Shot {
    pub sample_id: usize,
    pub media: Id,
    pub in_ms: Ms,
    pub out_ms: Ms,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<[f64; 2]>,
}

fn auto(samples: &[Candidate], target: Ms, shot_ms: Ms, keep: &HashSet<usize>) -> Vec<Pick> {
    let n = (((target - 1) / shot_ms + 1) as usize).min(samples.len());
    let mut selected = vec![false; samples.len()];
    let mut capacity = 0;
    let mut last = None;
    // Spread shots through the trip. Prefer well exposed, detailed and
    // different frames. This is a technical ranking, not a semantic model.
    for i in 0..n {
        let group = i * samples.len() / n..(i + 1) * samples.len() / n;
        let previous = last;
        let rank = |idx: usize| {
            let c = samples[idx];
            let penalty = previous.map_or(0., |prev: &Candidate| {
                (1. - difference(&prev.signature, &c.signature) * 8.).max(0.) * 24.
            });
            c.score - penalty + (c.duration() as f32 / shot_ms as f32).min(1.) * 25.
        };
        let mut mandatory = false;
        for idx in group.clone().filter(|idx| keep.contains(&samples[*idx].id)) {
            selected[idx] = true;
            capacity += samples[idx].duration();
            mandatory = true;
            last = Some(&samples[idx]);
        }
        if !mandatory {
            let idx = group.max_by(|a, b| rank(*a).total_cmp(&rank(*b))).unwrap();
            capacity += samples[idx].duration();
            selected[idx] = true;
            last = Some(&samples[idx]);
        }
    }
    if capacity < target {
        let mut remaining = (0..samples.len())
            .filter(|i| !selected[*i])
            .collect::<Vec<_>>();
        remaining.sort_by_key(|i| std::cmp::Reverse(samples[*i].duration()));
        for index in remaining {
            if capacity >= target {
                break;
            }
            capacity += samples[index].duration();
            selected[index] = true;
        }
    }
    samples
        .iter()
        .zip(selected)
        .filter(|(_, take)| *take)
        .map(|(c, _)| Pick {
            sample_id: c.id,
            duration_ms: None,
            focus_ms: None,
            subject: None,
        })
        .collect()
}

fn plan(
    samples: &[Candidate],
    target: Ms,
    shot_ms: Ms,
    picks: Option<Vec<Pick>>,
) -> Result<Vec<Shot>> {
    ensure!(
        (1..=DAY).contains(&target) && (1..=DAY).contains(&shot_ms),
        "Invalid target_ms or shot_ms"
    );
    ensure!(!samples.is_empty(), "No samples");
    let picks = picks.unwrap_or_else(|| auto(samples, target, shot_ms, &HashSet::new()));
    ensure!(
        !picks.is_empty() && picks.len() <= samples.len() && picks.len() as Ms <= target,
        "Choose a nonempty set of available samples"
    );
    let mut seen = HashSet::new();
    let mut remaining = target;
    let mut lengths = Vec::new();
    let mut flexible = Vec::new();
    for (i, pick) in picks.iter().enumerate() {
        ensure!(seen.insert(pick.sample_id), "Duplicate sample ID");
        let Some(c) = pick.sample_id.checked_sub(1).and_then(|j| samples.get(j)) else {
            bail!("Unknown sample ID");
        };
        if let Some(at) = pick.focus_ms {
            ensure!(
                (c.in_ms..c.out_ms).contains(&at),
                "Focus outside source window"
            );
        }
        if let Some(ms) = pick.duration_ms {
            ensure!(
                (1..=c.duration()).contains(&ms),
                "Duration exceeds the sampled range"
            );
            remaining -= ms;
            lengths.push(ms);
        } else {
            lengths.push(0);
            flexible.push((c.duration(), i));
        }
    }
    ensure!(
        remaining >= flexible.len() as Ms,
        "Fixed durations leave too little time"
    );
    flexible.sort_unstable();
    for (n, &(capacity, idx)) in flexible.iter().enumerate() {
        let duration = (remaining / (flexible.len() - n) as Ms).min(capacity);
        lengths[idx] = duration;
        remaining -= duration;
    }
    ensure!(
        remaining == 0,
        "Selected ranges cannot fill target_ms. Add picks or adjust the duration."
    );
    Ok(picks
        .iter()
        .zip(lengths)
        .map(|(pick, length)| {
            let c = samples[pick.sample_id - 1];
            let start = (pick.focus_ms.unwrap_or(c.frame_ms) - length / 2)
                .clamp(c.in_ms, c.out_ms - length);
            Shot {
                sample_id: c.id,
                media: c.media,
                in_ms: start,
                out_ms: start + length,
                subject: pick.subject,
            }
        })
        .collect())
}

/// Use an integer sample ID, or specify timing for a precise excerpt.
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub(super) enum Choice {
    Id(usize),
    Timed(Pick),
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Section {
    /// Optional chapter marker, 1–120 characters. Existing notes win.
    pub label: Option<String>,
    pub first: usize,
    pub last: Option<usize>,
    pub duration_ms: Ms,
    pub shot_ms: Option<Ms>,
    pub keep: Option<Vec<usize>>,
}

pub(super) struct Story {
    pub shots: Vec<Shot>,
    pub counts: Vec<usize>,
    pub music_matches: usize,
}

#[derive(Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Rhythm {
    pub varied: Option<bool>,
    pub bpm: Option<f64>,
    pub beat_offset_ms: Option<Ms>,
    /// A completed project analysis from analyze_music. Omit bpm and beat_offset_ms.
    pub analysis_id: Option<u64>,
    #[serde(skip)]
    pub music: Option<Arc<super::music::Timing>>,
}

impl Rhythm {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.analysis_id.is_none() || self.bpm.is_none() && self.beat_offset_ms.is_none(),
            "Use analysis_id or a fixed bpm, not both"
        );
        if let Some(bpm) = self.bpm {
            ensure!(
                (30.0..=300.).contains(&bpm),
                "bpm must be between 30 and 300"
            );
        }
        if let Some(offset) = self.beat_offset_ms {
            ensure!(
                self.bpm.is_some() && (-DAY..=DAY).contains(&offset),
                "Use a beat offset with bpm"
            );
        }
        Ok(())
    }

    /// Shift adjacent boundaries instead of moving the entire downstream
    /// timeline. Never overshoot the source, shorten a shot by more than
    /// half or alter the requested section duration.
    fn pace(
        &self,
        shots: &mut [Shot],
        samples: &[Candidate],
        start: Ms,
        keep: &HashSet<usize>,
    ) -> usize {
        let mut matches = 0;
        let length = |s: &Shot| s.out_ms - s.in_ms;
        let bounds = |s: &Shot| samples[s.sample_id - 1];
        let recenter = |s: &mut Shot, len: Ms| {
            let c = bounds(s);
            s.in_ms = (c.frame_ms - len / 2).clamp(c.in_ms, c.out_ms - len);
            s.out_ms = s.in_ms + len;
        };
        let mut previous = 0;
        let mut boundary = start;
        // Give the establishing shot and closing view room. Break up long
        // runs of similarly scored footage and hold highlighted moments.
        let pulse = [0.14, -0.03, -0.16, 0.04, 0.11, -0.12, 0.01, -0.08];
        for i in 0..shots.len().saturating_sub(1) {
            let (left, right) = shots.split_at_mut(i + 1);
            let current = &mut left[i];
            let final_pair = right.len() == 1;
            let next = &mut right[0];
            let a = bounds(current);
            let b = bounds(next);
            let original = length(current) + previous;
            let next_len = length(next);
            boundary += original;
            let width = original.min(next_len);
            let movement = if self.varied.unwrap_or(true) {
                let base = if final_pair && i > 0 {
                    -0.13
                } else {
                    pulse[i % pulse.len()]
                };
                let priority = |c: Candidate| if keep.contains(&c.id) { 0.1 } else { 0. };
                // The visual score has already influenced which frames we
                // chose. When following a song, tiny decoder differences in
                // that score must not shift a beat or pick a different one.
                let visual = if self.music.is_some() {
                    0.
                } else {
                    0.0015 * f64::from(a.score - b.score)
                };
                let bias = base + priority(a) - priority(b) + visual;
                (width as f64 * bias.clamp(-0.18, 0.18)).round() as Ms
            } else {
                0
            };
            let low = (-width / 4).max(next_len - b.duration());
            let high = (width / 4).min(a.duration() - length(current));
            let mut shift = movement.clamp(low, high);
            if let Some(music) = &self.music {
                if let Some(at) =
                    music.snap(boundary, boundary + shift, boundary + low, boundary + high)
                {
                    shift = at - boundary;
                    matches += 1;
                }
            } else if let Some(bpm) = self.bpm {
                let period = 60000. / bpm;
                let origin = self.beat_offset_ms.unwrap_or(0);
                let beat = (((boundary + shift - origin) as f64 / period).round() * period).round()
                    as Ms
                    + origin;
                if (low..=high).contains(&(beat - boundary)) {
                    shift = beat - boundary;
                }
            }
            recenter(current, original + shift - previous);
            recenter(next, next_len - shift);
            previous = shift;
        }
        matches
    }
}

pub(super) fn story(
    samples: &[Candidate],
    target: Ms,
    shot_ms: Ms,
    picks: Option<Vec<Choice>>,
    sections: Option<Vec<Section>>,
    skip: Option<Vec<usize>>,
    rhythm: Option<Rhythm>,
) -> Result<Story> {
    ensure!(
        (1..=DAY).contains(&target) && (1..=DAY).contains(&shot_ms),
        "Invalid target_ms or shot_ms"
    );
    if let Some(picks) = picks {
        ensure!(
            sections.is_none() && skip.is_none() && rhythm.is_none(),
            "picks use explicit timing and cannot be combined with sections, skip or rhythm"
        );
        let picks = picks
            .into_iter()
            .map(|p| match p {
                Choice::Id(sample_id) => Pick {
                    sample_id,
                    duration_ms: None,
                    focus_ms: None,
                    subject: None,
                },
                Choice::Timed(p) => p,
            })
            .collect();
        let shots = plan(samples, target, shot_ms, Some(picks))?;
        return Ok(Story {
            counts: vec![shots.len()],
            shots,
            music_matches: 0,
        });
    }
    let rhythm = rhythm.unwrap_or_default();
    rhythm.validate()?;
    let mut at = 0;
    let sections = sections.unwrap_or_else(|| {
        vec![Section {
            label: None,
            first: 1,
            last: Some(samples.len()),
            duration_ms: target,
            shot_ms: None,
            keep: None,
        }]
    });
    ensure!(
        (1..=samples.len()).contains(&sections.len()),
        "Use one or more sections within the scan"
    );
    ensure!(
        sections.iter().all(|s| (1..=DAY).contains(&s.duration_ms))
            && sections.iter().map(|s| s.duration_ms).sum::<Ms>() == target,
        "Section durations must add up to target_ms"
    );
    let mut reserved = HashSet::new();
    for id in skip.unwrap_or_default() {
        ensure!((1..=samples.len()).contains(&id), "Unknown skip ID {id}");
        reserved.insert(id);
    }
    // A closing shot or a future chapter highlight can sit inside an
    // earlier chapter's search range. Reserve it before ranking anything.
    let mut owner = vec![None; samples.len() + 1];
    for (i, section) in sections.iter().enumerate() {
        let last = section.last.unwrap_or(section.first);
        let single = (section.first == last).then_some(last);
        for &id in section.keep.iter().flatten().chain(single.iter()) {
            ensure!(
                (1..=samples.len()).contains(&id)
                    && (section.first..=last).contains(&id)
                    && !reserved.contains(&id),
                "Highlight {id} in section {} is outside the range or skipped",
                i + 1
            );
            ensure!(
                owner[id].is_none_or(|other| other == i),
                "Highlight {id} requested by multiple sections"
            );
            owner[id] = Some(i);
        }
    }
    let mut shots = Vec::new();
    let mut counts = Vec::new();
    let mut music_matches = 0;
    for (i, s) in sections.into_iter().enumerate() {
        let number = i + 1;
        let last = s.last.unwrap_or(s.first);
        let pace = s.shot_ms.unwrap_or(shot_ms);
        ensure!(
            s.first > 0 && s.first <= last && last <= samples.len() && (1..=DAY).contains(&pace),
            "Invalid range or shot_ms in section {number}"
        );
        let keep = s
            .keep
            .unwrap_or_default()
            .into_iter()
            .collect::<HashSet<_>>();
        let mut available = samples[s.first - 1..last]
            .iter()
            .filter(|f| !reserved.contains(&f.id) && owner[f.id].is_none_or(|n| n == i))
            .copied()
            .collect::<Vec<_>>();
        ensure!(
            !available.is_empty(),
            "No unused samples in section {number}"
        );
        // An entire time bucket can be black, e.g. while the camera is
        // stowed. Skip those stretches when the chapter has enough material.
        let viable = |f: &Candidate| f.score >= 18. || keep.contains(&f.id);
        if available
            .iter()
            .copied()
            .filter(viable)
            .map(Candidate::duration)
            .sum::<Ms>()
            >= s.duration_ms
        {
            available.retain(viable);
        }
        let selected = auto(&available, s.duration_ms, pace, &keep);
        let mut segment = plan(samples, s.duration_ms, pace, Some(selected))
            .map_err(|err| anyhow::anyhow!("Section {number}: {err}"))?;
        music_matches += rhythm.pace(&mut segment, samples, at, &keep);
        at += s.duration_ms;
        reserved.extend(segment.iter().map(|s| s.sample_id));
        counts.push(segment.len());
        shots.extend(segment);
    }
    Ok(Story {
        shots,
        counts,
        music_matches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn samples(n: usize) -> Vec<Candidate> {
        (0..n)
            .map(|i| {
                let start = i as Ms * 15000;
                Candidate {
                    id: i + 1,
                    media: 1,
                    in_ms: start,
                    out_ms: start + 15000,
                    frame_ms: start + 7500,
                    luma_pct: 45.,
                    chroma_pct: 15.,
                    detail: 33.,
                    change: 15.,
                    score: if i % 3 == 2 { 1. } else { 75. },
                    signature: [(i % 255) as u8; 24],
                }
            })
            .collect()
    }

    #[test]
    fn four_hours_to_twenty_minutes_without_overlaps() -> Result<()> {
        let frames = samples(960);
        let selected = plan(&frames, 1200000, 8000, None)?;
        assert_eq!(selected.len(), 150);
        assert!(
            selected
                .iter()
                .all(|c| c.out_ms - c.in_ms == 8000 && c.sample_id % 3 != 0)
        );
        assert!(selected.windows(2).all(|w| w[0].out_ms <= w[1].in_ms));
        assert!(selected[0].in_ms < 100000 && selected.last().unwrap().in_ms > 14_300_000);
        Ok(())
    }
    #[test]
    fn hook_and_chapters_keep_required_shots_skip_duds_and_preserve_total() -> Result<()> {
        let frames = samples(960);
        let sections = serde_json::from_str(
            r#"[
            {"first":900,"duration_ms":6000},
            {"first":1,"last":300,"duration_ms":294000,"shot_ms":6000,"keep":[3]},
            {"first":301,"last":960,"duration_ms":900000,"shot_ms":10000}
        ]"#,
        )?;
        let result = story(
            &frames,
            1200000,
            8000,
            None,
            Some(sections),
            Some(vec![2, 8, 10]),
            None,
        )?;
        assert_eq!(result.counts, [1, 49, 90]);
        let shots = result.shots;
        assert_eq!(shots[0].sample_id, 900);
        assert_eq!(shots[1].sample_id, 3);
        let ids = shots.iter().map(|s| s.sample_id).collect::<HashSet<_>>();
        assert_eq!(ids.len(), 140);
        assert!([2, 8, 10].iter().all(|id| !ids.contains(id)));
        assert_eq!(
            shots.iter().map(|c| c.out_ms - c.in_ms).sum::<Ms>(),
            1200000
        );
        let bad =
            serde_json::from_str(r#"[{"first":1,"last":960,"duration_ms":10000,"keep":[5]}]"#)?;
        assert!(story(&frames, 10000, 8000, None, Some(bad), Some(vec![5]), None).is_err());
        Ok(())
    }

    #[test]
    fn varied_edits_hit_the_beat_without_extending_a_short_source() -> Result<()> {
        let mut frames = samples(120);
        let rhythm = Rhythm {
            bpm: Some(120.),
            beat_offset_ms: Some(137),
            ..Default::default()
        };
        let cut = story(&frames, 200000, 8000, None, None, None, Some(rhythm))?;
        let mut total = 0;
        let mut lengths = HashSet::new();
        for s in &cut.shots {
            let len = s.out_ms - s.in_ms;
            lengths.insert(len);
            assert!((4000..=12000).contains(&len));
            total += len;
            if total < 200000 {
                assert_eq!(total % 500, 137);
            }
        }
        assert_eq!(total, 200000);
        assert!(lengths.len() > 4);
        for (i, frame) in frames.iter_mut().enumerate() {
            frame.out_ms = frame.in_ms + 1 + (i * 149 % 1800) as Ms;
            frame.frame_ms = (frame.in_ms + frame.out_ms) / 2;
        }
        let full = frames.iter().map(|f| f.duration()).sum::<Ms>();
        for n in [1, 50, 67, 82, 98, 99, 100] {
            let target = full * n / 100;
            let rhythm = Rhythm {
                bpm: Some(88.5),
                beat_offset_ms: Some(-83),
                ..Default::default()
            };
            let timeline = story(&frames, target, 700, None, None, None, Some(rhythm))?.shots;
            assert_eq!(
                timeline.iter().map(|s| s.out_ms - s.in_ms).sum::<Ms>(),
                target
            );
            assert!(timeline.iter().all(|s| {
                let c = frames[s.sample_id - 1];
                s.in_ms >= c.in_ms && s.out_ms <= c.out_ms && s.in_ms < s.out_ms
            }));
        }
        Ok(())
    }

    #[test]
    fn bypass_a_run_of_blanks_but_respect_requested_shots_and_budget() -> Result<()> {
        let mut frames = samples(20);
        for f in &mut frames {
            f.score = if f.id <= 8 { 0. } else { 80. };
        }
        let result = story(&frames, 60000, 6000, None, None, None, None)?;
        assert_eq!(result.shots.len(), 10);
        assert!(result.shots.iter().all(|s| s.sample_id > 8));
        let sections =
            serde_json::from_str(r#"[{"first":1,"last":20,"duration_ms":60000,"keep":[3]}]"#)?;
        let fixed = story(&frames, 60000, 6000, None, Some(sections), None, None)?;
        assert_eq!(fixed.shots[0].sample_id, 3);
        let full = story(&frames, 300000, 7000, None, None, None, None)?;
        assert_eq!(full.shots.len(), 20);
        Ok(())
    }

    #[test]
    fn reserve_a_closing_hero_shot_before_choosing_chronological_b_roll() -> Result<()> {
        let frames = samples(8);
        let sections = serde_json::from_str(
            r#"[{"first":1,"last":8,"duration_ms":35000},
                {"first":1,"last":8,"duration_ms":5000,"keep":[5]},
                {"first":8,"duration_ms":5000}]"#,
        )?;
        let result = story(&frames, 45000, 7000, None, Some(sections), None, None)?;
        let ids = result.shots.iter().map(|s| s.sample_id).collect::<Vec<_>>();
        assert_eq!(&ids[ids.len() - 2..], &[5, 8]);
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
        Ok(())
    }

    #[test]
    fn directed_edit_obeys_picks_focus_fixed_duration_and_budget() -> Result<()> {
        let mut frames = samples(3);
        frames[2].out_ms = 31500;
        frames[2].frame_ms = 30750;
        let picks = vec![
            Pick {
                sample_id: 2,
                duration_ms: Some(12000),
                focus_ms: Some(15000),
                subject: Some([0.15, 0.6]),
            },
            Pick {
                sample_id: 3,
                duration_ms: None,
                focus_ms: None,
                subject: None,
            },
            Pick {
                sample_id: 1,
                duration_ms: None,
                focus_ms: Some(14999),
                subject: None,
            },
        ];
        let result = plan(&frames, 20001, 8000, Some(picks.clone()))?;
        assert_eq!(result[0].subject, Some([0.15, 0.6]));
        let intervals = result
            .iter()
            .map(|c| (c.in_ms, c.out_ms))
            .collect::<Vec<_>>();
        assert_eq!(intervals, [(15000, 27000), (30000, 31500), (8499, 15000)]);
        assert!(plan(&frames, 35000, 8000, Some(picks.clone())).is_err());
        assert!(plan(&frames, 7000, 8000, Some(picks.clone())).is_err());
        assert!(plan(&frames, 25000, 8000, Some(vec![picks[0], picks[0]])).is_err());
        assert!(plan(&frames, 31501, 8000, None).is_err());
        Ok(())
    }
}
