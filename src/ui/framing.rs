//! The viewer edits the timeline. The phone export panel only edits a snapshot.
use super::{Dialog, Editor, Tab, platform, style::*, workers::FrameQueue};
use crate::{
    language::tr,
    model::{self, Aspect, MobileFraming, Ms},
};
use anyhow::{Result, ensure};
use eframe::egui::*;
use std::{path::Path, sync::Arc};

#[derive(Default)]
pub(super) struct Mobile {
    pub active: bool,
    pub framing: MobileFraming,
    pub at: Ms,
    pub preview: Option<Preview>,
}

pub(super) struct Preview {
    key: (u64, MobileFraming),
    project: Arc<model::Project>,
    at: Ms,
    loading: Option<u64>,
    pub poster: Option<TextureHandle>,
}

impl Mobile {
    fn request_preview(&mut self, p: &model::Project, revision: u64, frames: &mut FrameQueue) {
        if p.clips.is_empty() {
            self.preview = None;
            return;
        }
        let key = (revision, self.framing);
        let project = match self.preview.as_ref().filter(|prev| prev.key == key) {
            Some(prev) if prev.at == self.at => return,
            Some(prev) => prev.project.clone(),
            None => Arc::new(p.clone().into_mobile(self.framing)),
        };
        self.preview = Some(Preview {
            key,
            at: self.at,
            loading: Some(frames.request(project.clone(), self.at)),
            project,
            poster: None,
        });
    }

    pub fn receive(&mut self, ctx: &Context, request: u64, image: Option<ColorImage>) {
        if let Some(preview) = &mut self.preview
            && preview.loading == Some(request)
        {
            preview.loading = None;
            preview.poster =
                image.map(|img| ctx.load_texture("Mobile", img, TextureOptions::LINEAR));
        }
    }
}

pub(super) fn aspects() -> [(Aspect, &'static str); 3] {
    [
        (Aspect::Landscape, tr("16:9  Bred", "16:9  Wide")),
        (Aspect::Portrait, tr("9:16  Mobil", "9:16  Mobile")),
        (Aspect::Square, tr("1:1  Kvadrat", "1:1  Square")),
    ]
}

impl Editor {
    fn mobile_copy(&mut self, framing: MobileFraming, at: Ms) -> Result<()> {
        self.check_project_switch()?;
        ensure!(
            !self.importing,
            tr("Vent til importen er ferdig", "Wait for import to finish")
        );
        self.pause();
        self.save()?;
        let name = format!("{} 9x16.fjord", self.p.name.replace('/', "-"));
        if let Some(path) = platform::panel("save", self.folder(), &name)?.first() {
            self.open_mobile_copy(path, framing, at)?;
        }
        Ok(())
    }

    pub(super) fn open_mobile_copy(
        &mut self,
        path: &Path,
        framing: MobileFraming,
        at: Ms,
    ) -> Result<()> {
        self.create_at(path, Some(self.p.clone().into_mobile(framing)))?;
        self.jump_to(at);
        self.tab = Tab::Picture;
        self.mobile.active = true;
        Ok(())
    }

    pub(super) fn framing_bar(&mut self, ui: &mut Ui, top: Rect, space: f32) {
        if let Some(ms) = self.trim_source {
            text(
                ui,
                top.left_center() + vec2(17., 0.),
                Align2::LEFT_CENTER,
                format!("{}  ·  {}", tr("Kilde", "Source"), precise(ms)),
                body(13.),
                SOFT,
            );
            return;
        }
        let mut selector = child(ui, "canvas", inside(top, 10., 6., 76., 29.));
        let mut aspect = self.p.aspect;
        let mut copy = false;
        ComboBox::from_id_salt("aspect")
            .width(76.)
            .selected_text(aspect.label())
            .show_ui(&mut selector, |ui| {
                ui.label(tr("Prosjektformat", "Project aspect ratio"));
                for (value, label) in aspects() {
                    ui.selectable_value(&mut aspect, value, label);
                }
                ui.separator();
                if self.p.aspect != Aspect::Portrait && !self.p.clips.is_empty() {
                    copy = ui
                        .button(tr("Lag mobilkopi …", "Create mobile copy…"))
                        .on_hover_text(tr(
                            "Åpne en egen 9:16-kopi med klipp som fyller bildet.",
                            "Open a separate 9:16 copy with clips filling the frame.",
                        ))
                        .clicked();
                }
                if ui
                    .button(tr("Prosjektinnstillinger …", "Project settings…"))
                    .clicked()
                {
                    self.show_dialog(Dialog::Project);
                }
            })
            .response
            .on_hover_text(tr(
                "Endre prosjektformat eller lag en mobilkopi",
                "Change the project aspect ratio or create a mobile copy",
            ));
        if copy {
            self.perform(|s| s.mobile_copy(MobileFraming::Fill, s.head));
            return;
        }
        if aspect != self.p.aspect {
            self.pause();
            self.p.aspect = aspect;
            self.mobile.active = false;
            self.select_at(self.head);
            self.tab = Tab::Picture;
            self.change(true);
        }
        let mut x = 92.;
        if space >= 300. {
            if action(
                ui,
                inside(top, x, 5., 76., 30.),
                "",
                &format!("{} fps", model::fps_label(self.p.fps_milli)),
                Btn::Quiet,
            )
            .on_hover_text(tr("Bildefrekvens", "Frame rate"))
            .clicked()
            {
                self.show_dialog(Dialog::Project);
            }
            x += 80.;
        }
        let Some((index, _)) = self.visible_clip() else {
            return;
        };
        for (fill, label, w) in [
            (false, tr("Tilpass", "Fit"), 62.),
            (true, tr("Fyll", "Fill"), 48.),
        ] {
            let on = self.p.clips[index].fill == fill;
            if action(
                ui,
                inside(top, x, 6., w, 28.),
                "",
                label,
                if on { Btn::Active } else { Btn::Soft },
            )
            .on_hover_text(if fill {
                tr(
                    "Fyll bildet med dette klippet. Dra i bildet for å flytte utsnittet.",
                    "Fill the frame with this clip. Drag the picture to reframe it.",
                )
            } else {
                tr(
                    "Tilpass klippet og stopp eventuell sporing. Det kan bli svarte felt.",
                    "Fit the clip and stop any tracking. Black bars may appear.",
                )
            })
            .clicked()
            {
                self.pause();
                self.select(self.p.clips[index].id, false);
                self.tab = Tab::Picture;
                if !on {
                    self.p.clips[index].set_fill(fill);
                    self.change(true);
                }
            }
            x += w + 4.;
        }
        if x + 34. <= space {
            let clip = &self.p.clips[index];
            let id = clip.id;
            if tool(
                ui,
                inside(top, x, 5., 30., 30.),
                egui_phosphor::regular::SCAN,
                tr("Følg motiv …", "Track subject…"),
                !clip.tracking.is_empty(),
                true,
            ) {
                self.perform(|s| s.open_tracking(id));
            }
        }
    }

    // Playback and frame-stepping can leave another item selected. The end
    // position displays the last frame, even though the out point is exclusive.
    fn visible_clip(&self) -> Option<(usize, Ms)> {
        let last = self.p.clips.len().checked_sub(1)?;
        self.p.positions().enumerate().find_map(|(i, (start, c))| {
            let local = self.head - start;
            (local < c.duration() || i == last).then_some((i, local))
        })
    }

    pub(super) fn drag_clip(&mut self, response: &Response, surface: Rect) {
        let Some((index, local)) = self.visible_clip() else {
            return;
        };
        let Some(pointer) = response.interact_pointer_pos() else {
            return;
        };
        let key = response.id.with("pan");
        if response.drag_started()
            && let Some(origin) = response.ctx.input(|i| i.pointer.press_origin())
        {
            self.pause();
            response
                .ctx
                .data_mut(|d| d.insert_temp(key, (Arc::new(self.p.clips[index].clone()), origin)));
        }
        let Some((original, origin)) = response
            .ctx
            .data(|d| d.get_temp::<(Arc<model::Clip>, Pos2)>(key))
        else {
            return;
        };
        let clip = &self.p.clips[index];
        if clip.id != original.id {
            return;
        }
        let Ok(source) = self.p.media(clip.media) else {
            return;
        };
        let movement = (pointer - origin) / surface.size();
        let new = original.dragged_pan(
            source,
            self.p.aspect,
            local,
            [movement.x.into(), movement.y.into()],
        );
        if new != [clip.pan_x, clip.pan_y] {
            self.select(original.id, false);
            self.tab = Tab::Picture;
            let clip = &mut self.p.clips[index];
            [clip.pan_x, clip.pan_y] = new;
            self.change(true);
        }
    }

    pub(super) fn mobile_options(&mut self, ui: &mut Ui) {
        let portrait = self.p.aspect == Aspect::Portrait;
        let end = (self.p.duration() - 1).max(0);
        let mobile = &mut self.mobile;
        mobile.at = mobile.at.min(end);
        let mut copy = false;
        let mut edit = false;
        let mut frame = Rect::NOTHING;
        ui.horizontal_top(|ui| {
            frame = ui.allocate_space(vec2(144., 256.)).1;
            ui.add_space(7.);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("1080 × 1920   ·   9:16")
                        .font(bold(18.))
                        .color(MAIN),
                );
                ui.label("MP4   ·   H.264   ·   AAC");
                ui.label(RichText::new("Instagram Reels, YouTube Shorts, TikTok").color(SUB));
                ui.separator();
                if portrait {
                    ui.label(tr(
                        "Filmen er allerede i 9:16. Hvert klipp beholder utsnittet du har valgt.",
                        "Your movie is already 9:16. Each clip keeps the framing you chose.",
                    ));
                    let adjust = ui.button(tr("Juster i spilleren", "Adjust in viewer"));
                    #[cfg(feature = "ui-test")]
                    if let Some(test) = &mut self.framing_test {
                        test.adjust = Some(adjust.rect.center());
                    }
                    edit = adjust.clicked();
                } else {
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut mobile.framing,
                            MobileFraming::Fill,
                            tr("Fyll skjermen", "Fill screen"),
                        );
                        ui.selectable_value(
                            &mut mobile.framing,
                            MobileFraming::Fit,
                            tr("Tilpass", "Fit"),
                        );
                    });
                    ui.label(if mobile.framing == MobileFraming::Fill {
                        tr(
                            "Brede klipp beskjæres på sidene.",
                            "Wide clips are cropped at the sides.",
                        )
                    } else {
                        tr(
                            "Kan gi svarte felt over og under.",
                            "May leave black bars above and below.",
                        )
                    });
                    ui.label(
                        RichText::new(tr(
                            "Eksporten endrer ikke prosjektet.",
                            "Export leaves the project unchanged.",
                        ))
                        .color(SUB),
                    );
                    copy = ui
                        .button(tr("Juster i en mobilkopi …", "Adjust in a mobile copy…"))
                        .on_hover_text(tr(
                            "Lagre et eget 9:16-prosjekt for å justere hvert klipp.",
                            "Save a separate 9:16 project to adjust each clip.",
                        ))
                        .clicked();
                }
            });
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = ui.available_width() - 92.;
            ui.add(Slider::new(&mut mobile.at, 0..=end).show_value(false))
                .on_hover_text(tr(
                    "Sjekk utsnittet i filmen",
                    "Check framing throughout the movie",
                ));
            ui.label(RichText::new(precise(mobile.at)).font(mono(12.)));
        });
        mobile.request_preview(&self.p, self.workers.current(), &mut self.workers.frames);
        ui.painter().rect_filled(frame, 0, BG);
        ui.painter()
            .rect_stroke(frame, 0, Stroke::new(1., BORDER), StrokeKind::Outside);
        if let Some(picture) = mobile.preview.as_ref().and_then(|p| p.poster.as_ref()) {
            Image::new(picture).paint_at(ui, frame);
        } else if mobile.preview.as_ref().is_some_and(|p| p.loading.is_some()) {
            ui.put(
                Rect::from_center_size(frame.center(), vec2(24., 24.)),
                Spinner::new().color(ACCENT),
            );
        } else {
            text(
                ui,
                frame.center(),
                Align2::CENTER_CENTER,
                tr("Ingen visning", "No preview"),
                body(13.),
                SUB,
            );
        }
        let at = mobile.at;
        let framing = mobile.framing;
        if copy {
            self.perform(|s| s.mobile_copy(framing, at));
        } else if edit {
            self.dialog = None;
            self.jump_to(at);
            self.tab = Tab::Picture;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::workers::FrameSource;

    #[test]
    fn mobile_scrubbing_keeps_only_the_latest_waiting_frame() -> Result<()> {
        let mut p = model::Project::new("Scrub");
        let media = p.import(model::Media {
            id: 0,
            path: std::env::temp_dir().join("wide.mov"),
            kind: model::Kind::Video,
            duration_ms: 2000,
            width: 1920,
            height: 1080,
            fps: 25.,
            has_audio: false,
            prepared: false,
            sample: None,
            music: false,
            freetouse: None,
        });
        p.append(media, 0, None)?;
        let mut mobile = Mobile::default();
        let (mut queue, worker) = FrameQueue::new();
        mobile.request_preview(&p, 1, &mut queue);
        let (first, FrameSource::Timeline(original, at)) = worker.try_recv()? else {
            panic!()
        };
        assert_eq!(at, 0);
        assert!(original.clips[0].fill);
        // Hold the decoder on the first frame during a long scrub.
        for at in 1..=100 {
            mobile.at = at;
            mobile.request_preview(&p, 1, &mut queue);
        }
        assert!(worker.try_recv().is_err());
        assert_eq!(Arc::strong_count(&original), 3); // decoder, preview, pending
        queue.ready();
        let (last, FrameSource::Timeline(snapshot, at)) = worker.try_recv()? else {
            panic!()
        };
        assert_eq!((last, at), (101, 100));
        assert!(Arc::ptr_eq(&snapshot, &original));
        let ctx = Context::default();
        let image = || Some(ColorImage::filled([2, 2], Color32::RED));
        mobile.receive(&ctx, first, image());
        assert!(mobile.preview.as_ref().unwrap().poster.is_none());
        queue.ready();
        mobile.receive(&ctx, last, image());
        assert!(mobile.preview.as_ref().unwrap().poster.is_some());
        mobile.request_preview(&p, 1, &mut queue);
        assert!(worker.try_recv().is_err());

        mobile.framing = MobileFraming::Fit;
        mobile.request_preview(&p, 1, &mut queue);
        let FrameSource::Timeline(fitted, _) = worker.try_recv()?.1 else {
            panic!()
        };
        assert!(!fitted.clips[0].fill);
        queue.ready();
        p.clips[0].zoom = 2.;
        mobile.request_preview(&p, 2, &mut queue);
        let (late, FrameSource::Timeline(updated, _)) = worker.try_recv()? else {
            panic!()
        };
        assert_eq!(updated.clips[0].zoom, 2.);
        p.clips.clear();
        mobile.request_preview(&p, 3, &mut queue);
        queue.ready();
        mobile.receive(&ctx, late, image());
        assert!(mobile.preview.is_none());
        assert!(worker.try_recv().is_err());
        Ok(())
    }
}
