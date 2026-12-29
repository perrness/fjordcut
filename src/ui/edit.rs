use super::{Editor, style::*};
use crate::{
    clipboard::Bundle,
    language::{tr, translated},
    model::Id,
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::{self, Event, Key, Ui};

#[derive(Default)]
pub(super) struct Clipboard {
    saved: Option<Bundle>,
    pub(super) marker: String,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Copy,
    Cut,
    Paste,
    Duplicate,
    PasteGrade,
    Delete,
    SelectAll,
    Clear,
}

impl Editor {
    pub(super) fn is_selected(&self, id: Id) -> bool {
        self.selected == Some(id) || self.extra.contains(&id)
    }

    pub(super) fn selection(&self) -> Vec<Id> {
        self.selected
            .into_iter()
            .chain(self.extra.iter().copied())
            .collect()
    }

    fn choose(&mut self, ids: Vec<Id>, jump: bool) {
        let mut it = ids.into_iter();
        self.extra.clear();
        if let Some(id) = it.next() {
            self.select(id, jump);
            self.extra.extend(it);
        } else {
            self.selected = None;
            self.focused = None;
        }
    }

    pub(super) fn extend_selection(&mut self, id: Id, range: bool) {
        self.pause();
        if range && let Some(anchor) = self.selected {
            let mut row = if self.p.clips.iter().any(|c| c.id == anchor) {
                self.p
                    .positions()
                    .map(|(ms, c)| (ms, c.id))
                    .collect::<Vec<_>>()
            } else if self.p.sounds.iter().any(|a| a.id == anchor) {
                self.p.sounds.iter().map(|a| (a.at_ms, a.id)).collect()
            } else {
                self.p.overlays.iter().map(|o| (o.at_ms, o.id)).collect()
            };
            row.sort_by_key(|e| e.0);
            if let (Some(a), Some(b)) = (
                row.iter().position(|v| v.1 == anchor),
                row.iter().position(|v| v.1 == id),
            ) {
                self.extra = row[a.min(b)..=a.max(b)]
                    .iter()
                    .map(|t| t.1)
                    .filter(|&i| i != anchor)
                    .collect();
                return;
            }
        }
        if self.selected == Some(id) {
            self.selected = self.extra.pop_last();
        } else if !self.extra.remove(&id)
            && let Some(old) = self.selected.replace(id)
        {
            self.extra.insert(old);
        }
        self.focused = None;
    }

    pub(super) fn can_edit(&self, action: Action) -> bool {
        match action {
            Action::SelectAll => {
                !self.p.clips.is_empty() || !self.p.overlays.is_empty() || !self.p.sounds.is_empty()
            }
            Action::Paste => self.clipboard.saved.is_some(),
            Action::PasteGrade => {
                self.clipboard.saved.as_ref().is_some_and(Bundle::has_grade)
                    && self.selected.is_some()
                    && self
                        .selection()
                        .iter()
                        .all(|id| self.p.grade(*id).is_some())
            }
            _ => self.selected.is_some(),
        }
    }

    pub(super) fn edit_action(&mut self, action: Action) {
        if self.can_edit(action) {
            self.perform(|editor| editor.run_action(action));
        }
    }

    fn run_action(&mut self, action: Action) -> Result<()> {
        self.pause();
        let ids = self.selection();
        let n = ids.len();
        match action {
            Action::SelectAll => {
                self.choose(
                    self.p
                        .clips
                        .iter()
                        .map(|c| c.id)
                        .chain(self.p.sounds.iter().map(|a| a.id))
                        .chain(self.p.overlays.iter().map(|o| o.id))
                        .collect(),
                    false,
                );
            }
            Action::Clear => self.choose(vec![], false),
            Action::Delete => self.delete(),
            Action::Copy | Action::Cut => {
                let bundle = Bundle::capture(&self.p, &ids)?;
                let cut = matches!(action, Action::Cut);
                if cut {
                    let at = bundle.start();
                    self.delete();
                    self.head = at.min(self.p.duration());
                }
                // The system pasteboard receives a short label, never project
                // paths or media. The session keeps the editing decisions.
                self.clipboard.marker = format!("Fjordcut · {n} · {}", self.revision);
                self.clipboard.saved = Some(bundle);
                #[cfg(all(feature = "ui-test", not(windows)))]
                let test = self.test.folder.is_some();
                #[cfg(any(not(feature = "ui-test"), windows))]
                let test = false;
                if !test {
                    self.ctx.copy_text(self.clipboard.marker.clone());
                }
                self.notify(if cut {
                    translated!("Klippet ut {n}", "Cut {n}")
                } else {
                    translated!("Kopiert {n}", "Copied {n}")
                });
            }
            Action::Duplicate | Action::Paste => {
                let created = if matches!(action, Action::Duplicate) {
                    Bundle::capture(&self.p, &ids)?.paste_in_editor(&mut self.p, None)?
                } else {
                    let bundle = self
                        .clipboard
                        .saved
                        .as_ref()
                        .context(tr("Kopier et klipp først", "Copy a clip first"))?;
                    bundle.paste_in_editor(&mut self.p, Some(self.head))?
                };
                self.choose(created, true);
                self.change(true);
            }
            Action::PasteGrade => {
                self.clipboard
                    .saved
                    .as_ref()
                    .context(tr("Kopier en video først", "Copy a video first"))?
                    .paste_grade(&mut self.p, &ids)?;
                self.change(true);
                self.notify(translated!(
                    "Farger limt inn på {n} klipp",
                    "Grade pasted on {n} clips"
                ));
            }
        }
        Ok(())
    }

    pub(super) fn trim_to_playhead(&mut self, start: bool) -> Result<()> {
        self.pause();
        let at = self.p.trim_video_at(self.head, start)?;
        self.jump_to(at);
        self.change(true);
        Ok(())
    }

    fn paste_text(&mut self, raw: &str) -> Result<()> {
        let text = raw.trim();
        ensure!(
            !text.is_empty() && text.len() <= 512 && !text.starts_with("Fjordcut · "),
            tr(
                "Kopier et klipp eller en kort tekst først",
                "Copy a clip or short text first"
            )
        );
        ensure!(
            !self.p.clips.is_empty(),
            tr("Legg til video før tekst", "Add video before a title")
        );
        self.pause();
        let at = self.insert_at();
        let duration = (self.p.duration() - at).clamp(1, 3000);
        let id = self.p.add_overlay(None, Some(text.into()), at, duration);
        self.select(id, true);
        self.change(true);
        Ok(())
    }

    // egui-winit translates native ⌘X, ⌘C and ⌘V into dedicated events.
    // The caller gives text fields, modals and popups first refusal.
    pub(super) fn edit_keys(&mut self, ctx: &egui::Context) {
        let mods = ctx.input(|i| i.modifiers);
        let events = ctx.input(|i| {
            i.events
                .iter()
                .filter(|e| matches!(e, Event::Copy | Event::Cut | Event::Paste(_)))
                .cloned()
                .collect::<Vec<_>>()
        });
        for event in events {
            match event {
                Event::Copy => self.edit_action(Action::Copy),
                Event::Cut => self.edit_action(Action::Cut),
                Event::Paste(text) if text == self.clipboard.marker => {
                    self.edit_action(if mods.alt || mods.shift {
                        Action::PasteGrade
                    } else {
                        Action::Paste
                    });
                }
                Event::Paste(_) if mods.alt || mods.shift => {
                    self.notify(tr("Kopier en video først", "Copy a video first"));
                }
                Event::Paste(text) => self.perform(|s| s.paste_text(&text)),
                _ => (),
            }
        }
        if mods.command {
            if ctx.input(|i| i.key_pressed(Key::D)) {
                self.edit_action(Action::Duplicate);
            }
            if ctx.input(|i| i.key_pressed(Key::A)) {
                self.edit_action(if mods.shift {
                    Action::Clear
                } else {
                    Action::SelectAll
                });
            }
        }
    }

    pub(super) fn timeline_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(202.);
        for (action, label, keys) in [
            (
                Action::Cut,
                tr("Klipp ut", "Cut"),
                crate::language::hint!("⌘X"),
            ),
            (
                Action::Copy,
                tr("Kopier", "Copy"),
                crate::language::hint!("⌘C"),
            ),
            (
                Action::Paste,
                tr("Lim inn", "Paste"),
                crate::language::hint!("⌘V"),
            ),
            (
                Action::Duplicate,
                tr("Dupliser", "Duplicate"),
                crate::language::hint!("⌘D"),
            ),
            (
                Action::PasteGrade,
                tr("Lim inn farger", "Paste grade"),
                crate::language::hint!("⌥⌘V"),
            ),
            (Action::Delete, tr("Slett", "Delete"), "⌫"),
            (
                Action::SelectAll,
                tr("Marker alt", "Select all"),
                crate::language::hint!("⌘A"),
            ),
            (
                Action::Clear,
                tr("Fjern markering", "Deselect"),
                crate::language::hint!("⇧⌘A"),
            ),
        ] {
            if matches!(action, Action::Delete | Action::SelectAll) {
                ui.separator();
            }
            let button =
                egui::Button::new(label).shortcut_text(egui::RichText::new(keys).color(SUB));
            if ui.add_enabled(self.can_edit(action), button).clicked() {
                ui.close();
                self.edit_action(action);
            }
        }
    }
}
