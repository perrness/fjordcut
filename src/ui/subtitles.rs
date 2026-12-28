//! Preview the local transcript before committing any layers to the project.
use super::{Dialog, Editor, chrome::btn, style::*};
use crate::{
    language::{tr, translated},
    model::Ms,
    speech::{self, Job, State},
    store::Snapshot,
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::*;
use egui_phosphor::regular as i;
use std::{ops::Range, sync::Arc, time::Duration};

fn draft_text(painter: &Painter, text: &str, width: f32) -> Arc<Galley> {
    // Keep the actual subtitle's line breaks, including full-width characters.
    let layout = |size| painter.layout_no_wrap(text.into(), body(size), MAIN);
    let draft = layout(15.);
    if draft.size().x > width {
        layout((15. * width / draft.size().x).floor().max(9.))
    } else {
        draft
    }
}

#[derive(Default)]
pub(super) struct Panel {
    language: usize,
    selection: Option<Range<Ms>>,
    selected_only: bool,
    include_music: bool,
    replace: bool,
    job: Option<Job>,
    stopping: Vec<Job>,
}

impl Panel {
    // The worker owns the helper processes and temporary files. Request
    // cancellation now and join completed workers on a later frame.
    pub(super) fn update(&mut self, open: bool) {
        if !open && let Some(job) = self.job.take() {
            job.cancel();
            self.stopping.push(job);
        }
        self.stopping.retain(|job| !job.finished());
    }
}

impl Editor {
    #[cfg(all(feature = "ui-test", not(windows)))]
    pub(super) fn subtitle_preview_ready(&mut self) -> bool {
        let Some(job) = &mut self.subtitles.job else {
            panic!("Transcribe did not start: {:?}", self.message);
        };
        match job.poll(0) {
            State::Running => false,
            State::Complete(t) => {
                assert!(!t.cues.is_empty(), "No captions in the test draft");
                true
            }
            State::Failed(error) => panic!("{error}"),
            State::Cancelled => panic!("Unexpected cancellation"),
        }
    }

    pub(super) fn open_subtitles(&mut self) {
        self.subtitles.update(false);
        let selection = match self.review.range {
            [Some(a), Some(b)] if a < b && b <= self.p.duration() => Some(a..b),
            _ => None,
        };
        self.subtitles = Panel {
            stopping: std::mem::take(&mut self.subtitles.stopping),
            selected_only: selection.is_some(),
            selection,
            ..Default::default()
        };
        self.show_dialog(Dialog::Subtitles);
    }

    fn subtitle_snapshot(&self) -> Result<Snapshot> {
        let changed = tr(
            "Prosjektet er endret. Lukk vinduet og prøv igjen.",
            "Project changed. Close this dialog and try again.",
        );
        let snap = self.store.as_ref().context(changed)?.load()?;
        ensure!(
            !self.dirty
                && !self.importing
                && snap.revision == self.revision
                && snap.inode == self.saved_inode,
            changed
        );
        Ok(snap)
    }

    fn commit_subtitles(&mut self) -> Result<()> {
        let mut snap = self.subtitle_snapshot()?;
        let first = self
            .subtitles
            .job
            .as_mut()
            .unwrap()
            .apply(&mut snap, self.subtitles.replace)?;
        let saved = self
            .store
            .as_ref()
            .unwrap()
            .save(snap.revision, snap.project)?;
        self.accept(saved, true);
        if let Some(id) = first {
            self.select(id, true);
        }
        self.dialog = None;
        self.notify(crate::language::hint!(
            "Undertekster lagt til. Angre med ⌘Z.",
            "Subtitles added. Undo with ⌘Z.",
        ));
        Ok(())
    }

    pub(super) fn subtitles_modal(&mut self, ui: &mut Ui) {
        let panel = &mut self.subtitles;
        let Some(job) = &mut panel.job else {
            ui.label(crate::language::hint!(
                "Whisper Turbo gjenkjenner tale på Macen. Du får se teksten før du legger den på tidslinjen.",
                "Whisper Turbo recognizes speech on your Mac. Review the text before adding it to the timeline.",
            ));
            ui.add_space(5.);
            let choices = [
                ("auto", tr("Automatisk", "Automatic")),
                ("no", tr("Norsk", "Norwegian")),
                ("en", tr("Engelsk", "English")),
                ("sv", tr("Svensk", "Swedish")),
                ("da", tr("Dansk", "Danish")),
                ("de", tr("Tysk", "German")),
                ("fr", tr("Fransk", "French")),
                ("es", tr("Spansk", "Spanish")),
            ];
            ui.horizontal(|ui| {
                ui.label(tr("Talespråk", "Spoken language"));
                ComboBox::from_id_salt("spoken_language")
                    .width(180.)
                    .selected_text(choices[panel.language].1)
                    .show_ui(ui, |ui| {
                        for (index, (_, label)) in choices.iter().enumerate() {
                            ui.selectable_value(&mut panel.language, index, *label);
                        }
                    });
            });
            let mut range = 0..self.p.duration();
            if let Some(selected) = &panel.selection {
                ui.checkbox(
                    &mut panel.selected_only,
                    tr("Bare markert tidsrom (I–O)", "Marked range only (I–O)"),
                );
                if panel.selected_only {
                    range = selected.clone();
                }
            }
            if self.p.sounds.iter().any(|s| {
                s.volume > 0.
                    && s.at_ms < range.end
                    && s.at_ms + s.duration() > range.start
                    && self.p.media(s.media).is_ok_and(|m| m.music)
            }) {
                ui.checkbox(
                    &mut panel.include_music,
                    tr(
                        "Ta med spor merket som musikk",
                        "Include tracks marked as music",
                    ),
                );
                let hint = tr(
                    "Lydfiler på minst ett minutt merkes som musikk ved import. Ta dem med hvis du har et eget intervjuopptak.",
                    "Audio files of a minute or longer are tagged as music on import. Include them for separately recorded interviews.",
                );
                ui.label(RichText::new(hint).color(SOFT).size(13.));
            } else {
                panel.include_music = false;
            }
            ui.add_space(5.);
            let language = choices[panel.language].0;
            let label = format!(
                "{}   ·   {} – {}",
                tr("Transkriber", "Transcribe"),
                precise(range.start),
                precise(range.end)
            );
            let style = if self.importing {
                Btn::Disabled
            } else {
                Btn::Primary
            };
            if btn(ui, i::WAVEFORM, &label, style) {
                self.perform(|s| {
                    s.save()?;
                    let snap = s.subtitle_snapshot()?;
                    s.subtitles.job = Some(Job::start(
                        snap,
                        range,
                        language,
                        s.subtitles.include_music,
                    )?);
                    Ok(())
                });
            }
            return;
        };

        let old = speech::existing(&self.p, &job.range);
        match job.poll(0) {
            State::Running => {
                ui.ctx().request_repaint_after(Duration::from_millis(125));
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::hint!(
                        "Transkriberer på Macen…",
                        "Transcribing on your Mac…"
                    ));
                });
                ui.add(ProgressBar::new(job.percent() as f32 / 100.).show_percentage());
                if btn(ui, i::X, tr("Avbryt", "Cancel"), Btn::Soft) {
                    self.dialog = None;
                }
                return;
            }
            State::Failed(error) => {
                ui.colored_label(ALERT, error.as_str());
            }
            State::Cancelled => {
                ui.label(tr("Avbrutt", "Cancelled"));
            }
            State::Complete(transcript) if transcript.cues.is_empty() => {
                ui.label(tr(
                    "Fant ingen tale. Sjekk volumet, tidsrommet og om taleopptaket er merket som musikk.",
                    "No speech found. Check the volume, range and whether your recording is marked as music.",
                ));
            }
            State::Complete(transcript) => {
                let count = transcript.cues.len();
                ui.label(tr(
                    "Sjekk navn og dialektord. Du kan rette hver tekst på tidslinjen.",
                    "Check names and dialect words. You can edit each subtitle on the timeline.",
                ));
                ui.separator();
                ScrollArea::vertical()
                    .max_height(224.)
                    .show_rows(ui, 50., count, |ui, rows| {
                        for cue in &transcript.cues[rows] {
                            let r = ui.allocate_space(vec2(ui.available_width(), 50.)).1;
                            text(
                                ui,
                                r.left_center(),
                                Align2::LEFT_CENTER,
                                precise(cue.start_ms),
                                mono(12.),
                                ACCENT,
                            );
                            let pos = r.left_center() + vec2(112., 0.);
                            let draft = draft_text(ui.painter(), &cue.text, r.right() - pos.x);
                            let rect = Align2::LEFT_CENTER.anchor_size(pos, draft.size());
                            ui.painter().galley(rect.min, draft, MAIN);
                            line(ui, r);
                        }
                    });
                if old > 0 {
                    ui.checkbox(
                        &mut panel.replace,
                        tr(
                            "Erstatt eksisterende undertekster i tidsrommet, inkludert rettelser",
                            "Replace existing subtitles in this range, including corrections",
                        ),
                    );
                }
                let label = if count == 1 {
                    tr("Legg til 1 undertekst", "Add 1 subtitle").to_owned()
                } else {
                    translated!("Legg til {count} undertekster", "Add {count} subtitles")
                };
                let style = if old > 0 && !panel.replace {
                    Btn::Disabled
                } else {
                    Btn::Primary
                };
                if btn(ui, i::SUBTITLES, &label, style) {
                    self.perform(Self::commit_subtitles);
                    return;
                }
            }
        }
        if btn(ui, i::ARROW_LEFT, tr("Tilbake", "Back"), Btn::Soft) {
            self.subtitles.job = None;
            self.subtitles.replace = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_full_width_lines_fit_the_draft_row() {
        let ctx = Context::default();
        theme(&ctx);
        let _ = ctx.run(RawInput::default(), |ctx| {
            let line = "海".repeat(40);
            let text = format!("{line}\n{line}");
            let draft = draft_text(&ctx.debug_painter(), &text, 410.);
            assert_eq!(draft.text(), text);
            assert_eq!(draft.rows.len(), 2);
            assert!(
                draft.size().x <= 410. && draft.size().y <= 50.,
                "{:?}",
                draft.size()
            );
        });
    }
}
