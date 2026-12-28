//! Build a single Core Image colour cube per distinct grade, off the render path.
//! The camera transform and creative look operate on encoded SDR RGB in that order.
use crate::grading::{Curves, Transfers, Wheels};
use crate::language::tr;
use crate::model::Id;
use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    #[default]
    Neutral,
    Travel,
    Sunset,
    Nordic,
    Mono,
    FlatLift,
}

impl Look {
    pub const ALL: [Self; 6] = [
        Self::Neutral,
        Self::Travel,
        Self::Sunset,
        Self::Nordic,
        Self::Mono,
        Self::FlatLift,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Neutral => tr("Nøytral", "Neutral"),
            Self::Travel => tr("Reise", "Travel"),
            Self::Sunset => tr("Solnedgang", "Sunset"),
            Self::Nordic => tr("Nordisk", "Nordic"),
            Self::Mono => "Mono",
            Self::FlatLift => tr("Klarhet", "Clarity"),
        }
    }

    pub fn grade(self) -> Grade {
        let mut g = Grade::default();
        match self {
            Self::Neutral => (),
            Self::Travel => {
                g.contrast = 1.1;
                g.saturation = 1.2;
                g.warmth = 0.1;
                g.shadows = 0.12;
                g.wheels.lift.x = -0.055;
                g.wheels.gain.x = 0.035;
                g.wheels.gain.y = 0.022;
                g.curves.master.insert(0.25, 0.238);
                g.curves.master.insert(0.75, 0.764);
            }
            Self::Sunset => {
                g.warmth = 0.45;
                g.tint = 0.08;
                g.highlights = -0.15;
                g.contrast = 1.12;
                g.vignette = 0.22;
                g.wheels.gamma.x = 0.08;
                g.wheels.gamma.y = 0.025;
                g.curves.blue.insert(0.65, 0.615);
            }
            Self::Nordic => {
                g.saturation = 0.84;
                g.warmth = -0.27;
                g.contrast = 1.12;
                g.shadows = 0.14;
                g.wheels.lift.y = -0.06;
                g.curves.red.insert(0.33, 0.301);
            }
            Self::Mono => {
                g.saturation = 0.;
                g.contrast = 1.22;
                g.vignette = 0.35;
            }
            Self::FlatLift => {
                g.contrast = 1.38;
                g.saturation = 1.46;
                g.shadows = -0.09;
                g.highlights = 0.12;
                g.curves.master.insert(0.45, 0.465);
            }
        }
        g
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grade {
    pub lut: Option<Id>,
    pub lut_mix: f32,
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub warmth: f32,
    pub tint: f32,
    pub shadows: f32,
    pub highlights: f32,
    pub vignette: f32,
    #[serde(default, skip_serializing_if = "Wheels::neutral")]
    pub wheels: Wheels,
    #[serde(default, skip_serializing_if = "Curves::neutral")]
    pub curves: Curves,
}

impl Default for Grade {
    fn default() -> Self {
        Self {
            lut: None,
            lut_mix: 1.,
            exposure: 0.,
            contrast: 1.,
            saturation: 1.,
            warmth: 0.,
            tint: 0.,
            shadows: 0.,
            highlights: 0.,
            vignette: 0.,
            wheels: Wheels::default(),
            curves: Curves::default(),
        }
    }
}

impl Grade {
    pub fn validate(&self) -> Result<()> {
        self.wheels.validate()?;
        ensure!(
            self.exposure.abs() <= 3.
                && (0.0..=2.5).contains(&self.contrast)
                && (0.0..=3.0).contains(&self.saturation)
                && (0.0..=1.0).contains(&self.lut_mix)
                && (0.0..=1.0).contains(&self.vignette)
                && [self.warmth, self.tint, self.shadows, self.highlights]
                    .iter()
                    .all(|v| v.abs() <= 1.),
            tr(
                "Fargeinnstillingene er utenfor området",
                "Color settings are out of range"
            )
        );
        Ok(())
    }

    pub fn set_look(&mut self, look: Look) {
        *self = Grade {
            lut: self.lut,
            lut_mix: self.lut_mix,
            ..look.grade()
        };
    }

    // Approximate exposure in gamma-encoded space. Precompute the gain once per cube.
    fn adjust(&self, mut rgb: [f32; 3], gain: f32) -> [f32; 3] {
        rgb[0] *= gain * (1. + self.warmth * 0.22 + self.tint * 0.08);
        rgb[1] *= gain * (1. - self.tint * 0.18);
        rgb[2] *= gain * (1. - self.warmth * 0.22 + self.tint * 0.08);
        let luma = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
        let y = luma.clamp(0., 1.);
        let lift = 0.35 * (self.shadows * (1. - y).powi(2) + self.highlights * y.powi(2));
        rgb.map(|v| {
            ((luma + self.saturation * (v - luma) - 0.45) * self.contrast + 0.45 + lift)
                .clamp(0., 1.)
        })
    }

    pub(crate) fn transfers(&self) -> Transfers {
        Transfers::new(&self.wheels, &self.curves)
    }
    pub(crate) fn swatch(
        &self,
        rgb: [u8; 3],
        camera: Option<&Cube>,
        falloff: f32,
        transfer: &Transfers,
    ) -> [u8; 3] {
        let mut color = rgb.map(|v| v as f32 / 255.);
        if let Some(cube) = camera {
            let mapped = cube.interpolate(color);
            for i in 0..3 {
                color[i] += (mapped[i] - color[i]) * self.lut_mix;
            }
        }
        let shade = 1. - 0.68 * self.vignette * falloff;
        transfer
            .finish(self.adjust(transfer.balance(color), (self.exposure / 2.2).exp2()))
            .map(|v| (v * shade * 255.).round() as u8)
    }

    pub fn table(&self, file: Option<&Path>) -> Result<Table> {
        self.validate()?;
        let source = file.map(cached_cube).transpose()?;
        let n = source.as_ref().map_or(33, |c| c.n.max(33));
        let gain = (self.exposure / 2.2).exp2();
        let mut data = Vec::with_capacity(n * n * n);
        let transfer = self.transfers();
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    let input = [r, g, b].map(|x| x as f32 / (n - 1) as f32);
                    let mut color = input;
                    if let Some(c) = &source {
                        let mapped = if c.n == n {
                            c.rgb[data.len()]
                        } else {
                            c.interpolate(input)
                        };
                        for i in 0..3 {
                            color[i] += (mapped[i] - input[i]) * self.lut_mix;
                        }
                    }
                    let [r, g, b] = transfer.finish(self.adjust(transfer.balance(color), gain));
                    data.push([r, g, b, 1.]);
                }
            }
        }
        Ok(Table { n: n as u32, data })
    }
}

pub struct Table {
    pub n: u32,
    pub data: Vec<[f32; 4]>,
}

pub struct Cube {
    n: usize,
    rgb: Vec<[f32; 3]>,
}

impl Cube {
    fn interpolate(&self, rgb: [f32; 3]) -> [f32; 3] {
        let pos = rgb.map(|v| v * (self.n - 1) as f32);
        let base = pos.map(|v| (v as usize).min(self.n - 2));
        let mut out = [0.; 3];
        for mask in 0..8 {
            let mut index = 0;
            let mut weight = 1.;
            for i in (0..3).rev() {
                let bit = (mask >> i) & 1;
                let t = pos[i] - base[i] as f32;
                weight *= if bit == 1 { t } else { 1. - t };
                index = index * self.n + base[i] + bit;
            }
            for (x, val) in out.iter_mut().zip(self.rgb[index]) {
                *x += val * weight;
            }
        }
        out
    }

    fn parse(s: &str) -> Result<Self> {
        let mut rgb = vec![];
        let mut n: usize = 0;
        for (index, line) in s.trim_start_matches('\u{feff}').lines().enumerate() {
            let mut row = line.split('#').next().unwrap().split_whitespace();
            let Some(first) = row.next() else { continue };
            let mut number = || -> Result<f32> {
                Ok(row
                    .next()
                    .context(tr("Mangler LUT-verdi", "Missing LUT value"))?
                    .parse()?)
            };
            match first {
                "TITLE" => continue,
                "LUT_3D_SIZE" => {
                    ensure!(
                        n == 0,
                        tr("Flere tabeller i samme LUT", "Multiple tables in one LUT")
                    );
                    n = row
                        .next()
                        .context(tr("Mangler LUT-størrelse", "Missing LUT size"))?
                        .parse()?;
                    ensure!(
                        (2..=65).contains(&n),
                        tr(
                            "Støtter 3D LUT fra 2 til 65 punkter per akse",
                            "3D LUTs require 2 to 65 points per axis"
                        )
                    );
                }
                "DOMAIN_MIN" | "DOMAIN_MAX" => {
                    let v = if first == "DOMAIN_MIN" { 0. } else { 1. };
                    ensure!(
                        [number()?, number()?, number()?] == [v; 3],
                        tr("LUT krever domenet 0–1", "A LUT requires a domain of 0–1")
                    );
                }
                "LUT_3D_INPUT_RANGE" => {
                    ensure!(
                        number()? == 0. && number()? == 1.,
                        tr("Ugyldig LUT-domene", "Invalid LUT domain")
                    )
                }
                "LUT_1D_SIZE" => bail!(tr("Velg en 3D .cube-fil", "Select a 3D .cube file")),
                _ => {
                    let value = [
                        first.parse().with_context(|| {
                            crate::language::translated!(
                                "Ugyldig LUT-linje {}",
                                "Invalid LUT row {}",
                                index + 1
                            )
                        })?,
                        number()?,
                        number()?,
                    ];
                    ensure!(
                        n > 0
                            && rgb.len() < n * n * n
                            && row.next().is_none()
                            && value.iter().all(|v| v.is_finite() && v.abs() < 1e5),
                        crate::language::translated!(
                            "Ugyldige LUT-data på linje {}",
                            "Invalid LUT values in row {}",
                            index + 1
                        )
                    );
                    rgb.push(value);
                }
            }
        }
        ensure!(
            n > 0 && rgb.len() == n * n * n,
            tr("Ufullstendig LUT-fil", "Incomplete LUT file")
        );
        Ok(Self { n, rgb })
    }
}

type Cache = (std::path::PathBuf, SystemTime, u64, Arc<Cube>);

pub fn cached_cube(file: &Path) -> Result<Arc<Cube>> {
    #[cfg(windows)]
    crate::files::local_source(file)?;
    static CACHE: OnceLock<Mutex<Vec<Cache>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let meta = fs::metadata(file)?;
    let time = meta.modified()?;
    ensure!(
        meta.is_file() && meta.len() <= 32 * 1024 * 1024,
        tr("Ugyldig LUT-fil", "Invalid LUT file")
    );
    if let Some(entry) = cache
        .lock()
        .unwrap()
        .iter()
        .find(|(path, t, len, _)| path == file && *t == time && *len == meta.len())
    {
        return Ok(entry.3.clone());
    }
    let cube = Arc::new(Cube::parse(&fs::read_to_string(file)?)?);
    let mut entries = cache.lock().unwrap();
    if entries.len() >= 8 {
        entries.remove(0);
    }
    entries.push((file.into(), time, meta.len(), cube.clone()));
    Ok(cube)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_order_validation_and_interpolation() {
        let input = "# demo\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1";
        let cube = Cube::parse(input).unwrap();
        assert_eq!(cube.interpolate([0.25, 0.5, 0.875]), [0.25, 0.5, 0.875]);
        assert!(Cube::parse(&input.replace("1 1 1", "")).is_err());
        assert!(Cube::parse(&input.replace("1 1 1", "1 NaN 1")).is_err());
        assert!(Cube::parse("LUT_3D_SIZE 9484").is_err());
        assert!(Cube::parse("DOMAIN_MIN 1 0 1").is_err());
    }

    #[test]
    fn swatch_uses_camera_mix_before_look_and_corner_shading() {
        let cube = Cube {
            n: 2,
            rgb: vec![[1., 0., 0.]; 8],
        };
        let mut g = Grade::default();
        assert_eq!(
            g.swatch([0, 0, 255], Some(&cube), 0., &g.transfers()),
            [255, 0, 0]
        );
        g.lut_mix = 0.5;
        assert_eq!(
            g.swatch([0, 0, 255], Some(&cube), 0., &g.transfers()),
            [128, 0, 128]
        );
        g.set_look(Look::Mono);
        let center = g.swatch([0, 0, 255], Some(&cube), 0., &g.transfers());
        assert_eq!(center, [center[0]; 3]);
        assert!(g.swatch([0, 0, 255], Some(&cube), 1., &g.transfers())[0] < center[0]);
    }

    #[test]
    fn looks_are_non_destructive_and_preserve_input_transform() {
        let mut grade = Grade {
            lut: Some(7),
            ..Grade::default()
        };
        assert_eq!(
            grade.swatch([11, 53, 225], None, 0., &grade.transfers()),
            [11, 53, 225]
        );
        grade.set_look(Look::Mono);
        assert_eq!(grade.lut, Some(7));
        let [r, g, b] = grade.swatch([27, 120, 230], None, 0., &grade.transfers());
        assert_eq!([r, g, b], [r; 3]);
    }
}
