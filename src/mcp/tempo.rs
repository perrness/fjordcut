//! Coarse, fixed-tempo beat grid for music. Keep the 10 ms onset envelope on
//! the Mac. Variable tempo, weak percussion and ambiguous rhythms may not fit.
use serde::Serialize;
use std::f64::consts::TAU;

#[derive(Serialize, Debug)]
pub(super) struct Tempo {
    pub bpm: f64,
    pub beat_offset_ms: i64,
    pub alignment: f64,
}

pub(super) fn estimate(peaks: &[f32]) -> Option<Tempo> {
    if peaks.len() < 400 {
        return None;
    }
    let highest = peaks.iter().copied().fold(0., f32::max);
    if highest < 0.008 {
        return None;
    }
    let mut accents = Vec::<(f64, f64)>::new();
    let mut last = 0;
    let mut average = 0.;
    for (i, &p) in peaks.iter().enumerate() {
        let rise = p - average;
        if rise > 0.13 * highest && (accents.is_empty() || i >= last + 7) {
            // Keep the leading edge. A transient that straddles a 10 ms
            // boundary is one event even if the second bin is louder.
            accents.push((i as f64 * 0.01, rise as f64));
            last = i;
        }
        average = if p > average {
            0.45 * average + 0.55 * p
        } else {
            0.92 * average + 0.08 * p
        };
    }
    if accents.len() < 7 || accents.last()?.0 - accents.first()?.0 < 3.5 {
        return None;
    }
    let sum = accents.iter().map(|(_, weight)| weight).sum::<f64>();
    let mut best = (0., 0., 0.);
    // Phase concentration favors a consistent pulse. Prefer a lower
    // fundamental when an octave is equally well supported.
    for step in 240..=760 {
        let bpm = step as f64 * 0.25;
        let (mut x, mut y) = (0., 0.);
        for (t, weight) in &accents {
            let (sin, cos) = (TAU * t * bpm / 60.).sin_cos();
            x += cos * weight;
            y += sin * weight;
        }
        let score = x.hypot(y) / sum;
        if score > best.0 && !(bpm > best.1 * 1.8 && score - best.0 < 0.04) {
            let phase = (y.atan2(x) / TAU).rem_euclid(1.);
            best = (score, bpm, phase);
        }
    }
    let (alignment, bpm, phase) = best;
    if alignment < 0.35 {
        return None;
    }
    let period = 60000. / bpm;
    let offset = (period * phase).round();
    Some(Tempo {
        bpm,
        beat_offset_ms: if offset >= period - 5. {
            0
        } else {
            offset as i64
        },
        alignment: (alignment * 100.).round() / 100.,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tempo_follows_events_not_the_first_sample() {
        for bpm in [71., 90., 112.5, 120., 128., 166.] {
            let mut peaks = vec![0.; 3000];
            let mut t = 0.13;
            while t < 29.95 {
                peaks[(t * 100.0_f64).round() as usize] = 0.9;
                t += 60. / bpm;
            }
            let tempo = estimate(&peaks).unwrap();
            assert_eq!(tempo.bpm, bpm);
            assert!((tempo.beat_offset_ms - 130).abs() <= 5, "{tempo:?}");
            assert!(tempo.alignment > 0.95);
        }
        assert!(estimate(&[0.25; 3000]).is_none());
        assert!(estimate(&[0.; 9000]).is_none());
    }
}
