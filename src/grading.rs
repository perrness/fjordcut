//! Editable primary controls in encoded RGB. The camera transform runs first.
//! Curves run after the primary corrections and before the spatial vignette.
use crate::language::tr;
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Color balance in a unit disk. Red points right, green upper left, blue
/// lower left. Level is the achromatic adjustment, in the range -1..1.
#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Wheel {
    pub x: f32,
    pub y: f32,
    pub level: f32,
}

impl Wheel {
    pub fn validate(self) -> Result<()> {
        ensure!(
            self.x.hypot(self.y) <= 1.00001 && self.level.abs() <= 1.,
            tr(
                "Hold fargehjulet innenfor sirkelen og nivået mellom −1 og 1",
                "Keep the wheel in the unit disk and the level between −1 and 1"
            )
        );
        Ok(())
    }

    pub fn balance(self) -> [f32; 3] {
        let y = self.y * 0.866_025_4;
        [self.x, -self.x * 0.5 + y, -self.x * 0.5 - y].map(|v| self.level + v)
    }

    pub fn set_color(&mut self, hex: &str, strength: f32) -> Result<()> {
        let hex = hex.trim().trim_start_matches('#');
        ensure!(
            hex.len() == 6 && hex.bytes().all(|v| v.is_ascii_hexdigit()),
            tr("Skriv en farge som #F6AC78", "Use a color such as #F6AC78")
        );
        ensure!(
            (0.0..=1.).contains(&strength),
            tr("Velg styrke 0–1", "Choose strength 0–1")
        );
        let value = u32::from_str_radix(hex, 16)?;
        let [r, g, b] = [16, 8, 0].map(|s| ((value >> s) & 255) as f32 / 255.);
        self.x = (r - (g + b) * 0.5) * strength;
        self.y = (g - b) * 0.866_025_4 * strength;
        self.validate()
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wheels {
    pub lift: Wheel,
    pub gamma: Wheel,
    pub gain: Wheel,
    pub offset: Wheel,
}

impl Wheels {
    pub fn validate(self) -> Result<()> {
        for w in [self.lift, self.gamma, self.gain, self.offset] {
            w.validate()?;
        }
        Ok(())
    }

    pub fn neutral(&self) -> bool {
        *self == Self::default()
    }

    fn map(&self, rgb: [f32; 3]) -> [f32; 3] {
        let offset = self.offset.balance();
        let lift = self.lift.balance();
        let gamma = self.gamma.balance();
        let gain = self.gain.balance();
        std::array::from_fn(|i| {
            let v = rgb[i] + offset[i] * 0.25;
            let lifted = v + lift[i] * 0.25 * (1. - v);
            lifted.max(0.).powf((-gamma[i]).exp2()) * gain[i].exp2()
        })
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    /// Optional #RRGGBB colors. These set the lift, gamma and gain wheels,
    /// keeping their master levels. Missing colors leave their wheel alone.
    pub shadows: Option<String>,
    pub midtones: Option<String>,
    pub highlights: Option<String>,
    /// 0..1, default 0.22. Neutral gray clears a tint.
    pub strength: Option<f32>,
}

impl Palette {
    pub fn apply(&self, controls: &mut Wheels) -> Result<()> {
        let mut changed = false;
        let mut next = *controls;
        for (hex, wheel) in [
            (&self.shadows, &mut next.lift),
            (&self.midtones, &mut next.gamma),
            (&self.highlights, &mut next.gain),
        ] {
            if let Some(hex) = hex {
                wheel.set_color(hex, self.strength.unwrap_or(0.22))?;
                changed = true;
            }
        }
        ensure!(
            changed,
            tr("Velg minst én farge", "Choose at least one color")
        );
        *controls = next;
        Ok(())
    }
}

pub const MAX_POINTS: usize = 10;
pub const GAP: f32 = 0.01;

/// Ordered [input, output] pairs, each in 0..1. First x=0, last x=1.
/// Insert up to eight interior points. [[0,0],[1,1]] resets the channel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "Vec<[f32;2]>", into = "Vec<[f32;2]>")]
#[schemars(with = "Vec<[f32;2]>")]
pub struct Curve {
    len: u8,
    points: [[f32; 2]; MAX_POINTS],
}

impl Default for Curve {
    fn default() -> Self {
        let mut points = [[0.; 2]; MAX_POINTS];
        points[1] = [1., 1.];
        Self { len: 2, points }
    }
}

impl From<Curve> for Vec<[f32; 2]> {
    fn from(c: Curve) -> Self {
        c.points().to_vec()
    }
}

impl TryFrom<Vec<[f32; 2]>> for Curve {
    type Error = anyhow::Error;
    fn try_from(points: Vec<[f32; 2]>) -> Result<Self> {
        ensure!(
            (2..=MAX_POINTS).contains(&points.len())
                && points[0][0] == 0.
                && points.last().unwrap()[0] == 1.
                && points.iter().flatten().all(|v| (0.0..=1.).contains(v))
                && points
                    .windows(2)
                    .all(|pair| pair[1][0] - pair[0][0] >= GAP - 1e-6),
            tr(
                "Bruk 2–10 kurvepunkter fra 0 til 1, med minst 0,01 mellom x-verdiene",
                "Supply 2–10 curve points spanning 0 to 1 with x values at least 0.01 apart"
            )
        );
        let mut c = Self {
            len: points.len() as u8,
            ..Self::default()
        };
        c.points[..points.len()].copy_from_slice(&points);
        Ok(c)
    }
}

impl Curve {
    pub fn points(&self) -> &[[f32; 2]] {
        &self.points[..self.len as usize]
    }

    pub fn insert(&mut self, x: f32, y: f32) -> Option<usize> {
        let i = self.points().partition_point(|p| p[0] < x);
        let n = self.points().len();
        if i == 0
            || i >= n
            || n >= MAX_POINTS
            || x - self.points[i - 1][0] < GAP
            || self.points[i][0] - x < GAP
        {
            return None;
        }
        self.points.copy_within(i..n, i + 1);
        self.len += 1;
        self.points[i] = [x, y.clamp(0., 1.)];
        Some(i)
    }

    pub fn adjust(&mut self, i: usize, x: f32, y: f32) {
        let n = self.points().len();
        if i >= n || !x.is_finite() || !y.is_finite() {
            return;
        }
        let x = if i == 0 || i + 1 == n {
            self.points[i][0]
        } else {
            let low = self.points[i - 1][0] + GAP;
            x.clamp(low, (self.points[i + 1][0] - GAP).max(low))
        };
        self.points[i] = [x, y.clamp(0., 1.)];
    }

    pub fn remove(&mut self, i: usize) -> bool {
        let n = self.points().len();
        if i == 0 || i >= n - 1 {
            return false;
        }
        self.points.copy_within(i + 1..n, i);
        self.points[n - 1] = [0., 0.];
        self.len -= 1;
        true
    }

    // Shape-preserving cubic Hermite interpolation. A local extremum has
    // zero slope so a user's highlights cannot overshoot into clipping.
    pub fn sample(&self, x: f32) -> f32 {
        let points = self.points();
        let x = x.clamp(0., 1.);
        let right = points
            .partition_point(|p| p[0] < x)
            .clamp(1, points.len() - 1);
        let left = right - 1;
        let slope =
            |i: usize| (points[i + 1][1] - points[i][1]) / (points[i + 1][0] - points[i][0]);
        let tangent = |i: usize| {
            if i == 0 {
                return slope(0);
            }
            if i + 1 == points.len() {
                return slope(i - 1);
            }
            let (a, b) = (slope(i - 1), slope(i));
            if a * b <= 0. {
                0.
            } else {
                2. * a * b / (a + b)
            }
        };
        let dx = points[right][0] - points[left][0];
        let t = (x - points[left][0]) / dx;
        let u = 1. - t;
        let a = points[left][1];
        let b = points[right][1];
        (a * u * u * (1. + 2. * t)
            + b * t * t * (1. + 2. * u)
            + dx * t * u * (tangent(left) * u - tangent(right) * t))
            .clamp(a.min(b), a.max(b))
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curves {
    pub master: Curve,
    pub red: Curve,
    pub green: Curve,
    pub blue: Curve,
}

impl Curves {
    pub fn neutral(&self) -> bool {
        *self == Self::default()
    }
    fn map(&self, v: f32) -> [f32; 3] {
        let x = self.master.sample(v);
        [
            self.red.sample(x),
            self.green.sample(x),
            self.blue.sample(x),
        ]
    }
}

// The three channels are separable in each of these two stages. Sample them
// once per grade instead of evaluating powers and splines for every cube entry.
#[derive(Default)]
pub(super) struct Transfers {
    balance: Vec<[f32; 3]>,
    finish: Vec<[f32; 3]>,
}
impl Transfers {
    pub fn new(wheels: &Wheels, curves: &Curves) -> Self {
        let mut result = Self::default();
        let balance = !wheels.neutral();
        let finish = !curves.neutral();
        if balance || finish {
            for i in 0..=4096 {
                let v = i as f32 / 4096.;
                if balance {
                    result.balance.push(wheels.map([v; 3]));
                }
                if finish {
                    result.finish.push(curves.map(v));
                }
            }
        }
        result
    }

    fn lookup(map: &[[f32; 3]], rgb: [f32; 3]) -> [f32; 3] {
        if map.is_empty() {
            return rgb;
        }
        std::array::from_fn(|i| {
            let x = rgb[i].clamp(0., 1.) * 4096.;
            let lo = (x as usize).min(4095);
            let a = map[lo][i];
            a + (map[lo + 1][i] - a) * (x - lo as f32)
        })
    }

    pub fn balance(&self, rgb: [f32; 3]) -> [f32; 3] {
        Self::lookup(&self.balance, rgb)
    }
    pub fn finish(&self, rgb: [f32; 3]) -> [f32; 3] {
        Self::lookup(&self.finish, rgb)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wheels_control_black_mid_white_and_whole_signal_separately() {
        let neutral = Wheel::default();
        let high = Wheel {
            level: 1.,
            ..neutral
        };
        let tone = [0., 0.25, 1.];
        for (controls, expected) in [
            (
                Wheels {
                    lift: high,
                    ..Default::default()
                },
                [0.25, 0.4375, 1.],
            ),
            (
                Wheels {
                    gamma: high,
                    ..Default::default()
                },
                [0., 0.5, 1.],
            ),
            (
                Wheels {
                    gain: high,
                    ..Default::default()
                },
                [0., 0.5, 2.],
            ),
            (
                Wheels {
                    offset: high,
                    ..Default::default()
                },
                [0.25, 0.5, 1.25],
            ),
        ] {
            assert_eq!(
                Transfers::new(&controls, &Curves::default()).balance(tone),
                expected
            );
        }
        assert!(
            Wheel {
                x: 0.8,
                y: 0.9,
                level: 0.
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn curve_knots_round_trip_and_local_extrema_do_not_overshoot() -> Result<()> {
        let mut c = Curve::default();
        let i = c.insert(0.25, 0.75).unwrap();
        c.insert(0.75, 0.25).unwrap();
        for step in 25..=75 {
            assert!((0.25..=0.75).contains(&c.sample(step as f32 / 100.)));
        }
        c.adjust(i, 0.4, 0.95);
        assert!((c.sample(0.4) - 0.95).abs() < 0.0001);
        let json = serde_json::to_value(c)?;
        assert_eq!(serde_json::from_value::<Curve>(json)?, c);
        assert!(serde_json::from_str::<Curve>("[[0,0],[1,1],[0.5,0.5]]").is_err());
        assert!(c.remove(2) && c.remove(1));
        assert_eq!(c, Curve::default());
        Ok(())
    }
}
