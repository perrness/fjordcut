//! Shared media validation, edit plans and export transactions.
use crate::{
    color::{self, Grade, Table},
    model::*,
};
use crate::{formats, language::tr};
use anyhow::{Context, Result, ensure};
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(not(windows))]
use anyhow::bail;
use base64::{Engine, engine::general_purpose::STANDARD};
#[cfg(not(windows))]
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(not(windows))]
use std::{
    collections::{BTreeMap, btree_map::Entry},
    ffi::{CStr, CString, c_char, c_void},
    os::fd::AsRawFd,
    ptr::NonNull,
    sync::Arc,
};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};
#[cfg(windows)]
pub(crate) use windows::{Activity, Sampler, read_audio, tracking_frames};
#[cfg(windows)]
pub use windows::{Scene, thumbnail};
#[cfg(windows)]
use windows::{audio_profile, native_probe};

#[cfg(not(windows))]
#[repr(C)]
struct TableView {
    data: *const f32,
    size: u32,
}

#[cfg(not(windows))]
unsafe extern "C" {
    fn fc_begin_activity(render: bool) -> *mut c_void;
    fn fc_end_activity(token: *mut c_void);
    fn fc_excerpt(scene: *mut c_void, fd: i32, start: Ms, duration: Ms) -> *mut c_char;
    fn fc_source_pcm(
        file: *const c_char,
        fd: i32,
        start: Ms,
        length: Ms,
        report: extern "C" fn(*mut c_void, f64) -> bool,
        ctx: *mut c_void,
    ) -> *mut c_char;
    fn fc_stream(
        scene: *mut c_void,
        fd: i32,
        audio: bool,
        ten_bit: bool,
        report: extern "C" fn(*mut c_void, f64) -> bool,
        ctx: *mut c_void,
    ) -> *mut c_char;
    fn fc_probe(file: *const c_char, still: bool) -> *mut c_char;
    fn fc_thumbnail(file: *const c_char, still: bool, at: Ms, max_size: u32) -> *mut c_char;
    fn fc_sampler_open(file: *const c_char, width: u32, exact: bool) -> *mut c_void;
    fn fc_sampler_drop(sampler: *mut c_void);
    fn fc_sample(sampler: *mut c_void, at: Ms) -> *mut c_char;
    fn fc_tags(sampler: *mut c_void, jpg: *const c_char) -> *mut c_char;
    fn fc_waveform(file: *const c_char, rhythm: bool) -> *mut c_char;
    fn fc_scene(
        previous: *mut c_void,
        json: *const c_char,
        tables: *const TableView,
        count: usize,
        message: *mut *mut c_char,
    ) -> *mut c_void;
    fn fc_scene_retain(scene: *mut c_void);
    fn fc_scene_drop(scene: *mut c_void);
    fn fc_frame(scene: *mut c_void, at: Ms) -> *mut c_char;
    fn fc_export(
        scene: *mut c_void,
        file: *const c_char,
        codec: u32,
        mov: bool,
        rate_factor: f64,
        youtube_bitrate: u32,
        report: extern "C" fn(*mut c_void, f64) -> bool,
        ctx: *mut c_void,
    ) -> *mut c_char;
}

#[cfg(not(windows))]
pub(crate) fn string(path: &Path) -> Result<CString> {
    Ok(CString::new(path.to_str().context(tr(
        "Stien må være gyldig UTF-8",
        "The path must be valid UTF-8",
    ))?)?)
}

/// The native callee returns a new strdup-allocated, NUL-terminated JSON string.
#[cfg(not(windows))]
pub(crate) unsafe fn answer<T: DeserializeOwned>(ptr: *mut c_char) -> Result<T> {
    ensure!(
        !ptr.is_null(),
        tr(
            "Tomt svar fra videomotoren",
            "Empty response from video engine"
        )
    );
    let parsed = unsafe { serde_json::from_slice::<Value>(CStr::from_ptr(ptr).to_bytes()) };
    unsafe { libc::free(ptr.cast()) };
    let value = parsed?;
    if let Some(err) = value["error"].as_str() {
        bail!("{err}");
    }
    Ok(serde_json::from_value(value)?)
}

macro_rules! media_extensions {
    ([$($video:literal),*], [$($other:literal),*]) => {
        pub const VIDEO_EXTENSIONS:&[&str]=&[$($video),*];
        pub const SUPPORTED:&[&str]=&[$($video,)* $($other),*];
    };
}

media_extensions!(
    [
        "mov", "mp4", "m4v", "3gp", "3g2", "3gpp", "mkv", "webm", "avi", "divx", "mxf", "m2t",
        "ts", "mts", "m2ts", "m2v", "mpg", "mpeg", "mpv", "mpe", "vob", "dv", "dif", "flv", "f4v",
        "ogv", "wmv", "asf", "hevc", "h265", "h264", "264", "265", "av1", "ivf", "rm", "rmvb",
        "qt", "mjpeg", "mjpg", "y4m", "nut"
    ],
    [
        "m4a", "mp3", "wav", "aif", "aiff", "caf", "aac", "flac", "oga", "ogg", "opus", "wma",
        "ac3", "eac3", "alac", "mka", "mp2", "au", "ape", "aifc", "amr", "dts", "m4b", "wv",
        "weba", "mpa", "jpg", "jpeg", "png", "gif", "heic", "heif", "tif", "tiff", "webp", "bmp",
        "avif", "cube"
    ]
);

pub fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

#[cfg(not(windows))]
pub(crate) fn native_probe(path: &Path, still: bool) -> Result<Value> {
    let file = string(path)?;
    unsafe { answer(fc_probe(file.as_ptr(), still)) }
}

fn resolved(m: &Media) -> Result<PathBuf> {
    resolve_with_progress(m, None)
}

fn resolve_with_progress(m: &Media, progress: Option<&Progress>) -> Result<PathBuf> {
    if let Some(progress) = progress {
        progress.check()?;
    }
    #[cfg(windows)]
    crate::files::local_source(&m.path)?;
    #[cfg(not(windows))]
    if m.prepared {
        return formats::prepare_with_progress(&m.path, progress);
    }
    Ok(m.path.clone())
}

pub fn probe(path: &Path) -> Result<Media> {
    probe_with_progress(path, None)
}

pub(crate) fn probe_with_progress(path: &Path, progress: Option<&Progress>) -> Result<Media> {
    if let Some(progress) = progress {
        progress.check()?;
    }
    let path = crate::files::canonical(path).with_context(|| {
        crate::language::translated!("Fant ikke {}", "Could not find {}", path.display())
    })?;
    ensure!(
        path.is_file(),
        tr("Velg en vanlig fil", "Choose a regular file")
    );
    let ext = extension(&path);
    ensure!(
        SUPPORTED.contains(&ext.as_str()),
        crate::language::translated!("Ukjent filtype .{ext}", "Unknown file type .{ext}")
    );
    let still = matches!(
        ext.as_str(),
        "png" | "gif" | "jpg" | "jpeg" | "heic" | "tif" | "tiff" | "webp" | "bmp" | "avif" | "heif"
    );
    let mut data = if ext == "cube" {
        color::cached_cube(&path)?;
        json!({"kind":"lut","duration_ms":0,"width":0,"height":0,"fps":0,"has_audio":false})
    } else {
        #[cfg(windows)]
        {
            native_probe(&path, still, progress)?
        }
        #[cfg(not(windows))]
        if still {
            native_probe(&path, true)?
        } else {
            match native_probe(&path, false) {
                Ok(data) => data,
                Err(e) => {
                    let prepared = formats::prepare_with_progress(&path, progress)
                        .with_context(|| format!("{e}"))?;
                    let mut data = native_probe(&prepared, false)?;
                    data["prepared"] = json!(true);
                    data
                }
            }
        }
    };
    data["path"] = json!(path);
    data["id"] = json!(0);
    let mut m: Media = serde_json::from_value(data)?;
    m.validate()?;
    m.sample = crate::relink::sample(&m.path).ok();
    m.music = m.kind == Kind::Audio && m.duration_ms >= 60_000;
    Ok(m)
}

/// A series of source thumbnails uses one AVAsset and one image generator.
/// Owned and released on the same background thread.
#[cfg(not(windows))]
pub(crate) struct Sampler(NonNull<c_void>, Ms);

#[cfg(not(windows))]
impl Sampler {
    pub fn open(m: &Media) -> Result<Self> {
        Self::new(m, 224, false, None)
    }

    pub fn inspect(m: &Media, width: u32) -> Result<Self> {
        Self::new(m, width, true, None)
    }

    fn new(m: &Media, width: u32, exact: bool, progress: Option<&Progress>) -> Result<Self> {
        ensure!(m.kind == Kind::Video, "Expected video");
        ensure!((16..=1920).contains(&width), "Invalid sample size");
        let path = string(&resolve_with_progress(m, progress)?)?;
        Ok(Self(
            NonNull::new(unsafe { fc_sampler_open(path.as_ptr(), width, exact) })
                .context("Cannot sample video")?,
            m.duration_ms,
        ))
    }

    pub fn tags(&mut self, jpeg: &str) -> Result<Vec<String>> {
        let s = CString::new(jpeg)?;
        unsafe { answer(fc_tags(self.0.as_ptr(), s.as_ptr())) }
    }

    pub fn frame(&mut self, at: Ms) -> Result<String> {
        ensure!(
            (0..self.1).contains(&at),
            tr("Ugyldig tidspunkt", "Invalid timestamp")
        );
        unsafe { answer(fc_sample(self.0.as_ptr(), at)) }
    }
}

#[cfg(not(windows))]
impl Drop for Sampler {
    fn drop(&mut self) {
        unsafe { fc_sampler_drop(self.0.as_ptr()) }
    }
}

#[cfg(not(windows))]
pub fn thumbnail(m: &Media, at: Ms, width: u32) -> Result<String> {
    ensure!(
        matches!(m.kind, Kind::Video | Kind::Image | Kind::Gif),
        tr(
            "Velg video, bilde eller GIF",
            "Select a video, image or GIF"
        )
    );
    ensure!(
        (16..=1920).contains(&width),
        tr("Ugyldig bildestørrelse", "Invalid image size")
    );
    ensure!(
        at >= 0 && (at < m.duration_ms || (at == 0 && m.kind != Kind::Video)),
        tr("Ugyldig tidspunkt", "Invalid timestamp")
    );
    let path = string(&resolved(m)?)?;
    unsafe {
        answer(fc_thumbnail(
            path.as_ptr(),
            m.kind != Kind::Video,
            at,
            width,
        ))
    }
}

pub fn waveform(m: &Media) -> Result<Vec<f32>> {
    m.check_music_source()?;
    let peaks = audio_profile(m, false)?;
    m.check_music_source()?;
    Ok(peaks)
}

pub(crate) fn envelope(m: &Media) -> Result<Vec<f32>> {
    audio_profile(m, true)
}

#[cfg(not(windows))]
/// Stream the source at the same 48 kHz stereo s16le clock as the editor.
/// Keep memory bounded. The native decoder owns a duplicate writer until
/// AVFoundation returns. Shutting down the local stream below still wakes
/// the analysis reader immediately on cancellation or a decoder timeout.
pub(crate) fn read_audio<T>(
    m: &Media,
    range: Range<Ms>,
    progress: &Progress,
    consume: impl FnOnce(std::os::unix::net::UnixStream) -> Result<T>,
) -> Result<T> {
    use std::{
        net::Shutdown,
        os::{fd::AsRawFd, unix::net::UnixStream},
        thread,
    };
    ensure!(
        m.has_audio && range.start >= 0 && !range.is_empty() && range.end <= m.duration_ms,
        "Invalid audio range"
    );
    let path = if m.prepared {
        formats::prepare_with_progress(&m.path, Some(progress))?
    } else {
        m.path.clone()
    };
    let (reader, writer) = UnixStream::pair()?;
    thread::scope(|scope| {
        let decode = thread::Builder::new().spawn_scoped(scope, move || {
            let decoded = Scene::source_pcm(
                &path,
                writer.as_raw_fd(),
                range.start,
                range.end - range.start,
                progress,
            );
            let _ = writer.shutdown(Shutdown::Write);
            decoded
        })?;
        let result = consume(reader);
        decode
            .join()
            .map_err(|_| anyhow::anyhow!("Audio decoder stopped"))??;
        result
    })
}

#[cfg(not(windows))]
fn audio_profile(m: &Media, rhythm: bool) -> Result<Vec<f32>> {
    ensure!(
        m.has_audio,
        tr("Mediet har ikke lyd", "No audio in this file")
    );
    let file = string(&resolved(m)?)?;
    unsafe { answer(fc_waveform(file.as_ptr(), rhythm)) }
}

pub fn decode(jpeg: &str) -> Result<image::RgbImage> {
    Ok(image::load_from_memory(&STANDARD.decode(jpeg)?)?.into_rgb8())
}

#[cfg(not(windows))]
pub(crate) fn tracking_frames(
    media: &Media,
    start: Ms,
    step: Ms,
    count: Ms,
    size: u32,
    progress: &Progress,
    mut consume: impl FnMut(image::RgbImage) -> Result<()>,
) -> Result<()> {
    let mut sampler = Sampler::new(media, size, true, Some(progress))?;
    for i in 0..count {
        progress.check()?;
        consume(decode(&sampler.frame(start + step * i)?)?)?;
    }
    Ok(())
}

fn apply_grade(
    p: &Project,
    grade: Grade,
    item: &mut Value,
    bypass: bool,
    grades: &mut Vec<Grade>,
    tables: &mut Vec<Table>,
) -> Result<()> {
    if bypass {
        item["grade"] = json!(Grade::default());
    } else if grade != Grade::default() {
        let index = if let Some(i) = grades.iter().position(|g| *g == grade) {
            i
        } else {
            let lut = grade.lut.map(|id| p.media(id)).transpose()?;
            let table = grade.table(lut.map(|m| m.path.as_path()))?;
            tables.push(table);
            grades.push(grade);
            tables.len() - 1
        };
        item["cube"] = json!(index);
    }
    Ok(())
}

#[cfg(not(windows))]
fn same_layer_sources(before: &Project, p: &Project) -> bool {
    // Restyle reuses the native audio mix. Match volume and fades to
    // the same visible video even when it moves across a hidden row.
    let source = |o: &Overlay| {
        o.grade.is_some().then_some((
            o.id,
            o.media,
            o.at_ms,
            o.offset_ms,
            o.duration_ms,
            o.volume,
            o.fade_in_ms,
            o.fade_out_ms,
        ))
    };
    before.layers == p.layers
        && before
            .visible_overlays()
            .filter_map(source)
            .eq(p.visible_overlays().filter_map(source))
}

// Restrict fades to the visible or audible portion without shortening
// the editable item. Video and its own audio must share this envelope.
fn limit_span(item: &mut Value, duration: Ms, fade_in: Ms, fade_out: Ms) {
    let fade_in = fade_in.min(duration);
    item["duration_ms"] = json!(duration);
    item["fade_in_ms"] = json!(fade_in);
    item["fade_out_ms"] = json!(fade_out.min(duration - fade_in));
}

fn overlays(
    p: &Project,
    bypass: bool,
    grades: &mut Vec<Grade>,
    tables: &mut Vec<Table>,
    locate: impl Fn(&Media) -> Result<PathBuf>,
) -> Result<Vec<Value>> {
    let end = p.duration();
    let mut overlays = vec![];
    for o in p.visible_overlays() {
        if o.at_ms >= end {
            continue;
        }
        let mut item = serde_json::to_value(o)?;
        if let Some(id) = o.media {
            let m = p.media(id)?;
            item["path"] = json!(locate(m)?);
            if let Some(grade) = o.grade {
                apply_grade(p, grade, &mut item, bypass, grades, tables)?;
                let span = o.duration_ms.min(end - o.at_ms);
                item["video"] = json!(true);
                item["in_ms"] = json!(o.offset_ms);
                item["out_ms"] = json!(o.offset_ms + span);
                limit_span(&mut item, span, o.fade_in_ms, o.fade_out_ms);
            }
        }
        overlays.push(item);
    }
    Ok(overlays)
}

// A cut initially creates two editable shots but need not interrupt playback.
// Join only in the render description, and only when the source clock maps
// exactly the same way on both sides (including millisecond rounding).
fn seamless(left: &Clip, right: &Clip) -> bool {
    left.media == right.media
        && left.out_ms == right.in_ms
        && left.fade_out_ms == 0
        && right.fade_in_ms == 0
        && (left.out_ms - left.in_ms) as f64 == left.duration() as f64 * left.speed
        && (right.out_ms - right.in_ms) as f64 == right.duration() as f64 * right.speed
        && *left
            == Clip {
                id: left.id,
                in_ms: left.in_ms,
                out_ms: left.out_ms,
                fade_in_ms: left.fade_in_ms,
                fade_out_ms: left.fade_out_ms,
                ..right.clone()
            }
}

fn render_clips(clips: &[Clip]) -> std::borrow::Cow<'_, [Clip]> {
    if !clips.windows(2).any(|w| seamless(&w[0], &w[1])) {
        return std::borrow::Cow::Borrowed(clips);
    }
    let mut runs = clips.to_vec();
    runs.dedup_by(|right, left| {
        if !seamless(left, right) {
            return false;
        }
        left.out_ms = right.out_ms;
        left.fade_out_ms = right.fade_out_ms;
        true
    });
    std::borrow::Cow::Owned(runs)
}

/// Stable render description shared by the player, preview tool and export.
/// Background sounds are cut at the movie end, without touching the source.
fn plan(p: &Project, height: u32, bypass: bool) -> Result<(Value, Vec<Table>)> {
    plan_with(p, height, bypass, resolved)
}

fn visual_clip(c: &Clip, media: &Media, aspect: Aspect) -> Result<Value> {
    let mut item = serde_json::to_value(c)?;
    if !c.tracking.is_empty() {
        item.as_object_mut().unwrap().remove("tracking");
        item["motion"] = json!(c.motion(media, aspect));
    }
    Ok(item)
}

fn plan_with(
    p: &Project,
    height: u32,
    bypass: bool,
    locate: impl Fn(&Media) -> Result<PathBuf>,
) -> Result<(Value, Vec<Table>)> {
    p.validate()?;
    ensure!(
        !p.clips.is_empty(),
        tr(
            "Legg video på tidslinjen først",
            "Place a video on the timeline first"
        )
    );
    let (width, height) = p.aspect.size(height);
    let mut tables = vec![];
    let mut grades = Vec::<Grade>::new();
    let mut audio = vec![];
    let mut clips = vec![];
    let end = p.duration();
    let mut at = 0;
    let rendered = render_clips(&p.clips);
    let mut camera_start = None;
    for (i, c) in rendered.iter().enumerate() {
        let media = p.media(c.media)?;
        let mut item = visual_clip(c, media, p.aspect)?;
        let path = locate(media)?;
        item["path"] = json!(path);
        item["at_ms"] = json!(at);
        item["duration_ms"] = json!(c.duration());
        if c.speed != 1. && rendered.get(i + 1).is_some_and(|next| c.continues(next)) {
            item["retime_continues"] = json!(true);
        }
        apply_grade(p, c.grade, &mut item, bypass, &mut grades, &mut tables)?;
        if media.has_audio && c.volume > 0. {
            // Keep camera audio continuous across visual-only edits.
            // Rounding a frame boundary must not retime or splice the mix.
            let (start, input, fade_in) = *camera_start.get_or_insert((at, c.in_ms, c.fade_in_ms));
            if !rendered.get(i + 1).is_some_and(|next| {
                c.continues(next)
                    && c.volume == next.volume
                    && c.fade_out_ms == 0
                    && next.fade_in_ms == 0
            }) {
                audio.push(json!({"path":path,"at_ms":start,"duration_ms":at+c.duration()-start,
                    "in_ms":input,"out_ms":c.out_ms,"volume":c.volume,"fade_in_ms":fade_in,"fade_out_ms":c.fade_out_ms}));
                camera_start = None;
            }
        }
        clips.push(item);
        at += c.duration();
    }
    for a in &p.sounds {
        if a.at_ms >= end || a.volume == 0. {
            continue;
        }
        let mut item = serde_json::to_value(a)?;
        let duration = a.duration().min(end - a.at_ms);
        limit_span(&mut item, duration, a.fade_in_ms, a.fade_out_ms);
        item["out_ms"] = json!(a.in_ms + duration);
        let source = p.media(a.media)?;
        item["path"] = json!(locate(source)?);
        #[cfg(windows)]
        if let Some(song) = source.music_source() {
            item["song"] = json!(song);
        }
        audio.push(item);
    }
    let overlays = overlays(p, bypass, &mut grades, &mut tables, locate)?;
    for o in &overlays {
        if o["video"] == true && o["volume"].as_f64().unwrap_or_default() > 0. {
            // Visual parameters must not invalidate the playback asset.
            let mut track = serde_json::Map::new();
            for k in [
                "path",
                "at_ms",
                "duration_ms",
                "in_ms",
                "out_ms",
                "volume",
                "fade_in_ms",
                "fade_out_ms",
            ] {
                track.insert(k.into(), o[k].clone());
            }
            audio.push(Value::Object(track));
        }
    }
    audio.sort_by_key(|v| v["at_ms"].as_i64());
    let (num, den) = frame_rate(p.fps_milli);
    Ok((
        json!({"width":width,"height":height,"fps_num":num,"fps_den":den,"duration_ms":end,
        "clips":clips,"audio":audio,"overlays":overlays}),
        tables,
    ))
}

/// Scope a user-initiated task to its worker, including error and cancel paths.
#[cfg(not(windows))]
pub(crate) struct Activity(*mut c_void);

#[cfg(not(windows))]
impl Activity {
    pub(crate) fn analysis() -> Self {
        Self(unsafe { fc_begin_activity(false) })
    }
    fn render() -> Self {
        Self(unsafe { fc_begin_activity(true) })
    }
}

#[cfg(not(windows))]
impl Drop for Activity {
    fn drop(&mut self) {
        unsafe { fc_end_activity(self.0) }
    }
}

fn in_window(track: &Value, window: &Range<Ms>) -> bool {
    let start = track["at_ms"].as_i64().unwrap();
    let end = start + track["duration_ms"].as_i64().unwrap();
    start < window.end && end > window.start
}

/// Plan once, with original paths, then convert only the selected audio.
/// No picture tracks or rendering resources are needed by the recognizer.
pub(crate) struct SpeechMix {
    audio: Vec<Value>,
    pub groups: Vec<Range<Ms>>,
}

impl SpeechMix {
    pub fn new(p: &Project, range: Range<Ms>, progress: &Progress) -> Result<Self> {
        progress.check()?;
        let (mut plan, _) = plan_with(p, 180, true, |m| Ok(m.path.clone()))?;
        let mut audio = std::mem::take(plan["audio"].as_array_mut().context("Missing audio plan")?);
        audio.retain(|a| in_window(a, &range));
        #[cfg(not(windows))]
        let prepared: std::collections::HashSet<_> = p
            .media
            .iter()
            .filter(|m| m.prepared)
            .map(|m| m.path.as_path())
            .collect();
        let mut groups: Vec<Range<Ms>> = vec![];
        for track in &mut audio {
            progress.check()?;
            #[cfg(not(windows))]
            let src = Path::new(track["path"].as_str().context("Missing audio source")?);
            #[cfg(not(windows))]
            if prepared.contains(src) {
                track["path"] = json!(formats::prepare_with_progress(src, Some(progress))?);
            }
            // Reading through long empty stretches can shift resampled
            // audio. Seek to each group and keep nearby edits together.
            let at = track["at_ms"].as_i64().unwrap();
            let end = at + track["duration_ms"].as_i64().unwrap();
            let span = at.max(range.start)..end.min(range.end);
            if let Some(last) = groups.last_mut()
                && span.start <= last.end + 5_000
            {
                last.end = last.end.max(span.end);
            } else {
                groups.push(span);
            }
        }
        Ok(Self { audio, groups })
    }

    #[cfg(not(windows))]
    pub fn write(&self, range: Range<Ms>, output: &Path, progress: &Progress) -> Result<()> {
        let mut audio: Vec<_> = self
            .audio
            .iter()
            .filter(|a| in_window(a, &range))
            .cloned()
            .collect();
        let folder = output.parent().context("Missing audio folder")?;
        Scene::retime(&mut audio, folder, range.clone(), progress)?;
        progress.check()?;
        let plan = json!({"speech":true, "audio":audio, "duration_ms":range.end});
        let scene = Scene::build(None, range.end, plan, &[])?;
        formats::speech_wav(output, progress, |fd| {
            scene.write_excerpt(fd.as_raw_fd(), range.start, range.end - range.start)
        })
    }
}

#[cfg(not(windows))]
pub struct Scene {
    pub(crate) handle: NonNull<c_void>,
    duration: Ms,
    originals: Arc<BTreeMap<Id, u64>>,
}

// A prepared scene moves to a single consumer. No shared Rust references
// cross threads. AppKit retains its own AVFoundation references for playback.
#[cfg(not(windows))]
unsafe impl Send for Scene {}

#[cfg(not(windows))]
impl Drop for Scene {
    fn drop(&mut self) {
        unsafe { fc_scene_drop(self.handle.as_ptr()) };
    }
}

#[cfg(not(windows))]
impl Scene {
    /// Interleaved 16-bit stereo at 48 kHz, exactly 48 frames per ms.
    pub(crate) fn excerpt(&self, start: Ms, duration: Ms) -> Result<Vec<u8>> {
        use std::{
            io::{Read, Seek},
            os::fd::AsRawFd,
        };
        ensure!(
            (0..self.duration).contains(&start)
                && (1..=5000).contains(&duration)
                && duration <= self.duration - start,
            "Choose 1–5000 ms within the timeline"
        );
        let mut file = tempfile::tempfile()?;
        self.write_excerpt(file.as_raw_fd(), start, duration)?;
        let len = duration as usize * 48 * 4;
        ensure!(
            file.metadata()?.len() == len as u64,
            "Incomplete audio preview"
        );
        let mut pcm = vec![0; len];
        file.rewind()?;
        file.read_exact(&mut pcm)?;
        Ok(pcm)
    }

    fn write_excerpt(&self, fd: i32, start: Ms, duration: Ms) -> Result<u64> {
        unsafe { answer(fc_excerpt(self.handle.as_ptr(), fd, start, duration)) }
    }

    pub(crate) fn source_pcm(
        src: &Path,
        fd: i32,
        start: Ms,
        length: Ms,
        progress: &Progress,
    ) -> Result<u64> {
        let input = string(src)?;
        let span = Span(progress, 0., 0.);
        let ctx = std::ptr::from_ref(&span).cast_mut().cast::<c_void>();
        unsafe {
            answer(fc_source_pcm(
                input.as_ptr(),
                fd,
                start,
                length,
                report,
                ctx,
            ))
        }
    }

    pub(crate) fn stream(
        &self,
        fd: i32,
        audio: bool,
        ten_bit: bool,
        span: Span<'_>,
    ) -> Result<u64> {
        let ctx = std::ptr::from_ref(&span).cast_mut().cast::<c_void>();
        unsafe {
            answer(fc_stream(
                self.handle.as_ptr(),
                fd,
                audio,
                ten_bit,
                report,
                ctx,
            ))
        }
    }

    pub fn new(p: &Project, height: u32, bypass: bool) -> Result<Self> {
        ensure!(
            [180, 270, 360, 480, 540, 720, 1080, 1440, 2160].contains(&height),
            tr("Ugyldig oppløsning", "Invalid resolution")
        );
        // Record each original once, before resolving any local working
        // copies. A replacement can leave the project and path unchanged.
        let mut originals = BTreeMap::new();
        for c in &p.clips {
            if let Entry::Vacant(entry) = originals.entry(c.media) {
                let path = &p.media(c.media)?.path;
                entry.insert(formats::source_key(path).with_context(|| {
                    crate::language::translated!(
                        "Fant ikke {}",
                        "Could not find {}",
                        path.display()
                    )
                })?);
            }
        }
        let (mut plan, tables) = plan(p, height, bypass)?;
        plan["originals"] = json!(originals);
        let mut scene = Self::build(None, p.duration(), plan, &tables)?;
        scene.originals = Arc::new(originals);
        Ok(scene)
    }

    pub(crate) fn review_preview(p: &Project, progress: &Progress) -> Result<Self> {
        let (plan, tables) =
            plan_with(p, 360, false, |m| resolve_with_progress(m, Some(progress)))?;
        progress.check()?;
        Self::build(None, p.duration(), plan, &tables)
    }

    // AVPlayer plays rate changes directly. Only an offline reader needs
    // temporary uncompressed camera audio. Keep this work off the UI path.
    fn offline(
        p: &Project,
        height: u32,
        bypass: bool,
        folder: &Path,
        window: std::ops::Range<Ms>,
        progress: &Progress,
    ) -> Result<Self> {
        let (mut plan, tables) = plan_with(p, height, bypass, |m| {
            resolve_with_progress(m, Some(progress))
        })?;
        let audio = plan["audio"].as_array_mut().context("Missing audio plan")?;
        audio.retain(|a| in_window(a, &window));
        Self::retime(audio, folder, window, progress)?;
        Self::build(None, p.duration(), plan, &tables)
    }

    fn retime(
        audio: &mut [Value],
        folder: &Path,
        window: Range<Ms>,
        progress: &Progress,
    ) -> Result<()> {
        for (index, a) in audio.iter_mut().enumerate() {
            let start = a["at_ms"].as_i64().unwrap();
            let duration = a["duration_ms"].as_i64().unwrap();
            let input = a["in_ms"].as_i64().unwrap();
            let length = a["out_ms"].as_i64().unwrap() - input;
            if length == duration {
                continue;
            }
            progress.check()?;
            // Bound a short audition even for a multi-hour source. Include
            // a little surrounding material for tempo analysis either side.
            let from = (window.start - start - 250).max(0);
            let to = (window.end - start + 250).min(duration);
            let mark = |t: Ms| (t * length + duration / 2) / duration;
            let begin = mark(from).min(length - 1);
            let end = mark(to).max(begin + 1);
            let source = Path::new(a["path"].as_str().context("Missing audio source")?);
            let rendered = folder.join(format!("camera-{index}.mov"));
            formats::tempo(
                source,
                &rendered,
                input + begin,
                end - begin,
                to - from,
                progress,
            )?;
            a["path"] = json!(rendered);
            a["in_ms"] = json!(0);
            a["out_ms"] = json!(to - from);
            a["render_offset_ms"] = json!(from);
        }
        Ok(())
    }

    pub(crate) fn listen(p: &Project, start: Ms, length: Ms) -> Result<Vec<u8>> {
        let temp = tempfile::tempdir()?;
        Self::offline(
            p,
            180,
            true,
            temp.path(),
            start..start + length,
            &Progress::default(),
        )?
        .excerpt(start, length)
    }

    fn build(base: Option<&Scene>, duration: Ms, plan: Value, tables: &[Table]) -> Result<Self> {
        let previous = base.map_or(std::ptr::null_mut(), |scene| scene.handle.as_ptr());
        let input = CString::new(serde_json::to_vec(&plan)?)?;
        let refs: Vec<_> = tables
            .iter()
            .map(|t| TableView {
                data: t.data.as_ptr().cast(),
                size: t.n,
            })
            .collect();
        let mut message = std::ptr::null_mut();
        // fc_scene copies all the table data before returning.
        let ptr = unsafe {
            fc_scene(
                previous,
                input.as_ptr(),
                refs.as_ptr(),
                refs.len(),
                &mut message,
            )
        };
        if let Some(handle) = NonNull::new(ptr) {
            Ok(Self {
                handle,
                duration,
                originals: base.map(|s| s.originals.clone()).unwrap_or_default(),
            })
        } else {
            unsafe {
                answer::<()>(message)?;
            }
            bail!(tr(
                "Kunne ikke lage tidslinjen",
                "Cannot create the timeline"
            ));
        }
    }

    /// The worker keeps its own reference to immutable timing, audio and
    /// visual settings. Live overrides are private to the playback layer.
    pub(crate) fn retain(&self) -> Self {
        unsafe {
            fc_scene_retain(self.handle.as_ptr());
        }
        Self {
            handle: self.handle,
            duration: self.duration,
            originals: self.originals.clone(),
        }
    }

    /// Editing a look must not open every file and rebuild hundreds of AV
    /// tracks on every slider event. Compare transport-affecting fields first.
    pub(crate) fn restyle(
        &self,
        before: &Project,
        p: &Project,
        bypass: bool,
    ) -> Result<Option<Self>> {
        if before.aspect != p.aspect
            || before.fps_milli != p.fps_milli
            || before.media != p.media
            || before.sounds != p.sounds
            || !same_layer_sources(before, p)
        {
            return Ok(None);
        }
        p.validate()?;
        let previous = render_clips(&before.clips);
        let current = render_clips(&p.clips);
        if previous.len() != current.len() {
            return Ok(None);
        }
        let mut changes = serde_json::Map::new();
        let mut grades = vec![];
        let mut tables = vec![];
        for (index, (old, c)) in previous.iter().zip(current.iter()).enumerate() {
            if old == c {
                continue;
            }
            // New Clip fields require a full refresh unless explicitly visual.
            let styled = Clip {
                grade: c.grade,
                fill: c.fill,
                zoom: c.zoom,
                pan_x: c.pan_x,
                pan_y: c.pan_y,
                tracking: c.tracking.clone(),
                ..old.clone()
            };
            if &styled != c {
                return Ok(None);
            }
            // A new track may have been analysed against a replacement
            // recording. Reusing the old composition would show the old take.
            let media = p.media(c.media)?;
            if (!c.tracking.is_empty() || !old.tracking.is_empty())
                && self.originals.get(&c.media) != Some(&formats::source_key(&media.path)?)
            {
                return Ok(None);
            }
            let mut item = visual_clip(c, media, p.aspect)?;
            apply_grade(p, c.grade, &mut item, bypass, &mut grades, &mut tables)?;
            changes.insert(index.to_string(), item);
        }
        if changes.is_empty() && before.overlays == p.overlays && before.clips == p.clips {
            return Ok(None);
        }
        let mut update = json!({"changes":changes});
        if before.overlays != p.overlays {
            update["overlays"] = json!(overlays(p, bypass, &mut grades, &mut tables, resolved)?);
        }
        Self::build(Some(self), self.duration, update, &tables).map(Some)
    }

    pub fn frame(&self, at: Ms) -> Result<String> {
        ensure!(
            (0..self.duration).contains(&at),
            tr(
                "Tidspunktet ligger utenfor videoen",
                "The time is outside the movie"
            )
        );
        unsafe { answer(fc_frame(self.handle.as_ptr(), at)) }
    }
}

#[derive(Default)]
pub struct Progress {
    pub cancelled: AtomicBool,
    pub permille: AtomicU32,
}

#[cfg(not(windows))]
pub(crate) struct Span<'a>(pub &'a Progress, pub f64, pub f64);

#[cfg(not(windows))]
extern "C" fn report(ctx: *mut c_void, fraction: f64) -> bool {
    // All native export functions call this synchronously.
    let Span(progress, base, scale) = unsafe { &*ctx.cast::<Span<'_>>() };
    let done = base + scale * fraction.clamp(0., 1.);
    progress
        .permille
        .fetch_max((done * 1000.).min(999.) as u32, Ordering::Relaxed);
    !progress.cancelled.load(Ordering::Relaxed)
}

impl Progress {
    pub(crate) fn check(&self) -> Result<()> {
        ensure!(
            !self.cancelled.load(Ordering::Relaxed),
            tr("Avbrutt", "Cancelled")
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Exported {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub frames: u64,
    pub duration_ms: Ms,
    pub codec: Codec,
    pub quality: Quality,
    pub bytes: u64,
}

pub fn export(
    p: &Project,
    resolution: Resolution,
    codec: Codec,
    dest: &Path,
    progress: &Progress,
) -> Result<Exported> {
    export_with_quality(p, resolution, codec, Quality::default(), dest, progress)
}

pub fn validate_output(codec: Codec, quality: Quality, dest: &Path) -> Result<()> {
    let ext = extension(dest);
    ensure!(
        quality != Quality::Youtube || (codec == Codec::H264 && ext == "mp4"),
        tr(
            "Velg H.264 i MP4 for YouTube.",
            "Choose H.264 in MP4 for YouTube."
        )
    );
    ensure!(
        codec.extensions().contains(&ext.as_str()),
        crate::language::translated!(
            "Velg filtypen .{} for denne koderen",
            "Use .{} for this codec",
            codec.extensions().join(", .")
        )
    );
    if cfg!(windows)
        || !matches!(
            codec,
            Codec::H264 | Codec::Hevc10 | Codec::Prores422 | Codec::ProresHq
        )
        || ext == "mkv"
    {
        formats::ffmpeg()?;
    }
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        tr(
            "Filen finnes allerede. Velg et nytt navn.",
            "File already exists. Choose a new name."
        )
    );
    Ok(())
}

pub fn export_with_quality(
    p: &Project,
    resolution: Resolution,
    codec: Codec,
    quality: Quality,
    dest: &Path,
    progress: &Progress,
) -> Result<Exported> {
    validate_output(codec, quality, dest)?;
    progress.check()?;
    let _activity = Activity::render();
    let ext = extension(dest);
    let folder = std::path::absolute(dest)?
        .parent()
        .context(tr("Ugyldig sti", "Invalid path"))?
        .to_path_buf();
    let temp = tempfile::Builder::new()
        .prefix(".fjordcut-")
        .tempdir_in(folder)?;
    let output = temp.path().join(format!("render.{ext}"));
    #[cfg(not(windows))]
    let scene = Scene::offline(
        p,
        if codec.audio_only() {
            180
        } else {
            resolution.pixels()
        },
        false,
        temp.path(),
        0..if codec == Codec::Gif { 0 } else { p.duration() },
        progress,
    )?;
    let (width, height) = if codec.audio_only() {
        (0, 0)
    } else {
        p.aspect.size(resolution.pixels())
    };
    #[cfg(windows)]
    let frames = windows::render(p, resolution, codec, quality, &output, progress)?;
    #[cfg(not(windows))]
    let mode = match codec {
        Codec::H264 => Some(0),
        Codec::Hevc10 => Some(1),
        Codec::Prores422 => Some(2),
        Codec::ProresHq => Some(3),
        _ => None,
    };
    #[cfg(not(windows))]
    let frames = if let Some(mode) = mode {
        let remux = ext == "mkv";
        let native = if remux {
            temp.path().join("source.mp4")
        } else {
            output.clone()
        };
        let file = string(&native)?;
        let span = Span(progress, 0., if remux { 0.93 } else { 1. });
        let ctx = std::ptr::from_ref(&span).cast_mut().cast::<c_void>();
        let frames: u64 = unsafe {
            answer(fc_export(
                scene.handle.as_ptr(),
                file.as_ptr(),
                mode,
                ext == "mov",
                quality.factor(),
                quality.youtube_bitrate(resolution, p.fps_milli),
                report,
                ctx,
            ))?
        };
        progress.check()?;
        let check = native_probe(&native, false)?;
        ensure!(
            check["width"] == width
                && check["height"] == height
                && check["duration_ms"]
                    .as_i64()
                    .is_some_and(|d| (d - p.duration()).abs() <= 85),
            tr(
                "Filmen fikk feil oppløsning eller lengde og ble ikke lagret",
                "Unexpected resolution or duration. The movie was not saved."
            )
        );
        if remux {
            formats::remux(&native, &output, progress)?;
        }
        frames
    } else {
        formats::encode(
            &scene,
            (width, height),
            p.fps_milli,
            codec,
            quality,
            &output,
            progress,
        )?
    };
    progress.check()?;
    let bytes = output.metadata()?.len();
    ensure!(bytes > 0, tr("Tom eksportfil", "Empty export file"));
    // A source can be replaced during a long render. Never publish it with
    // the frozen revision's credits if the recording no longer matches.
    p.check_export_music(codec)?;
    #[cfg(windows)]
    windows::publish(&output, dest)?;
    #[cfg(not(windows))]
    {
        let file = string(&output)?;
        // RENAME_EXCL is atomic and never replaces an existing file, even if
        // another app created it while we were rendering.
        let target = string(dest)?;
        let result = unsafe { libc::renamex_np(file.as_ptr(), target.as_ptr(), libc::RENAME_EXCL) };
        if result != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    progress.permille.store(1000, Ordering::Relaxed);
    Ok(Exported {
        path: dest.to_owned(),
        width,
        height,
        frames,
        duration_ms: p.duration(),
        codec,
        quality,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timeline() -> Result<Project> {
        let mut p = Project::new("Cuts");
        let m = p.import(Media {
            id: 0,
            path: std::env::temp_dir().join("shot.mov"),
            kind: Kind::Video,
            duration_ms: 10000,
            width: 3840,
            height: 2160,
            fps: 60.,
            has_audio: true,
            music: false,
            freetouse: None,
            prepared: false,
            sample: None,
        });
        p.append(m, 0, None)?;
        Ok(p)
    }

    #[cfg(not(windows))]
    #[test]
    fn restyle_matches_audio_to_each_visible_video() -> Result<()> {
        let mut p = timeline()?;
        let media = Some(p.clips[0].media);
        let back = p.layers[0].id;
        let hidden = p.add_layer();
        let front = p.add_layer();
        p.add_overlay_to(hidden, media, None, 0, 1000)?;
        p.hide_layer(hidden, true)?;
        let video = p.add_overlay_to(front, media, None, 0, 1000)?;
        p.overlays[1].volume = 1.;
        let before = p.clone();
        p.overlays[1].opacity = 0.5;
        assert!(same_layer_sources(&before, &p));
        p.overlays[1].fade_out_ms = 250;
        assert!(!same_layer_sources(&before, &p));
        p.overlays[1].fade_out_ms = 0;

        // The flat volume list stays [0, 1] but only the hidden video now has sound.
        p.move_to_layer(video, back)?;
        p.overlays[0].volume = 0.;
        p.overlays[1].volume = 1.;
        let original = plan(&before, 540, false)?.0;
        let muted = plan(&p, 540, false)?.0;
        assert_eq!(original["audio"].as_array().unwrap().len(), 2);
        assert_eq!(muted["audio"].as_array().unwrap().len(), 1);
        assert!(!same_layer_sources(&before, &p));
        Ok(())
    }

    #[test]
    fn render_runs_keep_the_edit_and_respect_per_shot_changes() -> Result<()> {
        let mut p = timeline()?;
        p.clips[0].fade_in_ms = 500;
        p.clips[0].fade_out_ms = 600;
        let original = plan(&p, 540, false)?.0;
        p.split(1000)?;
        p.split(3000)?;
        p.split(7000)?;
        assert_eq!(plan(&p, 540, false)?.0, original);
        assert_eq!(p.clips.len(), 4);
        let mut short = p.clips[1].clone();
        short.out_ms = short.in_ms + 1;
        short.speed = 1.5;
        let mut next = short.clone();
        next.in_ms += 1;
        next.out_ms += 1;
        // Two separately rounded 1 ms pieces cannot become a single 1 ms run.
        assert!(!seamless(&short, &next));
        let original_clip = p.clips[1].clone();
        for kind in 0..6 {
            let mut c = original_clip.clone();
            match kind {
                0 => c.grade.exposure = 0.1,
                1 => c.fade_in_ms = 200,
                2 => c.volume = 0.75,
                3 => c.fill = true,
                4 => c.speed = 1.1,
                _ => c.in_ms += 1,
            }
            p.clips[1] = c;
            let changed = plan(&p, 540, false)?.0;
            assert_ne!(changed, original);
            assert!(changed["clips"].as_array().unwrap().len() >= 2);
        }
        Ok(())
    }
}
