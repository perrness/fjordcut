use super::{Editor, chrome::btn, platform, style::*};
use crate::{
    language::{tr, translated},
    model::{Id, Media},
    relink,
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::*;
use egui_phosphor::regular as i;
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Links {
    pub found: Vec<relink::Match>,
    pending: Vec<Media>,
}

impl Links {
    pub fn find(sources: &[Media], id: Option<Id>, target: PathBuf) -> Result<Self> {
        if let Some(id) = id {
            let src = sources
                .iter()
                .find(|m| m.id == id)
                .context(tr("Ukjent kilde", "Unknown source"))?;
            return Ok(Self {
                found: vec![relink::Match::probe(src, &target)?],
                pending: vec![],
            });
        }
        let missing = sources
            .iter()
            .filter(|m| !m.path.is_absolute() || !m.path.is_file())
            .collect::<Vec<_>>();
        let found = relink::folder(&missing, &target, |path| Ok(crate::files::canonical(path)?))?;
        let pending = missing
            .into_iter()
            .filter(|m| !found.iter().any(|r| r.before.id == m.id))
            .cloned()
            .collect();
        Ok(Self { found, pending })
    }
}

impl Editor {
    pub(super) fn choose_link(&mut self, id: Option<Id>) -> Result<()> {
        ensure!(
            !self.importing,
            tr("Vent til importen er ferdig", "Wait for import to finish")
        );
        self.pause();
        let mode = if id.is_some() { "relink" } else { "folder" };
        if let Some(target) = platform::panel(mode, self.folder(), "")?.into_iter().next() {
            self.find_links(id, target)?;
        }
        Ok(())
    }
    pub(super) fn find_links(&mut self, id: Option<Id>, target: PathBuf) -> Result<()> {
        self.save()?;
        self.importing = true;
        self.import_file = None;
        self.dialog = None;
        self.workers.find_links(self.p.media.clone(), id, target);
        Ok(())
    }

    pub(super) fn apply_links(&mut self) -> Result<()> {
        relink::apply(&mut self.p, &self.links.found)?;
        let count = self.links.found.len();
        self.links = Default::default();
        self.dialog = None;
        self.asked.clear();
        self.looks.clear();
        self.pending_looks = None;
        self.skim_frame = None;
        self.skim_request = None;
        self.cache_media();
        self.change(true);
        self.notify(translated!(
            "Koblet til {count} filer   ·   Angre {}",
            "Relinked {count} files   ·   Undo {}",
            crate::language::hint!("⌘Z")
        ));
        Ok(())
    }

    pub(super) fn links_modal(&mut self, ui: &mut Ui) {
        let n = self.links.found.len();
        let left = self.links.pending.len();
        if n == 0 && left == 0 {
            ui.label(tr(
                "Alle originalene finnes på de lagrede stedene.",
                "All originals are at their saved locations.",
            ));
            return;
        }
        ui.label(
            RichText::new(translated!(
                "{n} funnet   ·   {left} mangler",
                "{n} found   ·   {left} missing"
            ))
            .color(SOFT),
        );
        ui.add_space(4.);
        ui.separator();
        ScrollArea::vertical()
            .max_height(262.)
            .auto_shrink([false, true])
            .show_rows(ui, 54., n + left, |ui, range| {
                for index in range {
                    let row = ui.allocate_space(vec2(ui.available_width(), 54.)).1;
                    let (file, detail, found) = if let Some(m) = self.links.found.get(index) {
                        (&m.before, &m.after.path, true)
                    } else {
                        let source = &self.links.pending[index - n];
                        (source, &source.path, false)
                    };
                    icon(
                        ui,
                        row.left_center() + vec2(12., 0.),
                        if found { i::LINK } else { i::LINK_BREAK },
                        19.,
                        if found { ACCENT } else { ALERT },
                    );
                    fit_text(
                        ui,
                        inside(row, 34., 5., row.width() - 34., 20.),
                        file.name(),
                        bold(14.),
                        MAIN,
                    );
                    let location = detail.display().to_string();
                    fit_text(
                        ui,
                        inside(row, 34., 27., row.width() - 34., 19.),
                        &location,
                        body(12.),
                        SUB,
                    );
                    ui.interact(row, ui.id().with(index), Sense::hover())
                        .on_hover_text(location);
                    line(ui, row);
                }
            });
        ui.add_space(8.);
        ui.label(RichText::new(tr(
            "Sjekk at filene stemmer. Bare filstiene i prosjektet endres. For filer med nytt navn, høyreklikk i biblioteket og velg «Koble til original».",
            "Check the files before relinking. This only updates references in the project. For renamed files, right-click in the library and choose “Relink original”." )).color(SOFT));
        ui.add_space(8.);
        if n > 0 {
            if btn(
                ui,
                i::LINK,
                tr("Koble til filene som ble funnet", "Relink matched files"),
                Btn::Primary,
            ) {
                self.perform(Self::apply_links);
            }
        } else if btn(
            ui,
            i::FOLDER_OPEN,
            tr("Velg en annen mappe", "Choose another folder"),
            Btn::Soft,
        ) {
            self.perform(|s| s.choose_link(None));
        }
    }
}
