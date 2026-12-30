use super::{Editor, Tab, style::*};
use crate::language::tr;
use crate::{
    color::{Grade, Look},
    library::Category,
    model::{Aspect, Clip, DAY, Kind, Media, Ms, Overlay, Sound, TitleStyle},
};
use eframe::egui::{self, *};
use egui_phosphor::regular as i;
use std::ops::RangeInclusive;

enum ClipAction {
    Trim(bool),
    Track,
}

pub(super) fn heading(ui: &mut Ui, label: &str) {
    let row = ui.allocate_space(vec2(ui.available_width(), 23.)).1;
    text(
        ui,
        row.left_center(),
        Align2::LEFT_CENTER,
        label,
        bold(13.5),
        MAIN,
    );
}

pub(super) fn sub_button(ui: &mut Ui, symbol: &str, title: &str) -> bool {
    let r = ui.allocate_space(vec2(ui.available_width(), 30.)).1;
    action(ui, r, symbol, title, Btn::Soft).clicked()
}

// A value is also directly editable: click the number, or drag it for fine control.
pub(super) fn slider<T: emath::Numeric>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    range: RangeInclusive<f64>,
    reset: f64,
) {
    let r = ui.allocate_space(vec2(ui.available_width(), 26.)).1;
    let col = if (value.to_f64() - reset).abs() > 1e-4 {
        ACCENT
    } else {
        SUB
    };
    text(
        ui,
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        body(13.),
        SOFT,
    );
    let rail = inside(r, 87., 2., r.width() - 147., 22.);
    #[cfg(feature = "ui-test")]
    if name == tr("Vannrett", "Horizontal") {
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("horizontal"), rail));
    }
    let hit = ui
        .interact(
            rail.expand2(vec2(4., 0.)),
            ui.id().with(("slider", name)),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .on_hover_text(tr("Dobbeltklikk for å nullstille", "Double-click to reset"));
    if hit.double_clicked() {
        *value = T::from_f64(reset);
    } else if (hit.dragged() || hit.clicked())
        && let Some(pt) = hit.interact_pointer_pos()
    {
        let t = ((pt.x - rail.left()) / rail.width()).clamp(0., 1.);
        let mapped = egui::lerp(range.clone(), t as f64);
        *value = T::from_f64((mapped * 100.).round() / 100.);
    }
    let x = |n: f64| {
        egui::lerp(
            rail.x_range(),
            ((n - range.start()) / (range.end() - range.start())).clamp(0., 1.) as f32,
        )
    };
    let a = x(reset);
    let b = x(value.to_f64());
    let y = r.center().y;
    ui.painter().rect_filled(
        at(rail.left(), y - 1.5, rail.width(), 3.),
        2,
        rgb(70, 74, 86),
    );
    if name == tr("Varme", "Warmth") || name == tr("Fargestikk", "Tint") {
        let colors = if name == tr("Varme", "Warmth") {
            [rgb(92, 156, 246), rgb(252, 193, 87)]
        } else {
            [rgb(101, 215, 161), rgb(230, 132, 208)]
        };
        for j in 0..24 {
            let t = j as f32 / 23.;
            let c = Color32::from(egui::lerp(Rgba::from(colors[0])..=Rgba::from(colors[1]), t));
            ui.painter().rect_filled(
                at(
                    rail.left() + j as f32 * rail.width() / 24.,
                    y - 1.5,
                    rail.width() / 24. + 0.5,
                    3.,
                ),
                0,
                c,
            );
        }
    } else {
        ui.painter()
            .rect_filled(at(a.min(b), y - 1.5, (b - a).abs(), 3.), 2, ACCENT);
    }
    ui.painter().circle_filled(
        pos2(b, y),
        if hit.hovered() || hit.dragged() {
            6.
        } else {
            4.5
        },
        MAIN,
    );
    let mut number = child(
        ui,
        ("number", name),
        inside(r, r.width() - 49., 0., 49., 26.),
    );
    number.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    number.visuals_mut().override_text_color = Some(col);
    number.spacing_mut().button_padding.x = 0.;
    number.add_sized(
        [49., 24.],
        DragValue::new(value)
            .fixed_decimals(2)
            .range(range)
            .speed(0.005),
    );
}

fn seconds(ui: &mut Ui, label: &str, value: &mut Ms, min: Ms, max: Ms) {
    let row = ui.allocate_space(vec2(ui.available_width(), 27.)).1;
    text(
        ui,
        row.left_center(),
        Align2::LEFT_CENTER,
        label,
        body(13.),
        SOFT,
    );
    let mut time = *value as f64 / 1000.;
    let answer = ui.put(
        inside(row, row.width() - 112., 0., 112., 26.),
        DragValue::new(&mut time)
            .suffix(" s")
            .fixed_decimals(3)
            .range(min as f64 / 1000.0..=max.max(min) as f64 / 1000.)
            .speed(0.01),
    );
    if answer.changed() {
        *value = ((time * 1000.).round() as Ms).clamp(min, max.max(min));
    }
}

pub(super) fn limit_fades(duration: Ms, start: &mut Ms, end: &mut Ms) {
    *start = (*start).min(duration);
    *end = (*end).min(duration - *start);
}

fn fades(ui: &mut Ui, duration: Ms, start: &mut Ms, end: &mut Ms) {
    limit_fades(duration, start, end);
    heading(ui, tr("Toning", "Fades"));
    seconds(ui, tr("Inn", "Fade in"), start, 0, duration - *end);
    seconds(ui, tr("Ut", "Fade out"), end, 0, duration - *start);
}

fn level(ui: &mut Ui, volume: &mut f64) {
    slider(ui, tr("Volum", "Volume"), volume, 0.0..=1.0, 1.0);
    let muted = *volume == 0.0;
    if sub_button(
        ui,
        if muted {
            i::SPEAKER_HIGH
        } else {
            i::SPEAKER_SLASH
        },
        if muted {
            tr("Slå på lyd", "Unmute")
        } else {
            tr("Demp lyd", "Mute")
        },
    ) {
        *volume = if muted { 1. } else { 0. };
    }
}

fn trim(ui: &mut Ui, start: &mut Ms, end: &mut Ms, max: Ms) {
    heading(ui, tr("Utvalg i kildefilen", "Source range"));
    seconds(ui, tr("Inn-punkt", "In point"), start, 0, *end - 1);
    seconds(ui, tr("Ut-punkt", "Out point"), end, *start + 1, max);
}

impl Editor {
    pub(super) fn inspector(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0, PANEL);
        let mut title = tr("Egenskaper", "Inspector").to_string();
        let mut cat = Category::All;
        let Ok(Some(id)) = self.inspector_target(self.displayed_at()) else {
            let x = r.center().x;
            let y = r.center().y;
            icon(ui, pos2(x, y - 34.), i::SLIDERS_HORIZONTAL, 34., MUTED);
            text(
                ui,
                pos2(x, y + 8.),
                Align2::CENTER_CENTER,
                tr("Velg et element", "Select an item"),
                bold(15.),
                SOFT,
            );
            text(
                ui,
                pos2(x, y + 32.),
                Align2::CENTER_CENTER,
                if self.extra.is_empty() {
                    tr(
                        "Klikk på et spor for å redigere.",
                        "Click a track to edit it.",
                    )
                } else {
                    tr(
                        "Klikk på ett element i utvalget.",
                        "Click one item in the selection.",
                    )
                },
                body(13.),
                SUB,
            );
            return;
        };
        let clip = self.p.clips.iter().position(|c| c.id == id);
        if let Some(index) = clip {
            self.need_media(self.p.clips[index].media);
        }
        let sound = self.p.sounds.iter().position(|a| a.id == id);
        let overlay = self.p.overlays.iter().position(|o| o.id == id);
        let layer = overlay
            .filter(|&k| self.p.overlays[k].grade.is_some())
            .and_then(|k| self.p.overlays[k].media);
        if let Some(id) = layer {
            self.need_media(id);
        }
        if let Some(j) = clip {
            cat = Category::Video;
            title = self.p.media(self.p.clips[j].media).unwrap().name().into();
        } else if let Some(j) = sound {
            let m = self.p.media(self.p.sounds[j].media).unwrap();
            cat = if m.music {
                Category::Music
            } else {
                Category::Sound
            };
            title = m.display_name();
        } else if let Some(j) = overlay {
            let o = &self.p.overlays[j];
            if let Some(mid) = o.media {
                cat = if layer.is_some() {
                    Category::Video
                } else {
                    Category::Graphics
                };
                title = self.p.media(mid).unwrap().name().into();
            } else {
                cat = Category::Text;
                title = tr("Tittel", "Title").into();
            }
        }
        let header = inside(r, 0., 0., r.width(), 45.);
        let (sym, col) = category_style(cat);
        icon(ui, header.left_center() + vec2(24., 0.), sym, 19., col);
        fit_text(
            ui,
            inside(header, 42., 0., header.width() - 94., 45.),
            &title,
            bold(14.),
            MAIN,
        );
        if self.p.item_locked(id) {
            line(ui, header);
            let lock = inside(r, 16., 60., r.width() - 32., 34.);
            if action(
                ui,
                lock,
                i::LOCK_SIMPLE,
                tr("Lås opp lag", "Unlock layer"),
                Btn::Soft,
            )
            .clicked()
                && let Some(index) = overlay
            {
                let layer_id = self.p.overlays[index].layer_id;
                self.perform(|s| s.layer_action(super::layers::LayerAction::Lock(layer_id, false)));
            }
            return;
        }
        if tool(
            ui,
            inside(header, header.width() - 43., 7., 30., 30.),
            i::TRASH,
            tr("Fjern fra tidslinjen", "Remove from timeline"),
            false,
            self.can_edit(super::edit::Action::Delete),
        ) {
            self.delete();
            return;
        }
        let top = if clip.is_some() || layer.is_some() {
            let tabs = inside(r, 14., 45., r.width() - 28., 33.);
            ui.painter().rect_filled(tabs, 7, BG);
            for (k, (tab, name, icon)) in [
                (Tab::Grade, tr("Farge", "Color"), i::PALETTE),
                (
                    Tab::Picture,
                    if layer.is_some() {
                        tr("Lag", "Layer")
                    } else {
                        tr("Klipp", "Clip")
                    },
                    i::FILM_STRIP,
                ),
                (Tab::Audio, tr("Lyd", "Audio"), i::SPEAKER_HIGH),
            ]
            .into_iter()
            .enumerate()
            {
                let w = (tabs.width() - 6.) / 3.;
                if action(
                    ui,
                    inside(tabs, 3. + k as f32 * w, 3., w, 27.),
                    icon,
                    name,
                    if self.tab == tab {
                        Btn::Active
                    } else {
                        Btn::Quiet
                    },
                )
                .clicked()
                {
                    self.tab = tab;
                }
            }
            if self.tab == Tab::Grade {
                self.grade_navigation(ui, inside(r, 14., 81., r.width() - 28., 29.));
                117.
            } else {
                89.
            }
        } else {
            line(ui, header);
            54.
        };
        let region = inside(r, 16., top, r.width() - 28., r.height() - top - 6.);
        let mut sub = child(ui, ("controls", id), region);
        sub.spacing_mut().item_spacing.y = 5.;
        ScrollArea::vertical()
            .id_salt(("inspector", self.tab as u8, self.color_panel.page as u8))
            .auto_shrink([false, false])
            .show(&mut sub, |ui| {
                ui.set_width(region.width() - 5.);
                if let Some(index) = clip {
                    let mut c = self.p.clips[index].clone();
                    let m = self.p.media(c.media).unwrap().clone();
                    let mut requested = None;
                    match self.tab {
                        Tab::Grade => self.grade_ui(ui, &mut c.grade, &m),
                        Tab::Picture => requested = self.clip_ui(ui, &mut c, &m),
                        Tab::Audio => {
                            if m.has_audio {
                                heading(ui, tr("Kameralyd", "Camera audio"));
                                level(ui, &mut c.volume);
                                fades(ui, c.duration(), &mut c.fade_in_ms, &mut c.fade_out_ms);
                                ui.label(
                                    RichText::new(tr(
                                        "Inn- og uttoning gjelder også bildet i dette klippet.",
                                        "Fades also affect the picture of this clip.",
                                    ))
                                    .size(13.)
                                    .color(SUB),
                                );
                            } else {
                                ui.label(tr("Opptaket har ingen lyd.", "This clip has no audio."));
                            }
                        }
                    }
                    // Opening the tracker can reload an external edit. Finish
                    // reading the original clip before this can invalidate it.
                    if let Some(ClipAction::Track) = requested {
                        self.perform(|s| s.open_tracking(c.id));
                        return;
                    } else if let Some(ClipAction::Trim(trim_start)) = requested {
                        self.perform(|s| {
                            s.pause();
                            let pos = s.p.trim_video_at(s.head, trim_start)?;
                            s.seek(if trim_start { pos } else { pos - 1 }, true);
                            s.change(true);
                            Ok(())
                        });
                    } else if c != self.p.clips[index] {
                        match self.p.replace_clip(index, c) {
                            Ok(()) => self.change(true),
                            Err(e) => self.error(e),
                        }
                    }
                }
                if let Some(index) = sound {
                    let mut a = self.p.sounds[index].clone();
                    self.audio_ui(ui, &mut a);
                    if self.p.sounds[index] != a {
                        self.perform(|s| s.update_sound(index, a));
                    }
                }
                if let Some(index) = overlay {
                    let mut o = self.p.overlays[index].clone();
                    if let Some(media) = layer {
                        let m = self.p.media(media).unwrap().clone();
                        match self.tab {
                            Tab::Grade => self.grade_ui(ui, o.grade.as_mut().unwrap(), &m),
                            Tab::Picture => self.overlay_ui(ui, &mut o),
                            Tab::Audio => {
                                if m.has_audio {
                                    heading(ui, tr("Lyd i videolaget", "Video layer audio"));
                                    level(ui, &mut o.volume);
                                    fades(ui, o.duration_ms, &mut o.fade_in_ms, &mut o.fade_out_ms);
                                    ui.label(
                                        RichText::new(tr(
                                            "Inn- og uttoning gjelder også bildet i dette laget.",
                                            "Fades also affect the picture of this layer.",
                                        ))
                                        .size(13.)
                                        .color(SUB),
                                    );
                                } else {
                                    ui.label(tr(
                                        "Opptaket har ingen lyd.",
                                        "This clip has no audio.",
                                    ));
                                }
                            }
                        }
                    } else {
                        self.overlay_ui(ui, &mut o);
                    }
                    if o != self.p.overlays[index] {
                        self.p.overlays[index] = o;
                        self.change(true);
                    }
                    if layer.is_some() && self.tab != Tab::Picture {
                        return;
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(index > 0, Button::new(tr("Flytt bak", "Send back")))
                            .clicked()
                        {
                            self.perform(|s| {
                                s.p.reorder_overlay(id, index - 1)?;
                                s.change(true);
                                Ok(())
                            });
                        }
                        if ui
                            .add_enabled(
                                index + 1 < self.p.overlays.len(),
                                Button::new(tr("Flytt frem", "Bring forward")),
                            )
                            .clicked()
                        {
                            self.perform(|s| {
                                s.p.reorder_overlay(id, index + 1)?;
                                s.change(true);
                                Ok(())
                            });
                        }
                    });
                }
            });
    }

    pub(super) fn basic_grade(&mut self, ui: &mut Ui, g: &mut Grade, m: &Media) {
        let row = ui.allocate_space(vec2(ui.available_width(), 29.)).1;
        text(
            ui,
            row.left_center(),
            Align2::LEFT_CENTER,
            tr("Kamera-LUT", "Camera LUT"),
            bold(13.5),
            MAIN,
        );
        let mut sub = child(ui, "lut", inside(row, 88., 1., row.width() - 122., 27.));
        let current = g
            .lut
            .and_then(|id| self.p.media(id).ok())
            .map(Media::name)
            .unwrap_or(tr("Ingen", "None"));
        let max = ((row.width() - 151.) / 7.).max(5.) as usize;
        let label = if current.chars().count() > max {
            format!("{}…", current.chars().take(max - 1).collect::<String>())
        } else {
            current.into()
        };
        ComboBox::from_id_salt("lut")
            .width(row.width() - 122.)
            .selected_text(label)
            .show_ui(&mut sub, |ui| {
                ui.selectable_value(&mut g.lut, None, tr("Ingen", "None"));
                for m in self.p.media.iter().filter(|m| m.kind == Kind::Lut) {
                    ui.selectable_value(&mut g.lut, Some(m.id), m.name());
                }
            })
            .response
            .on_hover_text(current);
        if tool(
            ui,
            inside(row, row.width() - 28., 0., 28., 28.),
            i::PLUS,
            tr("Importer 3D LUT (.cube)", "Import 3D LUT (.cube)"),
            false,
            true,
        ) {
            self.perform(|s| s.import_panel(true));
        }
        if g.lut.is_some() {
            slider(
                ui,
                tr("LUT-styrke", "LUT mix"),
                &mut g.lut_mix,
                0.0..=1.,
                1.,
            );
        }
        let bar = ui.allocate_space(vec2(ui.available_width(), 24.)).1;
        text(
            ui,
            bar.left_center(),
            Align2::LEFT_CENTER,
            tr("Stil", "Look"),
            bold(13.5),
            MAIN,
        );
        if tool(
            ui,
            inside(bar, bar.width() - 26., -1., 26., 26.),
            i::ARROW_COUNTER_CLOCKWISE,
            tr("Nullstill farger", "Reset grade"),
            false,
            true,
        ) {
            *g = Grade::default();
        }
        let grid = ui.allocate_space(vec2(ui.available_width(), 120.)).1;
        let w = (grid.width() - 12.) / 3.;
        let key = super::workers::LookKey {
            source: m.path.clone(),
            lut: g
                .lut
                .and_then(|id| self.p.media(id).ok())
                .map(|lut| lut.path.clone()),
            mix: g.lut_mix.to_bits(),
        };
        if !self.looks.contains_key(&key)
            && self.pending_looks.as_ref() != Some(&key)
            && let Some(src) = self.originals.get(&m.path)
        {
            self.workers.looks(key.clone(), src);
            self.pending_looks = Some(key.clone());
        }
        for (index, look) in Look::ALL.into_iter().enumerate() {
            let r = inside(
                grid,
                (index % 3) as f32 * (w + 6.),
                (index / 3) as f32 * 61.,
                w,
                57.,
            );
            let img = inside(r, 0., 0., w, 38.);
            if let Some(tex) = self
                .looks
                .get(&key)
                .and_then(|images| images.get(index))
                .or_else(|| self.thumbs.get(&(m.path.clone(), 0)))
            {
                cover(ui, tex, img, 5);
            } else {
                ui.painter().rect_filled(img, 5, RAISED);
            }
            let mut test = *g;
            test.set_look(look);
            let active = test == *g;
            let res = hit(ui, ("look", index), r);
            if active || res.hovered() {
                ui.painter().rect_stroke(
                    img.expand(1.),
                    6,
                    Stroke::new(1.6, if active { ACCENT } else { MAIN }),
                    StrokeKind::Inside,
                );
            }
            text(
                ui,
                img.center_bottom() + vec2(0., 10.),
                Align2::CENTER_CENTER,
                look.label(),
                body(12.),
                if active { ACCENT } else { SOFT },
            );
            if res.clicked() {
                g.set_look(look);
            }
        }
        ui.separator();
        slider(
            ui,
            tr("Eksponering", "Exposure"),
            &mut g.exposure,
            -3.0..=3.,
            0.,
        );
        slider(
            ui,
            tr("Kontrast", "Contrast"),
            &mut g.contrast,
            0.0..=2.5,
            1.,
        );
        slider(
            ui,
            tr("Metning", "Saturation"),
            &mut g.saturation,
            0.0..=3.,
            1.,
        );
        slider(ui, tr("Varme", "Warmth"), &mut g.warmth, -1.0..=1., 0.);
        slider(ui, tr("Fargestikk", "Tint"), &mut g.tint, -1.0..=1., 0.);
        slider(ui, tr("Skygger", "Shadows"), &mut g.shadows, -1.0..=1., 0.);
        slider(
            ui,
            tr("Høylys", "Highlights"),
            &mut g.highlights,
            -1.0..=1.,
            0.,
        );
        slider(ui, tr("Vignett", "Vignette"), &mut g.vignette, 0.0..=1., 0.);
    }

    fn clip_ui(&mut self, ui: &mut Ui, c: &mut Clip, m: &Media) -> Option<ClipAction> {
        let start = self.p.position(c.id).unwrap_or(0);
        let info = format!("{} × {}   ·   {:.2} fps", m.width, m.height, m.fps);
        ui.label(RichText::new(info).size(13.).color(SUB));
        let mut follow = false;
        if self.p.aspect == Aspect::Portrait {
            follow = self.clip_framing(ui, c);
            ui.separator();
        }
        trim(ui, &mut c.in_ms, &mut c.out_ms, m.duration_ms);
        let source = self.p.source_cut(c, start, self.head);
        let mut trim_at_head = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    source > c.in_ms && source < c.out_ms,
                    Button::new(tr("Sett inn-punkt", "Set in point")),
                )
                .clicked()
            {
                trim_at_head = Some(true);
            }
            if ui
                .add_enabled(
                    source > c.in_ms && source < c.out_ms,
                    Button::new(tr("Sett ut-punkt", "Set out point")),
                )
                .clicked()
            {
                trim_at_head = Some(false);
            }
        });
        slider(ui, tr("Hastighet", "Speed"), &mut c.speed, 0.25..=4., 1.);
        if c.duration() < 1 {
            c.speed = 1.;
        }
        if self.p.aspect != Aspect::Portrait {
            ui.separator();
            follow = self.clip_framing(ui, c);
        }
        fades(ui, c.duration(), &mut c.fade_in_ms, &mut c.fade_out_ms);
        if follow {
            Some(ClipAction::Track)
        } else {
            trim_at_head.map(ClipAction::Trim)
        }
    }

    fn clip_framing(&mut self, ui: &mut Ui, c: &mut Clip) -> bool {
        heading(ui, tr("Utsnitt", "Framing"));
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(!c.fill, tr("Tilpass", "Fit"))
                .on_hover_text(tr(
                    "Vis hele bildet og stopp eventuell sporing.",
                    "Fit the picture and stop any tracking.",
                ))
                .clicked()
            {
                c.set_fill(false);
            }
            ui.selectable_value(&mut c.fill, true, tr("Fyll bildet", "Fill"));
            if ui
                .button(i::CROSSHAIR)
                .on_hover_text(tr("Sentrer bildet", "Center picture"))
                .clicked()
            {
                c.pan_x = 0.;
                c.pan_y = 0.;
            }
        });
        let tracking = !c.tracking.is_empty();
        let row = ui.allocate_space(vec2(ui.available_width(), 30.)).1;
        let w = if tracking {
            row.width() - 78.
        } else {
            row.width()
        };
        let follow = action(
            ui,
            inside(row, 0., 0., w, 30.),
            i::SCAN,
            if tracking {
                tr("Bytt motiv …", "Change subject…")
            } else {
                tr("Følg motiv …", "Track subject…")
            },
            if tracking { Btn::Active } else { Btn::Soft },
        );
        #[cfg(feature = "ui-test")]
        if let Some(test) = &mut self.framing_test {
            test.follow = Some(follow.rect.center());
            test.stop = tracking.then(|| inside(row, w + 5., 0., 73., 30.).center());
        }
        if tracking
            && action(
                ui,
                inside(row, w + 5., 0., 73., 30.),
                "",
                tr("Stopp", "Stop"),
                Btn::Soft,
            )
            .on_hover_text(tr(
                "Stopp sporing og bruk et fast utsnitt",
                "Stop tracking and use fixed framing",
            ))
            .clicked()
        {
            c.tracking.clear();
        }
        ui.label(
            RichText::new(if !c.tracking.is_empty() {
                tr(
                    "Sporing på. Dra i spilleren for å justere plasseringen.",
                    "Tracking on. Drag in the viewer to adjust the offset.",
                )
            } else {
                tr(
                    "Dra i spilleren for å flytte bildet.",
                    "Drag in the viewer to move the picture.",
                )
            })
            .size(12.5)
            .color(SUB),
        );
        slider(ui, "Zoom", &mut c.zoom, 1.0..=6., 1.);
        slider(
            ui,
            tr("Vannrett", "Horizontal"),
            &mut c.pan_x,
            -1.0..=1.,
            0.,
        );
        slider(ui, tr("Loddrett", "Vertical"), &mut c.pan_y, -1.0..=1., 0.);
        follow.clicked()
    }

    pub(super) fn update_sound(&mut self, index: usize, next: Sound) -> anyhow::Result<()> {
        if next.volume > 0. {
            self.p.media(next.media)?.check_music_source()?;
        }
        self.p.sounds[index] = next;
        self.change(true);
        Ok(())
    }

    fn audio_ui(&mut self, ui: &mut Ui, a: &mut Sound) {
        let m = self.p.media(a.media).unwrap().clone();
        if let Some(credit) = &m.freetouse {
            ui.horizontal(|ui| {
                ui.hyperlink_to("Free To Use", crate::music::catalog::SOURCE);
                if ui
                    .small_button(tr("Kopier kreditering", "Copy credit"))
                    .on_hover_text(credit.text())
                    .clicked()
                {
                    ui.ctx().copy_text(credit.text());
                }
            });
        }
        if m.kind == Kind::Audio {
            let mut music = m.music;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut music, false, tr("Lydeffekt", "Sound effect"));
                ui.selectable_value(&mut music, true, tr("Musikk", "Music"));
            });
            if m.music != music {
                self.perform(|s| {
                    s.p.classify(m.id, music)?;
                    s.change(false);
                    Ok(())
                });
            }
        }
        level(ui, &mut a.volume);
        heading(ui, tr("På tidslinjen", "On timeline"));
        let old = a.at_ms;
        seconds(
            ui,
            "Start",
            &mut a.at_ms,
            0,
            (self.p.duration() - 1).max(old),
        );
        if a.at_ms != old {
            self.seek(a.at_ms, true);
        }
        trim(ui, &mut a.in_ms, &mut a.out_ms, m.duration_ms);
        fades(ui, a.duration(), &mut a.fade_in_ms, &mut a.fade_out_ms);
        if a.at_ms + a.duration() > self.p.duration() {
            ui.label(
                RichText::new(tr(
                    "Lyden stopper når filmen slutter.",
                    "Audio stops at the end of the movie.",
                ))
                .size(13.)
                .color(SUB),
            );
        }
    }

    fn overlay_ui(&mut self, ui: &mut Ui, o: &mut Overlay) {
        let video = o
            .media
            .filter(|_| o.grade.is_some())
            .and_then(|id| self.p.media(id).ok())
            .cloned();
        if let Some(m) = &video {
            heading(ui, tr("Videolag", "Video layer"));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Fyll bildet", "Fill frame")).clicked() {
                    o.width = self.p.aspect.fill_width(m).min(4.);
                    o.x = 0.5;
                    o.y = 0.5;
                }
                if ui
                    .button(tr("Bilde i bilde", "Picture in picture"))
                    .clicked()
                {
                    let (w, h) = self.p.aspect.size(1080);
                    let aspect = m.width as f64 * h as f64 / (m.height.max(1) as f64 * w as f64);
                    o.width = 0.34 * aspect.clamp(0.05, 1.);
                    o.x = 0.96 - o.width / 2.;
                    o.y = 0.21;
                }
            });
        }
        if let Some(t) = &mut o.text {
            if self.caption.as_ref().is_none_or(|(id, _)| *id != o.id) {
                self.caption = Some((o.id, t.clone()));
            }
            let buffer = &mut self.caption.as_mut().unwrap().1;
            let edit = ui.add(
                text_field(ui, ("caption", o.id), buffer, true)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .char_limit(128)
                    .text_color(MAIN)
                    .font(body(16.)),
            );
            if edit.changed() && !buffer.trim().is_empty() {
                t.clone_from(buffer);
            }
            if edit.lost_focus() {
                self.caption = None;
            }
            ui.horizontal(|ui| {
                for (value, name) in [
                    (TitleStyle::Plain, tr("Enkel", "Plain")),
                    (TitleStyle::Label, tr("Boks", "Box")),
                    (TitleStyle::Postcard, tr("Postkort", "Postcard")),
                ] {
                    ui.selectable_value(&mut o.style, value, name);
                }
            });
        }
        heading(ui, tr("Plassering", "Position"));
        slider(ui, tr("Vannrett", "Horizontal"), &mut o.x, 0.0..=1., 0.5);
        slider(ui, tr("Loddrett", "Vertical"), &mut o.y, 0.0..=1., 0.5);
        slider(
            ui,
            tr("Bredde", "Width"),
            &mut o.width,
            0.01..=if video.is_some() { 4. } else { 2. },
            if video.is_some() {
                1.
            } else if o.media.is_some() {
                0.28
            } else {
                0.52
            },
        );
        slider(ui, tr("Synlighet", "Opacity"), &mut o.opacity, 0.0..=1., 1.);
        ui.label(
            RichText::new(tr(
                "Du kan også dra i forhåndsvisningen.",
                "You can also drag in the viewer.",
            ))
            .color(SUB)
            .size(12.5),
        );
        heading(ui, tr("Tid", "Timing"));
        let was = o.at_ms;
        seconds(
            ui,
            "Start",
            &mut o.at_ms,
            0,
            (self.p.duration() - 1).max(was),
        );
        let maximum = if let Some(m) = video {
            seconds(
                ui,
                tr("Inn i kilde", "Source in"),
                &mut o.offset_ms,
                0,
                m.duration_ms - 1,
            );
            o.duration_ms = o.duration_ms.min(m.duration_ms - o.offset_ms);
            m.duration_ms - o.offset_ms
        } else {
            DAY
        };
        seconds(
            ui,
            tr("Varighet", "Duration"),
            &mut o.duration_ms,
            1,
            maximum,
        );
        if o.at_ms != was {
            self.seek(o.at_ms, true);
        }
        fades(ui, o.duration_ms, &mut o.fade_in_ms, &mut o.fade_out_ms);
        heading(ui, tr("Lagrekkefølge", "Layer order"));
    }
}
