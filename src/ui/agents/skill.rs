//! Choose a project skill independently of MCP registration and movie sharing.
use super::{Agent, caption, platform};
use crate::{language::tr, ui::style::*};
use anyhow::Result;
use eframe::egui::*;
use egui_phosphor::regular as i;
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Setup {
    info: bool,
    checked: Option<Instant>,
    clients: Vec<Client>,
}

struct Client {
    agent: Agent,
    installed: Result<bool>,
    pending: bool,
    failure: Option<anyhow::Error>,
}

impl Setup {
    fn refresh(&mut self, root: &Path) {
        if self
            .checked
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        if self.clients.is_empty() {
            self.clients.extend(Agent::ALL.map(|agent| Client {
                agent,
                installed: Ok(false),
                pending: false,
                failure: None,
            }));
        }
        for client in &mut self.clients {
            client.installed = client.agent.skill_installed(root);
            if !matches!(client.installed, Ok(false)) {
                client.pending = false;
                client.failure = None;
            }
        }
        self.checked = Some(Instant::now());
    }

    // Return true to use the same project folder picker as MCP settings.
    pub(super) fn show(&mut self, ui: &mut Ui, root: Option<&Path>) -> bool {
        if let Some(root) = root {
            self.refresh(root);
        }
        let mut choose = false;
        Frame::new()
            .stroke(Stroke::new(1., BORDER))
            .inner_margin(Margin::symmetric(13, 9))
            .corner_radius(8)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Fjordcut skill").font(bold(15.)).color(MAIN));
                    ui.add_space(9.);
                    if root.is_some() {
                        self.choices(ui);
                    } else {
                        choose = ui.link(tr("Velg prosjektmappe", "Choose project folder")).clicked();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let more = ui.link(if self.info {
                            tr("Skjul info", "Hide info")
                        } else {
                            tr("Mer info", "More info")
                        });
                        #[cfg(all(feature = "ui-test", not(windows)))]
                        ui.ctx().data_mut(|d| d.insert_temp(Id::new("skill-info"), more.rect));
                        if more.clicked() {
                            self.info = !self.info;
                        }
                    });
                });
                if self.info {
                    ui.label(tr(
                        "Veiledningen hjelper agenten å velge scener, bygge en historie, matche farger og mikse lyd. Den viser også hvordan agenten kan finne musikk og klippe til takten.",
                        "The guide helps your agent choose shots, shape the story, match colors and mix sound. It also explains how to find music and cut to the beat.",
                    ));
                    caption(ui, tr(
                        "Når du trykker Installer, lagres veiledningen bare i prosjektmappen. Velg Koble til under MCP-innstillinger for å gi agenten tilgang til filmen.",
                        "Click Install to save the guide in this project folder only. Choose Connect in MCP settings to give your agent access to the movie.",
                    ));
                    caption(ui, tr(
                        "Åpne mappen i en ny økt. Skriv $fjordcut i Codex eller /fjordcut i Claude Code og legg til oppdraget ditt, for eksempel «Lag et grovklipp på 30 sekunder med rolig musikk».",
                        "Open the folder in a new session. Type $fjordcut in Codex or /fjordcut in Claude Code, then add a request like “Make a 30-second rough cut with calm music.”",
                    ));
                }
                if let Some(root) = root {
                    for client in &mut self.clients {
                        if client.pending || !matches!(client.installed, Ok(false)) {
                            ui.push_id(client.agent.name(), |ui| client.destination(ui, root));
                        }
                    }
                    if self.info || self.clients.iter().any(|c| c.pending || c.installed.is_err()) {
                        choose = ui.link(tr("Bytt prosjektmappe", "Change project folder")).clicked();
                    }
                }
            });
        choose
    }

    fn choices(&mut self, ui: &mut Ui) {
        if self
            .clients
            .iter()
            .all(|client| matches!(client.installed, Ok(false)))
        {
            caption(ui, tr("Installer for", "Install for"));
        }
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_stroke = Stroke::new(1., SUB);
        widgets.inactive.corner_radius = 3.into();
        widgets.hovered.corner_radius = 3.into();
        widgets.active.corner_radius = 3.into();
        for client in &mut self.clients {
            let name = client.agent.name();
            match client.installed {
                Ok(false) => {
                    let choice = ui
                        .checkbox(&mut client.pending, name)
                        .on_hover_text(tr("Vis installasjonssted", "Show install location"));
                    #[cfg(all(feature = "ui-test", not(windows)))]
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(Id::new(("skill", name)), choice.rect));
                    if choice.changed() {
                        client.failure = None;
                    }
                }
                Ok(true) => {
                    ui.colored_label(ACCENT, format!("{} {name}", i::CHECK_CIRCLE));
                }
                Err(_) => {
                    ui.colored_label(ALERT, format!("{} {name}", i::WARNING));
                }
            }
        }
    }
}

impl Client {
    fn destination(&mut self, ui: &mut Ui, root: &Path) {
        let path = self.agent.skill_path(root);
        let full = path.display().to_string();
        ui.separator();
        ui.add(
            Label::new(RichText::new(&full).font(mono(12.)).color(SOFT))
                .wrap()
                .selectable(true),
        );
        ui.horizontal(|ui| {
            ui.strong(self.agent.name());
            if matches!(self.installed, Ok(true)) {
                ui.colored_label(ACCENT, tr("Installert", "Installed"));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.pending {
                    let rect = ui.allocate_space(vec2(120., 32.)).1;
                    #[cfg(all(feature = "ui-test", not(windows)))]
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(Id::new("skill-install"), rect));
                    if action(
                        ui,
                        rect,
                        i::DOWNLOAD_SIMPLE,
                        tr("Installer", "Install"),
                        Btn::Primary,
                    )
                    .clicked()
                    {
                        self.failure = self.agent.install_skill(root).err();
                        if self.failure.is_none() {
                            self.installed = Ok(true);
                            self.pending = false;
                        }
                    }
                } else if matches!(self.installed, Ok(true))
                    && ui.link(tr("Vis i mappe", "Show in folder")).clicked()
                {
                    platform::reveal(&path.join("SKILL.md"));
                }
                ui.add_space(5.);
                if ui.link(tr("Kopier sti", "Copy path")).clicked() {
                    ui.ctx().copy_text(full);
                }
            });
        });
        if let Some(e) = self
            .failure
            .as_ref()
            .or_else(|| self.installed.as_ref().err())
        {
            ui.colored_label(ALERT, e.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(out: &FullOutput, text: &str) -> Option<Pos2> {
        out.shapes.iter().find_map(|shape| match &shape.shape {
            Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
            _ => None,
        })
    }

    #[test]
    fn previewing_a_skill_is_read_only_until_install_is_clicked() -> Result<()> {
        let ctx = Context::default();
        theme(&ctx);
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("Fjell og sjø");
        std::fs::create_dir(&root)?;
        let path = Agent::Codex.skill_path(&root).display().to_string();
        let mut setup = Setup::default();
        let mut frame = |events| {
            ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(527.);
                        assert!(!setup.show(ui, Some(&root)));
                    });
                },
            )
        };
        let mut click = |label: &str| {
            let out = frame(vec![]);
            let pos = find(&out, label).unwrap_or_else(|| panic!("Missing {label}"));
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(vec![Event::PointerMoved(pos), button(true), button(false)])
        };
        let out = click(tr("Mer info", "More info"));
        assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
            if t.galley.text().contains("$fjordcut") && t.galley.text().contains("/fjordcut"))));
        assert!(find(&out, "Fjordcut skill").is_some());
        let install = tr("Installer", "Install");
        assert!(find(&out, install).is_none());
        let out = click("Codex");
        assert!(find(&out, &path).is_some() && find(&out, install).is_some());
        let out = click(tr("Kopier sti", "Copy path"));
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, OutputCommand::CopyText(value) if value == &path))
        );
        let out = click("Codex");
        assert!(find(&out, install).is_none());
        assert_eq!(root.read_dir()?.count(), 0);
        click("Codex");
        click(install);
        assert!(Agent::Codex.skill_installed(&root)?);
        assert!(!root.join(".claude").exists());
        assert_eq!(root.read_dir()?.count(), 1);
        let out = click(tr("Skjul info", "Hide info"));
        assert!(find(&out, tr("Installert", "Installed")).is_some());
        assert!(find(&out, &path).is_some());
        assert!(find(&out, install).is_none());
        Ok(())
    }
}
