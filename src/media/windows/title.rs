//! Titles are pixels, never FFmpeg filter text. Draw at the displayed
//! size so short captions and long sentences use consistent type.
use super::*;
use ab_glyph::{Font, FontArc, ScaleFont, point};
use image::{Rgba, RgbaImage};
use std::sync::OnceLock;

fn light() -> &'static FontArc {
    static LIGHT: OnceLock<FontArc> = OnceLock::new();
    LIGHT.get_or_init(|| FontArc::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).unwrap())
}

fn font(postcard: bool) -> &'static FontArc {
    static BODY: OnceLock<Option<FontArc>> = OnceLock::new();
    static ITALIC: OnceLock<Option<FontArc>> = OnceLock::new();
    let cell = if postcard { &ITALIC } else { &BODY };
    cell.get_or_init(|| {
        let name = if postcard {
            "georgiai.ttf"
        } else {
            "segoeuib.ttf"
        };
        std::env::var_os("SystemRoot")
            .and_then(|root| std::fs::read(PathBuf::from(root).join("Fonts").join(name)).ok())
            .and_then(|bytes| FontArc::try_from_vec(bytes).ok())
    })
    .as_ref()
    .unwrap_or_else(|| light())
}

fn face(primary: &'static FontArc, c: char) -> &'static FontArc {
    if primary.glyph_id(c).0 != 0 {
        return primary;
    }
    static FALLBACK: OnceLock<Option<FontArc>> = OnceLock::new();
    FALLBACK
        .get_or_init(|| {
            crate::files::subtitle_font()
                .ok()
                .and_then(|data| FontArc::try_from_vec(data).ok())
        })
        .as_ref()
        .unwrap_or(primary)
}

pub(super) fn draw(item: &Overlay, size: [usize; 2]) -> Result<RgbaImage> {
    let family = font(item.style == TitleStyle::Postcard);
    let text = item.text.as_deref().context("Missing title")?;
    let lines = text.split('\n').collect::<Vec<_>>();
    // Layout in em units, as in the CoreText compositor. ab_glyph's
    // pixel scale includes the ascender and descender of each face.
    let em_size = |font: &FontArc| {
        font.units_per_em()
            .map_or(128., |units| 128. * font.height_unscaled() / units)
    };
    let widths: Vec<f32> = lines
        .iter()
        .map(|line| {
            line.chars()
                .map(|c| {
                    let f = face(family, c);
                    let measure = f.as_scaled(em_size(f));
                    measure.h_advance(measure.glyph_id(c))
                })
                .sum()
        })
        .collect();
    let bar = widths.iter().copied().fold(1., f32::max) + 108.;
    let em = if size[0] > size[1] {
        27.
    } else if size[0] < size[1] {
        17.
    } else {
        22.
    };
    let span = if item.subtitle {
        bar.max(128. * em)
    } else {
        bar
    };
    let width = (size[0] as f64 * item.width).round().max(1.) as u32;
    let scale = width as f32 / span;
    let height = ((lines.len() as f32 * 166. + 32.) * scale).ceil() as u32;
    ensure!(
        u64::from(width) * u64::from(height) <= 32_000_000,
        "Title too large to render"
    );
    let mut image = RgbaImage::new(width, height);
    let label = item.style == TitleStyle::Label;
    if label {
        let half = (bar * scale / 2.).min(width as f32 / 2.);
        let mid = width as f32 / 2.;
        let corner = (scale * 28.).min(height as f32 / 2.).min(half);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let dx = ((x as f32 + 0.5 - mid).abs() - half + corner).max(0.);
            let dy =
                ((y as f32 + 0.5 - height as f32 / 2.).abs() - height as f32 / 2. + corner).max(0.);
            if dx * dx + dy * dy <= corner * corner {
                *pixel = Rgba([9, 14, 22, 199]);
            }
        }
    }
    for (row, line) in lines.iter().enumerate() {
        let mut x = (width as f32 - widths[row] * scale) * 0.5;
        for c in line.chars() {
            let f = face(family, c);
            let font = f.as_scaled(em_size(f) * scale);
            let y = (143. + 166. * row as f32) * scale;
            let mut glyph = font.scaled_glyph(c);
            let origin = x;
            x += font.h_advance(glyph.id);
            // A minimal Windows installation may lack Segoe UI Bold.
            // Give the embedded light face enough weight at preview size.
            let weight = if item.subtitle && std::ptr::eq(f, light()) {
                7. * scale
            } else {
                0.
            };
            let offsets = [(0., 0.), (weight, 0.), (0., weight), (weight, weight)];
            for &(dx, dy) in &offsets[..if weight > 0. { 4 } else { 1 }] {
                glyph.position = point(origin + dx, y + dy);
                let Some(outline) = font.outline_glyph(glyph.clone()) else {
                    continue;
                };
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, coverage| {
                    let x = (bounds.min.x as i32 + gx as i32) as u32;
                    let y = (bounds.min.y as i32 + gy as i32) as u32;
                    if x >= width || y >= height {
                        return;
                    }
                    let a = (255. * coverage).round() as u8;
                    if !label {
                        let d = (scale * 5.).ceil() as u32;
                        if y + d < height && image[(x, y + d)][3] == 0 {
                            image[(x, y + d)] = Rgba([0, 0, 0, a / 2]);
                        }
                    }
                    let bg = image[(x, y)];
                    let alpha = coverage + (1. - coverage) * f32::from(bg[3]) / 255.;
                    let mut pixel = Rgba([255, 255, 255, (alpha * 255.).round() as u8]);
                    if alpha > 0. {
                        for channel in 0..3 {
                            pixel[channel] = (f32::from(bg[channel])
                                + (255. - f32::from(bg[channel])) * coverage / alpha)
                                .round() as u8;
                        }
                    }
                    image[(x, y)] = pixel;
                });
            }
        }
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multilingual_subtitles_have_drawable_outlines() {
        for c in "Blåbær你好海こんにちは".chars() {
            let glyphs = face(font(false), c).as_scaled(42.);
            let glyph = glyphs.scaled_glyph(c);
            assert_ne!(glyph.id.0, 0, "Missing {c}");
            assert!(glyphs.outline_glyph(glyph).is_some(), "Cannot draw {c}");
        }
    }
}
