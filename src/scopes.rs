//! Approximate Rec.709 scopes from sampled display-referred RGB pixels.
//! No file I/O. The editor samples the running compositor, MCP can measure
//! individual source and timeline frames even when the editor is closed.
use image::{Rgb, RgbImage};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum View {
    #[default]
    Waveform,
    Parade,
    Histogram,
    Vector,
}

#[derive(Serialize, Clone, Debug)]
pub struct PaletteSamples {
    pub shadows: Option<String>,
    pub midtones: Option<String>,
    pub highlights: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Metrics {
    pub mean_luma_pct: f32,
    pub near_black_pct: f32,
    pub near_white_pct: f32,
    pub luma_percentiles_pct: [f32; 3],
    pub clipped_high_rgb_pct: [f32; 3],
    pub mean_chroma_pct: f32,
    pub palette: PaletteSamples,
}

fn luma([r, g, b]: [u8; 3]) -> u8 {
    ((54 * r as u32 + 183 * g as u32 + 19 * b as u32 + 128) >> 8) as u8
}

pub fn metrics(frame: &RgbImage) -> Metrics {
    let mut dist = [0u32; 256];
    let mut colors = [[0u64; 3]; 3];
    let mut weights = [0u64; 3];
    let mut clipped = [0u64; 3];
    let mut sum = 0u64;
    let mut saturation = 0u64;
    for px in frame.pixels() {
        let y = luma(px.0);
        dist[y as usize] += 1;
        sum += y as u64;
        let rgb = px.0;
        let chroma = rgb.iter().max().unwrap() - rgb.iter().min().unwrap();
        saturation += chroma as u64;
        let weight = chroma as u64 + 24;
        let zone = (y as usize * 3) / 256;
        weights[zone] += weight;
        for (i, c) in rgb.into_iter().enumerate() {
            colors[zone][i] += c as u64 * weight;
            clipped[i] += u64::from(c >= 254);
        }
    }
    let n = (frame.width() as u64 * frame.height() as u64).max(1);
    let pct = |x: u64| ((x as f64 / n as f64 * 1000.).round() / 10.) as f32;
    let average = |x: u64| ((x as f64 / n as f64 / 255. * 1000.).round() / 10.) as f32;
    let percentile = |fraction: u64| {
        let mut count = 0;
        for (i, &v) in dist.iter().enumerate() {
            count += v as u64;
            if count * 100 >= fraction * n {
                return (i as f32 / 255. * 1000.).round() / 10.;
            }
        }
        0.
    };
    let color = |i: usize| {
        let w = weights[i];
        (w > 0).then(|| {
            let [r, g, b] = colors[i].map(|x| (x + w / 2) / w);
            format!("#{r:02X}{g:02X}{b:02X}")
        })
    };
    Metrics {
        mean_luma_pct: average(sum),
        near_black_pct: pct(dist[..=5].iter().sum::<u32>() as u64),
        near_white_pct: pct(dist[250..].iter().sum::<u32>() as u64),
        luma_percentiles_pct: [percentile(1), percentile(50), percentile(99)],
        clipped_high_rgb_pct: clipped.map(pct),
        mean_chroma_pct: average(saturation),
        palette: PaletteSamples {
            shadows: color(0),
            midtones: color(1),
            highlights: color(2),
        },
    }
}

const BG: [u8; 3] = [15, 17, 21];
const GRID: [u8; 3] = [43, 48, 56];
const RGB: [[u8; 3]; 3] = [[255, 62, 64], [39, 234, 153], [65, 137, 255]];
const GRAY: [u8; 3] = [182, 241, 238];

fn chroma(rgb: [u8; 3]) -> (f32, f32) {
    let y = luma(rgb) as f32;
    (
        (rgb[2] as f32 - y) / (2. * (1. - 0.0722) * 255.),
        (rgb[0] as f32 - y) / (2. * (1. - 0.2126) * 255.),
    )
}
pub fn chart(frame: &RgbImage, view: View) -> RgbImage {
    let (w, h) = if view == View::Vector {
        (300, 300)
    } else {
        (480, 240)
    };
    let mut out = RgbImage::from_pixel(w, h, Rgb(BG));
    let mut counts = vec![[0u32; 3]; (w * h) as usize];
    let mut hist = [[0u32; 256]; 3];
    let point = |rgb: [u8; 3]| {
        let (cb, cr) = chroma(rgb);
        (
            ((0.5 + 0.91 * cb) * w as f32) as u32,
            ((0.5 - 0.91 * cr) * h as f32) as u32,
        )
    };
    for (x, _, pixel) in frame.enumerate_pixels() {
        let index = |x: u32, y: u32| (y.min(h - 1) * w + x.min(w - 1)) as usize;
        let rows = |val: u8| (255 - val as u32) * (h - 1) / 255;
        match view {
            View::Waveform => {
                let i = index(x * w / frame.width(), rows(luma(pixel.0)));
                counts[i][0] += 1;
            }
            View::Parade => {
                for c in 0..3 {
                    let i = index(
                        c * w / 3 + x * (w / 3) / frame.width(),
                        rows(pixel[c as usize]),
                    );
                    counts[i][c as usize] += 1;
                }
            }
            View::Vector => {
                let (x, y) = point(pixel.0);
                let i = index(x, y);
                counts[i][0] += 1;
            }
            View::Histogram => {
                for (c, bins) in hist.iter_mut().enumerate() {
                    bins[pixel[c] as usize] += 1;
                }
            }
        }
    }
    let peak = hist.iter().flatten().copied().max().unwrap_or(1).max(1) as f32;
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let cell = &counts[(y * w + x) as usize];
        let grid = if view == View::Vector {
            let radius = (x as f32 - 150.).hypot(y as f32 - 150.);
            x == 150 || y == 150 || (radius - 136.).abs() < 0.6 || (radius - 68.).abs() < 0.6
        } else {
            y % (h / 4) == 0 || x % (w / (if view == View::Parade { 6 } else { 8 })) == 0
        };
        let mut bg = if grid { GRID } else { BG };
        for c in 0..3 {
            let alpha = if view == View::Histogram {
                let value = (hist[c][(x * 256 / w) as usize] as f32 / peak).sqrt() * (h - 1) as f32;
                if value < h as f32 - y as f32 {
                    continue;
                }
                if value < h as f32 - y as f32 + 3. {
                    0.95
                } else {
                    0.47
                }
            } else {
                if cell[c] == 0 {
                    continue;
                }
                (0.3 + (cell[c] as f32).ln_1p() * 0.19).min(1.)
            };
            let color = if matches!(view, View::Waveform | View::Vector) {
                GRAY
            } else {
                RGB[c]
            };
            for i in 0..3 {
                bg[i] = bg[i].saturating_add((color[i] as f32 * alpha) as u8);
            }
        }
        pixel.0 = bg;
    }
    if view == View::Vector {
        for color in [
            [230, 0, 0],
            [0, 230, 0],
            [0, 0, 230],
            [230, 230, 0],
            [0, 230, 230],
            [230, 0, 230],
        ] {
            let (x, y) = point(color);
            for j in 0..=10 {
                for (u, v) in [(j, 0), (j, 10), (0, j), (10, j)] {
                    out.put_pixel(x + u - 5, y + v - 5, Rgb(color));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_ranges_and_saturated_pixels() {
        let mut frame = RgbImage::new(4, 1);
        for (i, c) in [[0, 0, 0], [128; 3], [255; 3], [255, 0, 0]]
            .into_iter()
            .enumerate()
        {
            frame.put_pixel(i as u32, 0, Rgb(c));
        }
        let stats = metrics(&frame);
        assert_eq!((stats.near_black_pct, stats.near_white_pct), (25., 25.));
        assert_eq!(stats.clipped_high_rgb_pct, [50., 25., 25.]);
        assert_eq!(stats.palette.midtones.as_deref(), Some("#808080"));
        assert_eq!(stats.palette.highlights.as_deref(), Some("#FFFFFF"));
        let wave = chart(&frame, View::Waveform);
        assert!(wave[(0, 239)][1] > 80 && wave[(240, 0)][1] > 80);
        assert!(chart(&frame, View::Vector)[(150, 150)][0] > 80);
        assert!(chart(&frame, View::Parade)[(120, 0)][0] > 80);
    }
}
