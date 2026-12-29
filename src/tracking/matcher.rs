//! Track a user-selected detail, with no face recognition or external model.
//! A small patch follows changes in appearance. Keeping the original patch
//! as a second reference reduces drift onto the background.
use crate::language::tr;
use anyhow::{Result, ensure};
use image::RgbImage;

type Color = [u8; 3];

#[derive(Clone)]
struct Sample {
    dx: i32,
    dy: i32,
    weight: i32,
    original: Color,
    recent: Color,
}

#[derive(Clone)]
pub(super) struct Matcher {
    samples: Vec<Sample>,
    center: Color,
    weight: i32,
    size: [i32; 2],
    position: [i32; 2],
    velocity: [f32; 2],
    missed: i32,
}

fn pixel(frame: &RgbImage, x: i32, y: i32) -> Color {
    let x = x.clamp(0, frame.width() as i32 - 1);
    let y = y.clamp(0, frame.height() as i32 - 1);
    frame.get_pixel(x as u32, y as u32).0
}

fn distance(a: Color, b: Color) -> i32 {
    (0..3).map(|i| i32::from(a[i].abs_diff(b[i]))).sum::<i32>() / 3
}

// The patch includes background when the subject is small. Keep a color
// reference at the actual click so a stationary sign cannot take its place.
fn center(frame: &RgbImage, x: i32, y: i32) -> Color {
    let mut sum = [0; 3];
    for j in -1..=1 {
        for i in -1..=1 {
            let p = pixel(frame, x + i, y + j);
            for k in 0..3 {
                sum[k] += i32::from(p[k]);
            }
        }
    }
    sum.map(|v| (v / 9) as u8)
}

impl Matcher {
    pub fn start(frame: &RgbImage, point: [f64; 2]) -> Result<Self> {
        let [w, h] = [frame.width() as i32, frame.height() as i32];
        let x = (point[0] * f64::from(w - 1)).round() as i32;
        let y = (point[1] * f64::from(h - 1)).round() as i32;
        let mut samples = vec![];
        // Start on a detail such as a badge. Widen over a plain shirt until
        // there is enough contrast to follow its edges.
        for step in 1..=(w.min(h) / 25).max(1) {
            samples.clear();
            let mut weight = 0;
            let mut sum = [0; 3];
            for j in -5i32..=5 {
                for i in -5i32..=5 {
                    let dx = i * step;
                    let dy = j * step;
                    let color = pixel(frame, x + dx, y + dy);
                    // Keep most of the weight on the selected detail when
                    // another pedestrian enters the outer part of the patch.
                    let importance = if i.abs().max(j.abs()) <= 2 { 12 } else { 1 };
                    weight += importance;
                    for k in 0..3 {
                        sum[k] += i32::from(color[k]) * importance;
                    }
                    samples.push(Sample {
                        dx,
                        dy,
                        weight: importance,
                        original: color,
                        recent: color,
                    });
                }
            }
            let mean = sum.map(|v| (v / weight) as u8);
            let contrast = samples
                .iter()
                .map(|s| distance(s.original, mean) * s.weight)
                .sum::<i32>()
                / weight;
            if contrast >= 12 {
                // Sparse, low-weight context distinguishes a repeating
                // texture from the same pattern shifted by a few pixels.
                for radius in [8, 13, 19, 26] {
                    let r = radius + (step - 1) * 5;
                    for (dx, dy) in [-r / 2, 0, r / 2]
                        .into_iter()
                        .flat_map(|d| [(d, -r), (d, r), (-r, d), (r, d)])
                    {
                        let color = pixel(frame, x + dx, y + dy);
                        samples.push(Sample {
                            dx,
                            dy,
                            weight: 1,
                            original: color,
                            recent: color,
                        });
                        weight += 1;
                    }
                }
                return Ok(Self {
                    samples,
                    center: center(frame, x, y),
                    weight,
                    size: [w, h],
                    position: [x, y],
                    velocity: [0.; 2],
                    missed: 0,
                });
            }
        }
        anyhow::bail!(tr(
            "Velg et punkt med flere detaljer, for eksempel kanten på en jakke.",
            "Pick a more distinctive detail, such as the edge of a jacket."
        ))
    }

    fn error(&self, frame: &RgbImage, [x, y]: [i32; 2], limit: f32) -> f32 {
        let change = distance(self.center, center(frame, x, y));
        let penalty = (change - 18).max(0) as f32 * 0.35;
        let scale = (4 * self.weight) as f32;
        let threshold = ((limit - penalty) * scale).ceil() as i32;
        let mut sum = 0;
        for s in &self.samples {
            // Every term is non-negative. Once this candidate cannot beat
            // the best match, skip the remaining texture comparisons.
            if sum >= threshold {
                return f32::INFINITY;
            }
            let color = pixel(frame, x + s.dx, y + s.dy);
            // A few changed pixels, e.g. a moving hand, should not outweigh
            // the rest of the patch.
            sum +=
                (3 * distance(color, s.recent) + distance(color, s.original)).min(400) * s.weight;
        }
        sum as f32 / scale + penalty
    }

    /// A miss holds the last reliable point and expands the local search.
    pub fn advance(&mut self, frame: &RgbImage) -> Result<([f64; 2], bool)> {
        let [w, h] = self.size;
        ensure!(
            frame.dimensions() == (w as u32, h as u32),
            "Source size changed"
        );
        let [x, y] = self.position;
        let elapsed = (1 + self.missed) as f32;
        let predicted = [
            (x + (self.velocity[0] * elapsed).round() as i32).clamp(0, w - 1),
            (y + (self.velocity[1] * elapsed).round() as i32).clamp(0, h - 1),
        ];
        let radius = (w.min(h) / 8).max(6) * (2 + self.missed.min(4)) / 2;
        // Refine the best coarse match even when it is initially above
        // the miss threshold. Small subjects may fall between samples.
        let mut best = (f32::INFINITY, [x, y]);
        let visit = |a: i32, b: i32, best: &mut (f32, [i32; 2])| {
            let speed = (a - x).abs() + (b - y).abs();
            let deviation = (a - predicted[0]).abs() + (b - predicted[1]).abs();
            // When two patches look alike, prefer the one moving in the
            // expected direction. Bound the penalty so a clear match can
            // still turn around, and relax it during an occlusion.
            let turn = (2. * deviation as f32 / elapsed).min(18.);
            let cost = (speed + 2 * deviation) as f32 * 1.5 / radius as f32;
            let patch = self.error(frame, [a, b], best.0 - cost);
            // A near-exact texture match can override the prediction.
            let score = cost + patch + turn * (patch / 6.).min(1.).powi(2);
            if score < best.0 {
                *best = (score, [a, b]);
            }
        };
        visit(x, y, &mut best);
        visit(predicted[0], predicted[1], &mut best);
        let step = (radius / 21).clamp(1, 4);
        for (span, stride) in [(radius, step), (step, 1)] {
            let ([ax, ay], [bx, by]) = if span == radius {
                // Search around both the last observation and the prediction.
                ([x, y], predicted)
            } else {
                (best.1, best.1)
            };
            let range = |a: i32, b: i32, size: i32| {
                ((a.min(b) - span).max(0)..=(a.max(b) + span).min(size - 1))
                    .step_by(stride as usize)
            };
            for b in range(ay, by, h) {
                for a in range(ax, bx, w) {
                    visit(a, b, &mut best);
                }
            }
        }
        let [a, b] = best.1;
        let found = best.0 < 38.;
        if found {
            let update = |v: f32, change: i32| (2. * v + change as f32 / elapsed) / 3.;
            self.velocity = [
                update(self.velocity[0], a - x),
                update(self.velocity[1], b - y),
            ];
            self.position = [a, b];
            self.missed = 0;
            // Adapt over several frames so a passer-by cannot immediately
            // replace the selected detail with their own colors.
            for s in &mut self.samples {
                let color = pixel(frame, a + s.dx, b + s.dy);
                for (old, new) in s.recent.iter_mut().zip(color) {
                    *old = ((2 * u16::from(*old) + u16::from(new)) / 3) as u8;
                }
            }
        } else {
            self.missed += 1;
            // Predict only for the search. The visible crop stays at the
            // last match until we have a reliable endpoint to interpolate to.
            if self.missed > 12 {
                self.velocity = [0.; 2];
            }
        }
        let [a, b] = self.position;
        Ok((
            [
                f64::from(a) / f64::from(w - 1),
                f64::from(b) / f64::from(h - 1),
            ],
            found,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn frame(center: Option<[i32; 2]>) -> RgbImage {
        RgbImage::from_fn(320, 180, |x, y| {
            let (x, y) = (x as i32, y as i32);
            if let Some([a, b]) = center
                && (x - a).abs() < 13
                && (y - b).abs() < 20
            {
                return if (x - a + 2 * y - 2 * b).rem_euclid(9) < 3 {
                    Rgb([252, 192, 48])
                } else {
                    Rgb([223, 37, 45])
                };
            }
            // A second object moves independently of the red jacket.
            if let Some([a, _]) = center
                && (320 - a - x).abs() < 13
                && (y - 140).abs() < 20
            {
                return Rgb([19, 234, 95]);
            }
            Rgb([((x + y) % 40) as u8, 26, (100 + (x * 3 + y) % 100) as u8])
        })
    }

    #[test]
    fn follows_the_selected_detail_in_either_direction_and_holds_through_a_miss() -> Result<()> {
        let matcher = Matcher::start(&frame(Some([158, 90])), [158. / 319., 90. / 179.])?;
        for step in [-1, 1] {
            let mut tracker = matcher.clone();
            for n in 0..=12 {
                let center = [158 + n * step * 9, 90 + n * step * 2];
                let (point, found) = tracker.advance(&frame(Some(center)))?;
                assert!(found, "lost at {center:?}");
                assert!(
                    (point[0] * 319. - f64::from(center[0])).abs() < 3.,
                    "{center:?} {point:?}"
                );
                assert!(
                    (point[1] * 179. - f64::from(center[1])).abs() < 3.,
                    "{center:?} {point:?}"
                );
                if n == 4 {
                    assert_eq!(tracker.advance(&frame(None))?, (point, false));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn keeps_direction_across_a_gap_with_two_similar_subjects() -> Result<()> {
        // Both jackets match the selected patch. The nearer one is behind
        // the pedestrian's last position, the other is on their trajectory.
        let picture = |people: &[i32]| {
            RgbImage::from_fn(320, 180, |x, y| {
                if y.abs_diff(90) <= 7 && people.iter().any(|a| (x as i32 - a).abs() <= 4) {
                    Rgb([41, 34, 28])
                } else {
                    Rgb([186, 187, 191])
                }
            })
        };
        for direction in [1, -1] {
            let mut tracker = Matcher::start(&picture(&[160]), [160. / 319., 90. / 179.])?;
            for i in 0..=4 {
                let x = 160 + direction * 6 * i;
                assert!(tracker.advance(&picture(&[x]))?.1);
            }
            assert!(!tracker.advance(&picture(&[]))?.1);
            let expected = 160 + direction * 36;
            let other = 160 + direction * 17;
            let ([x, _], found) = tracker.advance(&picture(&[expected, other]))?;
            assert!(found);
            assert!(
                (x * 319. - f64::from(expected)).abs() < 2.,
                "x = {}",
                x * 319.
            );
        }
        Ok(())
    }

    #[test]
    fn stays_with_the_selected_pedestrian_as_a_similar_coat_passes_in_front() -> Result<()> {
        // Very similar colors, and both coats briefly fill the entire patch.
        let crossing = |step: i32| {
            RgbImage::from_fn(320, 180, |x, y| {
                let x = x as i32;
                if y.abs_diff(90) <= 10 && (x - (160 + 2 * step)).abs() <= 8 {
                    Rgb([35, 33, 37])
                } else if y.abs_diff(90) <= 10 && (x - (160 - step)).abs() <= 8 {
                    Rgb([30, 28, 35])
                } else {
                    Rgb([175, 182, 189])
                }
            })
        };
        for direction in [1, -1] {
            let start = -16 * direction;
            let point = [f64::from(160 - start) / 319., 90. / 179.];
            let mut tracker = Matcher::start(&crossing(start), point)?;
            for i in -16..=16 {
                let step = i * direction;
                let ([x, _], found) = tracker.advance(&crossing(step))?;
                if i > 6 {
                    assert!(
                        found && (x * 319. - f64::from(160 - step)).abs() < 3.,
                        "step {step}, x = {}",
                        x * 319.
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn accepts_a_clear_match_after_a_fast_diagonal_move() -> Result<()> {
        let mut tracker = Matcher::start(&frame(Some([50, 50])), [50. / 319., 50. / 179.])?;
        for i in (0..=10).chain((0..10).rev()) {
            let at = [50 + 19 * i, 50 + 7 * i];
            let ([x, y], found) = tracker.advance(&frame(Some(at)))?;
            assert!(found, "lost at {at:?}");
            assert!((x * 319. - f64::from(at[0])).abs() < 3.);
            assert!((y * 179. - f64::from(at[1])).abs() < 3.);
        }
        Ok(())
    }

    #[test]
    fn small_moving_detail_returns_on_the_other_side_of_a_sign() -> Result<()> {
        // The jacket occupies only a few pixels. A large fixed template
        // attaches to the stationary background as the pedestrian recedes.
        let crossing = |n: i32| {
            let x = 270 - 2 * n;
            let y = 130 - n / 2;
            RgbImage::from_fn(352, 264, |a, b| {
                let (a, b) = (a as i32, b as i32);
                if (a - 180).abs() <= 10 && (b - 107).abs() <= 17 {
                    Rgb([71, 190, 194])
                } else if (a - x).abs() <= 5 - n / 45 && (b - y).abs() <= 5 {
                    Rgb([190, 26, 34])
                } else if (a - x).abs() <= 3 && (b - y).abs() <= 17 {
                    Rgb([42, 44, 54])
                } else if b < 100 {
                    Rgb([125, 134, 112])
                } else {
                    Rgb([200, 197, 196])
                }
            })
        };
        for (start, step) in [(0, 1), (90, -1)] {
            let point = [
                f64::from(270 - 2 * start) / 351.,
                f64::from(130 - start / 2) / 263.,
            ];
            let mut tracker = Matcher::start(&crossing(start), point)?;
            for j in 0..=90 {
                let n = start + step * j;
                let ([x, y], found) = tracker.advance(&crossing(n))?;
                if n == 45 {
                    assert!(!found);
                } else if (n - 45).abs() > 10 {
                    assert!(
                        found && (x * 351. - f64::from(270 - 2 * n)).abs() < 5.,
                        "x at {n}: {x}"
                    );
                    assert!(
                        (y * 263. - f64::from(130 - n / 2)).abs() < 6.,
                        "y at {n}: {y}"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn flat_image_does_not_invent_motion() {
        assert!(Matcher::start(&RgbImage::new(320, 180), [0.5, 0.5]).is_err());
    }
}
