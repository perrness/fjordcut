//! Editing time is in milliseconds. In/out points are source times, with an
//! exclusive out point. Only the main video track ripples. Other tracks are
//! anchored to absolute positions so music stays on the beat.
use crate::language::tr;
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, ops::Range, path::PathBuf};

use crate::color::Grade;

pub type Id = u64;
pub type Ms = i64;
fn muted(v: &f64) -> bool {
    *v == 0.
}
fn zero_ms(ms: &Ms) -> bool {
    *ms == 0
}
pub const DAY: Ms = 86_400_000;
pub const FPS: [u32; 8] = [23976, 24000, 25000, 29970, 30000, 50000, 59940, 60000];

/// Stored rate labels map to the exact video clock shared by playback,
/// frame stepping, native export and external encoders.
pub(crate) fn frame_rate(fps_milli: u32) -> (u32, u32) {
    match fps_milli {
        23976 => (24000, 1001),
        29970 => (30000, 1001),
        59940 => (60000, 1001),
        rate => (rate, 1000),
    }
}

/// Convert rounded edit labels through frame indices rather than adding
/// differences of rounded milliseconds. Use the inverse for pinned reviews.
struct FrameGrid {
    num: Ms,
    unit: Ms,
}

impl FrameGrid {
    fn new(rate: u32) -> Self {
        let (num, den) = frame_rate(rate);
        Self {
            num: i64::from(num).max(1),
            unit: i64::from(den) * 1000,
        }
    }
    fn index(&self, ms: Ms) -> Ms {
        (ms * self.num + self.unit / 2) / self.unit
    }
    fn label(&self, index: Ms) -> Ms {
        (index * self.unit + self.num / 2) / self.num
    }
    fn aligned(&self, ms: Ms) -> bool {
        self.label(self.index(ms)) == ms
    }
    fn containing(&self, ms: Ms) -> Ms {
        let nearest = self.index(ms);
        nearest - i64::from(self.label(nearest) > ms)
    }
}

// Map through the common frame marks of two half-open intervals.
// Between marks, interpolate continuously. Correcting only the exact
// stepped millisecond would make the clock jump backwards a moment later.
pub(crate) struct FrameClock {
    grid: FrameGrid,
    edit: Range<Ms>,
    source: Range<Ms>,
}

impl FrameClock {
    fn convert(&self, us: Ms, from: &Range<Ms>, to: &Range<Ms>) -> Ms {
        let grid = &self.grid;
        let last = |r: &Range<Ms>| grid.containing(r.end - 1) - grid.index(r.start);
        let count = last(from).min(last(to)).max(0);
        let frame = (grid.containing(us / 1000) - grid.index(from.start)).clamp(0, count);
        let edge = |r: &Range<Ms>, n: Ms| {
            if n == 0 {
                r.start
            } else if n > count {
                r.end
            } else {
                grid.label(grid.index(r.start) + n)
            }
        };
        let a = edge(from, frame);
        let b = edge(to, frame);
        let length = edge(from, frame + 1) - a;
        let span = edge(to, frame + 1) - b;
        b * 1000 + ((us - a * 1000) * span + length / 2) / length
    }

    pub(crate) fn source_us(&self, at: Ms) -> Ms {
        self.convert(at * 1000, &self.edit, &self.source)
    }

    pub(crate) fn edit_ms(&self, source_us: Ms) -> Ms {
        (self.convert(source_us, &self.source, &self.edit) + 500) / 1000
    }
}

/// Move from the frame containing the playhead. End-of-film is
/// exclusive, so stepping left from there reaches the last picture.
pub fn step_frame(fps_milli: u32, end: Ms, head: Ms, frames: i32) -> Ms {
    let grid = FrameGrid::new(fps_milli);
    let at = head.clamp(0, end);
    let mut index = grid.containing(at);
    if at == end && grid.label(index) < end {
        index += 1;
    }
    grid.label((index + i64::from(frames)).max(0)).min(end)
}

/// Display the conventional decimal label for a frame rate.
pub fn fps_label(fps: u32) -> String {
    format!("{}", fps as f64 / 1000.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Video,
    Audio,
    Image,
    Gif,
    Lut,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub id: Id,
    pub path: PathBuf,
    pub kind: Kind,
    pub duration_ms: Ms,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
    #[serde(default)]
    pub music: bool,
    /// Keep the original attribution with the source, even after a rename,
    /// category change, clipboard paste or a move to another computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freetouse: Option<crate::music::Credit>,
    /// This source needs an editor-compatible local copy. Only the original
    /// file path is persisted, never a cache path supplied by a client.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prepared: bool,
    /// File size and a small sample checksum for finding moved originals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<(u64, u32)>,
}

impl Media {
    pub(crate) fn validate(&self) -> Result<()> {
        let absolute = self.path.is_absolute();
        #[cfg(windows)]
        let absolute = absolute || crate::files::mac_reference(&self.path);
        ensure!(
            absolute && !self.path.as_os_str().as_encoded_bytes().contains(&0),
            tr(
                "Mediefilen må ha en absolutt sti",
                "Media needs an absolute path"
            )
        );
        ensure!(
            (0..=DAY).contains(&self.duration_ms)
                && (self.duration_ms > 0
                    || !matches!(self.kind, Kind::Video | Kind::Audio | Kind::Gif)),
            tr(
                "Ugyldig varighet, maks 24 timer",
                "Invalid duration, maximum is 24 hours"
            )
        );
        ensure!(
            !self.music || self.kind == Kind::Audio,
            tr(
                "Bare lydfiler kan klassifiseres som musikk",
                "Only audio files can be marked as music"
            )
        );
        ensure!(
            self.freetouse
                .as_ref()
                .is_none_or(|credit| self.kind == Kind::Audio && self.has_audio && credit.valid()),
            tr("Ugyldig musikkreditering", "Invalid music credit")
        );
        ensure!(
            self.fps.is_finite() && self.width <= 65536 && self.height <= 65536,
            tr("Ugyldig medieformat", "Invalid media format")
        );
        Ok(())
    }

    pub fn name(&self) -> &str {
        self.path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
    }
}

// Half a frame at the slowest supported rate, plus rounding to a millisecond.
const MAX_FRAME_DELTA: u64 = 22;

/// A frame cut can be the difference of two rounded project times.
/// Keep that duration only while the source marks and rate are intact.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FrameSpan {
    #[serde(default)]
    start: Option<Ms>,
    input: Ms,
    output: Ms,
    length: Ms,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retime: Option<Retime>,
}

// A 333 ms cut at half speed lands at 166.5 ms in the source.
// Preserve that phase for subsequent edits and source-anchored notes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Retime {
    speed: f64,
    in_us: Ms,
    out_us: Ms,
}

/// Source time in milliseconds and a point in the upright, uncropped image.
/// Keeping source coordinates makes a track reusable after trimming, speed
/// changes and reframing for a different screen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrackPoint(pub Ms, pub f64, pub f64);

pub(crate) const MAX_TRACK_POINTS: usize = 8192;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: Id,
    pub media: Id,
    pub in_ms: Ms,
    pub out_ms: Ms,
    pub speed: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_span: Option<FrameSpan>,
    pub grade: Grade,
    pub fill: bool,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracking: Vec<TrackPoint>,
    pub volume: f64,
    pub fade_in_ms: Ms,
    pub fade_out_ms: Ms,
}

// A sampled point and a trim boundary have different semantics. The
// exclusive end can be a trim, but a pin or inspected sample must stay
// inside the clip even when playback is slower than real time.
pub(crate) fn source_point_us(range: Range<Ms>, speed: f64, local: Ms) -> Ms {
    let elapsed = (local as f64 * speed * 1000.).round() as Ms;
    (range.start + elapsed).clamp(range.start, range.end - 1)
}

impl Clip {
    pub fn set_fill(&mut self, fill: bool) {
        self.fill = fill;
        if !fill {
            self.tracking.clear();
        }
    }

    pub(crate) fn scaled_size(&self, source: &Media, aspect: Aspect) -> [f64; 2] {
        let (w, h) = aspect.size(1080);
        let sx = f64::from(w) / f64::from(source.width.max(1));
        let sy = f64::from(h) / f64::from(source.height.max(1));
        let scale = self.zoom * if self.fill { sx.max(sy) } else { sx.min(sy) };
        [scale / sx, scale / sy]
    }

    /// Move the picture by a fraction of the viewer at a clip-local time.
    /// Work from the visible crop so a drag beyond an edge never has to
    /// be retraced on the next gesture. Preserve offsets on untouched axes.
    pub fn dragged_pan(
        &self,
        source: &Media,
        aspect: Aspect,
        local_ms: Ms,
        delta: [f64; 2],
    ) -> [f64; 2] {
        let size = self.scaled_size(source, aspect);
        let automatic = self.tracked_pan(local_ms, size);
        let offsets = [self.pan_x, self.pan_y];
        std::array::from_fn(|i| {
            let space = 1. - size[i];
            if space.abs() < 1e-6 || delta[i] == 0. {
                return offsets[i];
            }
            let visible = (automatic[i] + offsets[i]).clamp(-1., 1.);
            let target = (visible + 2. * delta[i] / space).clamp(-1., 1.);
            if target == visible {
                offsets[i]
            } else {
                (target - automatic[i]).clamp(-1., 1.)
            }
        })
    }

    // Same interpolation as the compositors: interpolate the source
    // position, then constrain the crop, then apply the manual offset.
    fn tracked_pan(&self, local_ms: Ms, [w, h]: [f64; 2]) -> [f64; 2] {
        let keys = &self.tracking;
        if keys.is_empty() {
            return [0., 0.];
        }
        let at = source_point_us(self.source_range_us(), self.speed, local_ms);
        let i = keys.partition_point(|p| p.0 * 1000 < at);
        let TrackPoint(a, x, y) = keys[i.saturating_sub(1)];
        let TrackPoint(b, u, v) = keys[i.min(keys.len() - 1)];
        let f = if a == b {
            0.
        } else {
            (at - a * 1000) as f64 / ((b - a) * 1000) as f64
        };
        [
            Self::center(x + f * (u - x), w).clamp(-1., 1.),
            Self::center(y + f * (v - y), h).clamp(-1., 1.),
        ]
    }

    /// Place a point from the upright source frame as close to the centre
    /// as possible without exposing an edge. Keep the clip's chosen zoom.
    pub fn center_subject(
        &mut self,
        source: &Media,
        aspect: Aspect,
        subject: [f64; 2],
    ) -> Result<()> {
        ensure!(
            subject.iter().all(|v| (0.0..=1.).contains(v)) && source.width > 0 && source.height > 0,
            tr(
                "Velg et punkt i kildebildet",
                "Choose a point inside the source frame"
            )
        );
        self.tracking.clear();
        self.fill = true;
        let [w, h] = self.scaled_size(source, aspect);
        self.pan_x = Self::center(subject[0], w).clamp(-1., 1.);
        self.pan_y = Self::center(subject[1], h).clamp(-1., 1.);
        Ok(())
    }

    fn center(point: f64, size: f64) -> f64 {
        if size <= 1. + 1e-6 {
            0.
        } else {
            (2. * point - 1.) * size / (size - 1.)
        }
    }

    /// Shared render keys [clip seconds, automatic pan x, automatic pan y].
    /// Interpolate first so movement starts when the subject leaves the edge.
    /// Both compositors add the manual offset to the resulting visible crop.
    pub(crate) fn motion(&self, source: &Media, aspect: Aspect) -> Vec<[f64; 3]> {
        let [w, h] = self.scaled_size(source, aspect);
        let range = self.source_range_us();
        let first = self
            .tracking
            .partition_point(|p| p.0 * 1000 < range.start)
            .saturating_sub(1);
        let end = self.tracking.partition_point(|p| p.0 * 1000 < range.end);
        self.tracking[first..(end + 1).min(self.tracking.len())]
            .iter()
            .map(|&TrackPoint(at, x, y)| {
                [
                    (at * 1000 - range.start) as f64 / (self.speed * 1_000_000.),
                    Self::center(x, w),
                    Self::center(y, h),
                ]
            })
            .collect()
    }

    fn span(&self) -> Option<FrameSpan> {
        let span = self.frame_span?;
        if span.input != self.in_ms
            || span.output != self.out_ms
            || !(1..=DAY).contains(&span.length)
        {
            return None;
        }
        let valid = match span.retime {
            None => {
                self.speed == 1.
                    && span.length.abs_diff(self.out_ms - self.in_ms) <= MAX_FRAME_DELTA
            }
            Some(r) => {
                r.speed == self.speed
                    && (0..r.out_us).contains(&r.in_us)
                    && r.out_us <= DAY * 1000
                    && (r.in_us + 500) / 1000 == self.in_ms
                    && (r.out_us + 500) / 1000 == self.out_ms
                    && span
                        .length
                        .abs_diff(((r.out_us - r.in_us) as f64 / (r.speed * 1000.)).round() as Ms)
                        <= if self.speed == 1. { MAX_FRAME_DELTA } else { 1 }
            }
        };
        valid.then_some(span)
    }

    pub fn duration(&self) -> Ms {
        self.span().map_or_else(
            || {
                if self.speed == 1. {
                    return self.out_ms - self.in_ms;
                }
                let source = self.source_range_us();
                ((source.end - source.start) as f64 / (self.speed * 1000.)).round() as Ms
            },
            |s| s.length,
        )
    }

    pub(crate) fn source_range_us(&self) -> Range<Ms> {
        // An unchanged source edge keeps its fractional position when
        // the other edge is trimmed or the rate changes. Only duration
        // depends on the exact pair of marks and the saved speed.
        let mut bounds = self.in_ms.saturating_mul(1000)..self.out_ms.saturating_mul(1000);
        if let Some(span) = self.frame_span
            && let Some(r) = span.retime
        {
            if span.input == self.in_ms
                && (0..=DAY * 1000).contains(&r.in_us)
                && (r.in_us + 500) / 1000 == self.in_ms
            {
                bounds.start = r.in_us;
            }
            if span.output == self.out_ms
                && (0..=DAY * 1000).contains(&r.out_us)
                && (r.out_us + 500) / 1000 == self.out_ms
            {
                bounds.end = r.out_us;
            }
        }
        bounds
    }

    fn preserve_span(&mut self, start: Ms, length: Ms, source: Range<Ms>) {
        let retime = (self.speed != 1.
            || source.start != self.in_ms * 1000
            || source.end != self.out_ms * 1000)
            .then_some(Retime {
                speed: self.speed,
                in_us: source.start,
                out_us: source.end,
            });
        self.frame_span =
            (retime.is_some() || self.out_ms - self.in_ms != length).then_some(FrameSpan {
                start: Some(start),
                input: self.in_ms,
                output: self.out_ms,
                length,
                retime,
            });
    }

    pub(crate) fn continues(&self, next: &Self) -> bool {
        self.media == next.media
            && self.speed == next.speed
            && self.out_ms == next.in_ms
            && (self.speed == 1.
                || (self.span().is_some()
                    && next.span().is_some()
                    && self.source_range_us().end == next.source_range_us().start))
    }

    pub fn source_time(&self, local: Ms) -> Ms {
        if local <= 0 {
            return self.in_ms;
        }
        if local >= self.duration() {
            return self.out_ms;
        }
        (source_point_us(self.source_range_us(), self.speed, local) + 500) / 1000
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    pub id: Id,
    pub media: Id,
    pub at_ms: Ms,
    pub in_ms: Ms,
    pub out_ms: Ms,
    pub volume: f64,
    pub fade_in_ms: Ms,
    pub fade_out_ms: Ms,
}

impl Sound {
    pub fn duration(&self) -> Ms {
        self.out_ms - self.in_ms
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TitleStyle {
    #[default]
    Plain,
    Label,
    Postcard,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overlay {
    pub id: Id,
    /// Identifies a row in Project::layers. Old files only have paint order.
    #[serde(default)]
    pub layer_id: Id,
    pub media: Option<Id>,
    pub text: Option<String>,
    /// Timed speech stays editable as ordinary text. Keep it distinguishable
    /// from hand-placed titles even after a change to the wording or style.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub subtitle: bool,
    pub style: TitleStyle,
    pub at_ms: Ms,
    pub duration_ms: Ms,
    /// Video layers carry their own editable grade and optional camera audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<Grade>,
    #[serde(default, skip_serializing_if = "muted")]
    pub volume: f64,
    /// Source time in a video or start offset into a looping GIF.
    #[serde(default, skip_serializing_if = "zero_ms")]
    pub offset_ms: Ms,
    /// A trim can land between millisecond labels. Keep the exact source
    /// position even when the layer is subsequently moved or split.
    #[cfg(windows)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) layer_start: Option<LayerStart>,
    /// Normalised centre from the top left and width relative to the canvas.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub opacity: f64,
    pub fade_in_ms: Ms,
    pub fade_out_ms: Ms,
}

/// A persistent group of visual items. Layer IDs have their own namespace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub id: Id,
    pub name: String,
    pub locked: bool,
    pub hidden: bool,
    pub text: bool,
}

#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LayerStart {
    pub input_ms: Ms,
    pub source_us: Ms,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Aspect {
    #[default]
    Landscape,
    Portrait,
    Square,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MobileFraming {
    #[default]
    Fill,
    Fit,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    Sd,
    Hd,
    #[default]
    FullHd,
    Qhd,
    Uhd,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    #[default]
    H264,
    Hevc10,
    Prores422,
    ProresHq,
    Vp9,
    Av1,
    Mpeg4,
    Gif,
    Wav,
    Mp3,
    Aac,
    Flac,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Compact,
    #[default]
    Balanced,
    High,
    Youtube,
}

impl Quality {
    /// Target bits/s for SDR H.264. Other modes use a codec-specific factor.
    pub fn youtube_bitrate(self, resolution: Resolution, fps_milli: u32) -> u32 {
        if self != Self::Youtube {
            return 0;
        }
        let (normal, fast) = match resolution {
            Resolution::Sd => (2500, 4000),
            Resolution::Hd => (5000, 7500),
            Resolution::FullHd => (8000, 12000),
            Resolution::Qhd => (16000, 24000),
            Resolution::Uhd => (40000, 60000),
        };
        1000 * if fps_milli >= 48000 { fast } else { normal }
    }

    pub fn factor(self) -> f64 {
        match self {
            Self::Compact => 0.5,
            Self::Balanced | Self::Youtube => 1.,
            Self::High => 1.65,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => tr("Liten fil", "Small file"),
            Self::Balanced => tr("Balansert", "Balanced"),
            Self::High => tr("Høy kvalitet", "High quality"),
            Self::Youtube => "YouTube",
        }
    }
}

impl Codec {
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::H264 | Self::Hevc10 => &["mp4", "mov", "mkv"],
            Self::Prores422 | Self::ProresHq => &["mov"],
            Self::Vp9 => &["webm", "mkv"],
            Self::Av1 => &["mp4", "mkv", "webm"],
            Self::Mpeg4 => &["avi"],
            Self::Gif => &["gif"],
            Self::Wav => &["wav"],
            Self::Mp3 => &["mp3"],
            Self::Aac => &["m4a"],
            Self::Flac => &["flac"],
        }
    }

    pub fn audio_only(self) -> bool {
        matches!(self, Self::Wav | Self::Flac | Self::Mp3 | Self::Aac)
    }

    pub fn supports_quality(self) -> bool {
        !matches!(
            self,
            Self::Prores422 | Self::ProresHq | Self::Gif | Self::Wav | Self::Flac
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264  ·  AAC",
            Self::Hevc10 => "HEVC 10-bit  ·  AAC",
            Self::Prores422 => "ProRes 422  ·  PCM",
            Self::ProresHq => "ProRes 422 HQ  ·  PCM",
            Self::Vp9 => "VP9  ·  Opus",
            Self::Av1 => "AV1  ·  10-bit",
            Self::Mpeg4 => "MPEG-4  ·  MP3",
            Self::Gif => tr("Animert, uten lyd", "Animated, silent"),
            Self::Wav => "PCM 16-bit",
            Self::Mp3 => "MPEG Audio Layer III",
            Self::Aac => "AAC",
            Self::Flac => tr("Tapsfri", "Lossless"),
        }
    }

    pub const ALL: [Self; 12] = [
        Self::H264,
        Self::Hevc10,
        Self::Prores422,
        Self::ProresHq,
        Self::Vp9,
        Self::Av1,
        Self::Mpeg4,
        Self::Gif,
        Self::Wav,
        Self::Mp3,
        Self::Aac,
        Self::Flac,
    ];
}

impl Aspect {
    /// Width of a centred video layer that covers this canvas, in canvas widths.
    pub fn fill_width(self, source: &Media) -> f64 {
        let (w, h) = self.size(1080);
        (source.width as f64 * h as f64 / (source.height.max(1) as f64 * w as f64)).max(1.)
    }

    pub fn size(self, short: u32) -> (u32, u32) {
        let long = (short * 8 + 4) / 9 * 2; // even dimensions for 4:2:0 encoders
        match self {
            Self::Landscape => (long, short),
            Self::Portrait => (short, long),
            Self::Square => (short, short),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Landscape => "16:9",
            Self::Portrait => "9:16",
            Self::Square => "1:1",
        }
    }
}

impl Resolution {
    pub fn pixels(self) -> u32 {
        match self {
            Self::Sd => 480,
            Self::Hd => 720,
            Self::FullHd => 1080,
            Self::Qhd => 1440,
            Self::Uhd => 2160,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub id: Id,
    pub at_ms: Ms,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub aspect: Aspect,
    pub fps_milli: u32,
    pub media: Vec<Media>,
    pub clips: Vec<Clip>,
    pub sounds: Vec<Sound>,
    /// Back to front, matching the order of the flat compositor input.
    #[serde(default)]
    pub layers: Vec<Layer>,
    /// A client may still have a deleted row selected when another adds one.
    #[serde(default)]
    pub(crate) max_deleted_layer_id: Id,
    pub overlays: Vec<Overlay>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Marker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub feedback: Vec<crate::feedback::Note>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub presets: std::collections::BTreeMap<String, Grade>,
    pub(crate) next_id: Id,
}

#[derive(Clone, Copy, PartialEq)]
enum VideoCut {
    Split,
    KeepAfter,
    KeepBefore,
}

impl Project {
    /// Convert an owned snapshot for preview, export or an editable copy.
    /// Portrait projects already have an individually composed shot list.
    pub fn into_mobile(mut self, framing: MobileFraming) -> Self {
        self.set_mobile(framing);
        self
    }

    pub fn set_mobile(&mut self, framing: MobileFraming) {
        if self.aspect == Aspect::Portrait {
            return;
        }
        let fill = framing == MobileFraming::Fill;
        for clip in &mut self.clips {
            clip.set_fill(fill);
        }
        if fill {
            // A centred full-frame cutaway should still cover the video below
            // it. Leave titles, graphics and picture-in-picture layers alone.
            let locked = self.locked_layers();
            for layer in &mut self.overlays {
                if layer.grade.is_some()
                    && !locked.contains(&layer.layer_id)
                    && layer.x == 0.5
                    && layer.y == 0.5
                    && let Some(source) = self.media.iter().find(|m| Some(m.id) == layer.media)
                {
                    let zoom = layer.width / self.aspect.fill_width(source);
                    if zoom >= 1. {
                        layer.width = (Aspect::Portrait.fill_width(source) * zoom).min(4.);
                    }
                }
            }
        }
        self.aspect = Aspect::Portrait;
    }

    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            aspect: Aspect::Landscape,
            fps_milli: 30000,
            media: vec![],
            clips: vec![],
            sounds: vec![],
            layers: Self::default_layers(),
            max_deleted_layer_id: 0,
            overlays: vec![],
            markers: vec![],
            feedback: vec![],
            presets: Default::default(),
            next_id: 1,
        }
    }

    pub fn media(&self, id: Id) -> Result<&Media> {
        self.media.iter().find(|m| m.id == id).with_context(|| {
            crate::language::translated!("Ukjent mediefil #{id}", "Unknown media #{id}")
        })
    }

    pub fn duration(&self) -> Ms {
        self.clips.iter().map(Clip::duration).sum()
    }

    pub fn positions(&self) -> impl Iterator<Item = (Ms, &Clip)> {
        self.clips.iter().scan(0, |at, clip| {
            let start = *at;
            *at += clip.duration();
            Some((start, clip))
        })
    }

    pub fn clip_at(&self, time: Ms) -> Option<(Ms, &Clip)> {
        self.positions()
            .find(|(start, c)| time >= *start && time < start + c.duration())
    }

    pub fn position(&self, id: Id) -> Option<Ms> {
        self.positions()
            .find(|(_, c)| c.id == id)
            .map(|(at, _)| at)
            .or_else(|| self.sounds.iter().find(|a| a.id == id).map(|a| a.at_ms))
            .or_else(|| self.overlays.iter().find(|o| o.id == id).map(|o| o.at_ms))
    }

    pub fn id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn import(&mut self, mut m: Media) -> Id {
        if let Some(old) = self.media.iter().find(|x| x.path == m.path) {
            return old.id;
        }
        let id = self.id();
        m.id = id;
        self.media.push(m);
        id
    }

    pub fn append(&mut self, media: Id, start: Ms, end: Option<Ms>) -> Result<Id> {
        let m = self.media(media)?;
        ensure!(
            m.kind == Kind::Video,
            tr(
                "Velg en video til hovedsporet",
                "Choose a video for the main track"
            )
        );
        let out_ms = end.unwrap_or(m.duration_ms);
        validate_trim(start, out_ms, m.duration_ms)?;
        validate_length(self.duration() + (out_ms - start))?;
        let id = self.id();
        self.clips.push(Clip {
            id,
            media,
            in_ms: start,
            out_ms,
            speed: 1.0,
            frame_span: None,
            grade: Grade::default(),
            fill: false,
            zoom: 1.,
            pan_x: 0.,
            pan_y: 0.,
            tracking: vec![],
            volume: 1.,
            fade_in_ms: 0,
            fade_out_ms: 0,
        });
        Ok(id)
    }

    pub fn add_sound(&mut self, media: Id, at_ms: Ms, start: Ms, end: Option<Ms>) -> Result<Id> {
        let m = self.media(media)?;
        ensure!(
            m.has_audio,
            tr("Filen har ingen lyd", "This file has no audio")
        );
        let out_ms = end.unwrap_or(m.duration_ms);
        validate_trim(start, out_ms, m.duration_ms)?;
        ensure!(
            (0..DAY).contains(&at_ms),
            tr("Ugyldig lydposisjon", "Invalid audio position")
        );
        let id = self.id();
        self.sounds.push(Sound {
            id,
            media,
            at_ms,
            in_ms: start,
            out_ms,
            volume: 0.5,
            fade_in_ms: 0,
            fade_out_ms: 0,
        });
        Ok(id)
    }

    pub fn grade(&self, id: Id) -> Option<&Grade> {
        self.clips
            .iter()
            .find(|c| c.id == id)
            .map(|c| &c.grade)
            .or_else(|| {
                self.overlays
                    .iter()
                    .find(|o| o.id == id)
                    .and_then(|o| o.grade.as_ref())
            })
    }
    pub fn grade_mut(&mut self, id: Id) -> Option<&mut Grade> {
        if self.item_locked(id) {
            return None;
        }
        self.clips
            .iter_mut()
            .find(|c| c.id == id)
            .map(|c| &mut c.grade)
            .or_else(|| {
                self.overlays
                    .iter_mut()
                    .find(|o| o.id == id)
                    .and_then(|o| o.grade.as_mut())
            })
    }
    pub fn add_overlay(
        &mut self,
        media: Option<Id>,
        text: Option<String>,
        at_ms: Ms,
        duration_ms: Ms,
    ) -> Id {
        let layer_id = self.insertion_layer(text.is_some(), at_ms, duration_ms);
        self.push_overlay(layer_id, media, text, at_ms, duration_ms)
    }

    pub(crate) fn push_overlay(
        &mut self,
        layer_id: Id,
        media: Option<Id>,
        text: Option<String>,
        at_ms: Ms,
        duration_ms: Ms,
    ) -> Id {
        let video = media.is_some_and(|id| self.media(id).is_ok_and(|m| m.kind == Kind::Video));
        let id = self.id();
        self.overlays.push(Overlay {
            id,
            layer_id,
            media,
            text,
            subtitle: false,
            style: TitleStyle::Plain,
            at_ms,
            duration_ms,
            offset_ms: 0,
            #[cfg(windows)]
            layer_start: None,
            grade: video.then(Grade::default),
            volume: 0.,
            x: 0.5,
            y: if media.is_some() { 0.5 } else { 0.8 },
            width: if video {
                1.
            } else if media.is_some() {
                0.28
            } else {
                0.52
            },
            opacity: 1.,
            fade_in_ms: 0,
            fade_out_ms: 0,
        });
        id
    }

    // An off-grid edit label can still be a frame edge if the compositor
    // placed a preceding run of whole source frames at its natural length.
    // Prove that run back to an aligned mark. An intentional subframe
    // trim (e.g. 410 ms at 25 fps) keeps its exact start.
    fn placed_on_frame(&self, mut i: usize, mut at: Ms, mut end: Ms, grid: &FrameGrid) -> bool {
        if grid.aligned(at) {
            return true;
        }
        if grid.unit % grid.num == 0 {
            return false;
        }
        while i > 0 {
            let next = &self.clips[i];
            let last = &self.clips[i - 1];
            if last.continues(next) || last.speed != 1. || !grid.aligned(last.out_ms) {
                return false;
            }
            let stop = at;
            i -= 1;
            at -= last.duration();
            while i > 0 && self.clips[i - 1].continues(&self.clips[i]) {
                i -= 1;
                at -= self.clips[i].duration();
            }
            let first = &self.clips[i];
            if !grid.aligned(first.in_ms) || !self.matches_rate(first) {
                return false;
            }
            let natural = grid.index(at) + grid.index(last.out_ms) - grid.index(first.in_ms);
            let error = (natural * grid.unit - stop * grid.num).abs();
            let picture = grid.label(natural);
            // Compare the adjacent source runs, not individual style
            // instructions. A subframe piece inside a continuous decode
            // must not shift later source frames when its grade changes.
            if error * 2 >= grid.unit || picture <= at || picture >= end {
                return false;
            }
            end = stop;
            if grid.aligned(at) {
                return true;
            }
        }
        false
    }

    fn matches_rate(&self, clip: &Clip) -> bool {
        let (n, d) = frame_rate(self.fps_milli);
        self.media(clip.media)
            .is_ok_and(|m| (m.fps - f64::from(n) / f64::from(d)).abs() < 0.002)
    }

    // The native composition plays consecutive pieces of the same media
    // as one source run, even with different grades. A cut between frames
    // must not reset the phase of every subsequent picture in that run.
    pub(crate) fn frame_clock(&self, clip: &Clip, start: Ms) -> Option<FrameClock> {
        if clip.speed != 1. || !FPS.contains(&self.fps_milli) || !self.matches_rate(clip) {
            return None;
        }
        let grid = FrameGrid::new(self.fps_milli);
        let index = self.clips.iter().position(|c| c.id == clip.id)?;
        let (mut first, mut last) = (index, index);
        let mut edit = start..start + clip.duration();
        while first > 0 && self.clips[first - 1].continues(&self.clips[first]) {
            first -= 1;
            edit.start -= self.clips[first].duration();
        }
        let input = self.clips[first].in_ms;
        while last + 1 < self.clips.len() && self.clips[last].continues(&self.clips[last + 1]) {
            last += 1;
            edit.end += self.clips[last].duration();
        }
        if !grid.aligned(input) || !self.placed_on_frame(first, edit.start, edit.end, &grid) {
            return None;
        }
        Some(FrameClock {
            grid,
            edit,
            source: input..self.clips[last].out_ms,
        })
    }

    pub(crate) fn video_point_us(&self, clip: &Clip, start: Ms, at: Ms) -> Ms {
        let range = clip.source_range_us();
        if let Some(clock) = self.frame_clock(clip, start) {
            if at == start && range.start != clip.in_ms * 1000 {
                return range.start;
            }
            return clock.source_us(at).clamp(range.start, range.end - 1);
        }
        source_point_us(range, clip.speed, at - start)
    }

    pub(crate) fn source_cut(&self, clip: &Clip, start: Ms, at: Ms) -> Ms {
        if at <= start || at >= start + clip.duration() {
            return clip.source_time(at - start);
        }
        (self.video_point_us(clip, start, at) + 500) / 1000
    }

    pub(crate) fn source_sample(&self, clip: &Clip, start: Ms, at: Ms) -> Ms {
        self.video_point_us(clip, start, at) / 1000
    }

    // A cut retains its exact edit length while its start stays put, even
    // if the following shot is deleted. A moved, standalone piece then
    // runs for its own source interval on the new timeline.
    pub(crate) fn release_spans(clips: &mut [Clip]) {
        if !clips.iter().any(|c| c.frame_span.is_some()) {
            return;
        }
        let mut total = clips.iter().map(Clip::duration).sum::<Ms>();
        let mut cursor = 0;
        for i in 0..clips.len() {
            let at = cursor;
            cursor += clips[i].duration();
            if clips[i]
                .frame_span
                .is_none_or(|span| span.retime.is_some() || span.start == Some(at))
                || i > 0 && clips[i - 1].continues(&clips[i])
                || i + 1 < clips.len() && clips[i].continues(&clips[i + 1])
            {
                continue;
            }
            let c = &mut clips[i];
            let previous = c.duration();
            let span = c.frame_span.take();
            let duration = c.duration();
            let adjusted = total - previous + duration;
            if adjusted > DAY {
                c.frame_span = span;
                continue;
            }
            total = adjusted;
            cursor += duration - previous;
            c.fade_in_ms = c.fade_in_ms.min(duration);
            c.fade_out_ms = c.fade_out_ms.min(duration - c.fade_in_ms);
        }
    }

    pub fn split(&mut self, at_ms: Ms) -> Result<Id> {
        let (right, _) = self.cut_video(at_ms, VideoCut::Split)?;
        Ok(right)
    }

    /// Use the same exclusive boundary for blade, Q/W and the inspector.
    /// Return the new playhead position after rippling the retained piece.
    pub fn trim_video_at(&mut self, at_ms: Ms, trim_start: bool) -> Result<Ms> {
        let mode = if trim_start {
            VideoCut::KeepAfter
        } else {
            VideoCut::KeepBefore
        };
        let (_, start) = self.cut_video(at_ms, mode)?;
        Ok(if trim_start { start } else { at_ms })
    }

    fn cut_video(&mut self, at_ms: Ms, mode: VideoCut) -> Result<(Id, Ms)> {
        let (start, clip) = self.clip_at(at_ms).context(tr(
            "Plasser spillehodet i et videoklipp",
            "Position the playhead inside a video clip",
        ))?;
        let requested_us = self.video_point_us(clip, start, at_ms);
        let middle = (requested_us + 500) / 1000;
        let index = self.clips.iter().position(|x| x.id == clip.id).unwrap();
        let mut right = clip.clone();
        ensure!(
            at_ms > start && middle > clip.in_ms && middle < clip.out_ms,
            tr(
                "Velg et punkt inne i klippet",
                "Choose a point inside the clip"
            )
        );
        let mut left = clip.clone();
        let source = clip.source_range_us();
        let boundary_us = if clip.speed != 1. {
            requested_us
        } else {
            middle * 1000
        };
        right.in_ms = middle;
        right.preserve_span(
            if mode == VideoCut::KeepAfter {
                start
            } else {
                at_ms
            },
            clip.duration() - (at_ms - start),
            boundary_us..source.end,
        );
        left.out_ms = middle;
        left.preserve_span(start, at_ms - start, source.start..boundary_us);
        if mode == VideoCut::Split {
            right.fade_in_ms = 0;
            left.fade_out_ms = 0;
        }
        for part in [&mut left, &mut right] {
            part.fade_in_ms = part.fade_in_ms.min(part.duration());
            part.fade_out_ms = part.fade_out_ms.min(part.duration() - part.fade_in_ms);
            self.validate_clip(part)?;
        }
        ensure!(
            left.duration() == at_ms - start
                && left.duration() + right.duration() == clip.duration(),
            tr("Velg et annet klippepunkt", "Choose another cut point")
        );
        self.align_split_notes(index, at_ms, boundary_us);
        if mode != VideoCut::Split {
            let keep = if mode == VideoCut::KeepAfter {
                right
            } else {
                left
            };
            let id = keep.id;
            self.clips[index] = keep;
            return Ok((id, start));
        }
        let id = self.id();
        right.id = id;
        self.split_notes_us(left.id, id, boundary_us);
        self.clips[index] = left;
        self.clips.insert(index + 1, right);
        Ok((id, start))
    }

    pub fn remove(&mut self, id: Id) -> Result<()> {
        if let Some(i) = self.feedback.iter().position(|m| m.id == id) {
            self.feedback.remove(i);
            return Ok(());
        }
        if let Some(i) = self.markers.iter().position(|m| m.id == id) {
            self.markers.remove(i);
            return Ok(());
        }
        self.remove_items(&[id])
    }

    pub fn reorder(&mut self, id: Id, index: usize) -> Result<()> {
        let from = self
            .clips
            .iter()
            .position(|x| x.id == id)
            .context(tr("Ukjent videoklipp", "Unknown video clip"))?;
        ensure!(
            index < self.clips.len(),
            tr(
                "Indeksen er utenfor videosporet",
                "Index outside video track"
            )
        );
        let clip = self.clips.remove(from);
        self.clips.insert(index, clip);
        Self::release_spans(&mut self.clips);
        Ok(())
    }

    /// Apply an inspector edit only if the project will still be saveable.
    pub fn replace_clip(&mut self, index: usize, next: Clip) -> Result<()> {
        let previous = self
            .clips
            .get(index)
            .filter(|c| c.id == next.id)
            .context(tr("Ukjent klipp", "Unknown clip"))?;
        self.validate_clip(&next)?;
        if previous.duration() != next.duration() {
            validate_length(self.duration() - previous.duration() + next.duration())?;
        }
        self.clips[index] = next;
        Ok(())
    }

    fn validate_clip(&self, c: &Clip) -> Result<()> {
        let m = self.media(c.media)?;
        ensure!(
            m.kind == Kind::Video,
            tr("Hovedsporet krever video", "The main track requires video")
        );
        validate_trim(c.in_ms, c.out_ms, m.duration_ms)?;
        ensure!(
            (0.25..=4.).contains(&c.speed),
            tr("Hastighet må være 0,25–4×", "Speed must be 0.25–4×")
        );
        ensure!(
            (1.0..=6.0).contains(&c.zoom) && c.pan_x.abs() <= 1. && c.pan_y.abs() <= 1.,
            tr("Kontroller utsnitt og zoom", "Check framing and zoom")
        );
        ensure!(
            (c.fill || c.tracking.is_empty())
                && c.tracking.len() <= MAX_TRACK_POINTS
                && c.tracking.windows(2).all(|pair| pair[0].0 < pair[1].0)
                && c.tracking
                    .iter()
                    .all(|&TrackPoint(t, x, y)| (0..m.duration_ms).contains(&t)
                        && (0.0..=1.).contains(&x)
                        && (0.0..=1.).contains(&y)),
            tr("Ugyldig motivsporing", "Invalid subject track")
        );
        ensure!(
            (0.0..=1.0).contains(&c.volume),
            tr("Volum må være 0–1", "Volume must be 0–1")
        );
        validate_fades(c.fade_in_ms, c.fade_out_ms, c.duration())?;
        self.validate_grade(&c.grade)
    }

    pub fn save_preset(&mut self, name: &str, grade: Grade) -> Result<()> {
        let name = name.trim();
        ensure!(
            !name.is_empty() && name.chars().count() <= 48 && !name.chars().any(char::is_control),
            tr(
                "Gi malen et navn på 1–48 tegn",
                "Use a preset name of 1–48 characters"
            )
        );
        ensure!(
            !self.presets.contains_key(name),
            tr("Malen finnes allerede", "Preset already exists")
        );
        ensure!(
            self.presets.len() < 100,
            tr("Plass til opptil 100 maler", "Maximum of 100 presets")
        );
        self.validate_grade(&grade)?;
        self.presets.insert(name.to_owned(), grade);
        Ok(())
    }

    fn validate_grade(&self, grade: &Grade) -> Result<()> {
        grade.validate()?;
        if let Some(id) = grade.lut {
            ensure!(
                self.media(id)?.kind == Kind::Lut,
                tr("Velg en .cube-fil", "Choose a .cube file")
            );
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.trim().is_empty() && self.name.len() <= 256,
            tr("Ugyldig navn", "Invalid name")
        );
        ensure!(
            FPS.contains(&self.fps_milli),
            tr("Ugyldig bildefrekvens", "Invalid frame rate")
        );
        ensure!(
            self.next_id > 0 && self.next_id < u64::MAX / 2,
            tr("Ugyldig ID", "Invalid ID")
        );
        let mut ids = HashSet::new();
        let mut unique = |id| -> Result<()> {
            ensure!(
                id > 0 && id < self.next_id && ids.insert(id),
                crate::language::translated!(
                    "Ugyldig eller duplisert ID #{id}",
                    "Invalid or duplicate ID #{id}"
                )
            );
            Ok(())
        };
        for m in &self.media {
            unique(m.id)?;
            m.validate()?;
        }
        ensure!(
            self.presets.len() <= 100,
            tr("For mange maler", "Too many presets")
        );
        for (name, grade) in &self.presets {
            ensure!(
                !name.trim().is_empty()
                    && name.chars().count() <= 48
                    && !name.chars().any(char::is_control),
                tr("Ugyldig malnavn", "Invalid preset name")
            );
            self.validate_grade(grade)?;
        }
        for note in &self.feedback {
            unique(note.id)?;
            note.validate(self.next_id)?;
        }
        let mut last = -1;
        for m in &self.markers {
            unique(m.id)?;
            m.validate()?;
            ensure!(
                m.at_ms > last,
                tr("Ugyldig rekkefølge på merker", "Invalid marker order")
            );
            last = m.at_ms;
        }
        for c in &self.clips {
            unique(c.id)?;
            self.validate_clip(c)?;
        }
        validate_length(self.duration())?;
        for a in &self.sounds {
            unique(a.id)?;
            let m = self.media(a.media)?;
            ensure!(
                m.has_audio,
                crate::language::translated!("Ingen lyd i {}", "No audio in {}", m.name())
            );
            validate_trim(a.in_ms, a.out_ms, m.duration_ms)?;
            ensure!(
                (0..DAY).contains(&a.at_ms) && (0.0..=1.0).contains(&a.volume),
                tr(
                    "Ugyldig lydposisjon eller volum",
                    "Invalid audio position or volume"
                )
            );
            validate_fades(a.fade_in_ms, a.fade_out_ms, a.duration())?;
        }
        self.validate_layers()?;
        for o in &self.overlays {
            unique(o.id)?;
            ensure!(
                !o.subtitle || o.text.is_some(),
                tr("En undertekst må ha tekst", "A subtitle needs text")
            );
            if let Some(grade) = &o.grade {
                let src = self.media(o.media.context(tr(
                    "Videolaget mangler en kilde",
                    "Missing video layer source",
                ))?)?;
                ensure!(
                    src.kind == Kind::Video
                        && o.text.is_none()
                        && (0..src.duration_ms).contains(&o.offset_ms)
                        && o.duration_ms <= src.duration_ms - o.offset_ms
                        && (0.0..=1.0).contains(&o.volume)
                        && (o.volume == 0. || src.has_audio),
                    tr(
                        "Kontroller kilde, varighet og lyd for videolaget",
                        "Check video layer source, duration and audio"
                    )
                );
                self.validate_grade(grade)?;
            } else {
                ensure!(
                    o.volume == 0.,
                    tr("Overlegget har ingen lyd", "Overlay has no audio")
                );
                let valid = match (&o.text, o.media) {
                    (Some(t), None) => o.offset_ms == 0 && !t.trim().is_empty() && t.len() <= 512,
                    (None, Some(id)) => {
                        let m = self.media(id)?;
                        match m.kind {
                            Kind::Gif => (0..m.duration_ms).contains(&o.offset_ms),
                            Kind::Image => o.offset_ms == 0,
                            _ => false,
                        }
                    }
                    _ => false,
                };
                ensure!(
                    valid,
                    tr(
                        "Velg én video, ett bilde, én GIF eller en tittel på opptil 512 byte",
                        "Choose a video, image, GIF or a title of up to 512 bytes"
                    )
                );
            }
            ensure!(
                (0..DAY).contains(&o.at_ms) && (1..=DAY).contains(&o.duration_ms),
                tr(
                    "Ugyldig plassering eller varighet",
                    "Invalid position or duration"
                )
            );
            ensure!(
                [o.x, o.y, o.opacity].iter().all(|v| (0.0..=1.).contains(v))
                    && (0.01..=if o.grade.is_some() { 4. } else { 2. }).contains(&o.width),
                tr(
                    "Posisjon og opasitet må være 0–1, bredde 0,01–2 eller opptil 4 for videolag",
                    "Position and opacity must be 0–1, width 0.01–2 or up to 4 for video"
                )
            );
            validate_fades(o.fade_in_ms, o.fade_out_ms, o.duration_ms)?;
        }
        Ok(())
    }
}

fn validate_length(duration: Ms) -> Result<()> {
    ensure!(
        duration <= DAY,
        tr(
            "Tidslinjen kan være opptil 24 timer",
            "Maximum timeline length is 24 hours"
        )
    );
    Ok(())
}

fn validate_trim(start: Ms, end: Ms, duration: Ms) -> Result<()> {
    ensure!(
        start >= 0 && end > start && end <= duration,
        crate::language::translated!(
            "Ugyldig utvalg {start}–{end} ms i fil på {duration} ms",
            "Invalid range {start}–{end} ms in a {duration} ms file"
        )
    );
    Ok(())
}

fn validate_fades(start: Ms, end: Ms, duration: Ms) -> Result<()> {
    ensure!(
        duration > 0 && (0..=duration).contains(&start) && (0..=duration - start).contains(&end),
        tr(
            "Inn- og uttoning kan ikke være lengre enn klippet",
            "Fades cannot exceed the clip duration"
        )
    );
    Ok(())
}
