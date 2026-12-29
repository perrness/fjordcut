//! Claude owns installation and configuration. Sharing a movie is a separate action.
use super::{caption, platform};
use crate::{
    agents::extension::{self, Installation},
    language::tr,
    ui::style::*,
};
use anyhow::Result;
use eframe::egui::*;
use egui_phosphor::regular as i;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Setup {
    status: Installation,
    checked: Option<Instant>,
    bundle: Option<PathBuf>,
    help: bool,
    launch_failed: bool,
    copied: Option<Instant>,
}

impl Setup {
    fn refresh(&mut self, ctx: &Context) {
        // Approval and removal both happen in Claude, possibly with this panel open.
        let interval = Duration::from_secs(2);
        ctx.request_repaint_after(interval);
        if self.checked.is_some_and(|t| t.elapsed() < interval) {
            return;
        }
        self.set_status(extension::installation());
    }

    fn set_status(&mut self, status: Installation) {
        if status != self.status {
            *self = Self {
                status,
                ..Self::default()
            };
        }
        self.checked = Some(Instant::now());
    }

    fn install(&mut self) -> Result<()> {
        let file = extension::create()?;
        let opened = extension::open(&file);
        self.offer(file, opened);
        Ok(())
    }

    fn offer(&mut self, file: PathBuf, opened: bool) {
        self.help = !opened;
        self.launch_failed = !opened;
        self.bundle = Some(file);
        self.copied = None;
    }

    fn show_management(&mut self, opened: bool) {
        // A successful handoff can't confirm which profile Claude opened.
        self.launch_failed = !opened;
        self.help = true;
        self.bundle = None;
        self.copied = None;
    }

    pub(super) fn show(&mut self, ui: &mut Ui, row: Rect, project: bool) -> Result<()> {
        self.refresh(ui.ctx());
        let status = self.status;
        let installed = status != Installation::Missing;
        text(
            ui,
            row.left_center() + vec2(14., if installed { -8. } else { 0. }),
            Align2::LEFT_CENTER,
            "Claude Desktop",
            bold(15.),
            MAIN,
        );
        if installed {
            let label = match status {
                Installation::Disabled => tr("Installert · slått av", "Installed · disabled"),
                Installation::Update => {
                    tr("Installert · må oppdateres", "Installed · update needed")
                }
                _ => tr("Installert", "Installed"),
            };
            text(
                ui,
                row.left_center() + vec2(14., 10.),
                Align2::LEFT_CENTER,
                label,
                body(12.),
                if status == Installation::Installed {
                    ACCENT
                } else {
                    SOFT
                },
            );
        }
        let setup = inside(
            row,
            row.width() - if project { 265. } else { 139. },
            7.,
            122.,
            34.,
        );
        if installed {
            if action(
                ui,
                setup,
                i::ARROW_SQUARE_OUT,
                tr("Administrer", "Manage"),
                Btn::Quiet,
            )
            .on_hover_text(tr(
                "Åpne Innstillinger → Skrivebordsapp → Utvidelser i Claude og velg Konfigurer ved Fjordcut.",
                "In Claude, go to Settings → Desktop app → Extensions and choose Configure next to Fjordcut.",
            ))
            .clicked()
            {
                self.show_management(extension::manage());
            }
        } else if action(
            ui,
            setup,
            i::DOWNLOAD_SIMPLE,
            tr("Installer", "Install"),
            Btn::Quiet,
        )
        .clicked()
        {
            self.install()?;
        }
        #[cfg(feature = "ui-test")]
        ui.ctx().data_mut(|d| {
            let key = if installed {
                "manage-claude"
            } else {
                "install-claude"
            };
            d.insert_temp(Id::new(key), setup);
        });
        if status == Installation::Update {
            let update = ui.horizontal_wrapped(|ui| {
                caption(
                    ui,
                    tr(
                        "Fjordcut er flyttet eller utvidelsen er utdatert.",
                        "Fjordcut moved or the extension is out of date.",
                    ),
                );
                ui.link(tr("Oppdater utvidelsen", "Update extension"))
                    .clicked()
            });
            if update.inner {
                self.install()?;
            }
        } else if status == Installation::Disabled && !self.help {
            caption(
                ui,
                tr(
                    "Velg Administrer og deretter Konfigurer ved Fjordcut for å slå på utvidelsen.",
                    "Choose Manage, then Configure next to Fjordcut to enable the extension.",
                ),
            );
        }
        self.instructions(ui)
    }

    fn instructions(&mut self, ui: &mut Ui) -> Result<()> {
        let Some(file) = &self.bundle else {
            if self.help {
                caption(
                    ui,
                    tr(
                        "Åpne Claude → Innstillinger → Skrivebordsapp → Utvidelser. Velg Konfigurer ved Fjordcut.",
                        "In Claude → Settings → Desktop app, click Manage next to Extensions. Choose Configure next to Fjordcut.",
                    ),
                );
                let create = ui.horizontal_wrapped(|ui| {
                    let create = self.status != Installation::Update
                        && ui
                            .link(tr(
                                "Lag ny installasjonsfil",
                                "Create new installation file",
                            ))
                            .on_hover_text(tr(
                                "Bruk dette hvis Fjordcut mangler i listen i Claude.",
                                "Use this if Fjordcut is missing from Claude’s list.",
                            ))
                            .clicked();
                    if ui.link(tr("Skjul hjelp", "Hide help")).clicked() {
                        self.help = false;
                    }
                    create
                });
                if create.inner {
                    self.bundle = Some(extension::create()?);
                }
            }
            return Ok(());
        };
        ui.horizontal_wrapped(|ui| {
            caption(
                ui,
                tr(
                    "Fullfør installasjonen i Claude Desktop.",
                    "Finish installing in Claude Desktop.",
                ),
            );
            if ui
                .link(if self.help {
                    tr("Skjul hjelp", "Hide help")
                } else {
                    tr("Vis hjelp", "Show help")
                })
                .clicked()
            {
                self.help = !self.help;
            }
            if ui
                .link(tr("Vis Fjordcut.mcpb", "Show Fjordcut.mcpb"))
                .clicked()
            {
                platform::reveal(file);
            }
        });
        if !self.help {
            return Ok(());
        }
        if self.launch_failed {
            caption(
                ui,
                tr(
                    "Fjordcut kunne ikke åpne Claude Desktop automatisk.",
                    "Fjordcut couldn’t open Claude Desktop automatically.",
                ),
            );
        }
        if cfg!(windows) {
            caption(
                ui,
                tr(
                    "Åpne Claude fra Start-menyen. Du trenger ikke finne Claude.exe.",
                    "Open Claude from the Start menu. You don’t need to locate Claude.exe.",
                ),
            );
        }
        caption(
            ui,
            tr(
                "1. Gå til Innstillinger → Skrivebordsapp → Utvidelser i Claude.\n2. Dra Fjordcut.mcpb til Utvidelser og godkjenn i Claude.",
                "1. In Claude, go to Settings → Desktop app. Click Manage next to Extensions.\n2. Drag Fjordcut.mcpb onto Extensions and approve in Claude.",
            ),
        );
        caption(
            ui,
            if cfg!(windows) {
                tr(
                    "Du kan også velge Avanserte innstillinger → Installer utvidelse og lime inn filstien i «Filnavn».",
                    "Or choose Advanced settings → Install Extension and paste the path into File name.",
                )
            } else {
                tr(
                    "Du kan også velge Avanserte innstillinger → Installer utvidelse, trykke ⇧⌘G og lime inn filstien.",
                    "Or choose Advanced settings → Install Extension, press ⇧⌘G and paste the file path.",
                )
            },
        );
        ui.horizontal_wrapped(|ui| {
            let copied = self
                .copied
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
            if ui
                .link(if copied {
                    tr("Filsti kopiert", "Path copied")
                } else {
                    tr("Kopier filsti", "Copy file path")
                })
                .on_hover_text(file.display().to_string())
                .clicked()
            {
                ui.ctx().copy_text(file.display().to_string());
                self.copied = Some(Instant::now());
            }
            if !self.launch_failed
                && ui
                    .link(tr("Åpne Utvidelser i Claude", "Open Extensions in Claude"))
                    .clicked()
            {
                self.launch_failed = !extension::manage();
            }
            ui.hyperlink_to(
                tr("Last ned Claude Desktop", "Download Claude Desktop"),
                "https://claude.com/download",
            );
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &Context, setup: &mut Setup, events: Vec<Event>) -> FullOutput {
        // Use the injected state even if the test machine has Claude installed.
        setup.checked = Some(Instant::now());
        ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(527.);
                    let row = ui.allocate_space(vec2(ui.available_width(), 48.)).1;
                    setup.show(ui, row, true).unwrap();
                });
            },
        )
    }

    fn label(output: &FullOutput, label: &str) -> Option<Pos2> {
        output.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect().center()),
            _ => None,
        })
    }

    #[test]
    fn manage_again_after_creating_a_file_restores_configuration_and_recovery() {
        let ctx = Context::default();
        theme(&ctx);
        let mut setup = Setup::default();
        for status in [Installation::Installed, Installation::Disabled] {
            setup.set_status(status);
            for opened in [true, false] {
                setup.show_management(opened);
                setup.bundle = Some(PathBuf::from("Fjordcut.mcpb"));
                setup.copied = Some(Instant::now());
                setup.set_status(status);
                setup.show_management(opened);
                let out = frame(&ctx, &mut setup, vec![]);
                assert!(
                    label(
                        &out,
                        tr("Lag ny installasjonsfil", "Create new installation file")
                    )
                    .is_some()
                );
                assert!(label(&out, tr("Vis Fjordcut.mcpb", "Show Fjordcut.mcpb")).is_none());
                assert!(setup.copied.is_none());
            }
        }
    }

    #[test]
    fn help_copies_the_generated_path_and_approval_replaces_install_with_manage() {
        let ctx = Context::default();
        theme(&ctx);
        let mut setup = Setup::default();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Sjøen & film 🌊/Fjordcut.mcpb");
        let install = tr("Installer", "Install");
        let manage = tr("Administrer", "Manage");
        let copy = tr("Kopier filsti", "Copy file path");
        let link = tr("Åpne Utvidelser i Claude", "Open Extensions in Claude");
        let manual = tr("Lag ny installasjonsfil", "Create new installation file");

        setup.offer(file.clone(), false);
        let out = frame(&ctx, &mut setup, vec![]);
        assert!(label(&out, install).is_some() && label(&out, manage).is_none());
        assert!(label(&out, link).is_none());
        let pos = label(&out, copy).unwrap();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let out = frame(
            &ctx,
            &mut setup,
            vec![Event::PointerMoved(pos), button(true), button(false)],
        );
        assert!(out.platform_output.commands.iter().any(
            |cmd| matches!(cmd, OutputCommand::CopyText(value) if value == file.to_str().unwrap())
        ));

        setup.offer(file, true);
        let out = frame(&ctx, &mut setup, vec![]);
        assert!(label(&out, tr("Vis hjelp", "Show help")).is_some());
        assert!(label(&out, manage).is_none());
        setup.help = true;
        let out = frame(&ctx, &mut setup, vec![]);
        assert!(label(&out, link).is_some());
        for status in [
            Installation::Installed,
            Installation::Disabled,
            Installation::Update,
        ] {
            setup.set_status(status);
            let out = frame(&ctx, &mut setup, vec![]);
            assert!(label(&out, install).is_none() && label(&out, manage).is_some());
            assert!(label(&out, manual).is_none());
            assert!(label(&out, tr("Vis Fjordcut.mcpb", "Show Fjordcut.mcpb")).is_none());
            assert_eq!(
                label(&out, tr("Oppdater utvidelsen", "Update extension")).is_some(),
                status == Installation::Update
            );
            for opened in [true, false] {
                setup.show_management(opened);
                let out = frame(&ctx, &mut setup, vec![]);
                assert_eq!(
                    label(&out, manual).is_some(),
                    status != Installation::Update
                );
            }
        }
        setup.set_status(Installation::Missing);
        let out = frame(&ctx, &mut setup, vec![]);
        assert!(label(&out, install).is_some() && label(&out, manage).is_none());
    }
}
