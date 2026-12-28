//! Per-device playhead and zoom live separately from the shared edit. Merely
//! looking around the timeline must never bump a revision or invalidate
//! the agent's draft. Named versions are ordinary independent project files.
use super::{Dialog, Editor, platform, state_folder, style::*};
use crate::{
    language::{tr, translated},
    model::{Id, Ms},
    versions::Version,
};
use anyhow::{Context as _, Result};
use eframe::egui::*;
use egui_phosphor::regular as i;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, time::Instant};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Position {
    project: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_folder: Option<PathBuf>,
    revision: u64,
    head: Ms,
    selected: Option<Id>,
    zoom: f32,
    scroll: f32,
}

impl Position {
    fn read() -> Vec<Self> {
        fs::read(state_folder().join("positions.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn store(&self) -> Result<()> {
        let dir = state_folder();
        fs::create_dir_all(&dir)?;
        let mut items = Self::read();
        items.retain(|v| v.project != self.project);
        items.insert(0, self.clone());
        items.truncate(8);
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer(&mut file, &items)?;
        file.persist(dir.join("positions.json"))?;
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Workspace {
    last: Option<Position>,
    checked: Option<Instant>,
    versions: Vec<Version>,
    pub(super) name: String,
    pub(super) project_name: Option<String>,
    focus: bool,
}

impl Editor {
    pub(super) fn restore_position(&mut self) {
        self.workspace = Default::default();
        let Some(store) = &self.store else { return };
        if let Some(v) = Position::read()
            .into_iter()
            .find(|p| p.project == store.path)
        {
            // A client can finish the cut while the editor is closed. Keep
            // the chosen folder across revisions, but reset the playhead.
            if let Some(folder) = &v.agent_folder
                && folder.is_absolute()
                && folder.parent().is_some()
                && store.path.starts_with(folder)
                && folder.is_dir()
            {
                self.root = folder.clone();
            }
            if v.revision != self.revision {
                return;
            }
            self.head = v.head.clamp(0, self.p.duration());
            self.selected = v.selected.filter(|&id| self.p.position(id).is_some());
            self.rail.zoom = v.zoom.clamp(1., 25_000.);
            self.rail.scroll = v.scroll.max(0.);
            self.workspace.last = Some(v);
        }
    }

    pub(super) fn remember_position(&mut self, force: bool) {
        let Some(store) = &self.store else { return };
        if self.dirty
            || self.rail.engaged()
            || (!force
                && (self.playing
                    || self.pointer_busy()
                    || self
                        .workspace
                        .checked
                        .is_some_and(|t| t.elapsed().as_secs() < 2)))
        {
            return;
        }
        self.workspace.checked = Some(Instant::now());
        let pos = Position {
            project: store.path.clone(),
            agent_folder: (store.path.starts_with(&self.root)
                && store.path.parent() != Some(&self.root))
            .then(|| self.root.clone()),
            revision: self.revision,
            head: self.head,
            selected: self.selected,
            zoom: self.rail.zoom,
            scroll: self.rail.scroll,
        };
        if self.workspace.last.as_ref() != Some(&pos) && pos.store().is_ok() {
            self.workspace.last = Some(pos);
        }
    }

    pub(super) fn show_versions(&mut self) -> Result<()> {
        self.pause();
        self.save()?;
        let Some(store) = self.store.as_ref() else {
            return Ok(());
        };
        self.workspace.versions = store.versions()?;
        self.workspace.focus = true;
        self.show_dialog(Dialog::Versions);
        Ok(())
    }

    fn save_version(&mut self) -> Result<()> {
        self.save()?;
        let store = self
            .store
            .as_ref()
            .context(tr("Åpne et prosjekt", "Open a project"))?;
        let saved = store.save_version(self.revision, &self.workspace.name, |_| Ok(()))?;
        self.workspace.name.clear();
        self.workspace.versions.insert(0, saved);
        self.workspace.focus = true;
        self.notify(tr("Arbeidsversjon lagret", "Version saved"));
        Ok(())
    }

    fn restore_version(&mut self, version: &Version) -> Result<()> {
        self.save()?;
        let store = self
            .store
            .as_ref()
            .context(tr("Åpne et prosjekt", "Open a project"))?;
        let p = store.version(&version.file)?.load()?.project;
        let snap = store.save_from(self.revision, Some(&self.p), p)?;
        self.selected = None;
        self.rail = Default::default();
        self.head = 0;
        self.accept(snap, true);
        self.dialog = None;
        self.notify(translated!(
            "Gjenopprettet «{}»   ·   Angre {}",
            "Restored “{}”   ·   Undo {}",
            version.name,
            crate::language::hint!("⌘Z")
        ));
        Ok(())
    }

    pub(super) fn versions_modal(&mut self, ui: &mut Ui) {
        ui.label(RichText::new(tr(
            "Prosjektet lagres automatisk. Ta vare på en egen versjon før du endrer klipp eller farger.",
            "Your project saves automatically. Keep a separate version before trying a new cut or grade.")).color(SOFT));
        ui.add_space(10.);
        let mut save = false;
        ui.horizontal(|ui| {
            let entry = ui.add_sized(
                [ui.available_width() - 130., 36.],
                text_field(ui, "version_label", &mut self.workspace.name, false)
                    .hint_text(tr("F.eks. Første grovklipp", "e.g. First rough cut"))
                    .char_limit(48)
                    .vertical_align(Align::Center)
                    .margin(Margin::symmetric(10, 6))
                    .font(body(15.)),
            );
            if self.workspace.focus {
                entry.request_focus();
                self.workspace.focus = false;
            }
            let enabled = !self.workspace.name.trim().is_empty();
            if entry.lost_focus() && enabled && ui.input(|i| i.key_pressed(Key::Enter)) {
                save = true;
            }
            let r = ui.allocate_space(vec2(ui.available_width(), 36.)).1;
            save |= action(
                ui,
                r,
                i::FLOPPY_DISK,
                tr("Lagre", "Save"),
                if enabled { Btn::Primary } else { Btn::Disabled },
            )
            .clicked()
                && enabled;
        });
        if save {
            self.perform(Self::save_version);
        }
        ui.add_space(9.);
        ui.separator();
        ui.add_space(4.);
        let mut restore = None;
        let mut reveal = None;
        if self.workspace.versions.is_empty() {
            ui.add_space(10.);
            ui.label(
                RichText::new(tr(
                    "Ingen navngitte versjoner ennå",
                    "No named versions yet",
                ))
                .color(SUB),
            );
            ui.add_space(10.);
        } else {
            ScrollArea::vertical()
                .max_height(265.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for v in &self.workspace.versions {
                        ui.push_id(&v.file, |ui| {
                            let row = ui.allocate_space(vec2(ui.available_width(), 61.)).1;
                            let width = row.width() - 171.;
                            fit_text(
                                ui,
                                inside(row, 2., 7., width, 22.),
                                &v.name,
                                bold(15.),
                                MAIN,
                            );
                            text(
                                ui,
                                pos2(row.left() + 2., row.top() + 42.),
                                Align2::LEFT_CENTER,
                                format!("{}   ·   r{}", v.saved, v.revision),
                                mono(12.),
                                SUB,
                            );
                            if tool(
                                ui,
                                inside(row, width + 4., 14., 31., 32.),
                                i::FOLDER_OPEN,
                                crate::language::hint!(
                                    "Vis versjonen i Finder",
                                    "Reveal in Finder"
                                ),
                                false,
                                true,
                            ) {
                                reveal = Some(v.file.clone());
                            }
                            if action(
                                ui,
                                inside(row, width + 41., 13., 129., 34.),
                                i::ARROW_COUNTER_CLOCKWISE,
                                tr("Gjenopprett", "Restore"),
                                Btn::Soft,
                            )
                            .clicked()
                            {
                                restore = Some(v.clone());
                            }
                            line(ui, row);
                        });
                    }
                });
        }
        if let Some(file) = reveal {
            self.perform(|s| {
                if let Some(store) = &s.store {
                    platform::reveal(&store.version(&file)?.path);
                }
                Ok(())
            });
        }
        if let Some(v) = restore {
            self.perform(|s| s.restore_version(&v));
        }
        ui.add_space(8.);
        ui.label(
            RichText::new(crate::language::hint!(
                "Versjonene deler originalfilene. Du kan angre en gjenoppretting med ⌘Z.",
                "Versions share source files. Undo a restore with ⌘Z.",
            ))
            .size(13.)
            .color(SUB),
        );
    }
}
