//! In-app review threads, anchored to source frames. Posting writes the
//! shared .fjord immediately so an MCP waiter can receive it in the same turn.
use super::{Dialog, Editor, SharedItems, chrome::btn, style::*};
use crate::{
    feedback::{self, Scope, Status, Target, Track},
    language::{tr, translated},
    model::{Id as ItemId, Ms, Project},
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::*;
use egui_phosphor::regular as i;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Review {
    pub range: [Option<Ms>; 2],
    pub target: Option<Target>,
    pub thread: Option<ItemId>,
    pub list: bool,
    pub frames: bool,
    pub draft: String,
    needs_target: bool,
    pub(super) interrupted: bool,
    pub poster: Option<TextureHandle>,
    pub request: u64,
    pub loading: bool,
    pub(super) pending: Option<(u64, Ms)>,
    focus: bool,
    pub done: bool,
    signal: Option<(Instant, bool)>,
}

impl Review {
    pub(super) fn reconcile(
        &mut self,
        current: &Project,
        shared: SharedItems,
        retained: &std::collections::HashSet<ItemId>,
    ) {
        // A title anchor has no source file. A new title with a reused
        // number and time would otherwise accept the old draft and pin.
        let lost_target = self.target.as_ref().is_some_and(|target| {
            // A cut can leave the ID on the left and the frame on the right.
            // Saved threads follow the cut, but a new draft has no thread yet.
            let detached = target.locate(current).is_none();
            std::iter::once(target.first).chain(target.last).any(|a| {
                matches!(a.track, Track::Title | Track::Graphic | Track::Layer)
                    && (detached || !retained.contains(&a.item_id))
            })
        });
        let lost_thread = self
            .thread
            .is_some_and(|id| !shared.keeps(id) || !current.feedback.iter().any(|n| n.id == id));
        if lost_target {
            self.target = None;
        }
        if lost_thread || (lost_target && self.thread.is_none()) {
            self.thread = None;
            self.target = None;
            self.poster = None;
            self.loading = false;
            self.needs_target = !self.list || !self.draft.is_empty();
            self.focus = self.needs_target;
        }
    }
}

fn status(value: Status) -> (&'static str, Color32) {
    match value {
        Status::Open => (tr("Åpen", "Open"), rgb(255, 195, 95)),
        Status::Answered => (tr("Svar", "Answered"), ACCENT),
        Status::Done => (tr("Ferdig", "Done"), SUB),
    }
}

impl Editor {
    pub(super) fn bound_review(&mut self, out: bool) {
        let end = self.p.duration();
        if end <= 0 {
            return;
        }
        if out {
            let stop = self.head.clamp(1, end);
            self.review.range[1] = Some(stop);
            if self.review.range[0].is_some_and(|t| t >= stop) {
                self.review.range[0] = None;
            }
        } else {
            let start = self.head.min(end - 1);
            self.review.range[0] = Some(start);
            if self.review.range[1].is_some_and(|t| t <= start) {
                self.review.range[1] = None;
            }
        }
        self.notify(match self.review.range {
            [Some(a), Some(b)] => translated!(
                "{} – {}   ·   R for tilbakemelding",
                "{} – {}   ·   R for feedback",
                precise(a),
                precise(b)
            ),
            [Some(_), None] => tr(
                "Start satt. Trykk O ved slutten.",
                "In set. Press O at the end.",
            )
            .into(),
            _ => tr(
                "Slutt satt. Trykk I ved starten.",
                "Out set. Press I at the start.",
            )
            .into(),
        });
    }

    // Target the selected sound/layer only while it is actually under the
    // playhead. Otherwise use the visible frame on the primary track.
    fn review_target(&self, scope: Scope) -> Result<Target> {
        let point = self.displayed_at();
        let id = if scope == Scope::Range {
            None
        } else if !self.extra.is_empty()
            && let Some(row) = self.selected_layer()
        {
            self.selected_layer_item_at(row, point)?.map(|o| o.id)
        } else {
            self.selected
                .filter(|id| Target::capture(&self.p, Some(*id), Some(point), None).is_ok())
        };
        match scope {
            Scope::Point => Target::capture(&self.p, id, Some(point), None),
            Scope::Clip => Target::capture(
                &self.p,
                id.or_else(|| self.p.clip_at(point).map(|(_, c)| c.id)),
                None,
                None,
            ),
            Scope::Range => {
                let [Some(a), Some(b)] = self.review.range else {
                    anyhow::bail!(tr(
                        "Sett inn og ut med I og O",
                        "Set in and out with I and O"
                    ));
                };
                Target::capture(&self.p, None, Some(a), Some(b))
            }
        }
    }

    pub(super) fn show_feedback(&mut self, pin: Option<[f32; 2]>, list: bool) -> Result<()> {
        self.pause();
        self.save()?;
        let resume = self.review.needs_target && !self.review.draft.is_empty();
        let scope = if !resume && pin.is_none() && self.review.range.iter().all(Option::is_some) {
            Scope::Range
        } else {
            Scope::Point
        };
        let target = self
            .review_target(scope)
            .or_else(|_| self.review_target(Scope::Point));
        self.review.target = match target {
            Ok(mut t) => {
                t.pin = pin;
                Some(t)
            }
            // Existing conversations are available even without a unique target.
            Err(_) if list || self.p.clips.is_empty() => None,
            Err(e) => return Err(e),
        };
        self.review.thread = None;
        if !resume {
            self.review.draft.clear();
        }
        self.review.needs_target = resume && (list || self.review.target.is_none());
        self.review.list = list || self.review.target.is_none();
        self.review.frames = false;
        self.review.done = false;
        self.review.focus = self.review.needs_target || !self.review.list;
        self.review.pending = None;
        self.review.signal = None;
        self.show_dialog(Dialog::Feedback);
        Ok(())
    }

    // A concurrent import can force a save while the text field has focus.
    // Keep the draft separate from both projects until the editor confirms it.
    pub(super) fn interrupt_feedback(&mut self) {
        self.review.interrupted = !self.review.draft.is_empty();
    }

    pub(super) fn resume_feedback(&mut self) {
        if !std::mem::take(&mut self.review.interrupted) {
            return;
        }
        let review = &mut self.review;
        // Reload already checked the thread's history in reconcile. A copy
        // retains the same threads. A moved or deleted frame can still have
        // a conversation, even when it can't take a new comment.
        if review.thread.is_none() && review.target.is_none() {
            review.needs_target = true;
        }
        review.list = false;
        review.focus = true;
        review.frames = false;
        review.poster = None;
        review.loading = false;
        review.pending = None;
        review.signal = None;
        self.show_dialog(Dialog::Feedback);
        self.notify(tr(
            "Utkastet er bevart. Sjekk bildet før du sender.",
            "Draft restored. Check the frame before sending.",
        ));
    }

    pub(super) fn open_thread(&mut self, id: ItemId) {
        // Clicking a timeline marker opens the list and the thread in
        // one action. Let the author recover a detached draft first.
        if self.review.needs_target {
            return;
        }
        self.review.thread = Some(id);
        self.review.list = false;
        self.review.draft.clear();
        self.review.focus = true;
    }

    pub(super) fn copy_reference(&mut self, target: &Target) -> Result<()> {
        ensure!(
            self.dialog != Some(Dialog::Feedback) || !self.review.needs_target,
            tr("Velg et nytt klipp", "Choose another clip")
        );
        self.save()?;
        let span = target
            .locate(&self.p)
            .context(tr("Klippet har endret seg", "The clip has changed"))?;
        let path = &self.store.as_ref().context("No project")?.path;
        let name = path
            .strip_prefix(&self.root)
            .unwrap_or_else(|_| std::path::Path::new(path.file_name().unwrap_or_default()));
        let a = target.first;
        let mut data = serde_json::json!({"project":name,"revision":self.revision,"item_id":a.item_id,"at_ms":span.at_ms});
        if let Some(ms) = span.end_ms {
            data["end_ms"] = serde_json::json!(ms);
        }
        if let Some(file) = target.file(&self.p) {
            data["file"] = serde_json::json!(file);
        }
        if let Some(ms) = a.source_ms() {
            data["source_ms"] = serde_json::json!(ms);
        }
        if let Some(pin) = target.pin {
            data["pin"] = serde_json::from_slice(&serde_json::to_vec(&pin)?)?;
        }
        let reference = format!("Fjordcut  {}  {data}", precise(span.at_ms));
        self.ctx.copy_text(reference);
        self.notify(tr("Klippreferanse kopiert", "Clip reference copied"));
        Ok(())
    }

    pub(super) fn quick_reference(&mut self) -> Result<()> {
        self.pause();
        let target = self.review_target(Scope::Point)?;
        self.copy_reference(&target)
    }

    pub(super) fn listening(&mut self) -> bool {
        if self
            .review
            .signal
            .is_none_or(|(when, _)| when.elapsed() > Duration::from_millis(400))
        {
            let active = self
                .store
                .as_ref()
                .is_some_and(|s| feedback::listening(&s.path));
            self.review.signal = Some((Instant::now(), active));
        }
        self.review.signal.is_some_and(|(_, on)| on)
    }

    pub(super) fn post_feedback(&mut self) -> Result<()> {
        ensure!(
            !self.review.needs_target,
            tr("Velg et klipp", "Choose a clip")
        );
        // An import can finish while the draft has focus. Commit it as
        // its own step before comparing the comment's base with disk.
        self.save()?;
        let mut p = self.p.clone();
        let text = &self.review.draft;
        if let Some(id) = self.review.thread {
            p.reply(id, text, false)?;
        } else {
            let t = self
                .review
                .target
                .clone()
                .context(tr("Velg et klipp", "Choose a clip"))?;
            p.comment(t, text)?;
        }
        self.review.signal = None;
        let waiting = self.listening();
        // Stage the change separately. If an agent just wrote, refresh and
        // let the user retry with the same draft rather than losing it.
        self.update_saved(false, |store, rev, original| {
            store.save_from(rev, Some(original), p)
        })?;
        self.review.draft.clear();
        self.review.range = [None, None];
        self.dialog = None;
        self.notify(if waiting {
            tr(
                "Kommentar lagret   ·   MCP lytter",
                "Comment saved   ·   MCP listening",
            )
        } else {
            tr(
                "Kommentar lagret   ·   Behandle alle med ⇧R",
                "Comment saved   ·   Review all with ⇧R",
            )
        });
        Ok(())
    }

    pub(super) fn change_status(&mut self, id: ItemId, new: Status) -> Result<()> {
        self.save()?;
        let mut p = self.p.clone();
        let note = p.note_mut(id)?;
        note.status = if new == Status::Open && note.messages.last().is_some_and(|m| m.agent) {
            Status::Answered
        } else {
            new
        };
        self.update_saved(false, |store, rev, original| {
            store.save_from(rev, Some(original), p)
        })?;
        self.review.list = true;
        self.review.done = false;
        self.review.thread = None;
        self.review.draft.clear();
        Ok(())
    }

    fn jump_note(&mut self, t: &Target) -> Result<()> {
        let time = t.locate(&self.p).context(tr(
            "Bildet er klippet bort",
            "Frame is no longer in this cut",
        ))?;
        self.dialog = None;
        self.select(t.first.item_id, false);
        self.seek(time.at_ms, true);
        self.rail.follow = true;
        Ok(())
    }

    pub(super) fn feedback_modal(&mut self, ui: &mut Ui) {
        if self.review.needs_target {
            ui.label(tr(
                "Bildet eller samtalen er endret. Velg et klipp på tidslinjen og trykk R for å fortsette med utkastet.",
                "The frame or thread has changed. Select a clip on the timeline and press R to continue with this draft.",
            ));
            let key = "retarget_draft";
            let focus = std::mem::take(&mut self.review.focus);
            if focus {
                reset_text_field(ui, key);
            }
            let field = text_field(ui, key, &mut self.review.draft, true)
                .char_limit(600)
                .desired_rows(3)
                .desired_width(f32::INFINITY);
            let area = ScrollArea::vertical()
                .max_height(156.)
                .id_salt("retarget_input")
                .show(ui, |ui| ui.add(field));
            if focus {
                area.inner.request_focus();
            }
            if btn(
                ui,
                i::ARROW_LEFT,
                tr("Til tidslinjen", "Back to timeline"),
                Btn::Primary,
            ) {
                self.dialog = None;
            }
            if !self.review.draft.is_empty()
                && btn(
                    ui,
                    i::TRASH,
                    tr("Forkast utkast", "Discard draft"),
                    Btn::Quiet,
                )
            {
                self.review.draft.clear();
                self.review.needs_target = false;
                self.review.list = true;
            }
            return;
        }
        let listening = self.listening();
        let count = self
            .p
            .feedback
            .iter()
            .filter(|n| n.status != Status::Done)
            .count();
        ui.ctx().request_repaint_after(Duration::from_millis(400));
        ui.horizontal(|ui| {
            let composing = !self.review.list && self.review.thread.is_none();
            if ui
                .add_enabled(
                    self.review.target.is_some(),
                    Button::selectable(composing, tr("Ny kommentar", "New comment")),
                )
                .clicked()
                && !composing
            {
                self.review.list = false;
                self.review.thread = None;
                self.review.draft.clear();
                self.review.focus = true;
            }
            if ui
                .selectable_label(
                    !composing,
                    translated!("Samtaler  {count}", "Threads  {count}"),
                )
                .clicked()
            {
                self.review.list = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if listening {
                    ui.label(
                        RichText::new(tr("●  MCP lytter", "●  MCP listening"))
                            .color(ACCENT)
                            .size(13.),
                    )
                    .on_hover_text(tr(
                        "Agenten venter på kommentarer til denne filmen. Stopp i klienten.",
                        "Your agent is waiting for comments on this film. Stop in your client.",
                    ));
                } else if self.agents.run.is_none() {
                    self.listen_button(ui, false);
                }
            });
        });
        ui.add_space(4.);
        if self.review.list {
            self.threads(ui, listening);
            return;
        }
        let note = self
            .review
            .thread
            .and_then(|id| self.p.feedback.iter().find(|n| n.id == id))
            .cloned();
        if self.review.thread.is_some() && note.is_none() {
            ui.label(tr(
                "Samtalen ble fjernet i en annen versjon.",
                "This thread was removed in another revision.",
            ));
            return;
        }
        let Some(mut target) = note
            .as_ref()
            .map(|n| n.target.clone())
            .or_else(|| self.review.target.clone())
        else {
            return;
        };
        let span = target.locate(&self.p);
        let row = ui.allocate_space(vec2(ui.available_width(), 135.)).1;
        let card = inside(row, 0., 0., 240., 135.);
        ui.painter().rect_filled(card, 7, BG);
        if let Some(time) = span {
            let key = (self.revision, time.at_ms);
            if self.review.pending != Some(key) {
                self.review.pending = Some(key);
                self.review.poster = None;
                self.review.loading = true;
                self.review.request = self
                    .workers
                    .frames
                    .request(self.p.clone().into(), time.at_ms);
            }
            if let Some(tex) = &self.review.poster {
                let size = tex.size_vec2();
                let frame = Rect::from_center_size(
                    card.center(),
                    size * (card.width() / size.x).min(card.height() / size.y),
                );
                ui.painter().image(
                    tex.id(),
                    frame,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
                if note.is_none() {
                    let mouse = ui
                        .interact(frame, ui.id().with("pin"), Sense::click_and_drag())
                        .on_hover_cursor(CursorIcon::Crosshair)
                        .on_hover_text(tr(
                            "Klikk for å peke. Høyreklikk for å fjerne.",
                            "Click to point. Right-click to clear.",
                        ));
                    if (mouse.clicked() || mouse.dragged())
                        && let Some(pt) = mouse.interact_pointer_pos()
                    {
                        let pos = (pt - frame.min) / frame.size();
                        target.pin = Some([pos.x.clamp(0., 1.), pos.y.clamp(0., 1.)]);
                        self.review.focus = true;
                    } else if mouse.secondary_clicked() {
                        target.pin = None;
                    }
                }
                if let Some([x, y]) = target.pin {
                    let point = frame.min + frame.size() * vec2(x, y);
                    ui.painter().circle_stroke(
                        point,
                        7.,
                        Stroke::new(5., Color32::from_black_alpha(190)),
                    );
                    ui.painter()
                        .circle_stroke(point, 7., Stroke::new(2.5, rgb(255, 196, 84)));
                }
            } else if self.review.loading {
                ui.put(
                    Rect::from_center_size(card.center(), vec2(24., 24.)),
                    Spinner::new().color(ACCENT),
                );
            } else {
                text(
                    ui,
                    card.center(),
                    Align2::CENTER_CENTER,
                    tr("Mangler bilde", "Frame unavailable"),
                    body(13.),
                    SUB,
                );
            }
        } else {
            text(
                ui,
                card.center(),
                Align2::CENTER_CENTER,
                tr("Bildet er klippet bort", "Frame is no longer in this cut"),
                body(13.),
                ALERT,
            );
        }
        let right = inside(row, 256., 1., row.width() - 256., 132.);
        fit_text(
            ui,
            inside(right, 0., 0., right.width(), 23.),
            target.file(&self.p).unwrap_or(tr("Tittel", "Title")),
            bold(15.),
            MAIN,
        );
        let timing = match span {
            Some(s) => s
                .end_ms
                .map(|b| format!("{} – {}", precise(s.at_ms), precise(b)))
                .unwrap_or_else(|| precise(s.at_ms)),
            None => translated!(
                "Opprinnelig {}",
                "Originally {}",
                precise(target.original_ms)
            ),
        };
        fit_text(
            ui,
            inside(right, 0., 25., right.width(), 22.),
            &timing,
            mono(14.),
            if span.is_some() { ACCENT } else { SUB },
        );
        let kind = match target.first.track {
            Track::Video => tr("Video", "Video"),
            Track::Sound => tr("Lyd", "Audio"),
            Track::Layer => tr("Videolag", "Video layer"),
            Track::Graphic => tr("Grafikk", "Graphic"),
            Track::Title => tr("Tekst", "Title"),
        };
        let mut details = format!("{kind} #{}", target.first.item_id);
        if let Some(ms) = target.first.source_ms() {
            details.push_str(&translated!(
                "    ·    Kilde {}",
                "    ·    Source {}",
                precise(ms)
            ));
        }
        fit_text(
            ui,
            inside(right, 0., 48., right.width(), 20.),
            &details,
            body(13.),
            SUB,
        );
        let mut controls = child(ui, "scope", inside(right, 0., 74., right.width(), 58.));
        if let Some(n) = &note {
            controls.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        span.is_some(),
                        Button::new(tr("Vis i filmen", "Show in movie")),
                    )
                    .clicked()
                {
                    self.perform(|s| s.jump_note(&target));
                }
                let closed = n.status == Status::Done;
                if ui
                    .button(if closed {
                        tr("Åpne igjen", "Reopen")
                    } else {
                        tr("Ferdig", "Done")
                    })
                    .clicked()
                {
                    self.perform(|s| {
                        s.change_status(n.id, if closed { Status::Open } else { Status::Done })
                    });
                }
            });
            let (label, color) = status(n.status);
            controls.colored_label(color, label);
        } else {
            controls.spacing_mut().item_spacing = vec2(4., 4.);
            controls.horizontal(|ui| {
                for (scope, name) in [
                    (Scope::Point, tr("Bilde", "Frame")),
                    (Scope::Clip, tr("Klipp", "Clip")),
                    (Scope::Range, tr("Tidsrom", "Range")),
                ] {
                    let enabled =
                        scope != Scope::Range || self.review.range.iter().all(Option::is_some);
                    if ui
                        .add_enabled(enabled, Button::selectable(target.scope == scope, name))
                        .clicked()
                        && scope != target.scope
                    {
                        match self.review_target(scope) {
                            Ok(t) => {
                                target = t;
                                self.review.focus = true;
                            }
                            Err(e) => self.error(e),
                        }
                    }
                }
            });
            controls.label(
                RichText::new(tr("Sett tidsrom med I og O", "Set a range with I and O"))
                    .size(12.)
                    .color(SUB),
            );
            self.review.target = Some(target.clone());
        }
        ui.add_space(3.);
        if let Some(n) = &note {
            ScrollArea::vertical()
                .id_salt(("dialogue", n.id))
                .max_height(111.)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width() - 9.);
                    for msg in &n.messages {
                        let author = if msg.agent {
                            tr("Agent", "Agent")
                        } else {
                            tr("Du", "You")
                        };
                        ui.horizontal_top(|ui| {
                            ui.label(
                                RichText::new(author)
                                    .color(if msg.agent { ACCENT } else { SOFT })
                                    .strong(),
                            );
                            ui.add(Label::new(&msg.text).wrap());
                        });
                    }
                });
        }
        let enter = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let key = (
            "review",
            self.store.as_ref().map(|s| &s.path),
            self.review.thread,
        );
        let field = text_field(ui, key, &mut self.review.draft, true)
            .hint_text(tr(
                "Hva vil du endre i denne delen?",
                "What would you like to change here?",
            ))
            .char_limit(600)
            .desired_rows(2)
            .desired_width(f32::INFINITY);
        let area = ScrollArea::vertical()
            .max_height(78.)
            .id_salt("review_input")
            .show(ui, |ui| ui.add(field));
        if self.review.focus {
            area.inner.request_focus();
            self.review.focus = false;
        }
        if note.is_none() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding = vec2(8., 4.);
                for choice in [
                    tr("Litt lenger", "A little longer"),
                    tr("Litt kortere", "A bit shorter"),
                    tr("Mer farge", "More color"),
                    tr("Lysere", "Brighter"),
                    tr("Lavere lyd", "Quieter"),
                ] {
                    if ui.button(RichText::new(choice).size(13.)).clicked() {
                        let space = if self.review.draft.is_empty() {
                            ""
                        } else {
                            " "
                        };
                        let text = format!("{}{space}{choice}.", self.review.draft);
                        if text.chars().count() <= 600 {
                            self.review.draft = text;
                        }
                        self.review.focus = true;
                    }
                }
            });
        }
        ui.add_space(2.);
        let hint = if listening {
            tr(
                "Agenten henter kommentaren når du lagrer. Stopp i klienten.",
                "Your agent picks up the comment when you save. Stop in your client.",
            )
        } else {
            tr(
                "Lagre underveis. Trykk ⇧R når du vil behandle kommentarene samlet.",
                "Save as you watch. Press ⇧R when you’re ready to run all comments.",
            )
        };
        ui.label(RichText::new(hint).color(SUB).size(13.));
        let footer = ui.allocate_space(vec2(ui.available_width(), 36.)).1;
        if action(
            ui,
            inside(footer, 0., 0., 204., 36.),
            i::COPY,
            tr("Kopier referanse", "Copy reference"),
            if span.is_some() {
                Btn::Quiet
            } else {
                Btn::Disabled
            },
        )
        .clicked()
        {
            self.perform(|s| s.copy_reference(&target));
        }
        let can_send = !self.review.draft.trim().is_empty() && (span.is_some() || note.is_some());
        let submit = action(
            ui,
            inside(footer, footer.width() - 192., 0., 192., 36.),
            i::PAPER_PLANE_TILT,
            if listening {
                crate::language::hint!("Send  ⌘Enter", "Send  ⌘Enter")
            } else {
                crate::language::hint!("Lagre  ⌘Enter", "Save  ⌘Enter")
            },
            if can_send {
                Btn::Primary
            } else {
                Btn::Disabled
            },
        )
        .clicked();
        if can_send && (submit || enter) {
            self.perform(Self::post_feedback);
        }
    }

    fn threads(&mut self, ui: &mut Ui, listening: bool) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.review.done, false, tr("Aktive", "Active"));
            ui.selectable_value(&mut self.review.done, true, tr("Ferdige", "Done"));
        });
        if !self.review.done {
            self.review_actions(ui, listening);
        }
        let entries = self
            .p
            .feedback
            .iter()
            .rev()
            .filter(|n| (n.status == Status::Done) == self.review.done)
            .collect::<Vec<_>>();
        if entries.is_empty() {
            ui.add_space(17.);
            ui.label(tr(
                "Ingen samtaler her. Høyreklikk i bildet for å peke og skrive en kommentar.",
                "No threads here yet. Right-click the viewer to point and leave a comment.",
            ));
            ui.add_space(22.);
            return;
        }
        let mut open = None;
        let mut go = None;
        ScrollArea::vertical()
            .id_salt("threads")
            .max_height((ui.ctx().content_rect().height() - 380.).clamp(140., 320.))
            .auto_shrink([false, true])
            .show_rows(ui, 59., entries.len(), |ui, range| {
                for index in range {
                    let n = entries[index];
                    let t = &n.target;
                    let pos = t.locate(&self.p);
                    let row = ui.allocate_space(vec2(ui.available_width() - 6., 59.)).1;
                    let r = inside(row, 0., 0., row.width() - 41., 55.);
                    let resp = hit(ui, ("thread", n.id), r);
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 6, HOVER);
                    }
                    let (label, color) = status(n.status);
                    let at = pos
                        .map_or_else(|| tr("Frakoblet", "Detached").into(), |v| precise(v.at_ms));
                    text(
                        ui,
                        r.min + vec2(6., 5.),
                        Align2::LEFT_TOP,
                        at,
                        mono(13.),
                        if pos.is_some() { SUB } else { ALERT },
                    );
                    fit_text(
                        ui,
                        inside(r, 121., 4., r.width() - 222., 18.),
                        t.file(&self.p).unwrap_or(tr("Tittel", "Title")),
                        body(13.),
                        SUB,
                    );
                    text(
                        ui,
                        r.right_top() + vec2(-10., 5.),
                        Align2::RIGHT_TOP,
                        label,
                        bold(13.),
                        color,
                    );
                    if let Some(msg) = n.messages.last() {
                        fit_text(
                            ui,
                            inside(r, 6., 24., r.width() - 12., 25.),
                            &msg.text.replace(['\r', '\n'], " "),
                            body(14.),
                            MAIN,
                        );
                    }
                    if resp.clicked() {
                        open = Some(n.id);
                    }
                    if ui
                        .push_id(n.id, |ui| {
                            tool(
                                ui,
                                inside(row, row.width() - 35., 11., 33., 32.),
                                i::CROSSHAIR,
                                tr("Vis i filmen", "Show in movie"),
                                false,
                                pos.is_some(),
                            )
                        })
                        .inner
                    {
                        go = Some(t.clone());
                    }
                    line(ui, row);
                }
            });
        if let Some(id) = open {
            self.open_thread(id);
        }
        if let Some(t) = go {
            self.perform(|s| s.jump_note(&t));
        }
    }
}
