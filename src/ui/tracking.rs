//! Select a point on the *original* (including areas outside the current
//! crop). The second view scrubs the actual compositor before a single save.
use super::{Dialog, Editor, Tab, style::*, workers::FrameQueue};
use crate::{
    language::tr,
    model::{self, Ms, Project},
    store::{FileStamp, Snapshot, Store},
    tracking::{Job, State, Target},
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::*;
use egui_phosphor::regular as i;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const CHECK_INTERVAL: Duration = Duration::from_millis(400);

pub(super) struct Panel {
    snapshot: Snapshot,
    stamp: FileStamp,
    checked: Instant,
    target: Target,
    start: Ms,
    at: Ms,
    subject: Option<[f64; 2]>,
    job: Option<Job>,
    draft: Option<Arc<Project>>,
    pub request: Option<u64>,
    pub poster: Option<TextureHandle>,
    message: Option<String>,
}

impl Panel {
    fn refresh(&mut self, frames: &mut FrameQueue) -> Result<()> {
        self.poster = None;
        self.request = None;
        self.target.check_source()?;
        self.request = Some(if let Some(p) = &self.draft {
            frames.request(p.clone(), self.at)
        } else {
            self.subject = None;
            self.message = None;
            self.target = Target::new(&self.snapshot, self.target.clip.id, Some(self.at))?;
            frames.original(&self.target)
        });
        Ok(())
    }

    fn poll(&mut self, editor: &mut Editor) -> Result<()> {
        // The editor's normal file watcher pauses while this modal is open.
        // Poll cheap identities during selection, analysis and draft review.
        if self.checked.elapsed() >= CHECK_INTERVAL {
            self.checked = Instant::now();
            let changed = tr(
                "Prosjektet er endret. Spor motivet på nytt.",
                "Project changed. Track the subject again.",
            );
            let stamp = editor
                .store
                .as_ref()
                .and_then(Store::stamp)
                .context(changed)?;
            if stamp != self.stamp {
                let current = editor.analysis_snapshot()?;
                ensure!(current.file_id == self.snapshot.file_id, changed);
                self.stamp = stamp;
            }
            self.target.check_source()?;
        }
        if self.draft.is_some() {
            return Ok(());
        }
        let Some(job) = &mut self.job else {
            return Ok(());
        };
        match job.poll(0) {
            State::Running => {}
            State::Failed(reason) => {
                self.message = Some(reason.clone());
                self.job = None;
            }
            State::Cancelled => self.job = None,
            State::Complete(track) => {
                if let Some(at) = track.first_missed_at_ms {
                    self.at = at;
                    self.message = Some(format!(
                        "{} {}/{}. {} {}.",
                        tr("Usikre treff", "Uncertain samples"),
                        track.missed,
                        track.samples,
                        tr("Sjekk utsnittet fra", "Check the framing from"),
                        precise(at)
                    ));
                }
                self.draft = Some(Arc::new(job.apply(&editor.analysis_snapshot()?)?));
                self.refresh(&mut editor.workers.frames)?;
            }
        }
        Ok(())
    }

    fn window(&self) -> [f32; 2] {
        let mut c = self.target.clip.clone();
        c.fill = true;
        let p = &self.snapshot.project;
        c.scaled_size(p.media(c.media).unwrap(), p.aspect)
            .map(|size| (1. / size).min(1.) as f32)
    }

    fn picture(&mut self, ui: &mut Ui, area: Rect, choosing: bool) {
        let painter = ui.painter();
        painter.rect_filled(area, 6, BG);
        let Some(texture) = &self.poster else {
            if self.request.is_some() {
                ui.put(
                    Rect::from_center_size(area.center(), Vec2::splat(26.)),
                    Spinner::new().color(ACCENT),
                );
            } else {
                text(
                    ui,
                    area.center(),
                    Align2::CENTER_CENTER,
                    tr("Kunne ikke vise bildet", "Could not load this frame"),
                    body(14.),
                    SUB,
                );
            }
            return;
        };
        let size = texture.size_vec2();
        let rect = Rect::from_center_size(area.center(), size * (area.size() / size).min_elem());
        Image::new(texture).paint_at(ui, rect);
        if self.draft.is_some() {
            return;
        }
        if choosing {
            let image = ui
                .interact(rect, ui.id().with("target"), Sense::click())
                .on_hover_cursor(CursorIcon::Crosshair);
            if image.clicked()
                && let Some(pos) = image.interact_pointer_pos()
            {
                let p = (pos - rect.min) / rect.size();
                self.subject = Some([f64::from(p.x), f64::from(p.y)]);
                self.message = None;
            }
        }
        if let Some([x, y]) = self.subject {
            let position = vec2(x as f32, y as f32);
            let point = rect.lerp_inside(position);
            let crop = Vec2::from(self.window());
            let center = position.clamp(crop * 0.5, Vec2::splat(1.) - crop * 0.5);
            let frame = Rect::from_center_size(rect.lerp_inside(center), rect.size() * crop);
            for bar in [
                Rect::from_min_max(rect.min, pos2(rect.right(), frame.top())),
                Rect::from_min_max(pos2(rect.left(), frame.bottom()), rect.max),
                Rect::from_min_max(pos2(rect.left(), frame.top()), frame.left_bottom()),
                Rect::from_min_max(frame.right_top(), pos2(rect.right(), frame.bottom())),
            ] {
                painter.rect_filled(bar, 0, Color32::from_black_alpha(142));
            }
            painter.rect_stroke(frame, 0, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
            painter.circle_stroke(point, 10., Stroke::new(4., BG));
            painter.circle_stroke(point, 10., Stroke::new(2., ACCENT));
            painter.circle_filled(point, 3., ACCENT);
        }
    }
}

impl Editor {
    pub(super) fn open_tracking(&mut self, id: model::Id) -> Result<()> {
        self.pause();
        self.save()?;
        let stamp = self.store.as_ref().and_then(Store::stamp).context(tr(
            "Kunne ikke lese prosjektet.",
            "Could not read the project.",
        ))?;
        let snapshot = self.analysis_snapshot()?;
        let mut target = Target::new(&snapshot, id, None)?;
        let start = target.at_ms;
        if (start..start + target.clip.duration()).contains(&self.head) {
            target = Target::new(&snapshot, id, Some(self.head))?;
        }
        self.tracking = Some(Panel {
            snapshot,
            stamp,
            checked: Instant::now(),
            start,
            at: target.at_ms,
            subject: None,
            job: None,
            draft: None,
            request: Some(self.workers.frames.original(&target)),
            target,
            poster: None,
            message: None,
        });
        // A successful retry supersedes the prompt to restart analysis.
        self.message = None;
        self.select(id, false);
        self.tab = Tab::Picture;
        self.show_dialog(Dialog::Tracking);
        Ok(())
    }

    fn commit_track(&mut self, job: &mut Job, at: Ms) -> Result<()> {
        let snap = self.analysis_snapshot()?;
        let next = job.apply(&snap)?;
        self.update_saved(true, |store, rev, original| {
            store.save_from(rev, Some(original), next)
        })?;
        self.dialog = None;
        self.jump_to(at);
        self.notify(if self.revision == snap.revision {
            tr(
                "Motivsporingen er uendret.",
                "Subject tracking is unchanged.",
            )
        } else {
            crate::language::hint!(
                "Motivsporing er på. Angre med ⌘Z.",
                "Subject tracking is on. Undo with ⌘Z.",
            )
        });
        Ok(())
    }

    pub(super) fn tracking_modal(&mut self, ui: &mut Ui) {
        let Some(mut panel) = self.tracking.take() else {
            return;
        };
        ui.ctx().request_repaint_after(CHECK_INTERVAL);
        if let Err(e) = panel.poll(self) {
            self.dialog = None;
            self.error(e);
            ui.ctx().request_repaint();
            return;
        }
        let review = panel.draft.is_some();
        let running = !review && panel.job.is_some();
        ui.label(if review {
            tr("Dra i tidslinjen for å sjekke utsnittet gjennom hele klippet.", "Scrub to check the framing throughout the clip.")
        } else {
            tr("Finn et tydelig bilde. Klikk på en detalj som følger motivet, for eksempel en jakkelomme.",
               "Find a clear frame. Click a detail that moves with the subject, such as a jacket pocket.")
        });
        let height = (ui.ctx().content_rect().height() - 342.).clamp(220., 384.);
        let area = ui.allocate_space(vec2(ui.available_width(), height)).1;
        panel.picture(ui, area, !running);
        #[cfg(feature = "ui-test")]
        if let Some(test) = &mut self.framing_test {
            test.pick = panel.poster.as_ref().filter(|_| !review).map(|texture| {
                let size = texture.size_vec2();
                Rect::from_center_size(area.center(), size * (area.size() / size).min_elem())
                    .lerp_inside(vec2(470. / 640., 0.5))
            });
        }
        if running {
            let percent = panel.job.as_ref().unwrap().percent();
            ui.add(
                ProgressBar::new(percent as f32 / 100.)
                    .text(format!(
                        "{}  {percent} %",
                        tr("Sporer motivet", "Tracking subject")
                    ))
                    .fill(ACCENT),
            );
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = ui.available_width() - 98.;
                let range = panel.start..=panel.start + panel.target.clip.duration() - 1;
                let scrub = ui.add(Slider::new(&mut panel.at, range).show_value(false));
                #[cfg(feature = "ui-test")]
                if let Some(test) = &mut self.framing_test {
                    test.scrub = (review && panel.poster.is_some())
                        .then(|| scrub.rect.lerp_inside(vec2(0.2, 0.5)));
                }
                if scrub.changed()
                    && let Err(e) = panel.refresh(&mut self.workers.frames)
                {
                    panel.message = Some(format!("{e:#}"));
                }
                ui.label(RichText::new(precise(panel.at)).font(mono(12.)));
            });
        }
        if let Some(message) = &panel.message {
            ui.colored_label(ALERT, message);
        } else if panel.window().iter().all(|v| *v > 0.999) {
            ui.colored_label(
                SOFT,
                tr(
                    "Hele bildet er synlig. Øk zoom eller bytt format for å se bevegelsen.",
                    "The whole picture fits. Zoom in or change the aspect ratio to see movement.",
                ),
            );
        } else {
            ui.colored_label(
                SUB,
                if review {
                    tr(
                        "Utsnittet bruker Fyll. Du kan justere zoom og plassering etterpå.",
                        "The crop uses Fill. You can adjust zoom and position afterwards.",
                    )
                } else {
                    tr(
                        "Følger motivet i begge retninger fra valgt bilde. Analysen skjer lokalt.",
                        "Tracks in both directions from this frame. Analysis runs locally.",
                    )
                },
            );
        }
        ui.add_space(5.);
        let row = ui.allocate_space(vec2(ui.available_width(), 36.)).1;
        if action(
            ui,
            inside(row, 0., 0., 100., 36.),
            "",
            tr("Avbryt", "Cancel"),
            Btn::Soft,
        )
        .clicked()
        {
            self.dialog = None;
        }
        if !running {
            let primary = inside(row, row.width() - 184., 0., 184., 36.);
            let enabled = panel.poster.is_some() && (review || panel.subject.is_some());
            #[cfg(feature = "ui-test")]
            if let Some(test) = &mut self.framing_test {
                test.primary = enabled.then(|| primary.center());
            }
            let button = action(
                ui,
                primary,
                if review { i::CHECK } else { i::SCAN },
                if review {
                    tr("Bruk sporing", "Apply tracking")
                } else {
                    tr("Start sporing", "Start tracking")
                },
                if enabled { Btn::Primary } else { Btn::Disabled },
            );
            if review
                && action(
                    ui,
                    inside(row, 112., 0., 154., 36.),
                    "",
                    tr("Velg på nytt", "Pick again"),
                    Btn::Quiet,
                )
                .clicked()
            {
                panel.job = None;
                panel.draft = None;
                self.perform(|s| panel.refresh(&mut s.workers.frames));
            } else if enabled && button.clicked() {
                if let Some(job) = &mut panel.job {
                    self.perform(|s| s.commit_track(job, panel.at));
                } else if let Some(point) = panel.subject {
                    panel.message = None;
                    match Job::start(panel.target.clone(), point) {
                        Ok(job) => panel.job = Some(job),
                        Err(e) => panel.message = Some(format!("{e:#}")),
                    }
                }
            }
        }
        self.tracking = Some(panel);
    }
}
