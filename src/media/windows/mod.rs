//! Windows uses the same validated edit plan, combined LUTs and audio
//! envelopes as the Apple compositor. Playback, MCP and export share these
//! readers. FFmpeg and FFprobe are separate, replaceable programs.
mod audio;
mod decoder;
mod export;
mod title;
mod video;

use super::{Progress, SpeechMix, formats, plan, tr};
use crate::model::*;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufWriter, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
};
use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};

pub(crate) use audio::{Mixer, read_audio};
pub use decoder::thumbnail;
pub(crate) use decoder::{Sampler, tracking_frames};
pub(super) use decoder::{audio_profile, probe as native_probe};
pub(super) use export::{publish, render};
pub(crate) use video::Pictures;

pub(crate) struct Activity(u32);
impl Activity {
    pub(crate) fn analysis() -> Self {
        Self(0)
    }

    pub(super) fn render() -> Self {
        // Request idle sleep prevention only on this export worker.
        Self(unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) })
    }
}
impl Drop for Activity {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { SetThreadExecutionState(self.0 | ES_CONTINUOUS) };
        }
    }
}

#[derive(Deserialize)]
struct Shot {
    #[serde(flatten)]
    clip: Clip,
    #[serde(default)]
    motion: Vec<[f64; 3]>,
    at_ms: Ms,
    duration_ms: Ms,
    cube: Option<usize>,
    #[serde(skip)]
    start_us: Ms,
    #[serde(skip)]
    run_start_us: Ms,
    #[serde(skip)]
    run_source_us: Ms,
}

#[derive(Deserialize)]
struct Layer {
    #[serde(flatten)]
    item: Overlay,
    cube: Option<usize>,
    #[serde(skip)]
    origin_us: Ms,
}

#[derive(Deserialize)]
struct Timeline {
    width: u32,
    height: u32,
    fps_num: Ms,
    fps_den: Ms,
    duration_ms: Ms,
    clips: Vec<Shot>,
    overlays: Vec<Layer>,
    audio: Vec<audio::Track>,
    #[serde(skip)]
    end_us: Ms,
    #[serde(skip)]
    // Pairs of (edit label, picture label) only where they differ.
    cuts: Vec<(Ms, Ms)>,
}

impl Timeline {
    fn frame_us(&self, index: Ms) -> Ms {
        (index * 1_000_000 * self.fps_den + self.fps_num / 2) / self.fps_num
    }

    // Recover an exact output frame from its millisecond label. A mark
    // between two frames is an intentional sub-frame edit and stays there.
    fn mark(&self, ms: Ms) -> Ms {
        let unit = 1000 * self.fps_den;
        let nearest = self.frame_us((ms * self.fps_num + unit / 2) / unit);
        if (nearest + 500) / 1000 == ms {
            nearest
        } else {
            ms * 1000
        }
    }

    // Keep a playhead on the same side of each cut in both directions,
    // including immediately before a rounded fractional frame boundary.
    fn map_time(&self, ms: Ms, to_picture: bool) -> Ms {
        let pair = |&(edit, picture): &(Ms, Ms)| {
            if to_picture {
                (edit, picture)
            } else {
                (picture, edit)
            }
        };
        let n = self.cuts.partition_point(|cut| pair(cut).0 < ms);
        if let Some((from, to)) = self.cuts.get(n).map(pair) {
            if ms == from {
                return to;
            }
            if ms >= to {
                return to - 1;
            }
        }
        if n > 0 {
            ms.max(pair(&self.cuts[n - 1]).1)
        } else {
            ms
        }
    }

    fn align(&mut self, sources: &HashMap<Id, Media>) {
        let unit = 1_000_000 * self.fps_den;
        let frame = |us: Ms| (us * self.fps_num + unit / 2) / unit;
        let mut first = 0;
        let mut cursor = 0;
        while first < self.clips.len() {
            let mut last = first;
            while last + 1 < self.clips.len()
                && self.clips[last].clip.continues(&self.clips[last + 1].clip)
            {
                last += 1;
            }
            let clip = &self.clips[first].clip;
            let stop = self.clips[last].at_ms + self.clips[last].duration_ms;
            let mut end = self.mark(stop);
            let mut source = clip.source_range_us().start;
            let from = self.mark(clip.in_ms);
            let to = self.mark(self.clips[last].clip.out_ms);
            // Preserve a sequence of whole-frame edits at fractional rates.
            // Rounding each clip independently can add a spurious last frame.
            let rate = self.fps_num as f64 / self.fps_den as f64;
            if clip.speed == 1.
                && (sources[&clip.media].fps - rate).abs() < 0.002
                && self.frame_us(frame(from)) == from
                && self.frame_us(frame(to)) == to
                && self.frame_us(frame(cursor)) == cursor
            {
                let natural = self.frame_us(frame(cursor) + frame(to) - frame(from));
                let next_end = self
                    .clips
                    .get(last + 1)
                    .map(|s| self.mark(s.at_ms + s.duration_ms));
                if (natural - stop * 1000).abs() * 2 * self.fps_num < unit
                    && natural > self.mark(self.clips[last].at_ms)
                    && next_end.is_none_or(|next| natural < next)
                {
                    end = natural;
                    source = from;
                }
            }
            let start = cursor;
            for i in first..=last {
                let shot = &mut self.clips[i];
                shot.start_us = cursor;
                shot.run_start_us = start;
                shot.run_source_us = source;
                let boundary = shot.at_ms + shot.duration_ms;
                cursor = if i == last { end } else { self.mark(boundary) };
                let picture = (cursor + 500) / 1000;
                if picture != boundary {
                    self.cuts.push((boundary, picture));
                }
            }
            first = last + 1;
        }
        self.end_us = cursor;
        // Playback never infers a layer's source position from a neighbour.
        // Removing, moving or hiding one layer must not retime another.
        for i in 0..self.overlays.len() {
            let item = &self.overlays[i].item;
            if item.grade.is_some()
                && let Some(id) = item.media
            {
                self.overlays[i].origin_us = self.layer_origin(item, &sources[&id]);
            }
        }
    }

    fn layer_time(&self, at: Ms) -> Ms {
        self.mark(self.map_time(at, true))
    }

    fn layer_origin(&self, item: &Overlay, source: &Media) -> Ms {
        let rate = self.fps_num as f64 / self.fps_den as f64;
        let offset = if let Some(mark) = item.layer_start.filter(|m| {
            m.input_ms == item.offset_ms && (0..source.duration_ms * 1000).contains(&m.source_us)
        }) {
            mark.source_us
        } else if (source.fps - rate).abs() < 0.002 {
            self.mark(item.offset_ms)
        } else {
            item.offset_ms * 1000
        };
        self.layer_time(item.at_ms) - offset
    }

    // Ignore paths and grades so edits need no media files or LUTs.
    fn for_edit(p: &Project) -> Option<Self> {
        // A hidden item can still be trimmed. Include it when computing the
        // source clock, while playback and export use only visible layers.
        let mut all;
        let p = if p.layers.iter().any(|l| l.hidden) {
            all = p.clone();
            for layer in &mut all.layers {
                layer.hidden = false;
            }
            &all
        } else {
            p
        };
        let (data, _) = super::plan_with(p, 180, true, |_| Ok(PathBuf::new())).ok()?;
        let mut edit: Self = serde_json::from_value(data).ok()?;
        let sources = p.media.iter().map(|m| (m.id, m.clone())).collect();
        edit.align(&sources);
        Some(edit)
    }
}

/// When positioning a group, resolve contiguous source pieces on the new
/// picture clock once. Preserve their inputs independently from then on.
pub(crate) fn place_layers(p: &mut Project, selected: impl Fn(Id, Id) -> bool) {
    let mut order: Vec<_> = p
        .overlays
        .iter()
        .enumerate()
        .filter_map(|(i, o)| {
            let id = o.media?;
            (o.grade.is_some() && selected(o.id, id)).then_some((o.at_ms, i, id))
        })
        .collect();
    if order.len() < 2 {
        return;
    }
    let Some(edit) = Timeline::for_edit(p) else {
        return;
    };
    order.sort_unstable();
    let mut ends = HashMap::<_, Ms>::new();
    for (at, i, id) in order {
        let item = &p.overlays[i];
        let key = (id, at, item.offset_ms);
        let origin = if let Some(&origin) = ends.get(&key) {
            p.overlays[i].layer_start = Some(LayerStart {
                input_ms: item.offset_ms,
                source_us: (edit.layer_time(at) - origin).max(0),
            });
            origin
        } else {
            let Ok(media) = p.media(id) else { continue };
            edit.layer_origin(item, media)
        };
        let item = &p.overlays[i];
        ends.insert(
            (id, at + item.duration_ms, item.offset_ms + item.duration_ms),
            origin,
        );
    }
}

/// One immutable picture clock per split or drag.
pub(crate) struct LayerTrim {
    edit: Timeline,
    index: usize,
}

impl LayerTrim {
    pub(crate) fn capture(p: &Project, id: Id) -> Option<Self> {
        p.overlays
            .iter()
            .find(|o| o.id == id && o.grade.is_some())?;
        let edit = Timeline::for_edit(p)?;
        let index = edit.overlays.iter().position(|l| l.item.id == id)?;
        Some(Self { edit, index })
    }

    pub(crate) fn input_at(&self, at: Ms) -> Option<LayerStart> {
        let layer = &self.edit.overlays[self.index];
        let item = &layer.item;
        if at == item.at_ms {
            return item.layer_start;
        }
        let input_ms = item.offset_ms + at - item.at_ms;
        let picture = self.edit.layer_time(at);
        (input_ms > 0).then_some(LayerStart {
            input_ms,
            source_us: (picture - layer.origin_us).max(0),
        })
    }
}

struct Assets {
    edit: Timeline,
    sources: HashMap<Id, Media>,
    folder: tempfile::TempDir,
}

#[derive(Clone)]
pub struct Scene(Arc<Assets>);

impl Scene {
    pub(crate) fn review_preview(p: &Project, progress: &Progress) -> Result<Self> {
        progress.check()?;
        Self::new(p, 360, false)
    }

    pub fn new(p: &Project, height: u32, bypass: bool) -> Result<Self> {
        ensure!(
            [180, 270, 360, 480, 540, 720, 1080, 1440, 2160].contains(&height),
            "Invalid resolution"
        );
        let (data, tables) = plan(p, height, bypass)?;
        let mut edit: Timeline = serde_json::from_value(data)?;
        let folder = tempfile::tempdir()?;
        // Only generated relative names enter filter expressions. Original
        // camera LUTs have already been parsed and validated by the editor.
        for (i, table) in tables.iter().enumerate() {
            let mut out = BufWriter::new(File::create_new(
                folder.path().join(format!("grade-{i}.cube")),
            )?);
            writeln!(out, "LUT_3D_SIZE {}", table.n)?;
            for [r, g, b, _] in &table.data {
                writeln!(out, "{r:.7} {g:.7} {b:.7}")?;
            }
            out.flush()?;
        }
        let sources = p.media.iter().map(|m| (m.id, m.clone())).collect();
        edit.align(&sources);
        Ok(Self(Arc::new(Assets {
            edit,
            sources,
            folder,
        })))
    }

    pub(crate) fn size(&self) -> [usize; 2] {
        [self.0.edit.width as usize, self.0.edit.height as usize]
    }

    pub(crate) fn duration(&self) -> Ms {
        self.0.edit.duration_ms
    }

    pub(crate) fn index(&self, at: Ms) -> Ms {
        let e = &self.0.edit;
        let at = e.map_time(at, true);
        // Invert a rounded label with a strict upper edge. A picture
        // at 500.5 ms has label 501, so 500 still belongs to its predecessor.
        ((at * e.fps_num + (e.fps_num - 1) / 2) / (1000 * e.fps_den))
            .min(self.count() - 1)
            .max(0)
    }

    pub(crate) fn time(&self, index: Ms) -> Ms {
        let e = &self.0.edit;
        let picture = (index * 1000 * e.fps_den + e.fps_num / 2) / e.fps_num;
        e.map_time(picture, false)
    }

    pub(crate) fn step_time(&self, fps: u32, head: Ms, frames: i32) -> Ms {
        let e = &self.0.edit;
        let end = e.map_time(e.duration_ms, true);
        let picture = step_frame(fps, end, e.map_time(head, true), frames);
        e.map_time(picture, false)
    }

    pub(crate) fn count(&self) -> Ms {
        let e = &self.0.edit;
        let unit = 1_000_000 * e.fps_den;
        ((e.end_us * e.fps_num - e.fps_num / 2 + unit - 1) / unit).max(1)
    }

    pub(crate) fn has_audio(&self) -> bool {
        !self.0.edit.audio.is_empty()
    }

    pub fn frame(&self, at: Ms) -> Result<String> {
        ensure!(
            (0..self.duration()).contains(&at),
            "The time is outside the movie"
        );
        let mut frames = Pictures::new(self, self.index(at), false);
        let [w, h] = self.size();
        jpeg(frames.display(Some(at), false)?.0, w as u32, h as u32)
    }

    pub(crate) fn listen(p: &Project, start: Ms, length: Ms) -> Result<Vec<u8>> {
        ensure!(
            (0..p.duration()).contains(&start)
                && (1..=5000).contains(&length)
                && length <= p.duration() - start,
            "Choose 1–5000 ms within the timeline"
        );
        let scene = Self::new(p, 180, true)?;
        let mut mixer = Mixer::new(&scene, start);
        let mut result = Vec::with_capacity(length as usize * 192);
        mixer.write(&mut result, length, &Progress::default(), 0)?;
        Ok(result)
    }
}

fn jpeg(rgb: &[u8], w: u32, h: u32) -> Result<String> {
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 88).encode(
        rgb,
        w,
        h,
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(STANDARD.encode(bytes))
}

fn fade(local: f64, duration: Ms, fade_in: Ms, fade_out: Ms) -> f64 {
    let start = if fade_in > 0 {
        local / fade_in as f64
    } else {
        1.
    };
    let end = if fade_out > 0 {
        (duration as f64 - local) / fade_out as f64
    } else {
        1.
    };
    start.min(end).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recording(fps: f64, duration_ms: Ms) -> Media {
        Media {
            id: 0,
            path: std::env::temp_dir().join("source.mov"),
            kind: Kind::Video,
            duration_ms,
            width: 1920,
            height: 1080,
            fps,
            has_audio: true,
            music: false,
            freetouse: None,
            prepared: false,
            sample: None,
        }
    }

    #[test]
    fn isolated_layer_keeps_its_clock_across_many_rounded_cuts() -> Result<()> {
        for (fps, length) in [(59940, 334), (30000, 667)] {
            let (num, den) = frame_rate(fps);
            for shots in [2, 7, 20, 24] {
                let mut p = Project::new("Layer clock");
                p.fps_milli = fps;
                let id = p.import(recording(f64::from(num) / f64::from(den), length));
                for _ in 0..=shots {
                    p.append(id, 0, None)?;
                }
                let start = shots * length;
                let layer = p.add_overlay(Some(id), None, start, 170);
                let original = Scene::new(&p, 480, false)?;
                let origin = original.0.edit.overlays[0].origin_us;
                assert_eq!(origin, original.0.edit.frame_us(20 * shots));
                let next = original.time(20 * shots + 1);
                p.split_item(layer, next)?;
                p.remove(layer)?;
                let reopened = serde_json::from_slice::<Project>(&serde_json::to_vec(&p)?)?;
                let edited = Scene::new(&reopened, 480, false)?;
                assert_eq!(
                    edited.0.edit.overlays[0].origin_us, origin,
                    "fps {fps}, shots {shots}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn layer_cut_just_before_a_rounded_shot_uses_the_viewers_clock() -> Result<()> {
        let mut p = Project::new("Near boundary");
        p.fps_milli = 30000;
        let id = p.import(recording(30., 667));
        for _ in 0..8 {
            p.append(id, 0, None)?;
        }
        let layer = p.add_overlay(Some(id), None, 4668, 170);
        let original = Scene::new(&p, 480, false)?;
        let origin = original.0.edit.overlays[0].origin_us;
        assert_eq!(origin, 4666000);
        let row = p.overlays[0].layer_id;
        for hidden in [false, true] {
            let mut cut = p.clone();
            cut.hide_layer(row, hidden)?;
            cut.split_item(layer, 4700)?;
            cut.remove(layer)?;
            if hidden {
                assert!(Scene::new(&cut, 480, false)?.0.edit.overlays.is_empty());
                cut.hide_layer(row, false)?;
            }
            let edited = Scene::new(&cut, 480, false)?;
            assert_eq!(edited.0.edit.overlays[0].origin_us, origin);
        }
        Ok(())
    }

    #[test]
    fn trimmed_video_layer_can_move_and_split_again() -> Result<()> {
        let mut p = Project::new("Move trimmed layer");
        p.fps_milli = 30000;
        let id = p.import(recording(30., 667));
        p.append(id, 0, None)?;
        let layer = p.add_overlay(Some(id), None, 67, 400);
        let right = p.split_item(layer, 133)?;
        p.remove(layer)?;
        p.overlays[0].at_ms = 167;
        let moved = Scene::new(&p, 480, false)?;
        let origin = moved.0.edit.overlays[0].origin_us;
        assert_eq!(origin, 100001);
        p.split_item(right, 233)?;
        p.remove(right)?;
        let reopened = serde_json::from_slice::<Project>(&serde_json::to_vec(&p)?)?;
        let edited = Scene::new(&reopened, 480, false)?;
        assert_eq!(edited.0.edit.overlays[0].origin_us, origin);
        Ok(())
    }

    #[test]
    fn pasted_layer_keeps_its_source_when_the_previous_piece_is_deleted() -> Result<()> {
        let mut p = Project::new("Paste split layer");
        p.fps_milli = 30000;
        let id = p.import(recording(30., 667));
        p.append(id, 0, None)?;
        let layer = p.add_overlay(Some(id), None, 100, 400);
        let right = p.split_item(layer, 167)?;
        let both = [layer, right];
        let bundle = crate::clipboard::Bundle::capture(&p, &both)?;
        p.remove_items(&both)?;
        let pasted = bundle.paste(&mut p, 67)?;
        let before = Scene::new(&p, 480, false)?;
        assert_eq!(before.0.edit.overlays[0].origin_us, 66667);
        assert_eq!(before.0.edit.overlays[1].origin_us, 66667);
        p.remove(pasted[0])?;
        let reopened = serde_json::from_slice::<Project>(&serde_json::to_vec(&p)?)?;
        let after = Scene::new(&reopened, 480, false)?;
        assert_eq!(after.0.edit.overlays[0].origin_us, 66667);
        Ok(())
    }

    #[test]
    fn half_millisecond_ties_belong_to_the_later_label() -> Result<()> {
        for (fps, next) in [(29970, 15), (59940, 30)] {
            let mut p = Project::new("Half millisecond");
            p.fps_milli = fps;
            let (num, den) = frame_rate(fps);
            let id = p.import(recording(f64::from(num) / f64::from(den), 1001));
            p.append(id, 0, None)?;
            let scene = Scene::new(&p, 480, false)?;
            assert_eq!(scene.time(next), 501);
            assert_eq!(scene.index(500), next - 1);
            assert_eq!(scene.index(501), next);
            assert_eq!(scene.step_time(fps, 500, 1), 501);
        }
        Ok(())
    }

    #[test]
    fn twenty_frame_shots_do_not_gain_an_extra_ntsc_frame() -> Result<()> {
        let mut p = Project::new("NTSC");
        p.fps_milli = 59940;
        let id = p.import(recording(60000. / 1001., 334));
        for _ in 0..3 {
            p.append(id, 0, None)?;
        }
        let scene = Scene::new(&p, 480, false)?;
        assert_eq!(scene.count(), 60);
        assert_eq!(scene.0.edit.clips[2].start_us, 667333);
        p.split(684)?;
        p.clips[2].grade.exposure = 0.25;
        let split = Scene::new(&p, 480, false)?;
        assert_eq!(split.count(), 60);
        assert_eq!(split.0.edit.clips[3].run_start_us, 667333);
        Ok(())
    }

    #[test]
    fn viewer_maps_edit_cuts_to_the_correct_picture_in_both_directions() -> Result<()> {
        for (fps, length, previous, following) in [(29970, 667, 1301, 1368), (59940, 334, 651, 684)]
        {
            let mut p = Project::new("Steps");
            p.fps_milli = fps;
            let (num, den) = frame_rate(fps);
            let id = p.import(recording(f64::from(num) / f64::from(den), length));
            for _ in 0..3 {
                p.append(id, 0, None)?;
            }
            let scene = Scene::new(&p, 480, false)?;
            let cut = 2 * length;
            assert_eq!(scene.index(cut), 40, "fps {fps} at cut");
            assert_eq!(scene.index(cut - 1), 39, "fps {fps} before cut");
            assert_eq!(scene.time(40), cut);
            assert_eq!(scene.time(39), previous);
            assert_eq!(scene.time(41), following);
            assert_eq!(scene.time(60), p.duration());
            assert_eq!(scene.step_time(fps, previous, 1), cut);
            assert_eq!(scene.step_time(fps, cut, -1), previous);
            assert_eq!(scene.step_time(fps, cut, 1), following);
            assert_eq!(scene.step_time(fps, following, -1), cut);
            for index in 0..scene.count() {
                assert_eq!(scene.index(scene.time(index)), index);
            }
        }
        Ok(())
    }

    #[test]
    fn cuts_preserve_camera_phase_at_fractional_speed() -> Result<()> {
        let mut p = Project::new("Shuttle");
        p.fps_milli = 30000;
        let id = p.import(recording(60., 2000));
        p.append(id, 0, None)?;
        p.clips[0].speed = 1.9;
        for at in [133, 233, 333, 367, 433] {
            p.split(at)?;
        }
        let scene = Scene::new(&p, 480, false)?;
        assert_eq!(scene.count(), 32);
        assert_eq!(scene.0.edit.audio.len(), 1);
        assert!(
            scene
                .0
                .edit
                .clips
                .iter()
                .all(|shot| shot.run_start_us == 0 && shot.run_source_us == 0)
        );
        Ok(())
    }
}
