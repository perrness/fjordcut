use super::{decoder::Reader, *};

pub(super) fn timing(m: &Media, source_us: Ms, speed: f64, num: Ms, den: Ms) -> (Ms, String) {
    // A GIF has variable delays and interdependent palettes. Decode it
    // from the beginning. For camera clips, seek with a short preroll so
    // the frame spanning the desired timestamp remains available.
    if m.kind == Kind::Image {
        return (0, "null".to_owned());
    }
    let seek = if m.kind == Kind::Gif {
        0
    } else {
        (source_us - 250_000).max(0)
    };
    // A source timestamp can have been rounded to a whole millisecond.
    // A half-millisecond tie rounds forward to the next edit label.
    let phase = source_us - seek + 499;
    (
        seek,
        format!(
            "settb=AVTB,setpts=(PTS-{phase})/{speed:.12},tpad=stop_mode=clone:stop_duration=1,fps=fps={num}/{den}:start_time=0:round=up"
        ),
    )
}

fn grade(filter: &mut String, cube: Option<usize>, vignette: f32) {
    if let Some(i) = cube {
        filter.push_str(&format!(",lut3d=file=grade-{i}.cube:interp=trilinear"));
    }
    if vignette > 0. {
        filter.push_str(&format!(",vignette=angle={:.6}:dither=0", vignette * 1.05));
    }
}

// The fps filter restarts t at zero for each seek. A balanced expression
// keeps the decoder's stack and work per output frame logarithmic.
fn crop_position(keys: &[[f64; 3]], axis: usize, start: f64, gap: u32, offset: f64) -> String {
    fn segment(keys: &[[f64; 3]], axis: usize, start: f64) -> String {
        match keys {
            [a] => format!("{:.9}", a[axis]),
            [a, b] => {
                let t = a[0] - start;
                let dt = b[0] - a[0];
                let delta = b[axis] - a[axis];
                format!(
                    "({:.9}+({delta:.9})*clip((t-({t:.9}))/{dt:.9},0,1))",
                    a[axis]
                )
            }
            _ => {
                let mid = keys.len() / 2;
                let t = keys[mid][0] - start;
                let left = segment(&keys[..=mid], axis, start);
                let right = segment(&keys[mid..], axis, start);
                format!("if(lt(t,{t:.9}),{left},{right})")
            }
        }
    }
    if keys.is_empty() || gap == 0 {
        return ((f64::from(gap) * (1. + offset) * 0.5).round() as u32).to_string();
    }
    // Like OffsetPan on Mac, shift the visible crop, including at an edge.
    let pan = segment(keys, axis, start);
    format!("'floor(0.5+{gap}*(1+clip(clip({pan},-1,1)+({offset:.9}),-1,1))/2)'")
}

// Clip to the output before scaling. A 6x zoom must not make a temporary
// frame six times wider and taller than the 4K master.
fn fit(
    filter: &mut String,
    m: &Media,
    w: u32,
    h: u32,
    shot: &Shot,
    deep: bool,
    start: f64,
) -> Result<()> {
    let clip = &shot.clip;
    ensure!(m.width > 0 && m.height > 0, "Missing video dimensions");
    let sx = f64::from(w) / f64::from(m.width);
    let sy = f64::from(h) / f64::from(m.height);
    let scale = clip.zoom * if clip.fill { sx.max(sy) } else { sx.min(sy) };
    let axis = |original: u32, canvas: u32, pan: f64, index| {
        let scaled = (f64::from(original) * scale).round().max(1.) as u32;
        let crop = (f64::from(canvas) / scale)
            .round()
            .clamp(1., f64::from(original)) as u32;
        let pad = canvas.saturating_sub(scaled);
        (
            crop,
            crop_position(&shot.motion, index, start, original - crop, pan),
            scaled.min(canvas),
            (f64::from(pad) * (1. + pan) * 0.5).round() as u32,
        )
    };
    let (cw, cx, sw, x) = axis(m.width, w, clip.pan_x, 1);
    let (ch, cy, sh, y) = axis(m.height, h, clip.pan_y, 2);
    let format = if deep { "rgb48le" } else { "rgb24" };
    filter.push_str(&format!(
        ",crop={cw}:{ch}:{cx}:{cy}:exact=1,scale={sw}:{sh}:flags=bicubic+accurate_rnd+full_chroma_int,setsar=1,format={format}"
    ));
    grade(filter, shot.cube, clip.grade.vignette);
    if sw < w || sh < h {
        // Letterbox after the LUT. A cube may intentionally lift black.
        filter.push_str(&format!(",format={format},pad={w}:{h}:{x}:{y}:black"));
    }
    Ok(())
}

fn main_reader(scene: &Scene, shot: &Shot, time_us: Ms, deep: bool) -> Result<Reader> {
    let e = &scene.0.edit;
    let clip = &shot.clip;
    let m = &scene.0.sources[&clip.media];
    // Never restart a continuous source at the rounded in-point of
    // a split. Filters may change there, but the camera clock does not.
    let elapsed = (time_us - shot.run_start_us).max(0);
    let us = shot.run_source_us + (elapsed as f64 * clip.speed).round() as Ms;
    let (seek, mut filter) = timing(m, us, clip.speed, e.fps_num, e.fps_den);
    let start = (time_us - shot.start_us) as f64 / 1_000_000.;
    fit(&mut filter, m, e.width, e.height, shot, deep, start)?;
    let format = if deep { "rgb48le" } else { "rgb24" };
    Reader::start(
        &m.path,
        m.kind,
        seek,
        Some(scene.0.folder.path()),
        &[
            "-map",
            "0:V:0",
            "-vf",
            &filter,
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            format,
            "-f",
            "rawvideo",
        ],
    )
}

struct Graphic {
    pixels: Vec<u8>,
    width: usize,
    reader: Option<Reader>,
    left: i64,
    top: i64,
    cycle: Ms,
}

impl Graphic {
    fn open(scene: &Scene, layer: &Layer, at: Ms, time_us: Ms, deep: bool) -> Result<Self> {
        let item = &layer.item;
        let e = &scene.0.edit;
        let position = |w: u32, h: u32| {
            (
                (f64::from(e.width) * item.x - f64::from(w) / 2.).round() as i64,
                (f64::from(e.height) * item.y - f64::from(h) / 2.).round() as i64,
            )
        };
        let Some(id) = item.media else {
            let pixels = title::draw(item, scene.size())?;
            let (left, top) = position(pixels.width(), pixels.height());
            let width = pixels.width() as usize;
            // Titles originate as eight-bit artwork. Duplicate the bytes
            // only for these, keeping full precision for decoded layers.
            let pixels = if deep {
                pixels.into_raw().into_iter().flat_map(|v| [v, v]).collect()
            } else {
                pixels.into_raw()
            };
            return Ok(Self {
                pixels,
                width,
                reader: None,
                left,
                top,
                cycle: Ms::MAX,
            });
        };
        let m = &scene.0.sources[&id];
        ensure!(m.width > 0 && m.height > 0, "Missing graphic dimensions");
        let w = (f64::from(e.width) * item.width).round().max(1.) as u32;
        let h = (f64::from(w) * f64::from(m.height) / f64::from(m.width))
            .round()
            .max(1.) as u32;
        let (x, y) = position(w, h);
        let left = x.max(0);
        let top = y.max(0);
        let visible_w = (x + i64::from(w)).min(i64::from(e.width)) - left;
        let visible_h = (y + i64::from(h)).min(i64::from(e.height)) - top;
        ensure!(visible_w > 0 && visible_h > 0, "Layer outside the canvas");
        let (source_us, cycle) = if m.kind == Kind::Gif {
            let local = (at - item.at_ms + item.offset_ms) % m.duration_ms;
            (local * 1000, at + m.duration_ms - local)
        } else {
            ((time_us - layer.origin_us).max(0), Ms::MAX)
        };
        let (seek, mut filter) = timing(m, source_us, 1., e.fps_num, e.fps_den);
        let crop = |n: i64, source: u32, display: u32| {
            ((n as f64) * f64::from(source) / f64::from(display)).round() as u32
        };
        let cx = crop(left - x, m.width, w).min(m.width - 1);
        let cy = crop(top - y, m.height, h).min(m.height - 1);
        let cw = crop(visible_w, m.width, w).clamp(1, m.width - cx);
        let ch = crop(visible_h, m.height, h).clamp(1, m.height - cy);
        let format = if deep { "rgba64le" } else { "rgba" };
        filter.push_str(&format!(",crop={cw}:{ch}:{cx}:{cy}:exact=1,scale={visible_w}:{visible_h}:flags=bicubic+accurate_rnd+full_chroma_int,setsar=1,format={format}"));
        grade(
            &mut filter,
            layer.cube,
            item.grade.map_or(0., |g| g.vignette),
        );
        let mut reader = Reader::start(
            &m.path,
            m.kind,
            seek,
            Some(scene.0.folder.path()),
            &[
                "-map",
                "0:V:0",
                "-vf",
                &filter,
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                format,
                "-f",
                "rawvideo",
            ],
        )?;
        let width = visible_w as usize;
        let mut pixels = vec![0; width * visible_h as usize * if deep { 8 } else { 4 }];
        if m.kind == Kind::Image {
            reader.fill(&mut pixels)?;
        }
        Ok(Self {
            pixels,
            width,
            reader: (m.kind != Kind::Image).then_some(reader),
            left,
            top,
            cycle,
        })
    }

    fn paint(
        &mut self,
        background: &mut [u8],
        size: [usize; 2],
        alpha: f64,
        deep: bool,
    ) -> Result<()> {
        if let Some(reader) = &mut self.reader {
            reader.fill(&mut self.pixels)?;
        }
        let max = if deep { 65535 } else { 255 };
        let opacity = (alpha * f64::from(max)).round() as u32;
        let stride = if deep { 6 } else { 3 };
        let rgba = if deep { 8 } else { 4 };
        let width = self.width;
        let lo = (-self.left).max(0) as usize;
        let hi = (size[0] as i64 - self.left).clamp(0, width as i64) as usize;
        if lo >= hi || opacity == 0 {
            return Ok(());
        }
        for (row, line) in self.pixels.chunks_exact(width * rgba).enumerate() {
            let y = self.top + row as i64;
            if y < 0 || y >= size[1] as i64 {
                continue;
            }
            let offset = (y as usize * size[0] + self.left.max(0) as usize) * stride;
            for (top, bottom) in line[lo * rgba..hi * rgba]
                .chunks_exact(rgba)
                .zip(background[offset..].chunks_exact_mut(stride))
            {
                if deep {
                    let component = |x: &[u8]| u32::from(u16::from_le_bytes([x[0], x[1]]));
                    let a = (component(&top[6..]) * opacity + 32767) / 65535;
                    if a == 0 {
                        continue;
                    }
                    for (src, dst) in top.chunks_exact(2).zip(bottom.chunks_exact_mut(2)) {
                        let value =
                            (component(src) * a + component(dst) * (65535 - a) + 32767) / 65535;
                        dst.copy_from_slice(&(value as u16).to_le_bytes());
                    }
                } else {
                    let a = (u32::from(top[3]) * opacity + 127) / 255;
                    if a == 0 {
                        continue;
                    }
                    for c in 0..3 {
                        bottom[c] = ((u32::from(top[c]) * a
                            + u32::from(bottom[c]) * (255 - a)
                            + 127)
                            / 255) as u8;
                    }
                }
            }
        }
        Ok(())
    }
}

// The timeline is Rec.709. JPEG previews and egui textures use sRGB.
// Keep encoder samples in their original transfer function.
fn display_rgb(
    pixels: &mut [u8],
    [width, height]: [usize; 2],
    scopes: bool,
) -> Option<image::RgbImage> {
    // Video scopes read the Rec.709 composition before the viewing transform.
    let sample = scopes.then(|| {
        image::RgbImage::from_fn(256, 144, |x, y| {
            let i = (y as usize * height / 144 * width + x as usize * width / 256) * 3;
            image::Rgb([pixels[i], pixels[i + 1], pixels[i + 2]])
        })
    });
    static LUT: std::sync::LazyLock<[u8; 256]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|i| {
            let v = i as f64 / 255.;
            let linear = if v < 0.081 {
                v / 4.5
            } else {
                ((v + 0.099) / 1.099).powf(1. / 0.45)
            };
            let srgb = if linear <= 0.0031308 {
                12.92 * linear
            } else {
                1.055 * linear.powf(1. / 2.4) - 0.055
            };
            (srgb * 255.).round() as u8
        })
    });
    let lut = &*LUT;
    for v in pixels {
        *v = lut[*v as usize];
    }
    sample
}

/// Sequential reads keep one decoder until the next cut. At most the
/// currently visible artwork and overlapping footage stay resident.
pub(crate) struct Pictures<'a> {
    scene: &'a Scene,
    index: Ms,
    deep: bool,
    frame: Vec<u8>,
    current: Option<(Id, Reader)>,
    graphics: HashMap<Id, Graphic>,
}

impl<'a> Pictures<'a> {
    pub(crate) fn new(scene: &'a Scene, index: Ms, deep: bool) -> Self {
        let [w, h] = scene.size();
        Self {
            scene,
            index,
            deep,
            frame: vec![0; w * h * if deep { 6 } else { 3 }],
            current: None,
            graphics: HashMap::new(),
        }
    }

    pub(crate) fn next(&mut self) -> Result<&[u8]> {
        self.next_frame()?;
        Ok(&self.frame)
    }

    pub(crate) fn display(
        &mut self,
        still: Option<Ms>,
        scopes: bool,
    ) -> Result<(&[u8], Option<image::RgbImage>)> {
        debug_assert!(!self.deep);
        if let Some(at) = still {
            // A requested still uses the actual edit point, even if an overlay
            // is shorter than one frame. Playback follows the frame grid.
            let edit = &self.scene.0.edit;
            let i = edit.clips.partition_point(|s| s.at_ms <= at) - 1;
            self.compose(i, at, edit.mark(edit.map_time(at, true)))?;
        } else {
            self.next_frame()?;
        }
        let sample = display_rgb(&mut self.frame, self.scene.size(), scopes);
        Ok((&self.frame, sample))
    }

    fn next_frame(&mut self) -> Result<()> {
        let edit = &self.scene.0.edit;
        let time_us = edit.frame_us(self.index);
        ensure!(time_us < edit.end_us, "End of movie");
        let i = edit.clips.partition_point(|s| s.start_us <= time_us) - 1;
        let shot = &edit.clips[i];
        let at = self
            .scene
            .time(self.index)
            .clamp(shot.at_ms, shot.at_ms + shot.duration_ms - 1);
        self.compose(i, at, time_us)
    }

    fn compose(&mut self, i: usize, at: Ms, time_us: Ms) -> Result<()> {
        let edit = &self.scene.0.edit;
        let shot = &edit.clips[i];
        let c = &shot.clip;
        if self.current.as_ref().is_none_or(|(id, _)| *id != c.id) {
            self.current = Some((c.id, main_reader(self.scene, shot, time_us, self.deep)?));
        }
        self.current.as_mut().unwrap().1.fill(&mut self.frame)?;
        let opacity = fade(
            (at - shot.at_ms) as f64,
            shot.duration_ms,
            c.fade_in_ms,
            c.fade_out_ms,
        );
        if opacity < 1. {
            if self.deep {
                for pixel in self.frame.chunks_exact_mut(2) {
                    let value = f64::from(u16::from_le_bytes([pixel[0], pixel[1]])) * opacity;
                    pixel.copy_from_slice(&(value.round() as u16).to_le_bytes());
                }
            } else {
                for pixel in &mut self.frame {
                    *pixel = (f64::from(*pixel) * opacity).round() as u8;
                }
            }
        }
        let mut active = HashMap::new();
        for layer in &edit.overlays {
            let item = &layer.item;
            let local = at - item.at_ms;
            if !(0..item.duration_ms).contains(&local) {
                continue;
            }
            ensure!(active.len() < 64, "Too many overlapping layers");
            let mut graphic = match self.graphics.remove(&item.id) {
                Some(g) if at < g.cycle => g,
                _ => Graphic::open(self.scene, layer, at, time_us, self.deep)?,
            };
            let opacity = item.opacity
                * fade(
                    local as f64,
                    item.duration_ms,
                    item.fade_in_ms,
                    item.fade_out_ms,
                );
            graphic.paint(&mut self.frame, self.scene.size(), opacity, self.deep)?;
            active.insert(item.id, graphic);
        }
        self.graphics = active;
        self.index += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_measure_before_srgb_display_conversion() {
        for (value, near_black, mean) in [(5, 100., 2.), (128, 0., 50.2)] {
            let mut pixels = [value; 3];
            let sample = display_rgb(&mut pixels, [1, 1], true).unwrap();
            let metrics = crate::scopes::metrics(&sample);
            assert_eq!(metrics.near_black_pct, near_black);
            assert_eq!(metrics.mean_luma_pct, mean);
            assert!(pixels[0] > value);
            let mut unmeasured = [value; 3];
            assert!(display_rgb(&mut unmeasured, [1, 1], false).is_none());
            assert_eq!(pixels, unmeasured);
        }
    }

    #[test]
    fn deep_layers_keep_all_channels_and_blend_at_sixteen_bits() -> Result<()> {
        let mut graphic = Graphic {
            pixels: [1023_u16, 32768, 65534, 65535]
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect(),
            width: 1,
            reader: None,
            left: 0,
            top: 0,
            cycle: Ms::MAX,
        };
        let mut frame = [0; 6];
        graphic.paint(&mut frame, [1, 1], 1., true)?;
        assert_eq!(frame, graphic.pixels[..6]);
        frame.fill(0);
        graphic.paint(&mut frame, [1, 1], 0.5, true)?;
        assert_eq!(frame, [0, 2, 0, 64, 255, 127]);
        Ok(())
    }
}
