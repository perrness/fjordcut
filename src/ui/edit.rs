use super::{Dialog, Editor, SharedItems, style::*};
use crate::{
    clipboard::Bundle,
    language::{tr, translated},
    model::{Id, Project},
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

    // Undoing a main cut can remove the selected half. Follow its source
    // frame into the restored clip, never an unrelated sound or layer.
    pub(super) fn same_main_frame(&self, next: &Project, selected: Id) -> bool {
        let Some(((a, old), (b, new))) = self.p.clip_at(self.head).zip(next.clip_at(self.head))
        else {
            return false;
        };
        self.extra.is_empty()
            && old.id == selected
            && old.media == new.media
            && self.p.media(old.media).ok() == next.media(new.media).ok()
            && self
                .p
                .video_point_us(old, a, self.head)
                .abs_diff(next.video_point_us(new, b, self.head))
                <= 1000
    }

    // Across branches, numbers can be reassigned to unrelated items,
    // layers and sources. Check pending work even after deselection.
    pub(super) fn reconcile_items(&mut self, prior: Option<&Project>, shared: SharedItems) {
        use std::collections::{HashMap, HashSet};
        fn pairs<'a, T>(
            old: &'a [T],
            new: &'a [T],
            id: impl Fn(&T) -> Id + 'a,
        ) -> impl Iterator<Item = (&'a T, &'a T)> {
            let old: HashMap<_, _> = old.iter().map(|item| (id(item), item)).collect();
            new.iter()
                .filter_map(move |item| Some((*old.get(&id(item))?, item)))
        }
        let feedback = self.dialog == Some(Dialog::Feedback) || self.review.interrupted;
        let targets = self.selected.is_some() || self.apply_lut_to.is_some() || feedback;
        if targets || !self.shown_overlays.is_empty() {
            let p = &self.p;
            let old = prior.unwrap_or(p);
            let sources: HashSet<_> = pairs(&old.media, &p.media, |m| m.id)
                .filter_map(|(a, b)| (a == b).then_some(b.id))
                .collect();
            let mut ids = HashSet::new();
            let mut retained = 0;
            for (a, b) in pairs(&old.overlays, &p.overlays, |o| o.id) {
                if shared.keeps(b.id) {
                    ids.insert(b.id);
                    // An edit or undo can change an item's text, timing or
                    // row without changing its ID. Its old preview expires.
                    if self.shown_overlays.contains_key(&b.id)
                        && a.media == b.media
                        && b.media.is_none_or(|id| sources.contains(&id))
                        && a.layer_id == b.layer_id
                        && a.text == b.text
                        && a.subtitle == b.subtitle
                        && a.at_ms == b.at_ms
                        && a.offset_ms == b.offset_ms
                        && a.duration_ms == b.duration_ms
                    {
                        retained += 1;
                    }
                }
            }
            if targets {
                let clips = pairs(&old.clips, &p.clips, |c| c.id).map(|(_, b)| b.id);
                let sounds = pairs(&old.sounds, &p.sounds, |s| s.id).map(|(_, b)| b.id);
                ids.extend(clips.chain(sounds).filter(|&id| shared.keeps(id)));
            }
            // Let the import finish in the library if its video disappeared.
            self.apply_lut_to = self.apply_lut_to.filter(|id| ids.contains(id));
            if feedback {
                self.review.reconcile(p, shared, &ids);
            }
            if let Some(id) = self.selected {
                self.extra.retain(|id| ids.contains(id));
                if !ids.contains(&id) {
                    self.selected = self.extra.pop_first();
                }
            }
            if retained < self.shown_overlays.len() {
                self.discard_preview();
            }
        }
        if self.selected.is_none() {
            self.extra.clear();
        }
        if self
            .focused
            .is_some_and(|id| self.p.media(id).is_err() && self.p.position(id).is_none())
        {
            self.focused = None;
        }
    }

    pub(super) fn choose(&mut self, ids: Vec<Id>, jump: bool) {
        self.rail.lost_selection = false;
        self.rail.layer_focus = None;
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
        self.rail.lost_selection = false;
        self.rail.layer_focus = None;
        if range && let Some(anchor) = self.selected {
            let mut row = if self.p.clips.iter().any(|c| c.id == anchor) {
                self.p
                    .positions()
                    .map(|(ms, c)| (ms, c.id))
                    .collect::<Vec<_>>()
            } else if self.p.sounds.iter().any(|a| a.id == anchor) {
                self.p.sounds.iter().map(|a| (a.at_ms, a.id)).collect()
            } else {
                let layer = self
                    .p
                    .overlays
                    .iter()
                    .find(|o| o.id == anchor)
                    .map(|o| o.layer_id);
                self.p
                    .overlays
                    .iter()
                    .filter(|o| Some(o.layer_id) == layer)
                    .map(|o| (o.at_ms, o.id))
                    .collect()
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
        if matches!(action, Action::Cut | Action::Delete | Action::PasteGrade)
            && self.p.layers.iter().any(|l| l.locked)
            && self
                .p
                .overlays
                .iter()
                .any(|o| self.is_selected(o.id) && self.p.layer(o.layer_id).is_ok_and(|l| l.locked))
        {
            return false;
        }
        match action {
            Action::Clear => self.selected.is_some() || self.rail.layer_focus.is_some(),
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
                let locked = self.p.locked_layers();
                self.choose(
                    self.p
                        .clips
                        .iter()
                        .map(|c| c.id)
                        .chain(self.p.sounds.iter().map(|a| a.id))
                        .chain(
                            self.p
                                .overlays
                                .iter()
                                .filter(|o| !locked.contains(&o.layer_id))
                                .map(|o| o.id),
                        )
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
                #[cfg(all(feature = "ui-test", windows))]
                let test = self.layer_test.is_some();
                #[cfg(not(feature = "ui-test"))]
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
                    Bundle::capture(&self.p, &ids)?.paste_in_editor(&mut self.p, None, None)?
                } else {
                    let target = self.layer_for_insert();
                    let bundle = self
                        .clipboard
                        .saved
                        .as_ref()
                        .context(tr("Kopier et klipp først", "Copy a clip first"))?;
                    bundle.paste_in_editor(&mut self.p, Some(self.head), target)?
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
        self.insert_text(text)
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
