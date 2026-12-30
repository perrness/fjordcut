use crate::{clipboard::Bundle, language::tr};
use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::Deserialize;
use std::sync::Arc;

use crate::{
    color::Look,
    grading::{Curve, Palette, Wheel},
    model::*,
};

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Edit {
    /// Append a video. in_ms/out_ms are source-relative, out is exclusive.
    Append {
        media: Id,
        in_ms: Option<Ms>,
        out_ms: Option<Ms>,
    },
    /// Split at timeline time. Default video, or supply an item ID for any track.
    Split { at_ms: Ms, id: Option<Id> },
    /// Ripple trim the current main clip at timeline time. true keeps from here (Q), false keeps before here (W).
    TrimAt { at_ms: Ms, trim_start: bool },
    /// Add or update a marker note at this exact time. Read via track=markers.
    Marker { at_ms: Ms, label: String },
    /// Ask the editor a question. item_id for a clip, at_ms for a frame, at_ms + end_ms for a main-track range. Optional normalized pin [x,y].
    Comment {
        item_id: Option<Id>,
        at_ms: Option<Ms>,
        end_ms: Option<Ms>,
        pin: Option<[f32; 2]>,
        text: String,
    },
    /// Answer a feedback ID in the app. Include the edits in this same batch.
    Reply { id: Id, text: String },
    /// Close a feedback thread or reopen with done=false.
    Resolve { id: Id, done: Option<bool> },
    /// Change the source range of a clip or sound, retaining its timeline start.
    Trim {
        id: Id,
        in_ms: Option<Ms>,
        out_ms: Option<Ms>,
    },
    /// Move a video to its final zero-based index.
    Reorder { id: Id, index: usize },
    /// Move a sound, overlay or marker to an absolute time.
    Move { id: Id, at_ms: Ms },
    /// Remove one timeline item without deleting its source.
    Remove { id: Id },
    /// Copy timeline items in sequence order to this session's clipboard.
    Copy { ids: Vec<Id> },
    /// Copy and remove. Undo restores the items.
    Cut { ids: Vec<Id> },
    /// Insert copied items, splitting main video if needed. layer_id targets the first copied layer if visible. Hidden copies stay hidden.
    Paste { at_ms: Ms, layer_id: Option<Id> },
    /// Duplicate after the selection. Keeps the clipboard.
    Duplicate { ids: Vec<Id> },
    /// Apply only the first copied clip's grade and LUT to target videos.
    PasteGrade { ids: Vec<Id> },
    /// Mark an imported audio file as music (true) or sound (false).
    Classify { media: Id, music: bool },
    /// Apply a music placement from audition. A replacement keeps the start and fades.
    Soundtrack { song: crate::music::Song },
    /// Fill the movie from at_ms (default zero), or set duration_ms for a planned cut.
    /// Ordered songs, last trimmed to fit. Fails on overlaps or insufficient music.
    /// For analyze_music use groups["i"] or [created_ids_by_edit[i]] for just one song.
    MusicSequence {
        media_ids: Vec<Id>,
        at_ms: Option<Ms>,
        duration_ms: Option<Ms>,
        volume: Option<f64>,
        fade_ms: Option<Ms>,
    },
    /// Add music or sound from a file. Volume is 0..1.
    AddSound {
        media: Id,
        at_ms: Ms,
        in_ms: Option<Ms>,
        out_ms: Option<Ms>,
        volume: Option<f64>,
        fade_in_ms: Option<Ms>,
        fade_out_ms: Option<Ms>,
    },
    /// Set volume 0..1 on video or sound. For videos, fades affect both picture and audio.
    Mix {
        id: Id,
        volume: Option<f64>,
        fade_in_ms: Option<Ms>,
        fade_out_ms: Option<Ms>,
    },
    /// Add an empty top layer. Layer IDs are separate from timeline item IDs.
    AddLayer { name: Option<String> },
    /// One change per operation. Read layer_id from get_project(track=layers).
    SetLayer {
        layer_id: Id,
        name: Option<String>,
        locked: Option<bool>,
        hidden: Option<bool>,
    },
    /// Move a whole layer to its final zero-based index, back to front.
    MoveLayer { layer_id: Id, index: usize },
    /// Delete a layer and all of its items, retaining the original media.
    RemoveLayer { layer_id: Id },
    /// Move an existing overlay to a different layer without changing its timing.
    MoveToLayer { id: Id, layer_id: Id },
    /// Supply video (muted by default), image, GIF or text. Optional layer_id targets a row. Centre x/y in 0..1, width relative to canvas. offset_ms is source start for video/GIF.
    AddOverlay {
        layer_id: Option<Id>,
        media: Option<Id>,
        text: Option<String>,
        at_ms: Ms,
        duration_ms: Ms,
        offset_ms: Option<Ms>,
        volume: Option<f64>,
        style: Option<TitleStyle>,
        x: Option<f64>,
        y: Option<f64>,
        width: Option<f64>,
        opacity: Option<f64>,
        fade_in_ms: Option<Ms>,
        fade_out_ms: Option<Ms>,
    },
    /// Update any overlay. Higher layer indices draw in front.
    Overlay {
        id: Id,
        text: Option<String>,
        duration_ms: Option<Ms>,
        offset_ms: Option<Ms>,
        volume: Option<f64>,
        style: Option<TitleStyle>,
        x: Option<f64>,
        y: Option<f64>,
        width: Option<f64>,
        opacity: Option<f64>,
        layer: Option<usize>,
        fade_in_ms: Option<Ms>,
        fade_out_ms: Option<Ms>,
    },
    /// Set clip speed 0.25..4, zoom 1..6, pan -1..1, and crop-to-fill.
    Transform {
        id: Id,
        speed: Option<f64>,
        fill: Option<bool>,
        zoom: Option<f64>,
        pan_x: Option<f64>,
        pan_y: Option<f64>,
        /// Return to fixed pan. While tracking, pan is an offset. Fit and a static subject also remove the track.
        stop_tracking: Option<bool>,
        /// Centre [x,y] from the original frame (0..1 from top left). Implies fill. Omit pan_x and pan_y.
        subject: Option<[f64; 2]>,
    },
    /// Store a complete editable grade, including a camera LUT, in this project.
    SavePreset { id: Id, name: String },
    /// Delete a named preset without changing shots that use it.
    DeletePreset { name: String },
    /// id=0 applies to main clips and unlocked video layers. A look resets sliders but preserves the camera LUT. lut=0 clears it.
    /// Exposure -3..3, contrast 0..2.5, saturation 0..3, vignette and lut_mix 0..1, other sliders -1..1.
    Grade {
        id: Id,
        /// Inclusive end clip ID in timeline order (id > 0).
        through: Option<Id>,
        /// Restrict the chosen range to this source.
        media: Option<Id>,
        /// Choose one starting point. A preset or copy also includes the camera LUT.
        preset: Option<String>,
        copy_from: Option<Id>,
        look: Option<Look>,
        /// Apply a split-tone palette via the wheels. Explicit wheels override it.
        palette: Option<Box<Palette>>,
        lift: Option<Wheel>,
        gamma: Option<Wheel>,
        gain: Option<Wheel>,
        offset: Option<Wheel>,
        master_curve: Option<Box<Curve>>,
        red_curve: Option<Box<Curve>>,
        green_curve: Option<Box<Curve>>,
        blue_curve: Option<Box<Curve>>,
        lut: Option<Id>,
        lut_mix: Option<f32>,
        exposure: Option<f32>,
        contrast: Option<f32>,
        saturation: Option<f32>,
        warmth: Option<f32>,
        tint: Option<f32>,
        shadows: Option<f32>,
        highlights: Option<f32>,
        vignette: Option<f32>,
    },
    /// Set project format. fps_milli is one of 23976, 24000, 25000, 29970, 30000, 50000, 59940, 60000.
    Format {
        aspect: Option<Aspect>,
        /// Convert an existing cut to 9:16 with fill or fit. Omit aspect. Preserves existing portrait framing.
        mobile: Option<MobileFraming>,
        fps_milli: Option<u32>,
        name: Option<String>,
    },
}

macro_rules! assign {
    ($obj:ident, $($field:ident),+) => {
        $(if let Some(value) = $field { $obj.$field = value; })+
    };
}

impl Edit {
    pub(super) fn apply(
        self,
        p: &mut Project,
        clipboard: &mut Option<Arc<Bundle>>,
    ) -> Result<Vec<Id>> {
        let created = self.assign(p, clipboard, false)?;
        // Ordinary MCP operations can depend on previous timeline
        // calculations. Never expose an invalid speed or source range.
        p.validate()?;
        Ok(created)
    }

    /// Only independent field assignments may run before final validation.
    /// None reads clip durations or changes the structure of the timeline.
    pub(super) fn apply_review_field(self, p: &mut Project, relative: bool) -> Result<()> {
        ensure!(
            matches!(self, Self::Grade { .. })
                || (!relative
                    && matches!(
                        self,
                        Self::Trim { .. }
                            | Self::Mix { .. }
                            | Self::Transform { subject: None, .. }
                            | Self::Overlay { layer: None, .. }
                    )),
            "Unsupported review field"
        );
        self.assign(p, &mut None, relative)?;
        Ok(())
    }

    fn assign(
        self,
        p: &mut Project,
        clipboard: &mut Option<Arc<Bundle>>,
        relative: bool,
    ) -> Result<Vec<Id>> {
        if let Self::Move { id, .. }
        | Self::Mix { id, .. }
        | Self::Overlay { id, .. }
        | Self::Grade { id, .. } = &self
        {
            p.check_unlocked(*id)?;
        }
        let mut created = None;
        match self {
            Self::Append {
                media,
                in_ms,
                out_ms,
            } => created = Some(p.append(media, in_ms.unwrap_or(0), out_ms)?),
            Self::Split { at_ms, id } => {
                created = Some(match id {
                    Some(id) => p.split_item(id, at_ms)?,
                    None => p.split(at_ms)?,
                })
            }
            Self::TrimAt { at_ms, trim_start } => {
                p.trim_video_at(at_ms, trim_start)?;
            }
            Self::Marker { at_ms, label } => created = Some(p.set_marker(at_ms, &label)?),
            Self::Comment {
                item_id,
                at_ms,
                end_ms,
                pin,
                text,
            } => {
                let mut target = crate::feedback::Target::capture(p, item_id, at_ms, end_ms)?;
                target.pin = pin;
                let id = p.comment(target, &text)?;
                let note = p.note_mut(id)?;
                note.status = crate::feedback::Status::Answered;
                note.messages[0].agent = true;
                created = Some(id);
            }
            Self::Reply { id, text } => p.reply(id, &text, true)?,
            Self::Resolve { id, done } => {
                p.note_mut(id)?.status = if done.unwrap_or(true) {
                    crate::feedback::Status::Done
                } else {
                    crate::feedback::Status::Open
                }
            }
            Self::Trim { id, in_ms, out_ms } => {
                if let Some(c) = p.clips.iter_mut().find(|c| c.id == id) {
                    assign!(c, in_ms, out_ms);
                } else {
                    let a = p
                        .sounds
                        .iter_mut()
                        .find(|a| a.id == id)
                        .context(tr("Ukjent klipp eller lyd", "Unknown video or audio clip"))?;
                    assign!(a, in_ms, out_ms);
                }
            }
            Self::Reorder { id, index } => p.reorder(id, index)?,
            Self::Move { id, at_ms } => {
                if p.markers.iter().any(|m| m.id == id) {
                    p.move_marker(id, at_ms)?;
                } else if let Some(a) = p.sounds.iter_mut().find(|a| a.id == id) {
                    a.at_ms = at_ms;
                } else {
                    p.overlays
                        .iter_mut()
                        .find(|o| o.id == id)
                        .context(tr("Ukjent lyd eller grafikk", "Unknown sound or graphic"))?
                        .at_ms = at_ms;
                }
            }
            Self::Remove { id } => p.remove(id)?,
            Self::Copy { ids } => *clipboard = Some(Arc::new(Bundle::capture(p, &ids)?)),
            Self::Cut { ids } => {
                *clipboard = Some(Arc::new(Bundle::capture(p, &ids)?));
                p.remove_items(&ids)?;
            }
            Self::Paste { at_ms, layer_id } => {
                return clipboard
                    .as_ref()
                    .context("Copy or cut first")?
                    .paste_to(p, at_ms, layer_id);
            }
            Self::Duplicate { ids } => return Bundle::capture(p, &ids)?.duplicate(p),
            Self::PasteGrade { ids } => clipboard
                .as_ref()
                .context("Copy a video first")?
                .paste_grade(p, &ids)?,
            Self::Classify { media, music } => p.classify(media, music)?,
            Self::Soundtrack { song } => created = Some(song.apply(p)?),
            Self::MusicSequence {
                media_ids,
                at_ms,
                duration_ms,
                volume,
                fade_ms,
            } => {
                return p.music_sequence(
                    &media_ids,
                    at_ms.unwrap_or(0),
                    duration_ms,
                    volume.unwrap_or(0.25),
                    fade_ms.unwrap_or(400),
                );
            }
            Self::AddSound {
                media,
                at_ms,
                in_ms,
                out_ms,
                volume,
                fade_in_ms,
                fade_out_ms,
            } => {
                created = Some(p.add_sound(media, at_ms, in_ms.unwrap_or(0), out_ms)?);
                let a = p.sounds.last_mut().unwrap();
                assign!(a, volume, fade_in_ms, fade_out_ms);
            }
            Self::Mix {
                id,
                volume,
                fade_in_ms,
                fade_out_ms,
            } => {
                if let Some(c) = p.clips.iter_mut().find(|c| c.id == id) {
                    assign!(c, volume, fade_in_ms, fade_out_ms);
                } else if let Some(o) = p
                    .overlays
                    .iter_mut()
                    .find(|o| o.id == id && o.grade.is_some())
                {
                    assign!(o, volume, fade_in_ms, fade_out_ms);
                } else {
                    let a = p
                        .sounds
                        .iter_mut()
                        .find(|a| a.id == id)
                        .context(tr("Ukjent klipp eller lyd", "Unknown video or audio clip"))?;
                    assign!(a, volume, fade_in_ms, fade_out_ms);
                }
            }
            Self::AddLayer { name } => {
                let layer_id = p.add_layer();
                if let Some(name) = name {
                    p.rename_layer(layer_id, &name)?;
                }
                created = Some(layer_id);
            }
            Self::SetLayer {
                layer_id,
                name,
                locked,
                hidden,
            } => match (name, locked, hidden) {
                (Some(name), None, None) => p.rename_layer(layer_id, &name)?,
                (None, Some(locked), None) => p.lock_layer(layer_id, locked)?,
                (None, None, Some(hidden)) => p.hide_layer(layer_id, hidden)?,
                _ => bail!("Set one of name, locked or hidden"),
            },
            Self::MoveLayer { layer_id, index } => p.move_layer(layer_id, index)?,
            Self::RemoveLayer { layer_id } => p.remove_layer(layer_id)?,
            Self::MoveToLayer { id, layer_id } => p.move_to_layer(id, layer_id)?,
            Self::AddOverlay {
                layer_id,
                media,
                text,
                at_ms,
                duration_ms,
                offset_ms,
                volume,
                style,
                x,
                y,
                width,
                opacity,
                fade_in_ms,
                fade_out_ms,
            } => {
                let id = if let Some(layer_id) = layer_id {
                    p.add_overlay_to(layer_id, media, text, at_ms, duration_ms)?
                } else {
                    p.add_overlay(media, text, at_ms, duration_ms)
                };
                created = Some(id);
                let o = p.overlays.iter_mut().find(|o| o.id == id).unwrap();
                assign!(
                    o,
                    offset_ms,
                    volume,
                    style,
                    x,
                    y,
                    width,
                    opacity,
                    fade_in_ms,
                    fade_out_ms
                );
            }
            Self::Overlay {
                id,
                text,
                duration_ms,
                offset_ms,
                volume,
                style,
                x,
                y,
                width,
                opacity,
                layer,
                fade_in_ms,
                fade_out_ms,
            } => {
                let index = p
                    .overlays
                    .iter()
                    .position(|o| o.id == id)
                    .context(tr("Ukjent overlegg", "Unknown overlay"))?;
                let o = &mut p.overlays[index];
                if let Some(t) = text {
                    o.text = Some(t);
                }
                assign!(
                    o,
                    duration_ms,
                    offset_ms,
                    volume,
                    style,
                    x,
                    y,
                    width,
                    opacity,
                    fade_in_ms,
                    fade_out_ms
                );
                if let Some(to) = layer {
                    p.reorder_overlay(id, to)?;
                }
            }
            Self::Transform {
                id,
                speed,
                fill,
                zoom,
                pan_x,
                pan_y,
                stop_tracking,
                subject,
            } => {
                let c = p
                    .clips
                    .iter_mut()
                    .find(|c| c.id == id)
                    .context(tr("Ukjent klipp", "Unknown clip"))?;
                assign!(c, speed, zoom, pan_x, pan_y);
                if let Some(fill) = fill {
                    c.set_fill(fill);
                }
                if stop_tracking == Some(true) {
                    c.tracking.clear();
                }
                if let Some(point) = subject {
                    ensure!(
                        fill != Some(false) && pan_x.is_none() && pan_y.is_none(),
                        "Use subject without pan_x, pan_y or fill=false"
                    );
                    let source = p
                        .media
                        .iter()
                        .find(|m| m.id == c.media)
                        .context("Missing video")?;
                    c.center_subject(source, p.aspect, point)?;
                }
            }
            Self::SavePreset { id, name } => {
                let grade = *p.grade(id).context("Unknown clip or video layer")?;
                p.save_preset(&name, grade)?;
            }
            Self::DeletePreset { name } => {
                p.presets.remove(&name).context("Unknown preset")?;
            }
            Self::Grade {
                id,
                through,
                media,
                preset,
                copy_from,
                palette,
                lift,
                gamma,
                gain,
                offset,
                master_curve,
                red_curve,
                green_curve,
                blue_curve,
                look,
                lut,
                lut_mix,
                exposure,
                contrast,
                saturation,
                warmth,
                tint,
                shadows,
                highlights,
                vignette,
            } => {
                ensure!(
                    [look.is_some(), preset.is_some(), copy_from.is_some()]
                        .into_iter()
                        .filter(|v| *v)
                        .count()
                        <= 1,
                    "Choose at most one of look, preset or copy_from"
                );
                let source = if let Some(name) = preset {
                    Some(*p.presets.get(&name).context("Unknown preset")?)
                } else if let Some(from) = copy_from {
                    Some(
                        *p.grade(from)
                            .context("Unknown source clip or video layer")?,
                    )
                } else {
                    None
                };
                let mut matches = 0;
                let index = |clip_id| {
                    p.clips
                        .iter()
                        .position(|c| c.id == clip_id)
                        .context("Unknown clip ID")
                };
                let is_layer = p.overlays.iter().any(|o| o.id == id && o.grade.is_some());
                let range = if is_layer {
                    ensure!(
                        through.is_none(),
                        "through requires a range on the main track"
                    );
                    0..0
                } else if id == 0 {
                    ensure!(through.is_none(), "through needs a starting clip ID");
                    0..p.clips.len()
                } else {
                    let start = index(id)?;
                    let last = index(through.unwrap_or(id))?;
                    ensure!(start <= last, "End clip precedes start");
                    start..last + 1
                };
                let locked = p.locked_layers();
                let layers = p
                    .overlays
                    .iter_mut()
                    .filter(|o| !locked.contains(&o.layer_id))
                    .filter(|o| (id == 0 || o.id == id) && media.is_none_or(|m| Some(m) == o.media))
                    .filter_map(|o| o.grade.as_mut());
                for g in p.clips[range]
                    .iter_mut()
                    .filter(|c| media.is_none_or(|m| m == c.media))
                    .map(|c| &mut c.grade)
                    .chain(layers)
                {
                    if let Some(start) = source {
                        *g = start;
                    }
                    if let Some(l) = look {
                        g.set_look(l);
                    }
                    if let Some(palette) = &palette {
                        palette.apply(&mut g.wheels)?;
                    }
                    let wheels = &mut g.wheels;
                    assign!(wheels, lift, gamma, gain, offset);
                    if let Some(v) = &master_curve {
                        g.curves.master = **v;
                    }
                    if let Some(v) = &red_curve {
                        g.curves.red = **v;
                    }
                    if let Some(v) = &green_curve {
                        g.curves.green = **v;
                    }
                    if let Some(v) = &blue_curve {
                        g.curves.blue = **v;
                    }
                    if let Some(media) = lut {
                        g.lut = (media != 0).then_some(media);
                    }
                    if relative {
                        // Adjust every selected shot from its own grade.
                        macro_rules! nudge {
                            ($field:ident, $lo:expr, $hi:expr) => {
                                if let Some(delta) = $field {
                                    ensure!(
                                        delta.abs() <= $hi - $lo,
                                        tr(
                                            "Fargejusteringen er for stor",
                                            "Color adjustment out of range"
                                        )
                                    );
                                    g.$field = (g.$field + delta).clamp($lo, $hi);
                                }
                            };
                        }
                        nudge!(exposure, -3., 3.);
                        nudge!(contrast, 0., 2.5);
                        nudge!(saturation, 0., 3.);
                        nudge!(warmth, -1., 1.);
                        nudge!(tint, -1., 1.);
                        nudge!(shadows, -1., 1.);
                        nudge!(highlights, -1., 1.);
                        nudge!(vignette, 0., 1.);
                    } else {
                        assign!(
                            g, lut_mix, exposure, contrast, saturation, warmth, tint, shadows,
                            highlights, vignette
                        );
                    }
                    matches += 1;
                }
                if matches == 0 {
                    bail!(tr("Ingen videoklipp valgt", "No video clips selected"));
                }
            }
            Self::Format {
                aspect,
                mobile,
                fps_milli,
                name,
            } => {
                if let Some(framing) = mobile {
                    ensure!(aspect.is_none(), "Choose either mobile or aspect");
                    p.set_mobile(framing);
                }
                assign!(p, aspect, fps_milli, name);
            }
        }
        Ok(created.into_iter().collect())
    }
}
