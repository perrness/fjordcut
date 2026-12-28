//! Project-scoped MCP setup and the explicit "run open comments" action.
use super::{Dialog, Editor, platform, style::*};
use crate::{
    agents::{Agent, Link, Run},
    feedback,
    language::{tr, translated},
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::*;
use egui_phosphor::regular as i;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Panel {
    chosen: bool,
    refreshed: Option<Instant>,
    clients: Vec<Result<Link>>,
    pub run: Option<Run>,
    outcome: Option<(bool, String)>,
    round: Option<Round>,
}

#[derive(Clone, Copy)]
pub(super) struct Round {
    count: usize,
    pub undone: bool,
}

impl Panel {
    pub fn clear_outcome(&mut self) {
        self.outcome = None;
        self.round = None;
    }
}

fn caption(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).color(SUB).size(13.));
}

impl Editor {
    pub(super) fn mcp_project(&self) -> Option<&Path> {
        let project = self.store.as_ref()?.path.strip_prefix(&self.root).ok()?;
        self.p
            .media
            .iter()
            .all(|m| m.path.starts_with(&self.root))
            .then_some(project)
    }

    fn registered(folder: &Path) -> bool {
        Agent::ALL
            .into_iter()
            .any(|a| matches!(a.link(folder), Ok(Link::Ready | Link::Moved)))
    }

    // Never search parent folders for settings or add a server just because
    // a project was opened. A manually configured client may have no
    // Fjordcut marker. The chosen folder still defines its relative paths.
    pub(super) fn connected_folder(&self, project: &Path) -> Option<PathBuf> {
        self.prefs
            .agent_folder
            .as_ref()
            .filter(|root| root.is_absolute() && project.starts_with(root))
            .cloned()
    }

    fn pick_root(&mut self) -> Result<()> {
        if let Some(path) = platform::panel("folder", Some(&self.root), "")?
            .into_iter()
            .next()
        {
            self.choose_agent_folder(&path)?;
        }
        Ok(())
    }

    pub(super) fn choose_agent_folder(&mut self, path: &Path) -> Result<()> {
        self.root = crate::files::canonical(path)?;
        self.agents.chosen = true;
        self.agents.refreshed = None;
        // Remember the explicit choice for nested films without requiring
        // write access to the client's configuration or changing it.
        if self.prefs.agent_folder.as_ref() != Some(&self.root) {
            self.prefs.agent_folder = Some(self.root.clone());
            self.prefs.save()?;
        }
        Ok(())
    }

    pub(super) fn registration(&mut self, agent: Agent, add: bool) -> Result<()> {
        self.save()?;
        self.agents.refreshed = None;
        agent.configure(&self.root, add)?;
        if add {
            self.prefs.agent = Some(agent);
            self.prefs.agent_folder = Some(self.root.clone());
            self.remember_position(true);
            self.prefs.save()?;
        } else if self.prefs.agent_folder.as_ref() == Some(&self.root)
            && !Self::registered(&self.root)
        {
            self.prefs.agent_folder = None;
            self.prefs.save()?;
        }
        self.notify(if add {
            tr(
                "Oppsett lagret. Åpne mappen i en ny klientøkt.",
                "Setup saved. Open this folder in a new client session.",
            )
        } else {
            tr(
                "Oppsett fjernet. Lukk aktive økter i klienten.",
                "Setup removed. Close any active client sessions.",
            )
        });
        Ok(())
    }

    pub(super) fn connect_modal(&mut self, ui: &mut Ui, ctx: &Context) {
        let height = (ctx.content_rect().height() - 148.).max(300.);
        ScrollArea::vertical()
            .id_salt("connect")
            .max_height(height)
            .show(ui, |ui| self.connections(ui, ctx));
    }
    fn connections(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.set_width(ui.available_width() - 9.);
        let selected = self.store.is_some() || self.agents.chosen;
        ui.label(tr("Velg en mappe med prosjektet og alle mediefilene. Agentens MCP-verktøy får tilgang til hele mappen.",
                "Choose a folder containing the project and its media. The agent’s MCP tools can access the entire folder."));
        ui.add_space(3.);
        let row = ui.allocate_space(vec2(ui.available_width(), 52.)).1;
        let folder = if selected {
            self.root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            tr("Velg prosjektmappe", "Choose a project folder").to_owned()
        };
        ui.painter().rect_filled(row, 7, BG);
        let path = inside(row, 12., 0., row.width() - 166., 52.);
        fit_text(
            ui,
            inside(path, 0., 3., path.width(), 23.),
            &folder,
            bold(14.),
            MAIN,
        );
        if selected {
            let full = self.root.display().to_string();
            fit_text(
                ui,
                inside(path, 0., 24., path.width(), 23.),
                &full,
                mono(11.5),
                SUB,
            );
            if hit(ui, "copy_root", path)
                .on_hover_text(format!(
                    "{}
{}",
                    full,
                    tr("Kopier sti", "Copy path")
                ))
                .clicked()
            {
                ctx.copy_text(full);
                self.notify(tr("Mappesti kopiert", "Folder path copied"));
            }
        }
        if action(
            ui,
            inside(row, row.width() - 142., 9., 134., 34.),
            i::FOLDER_OPEN,
            tr("Velg mappe", "Choose folder"),
            Btn::Soft,
        )
        .clicked()
        {
            self.perform(Self::pick_root);
            return;
        }
        let project = self.mcp_project().map(Path::to_owned);
        let outside = self.store.is_some() && project.is_none();
        if outside {
            ui.colored_label(
                ALERT,
                tr(
                    "Prosjektet eller en av filene ligger utenfor denne mappen.",
                    "The project or one of its files is outside this folder.",
                ),
            );
        }
        ui.add_space(4.);
        if self
            .agents
            .refreshed
            .is_none_or(|t| t.elapsed() > Duration::from_secs(2))
        {
            self.agents.clients = Agent::ALL
                .into_iter()
                .map(|a| {
                    if selected {
                        a.link(&self.root)
                    } else {
                        Ok(Link::Missing)
                    }
                })
                .collect();
            self.agents.refreshed = Some(Instant::now());
        }
        for (index, agent) in Agent::ALL.into_iter().enumerate() {
            let state = &self.agents.clients[index];
            let configured = matches!(state, Ok(Link::Ready));
            let moved = matches!(state, Ok(Link::Moved));
            let live = selected && feedback::listening(&self.root.join(agent.config()));
            let name = agent.name();
            let r = ui.allocate_space(vec2(ui.available_width(), 56.)).1;
            let accent = if live {
                ACCENT
            } else if state.is_err() {
                ALERT
            } else {
                SUB
            };
            ui.painter().rect_filled(r, 8, RAISED);
            ui.painter()
                .circle_filled(r.left_center() + vec2(16., 0.), 4., accent);
            text(
                ui,
                r.left_top() + vec2(30., 7.),
                Align2::LEFT_TOP,
                name,
                bold(15.),
                MAIN,
            );
            let status = if moved {
                tr("Flyttet", "Moved")
            } else if live {
                tr("Aktiv økt", "Active session")
            } else if configured {
                tr("Klar", "Configured")
            } else if state.is_err() {
                tr("Sjekk oppsettet", "Check settings")
            } else {
                tr("Prosjektfil", "Project file")
            };
            fit_text(
                ui,
                inside(r, 30., 26., r.width() - 182., 23.),
                &format!("{status}  ·  {}", agent.config()),
                body(12.5),
                accent,
            );
            let allowed = state.is_ok() && selected && (!outside || configured);
            let b = ui
                .push_id(agent.name(), |ui| {
                    action(
                        ui,
                        inside(r, r.width() - 141., 11., 130., 34.),
                        if configured { i::X } else { i::PLUGS_CONNECTED },
                        if configured {
                            tr("Koble fra", "Disconnect")
                        } else if moved {
                            tr("Oppdater sti", "Update path")
                        } else {
                            tr("Koble til", "Connect")
                        },
                        if !allowed {
                            Btn::Disabled
                        } else if configured {
                            Btn::Quiet
                        } else {
                            Btn::Primary
                        },
                    )
                })
                .inner;
            #[cfg(all(feature = "ui-test", not(windows)))]
            self.test.remember_button(agent, b.rect);
            if let Err(e) = state {
                ui.label(RichText::new(e.to_string()).color(ALERT).size(13.));
            }
            if b.clicked() && allowed {
                self.perform(|s| s.registration(agent, !configured));
            }
        }
        ui.add_space(3.);
        caption(
            ui,
            tr(
                "Åpne samme mappe i en ny lokal økt i Codex eller Claude Code. Godkjenn mappen og Fjordcut når klienten spør. Innstillingene i mappen inneholder lokale filstier.",
                "Open the same folder in a new local Codex or Claude Code session. Approve the folder and Fjordcut when prompted. The settings files contain local paths.",
            ),
        );
        if let Some(project) = project {
            ui.add_space(4.);
            ui.separator();
            let listening = self.listening();
            ui.horizontal(|ui| {
                ui.strong(tr(
                    "Kommenter mens du ser filmen",
                    "Give feedback as you watch",
                ));
                if listening {
                    ui.colored_label(ACCENT, tr("●  MCP lytter", "●  MCP listening"));
                }
            });
            caption(
                ui,
                if listening {
                    crate::language::hint!(
                        "Høyreklikk i bildet, skriv og trykk ⌘Enter. Agenten venter nå. Stopp i klienten når du er ferdig.",
                        "Right-click the viewer, type and press ⌘Enter. Your agent is waiting. Stop in your client when done.",
                    )
                } else {
                    crate::language::hint!(
                        "Lim inn lytteprompten i Claude Code eller Codex. Når det står «MCP lytter», høyreklikk i bildet, skriv og trykk ⌘Enter. Agenten kan også behandle åpne kommentarer. Stopp i klienten.",
                        "Paste the prompt into Claude Code or Codex. When you see “MCP listening”, right-click the viewer, type and press ⌘Enter. Your agent can also act on open comments. Stop in your client.",
                    )
                },
            );
            ui.add_space(3.);
            ui.horizontal(|ui| {
                if !listening {
                    self.listen_button(ui, true);
                }
                let r = ui.allocate_space(vec2(ui.available_width(), 34.)).1;
                if action(
                    ui,
                    r,
                    i::CHAT_TEXT,
                    tr("Vis samtaler   ⇧R", "View threads   ⇧R"),
                    Btn::Soft,
                )
                .clicked()
                {
                    self.perform(|s| s.show_feedback(None, true));
                }
            });
            self.edit_brief(ui, ctx, &project);
        } else if self.store.is_none() {
            caption(
                ui,
                tr(
                    "Åpne en film for å kopiere en lytteprompt til Claude Code eller Codex.",
                    "Open a film to copy a listening prompt for Claude Code or Codex.",
                ),
            );
        }
        ui.add_space(4.);
        caption(
            ui,
            tr(
                "MCP kjører lokalt. Klienten din kan sende tekst, filnavn, stillbilder og korte lydutdrag til en KI-tjeneste.",
                "MCP runs locally. Your client may send text, file names, frames and short audio clips to an AI service.",
            ),
        );
    }

    pub(super) fn open_requests(&self) -> usize {
        crate::mcp::review::pending(&self.p).count()
    }

    fn start_review(&mut self, agent: Agent) -> Result<()> {
        ensure!(
            self.agents.run.is_none()
                && self.open_requests() > 0
                && !self.importing
                && self
                    .store
                    .as_ref()
                    .is_none_or(|store| !feedback::listening(&store.path)),
            tr(
                "Kan ikke starte en gjennomgang nå.",
                "Cannot start a review right now."
            )
        );
        self.save()?;
        ensure!(
            self.inode() == self.saved_inode,
            tr(
                "Prosjektet er endret. Åpne det på nytt.",
                "Project changed. Reopen it."
            )
        );
        self.agents.clear_outcome();
        self.agents.run = Some(Run::start(
            agent,
            self.store
                .clone()
                .context(tr("Åpne et prosjekt først", "Open a project first"))?,
            self.p.clone(),
            self.revision,
            self.saved_inode,
            std::mem::take(&mut self.review.frames).then(|| self.root.clone()),
        )?);
        Ok(())
    }

    pub(super) fn cancel_review(&mut self) {
        if let Some(run) = &self.agents.run {
            run.cancel();
        }
        self.agents.outcome = Some((
            false,
            tr(
                "Avbrutt. Ingen endringer lagret.",
                "Cancelled. No changes saved.",
            )
            .into(),
        ));
    }

    pub(super) fn poll_review(&mut self, ctx: &Context) {
        if self.agents.run.is_none() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        if self.pointer_busy() {
            return;
        }
        let run = self.agents.run.as_mut().unwrap();
        let changed = run.revision != self.revision
            || run.inode != self.saved_inode
            || self.dirty
            || self.importing;
        let message = tr(
            "Prosjektet ble endret. Kjør kommentarene på nytt.",
            "The project changed. Run the comments again.",
        );
        if changed && !run.stopping() {
            run.cancel();
            self.agents.outcome = Some((true, message.into()));
        }
        let Some(result) = run.result() else { return };
        let cancelled = run.stopping();
        self.agents.run = None;
        if cancelled {
            if let Some((error, msg)) = self.agents.outcome.clone() {
                if error {
                    self.error(msg);
                } else {
                    self.notify(msg);
                }
            }
            return;
        }
        let count = self.open_requests();
        let save = self.update_saved(true, |store, revision, current| {
            let proposal = result?;
            ensure!(*current == proposal.before, message);
            store.save_from(revision, Some(&proposal.before), proposal.after)
        });
        if let Err(e) = save {
            self.agents.outcome = Some((true, e.to_string()));
            self.error(e);
        } else {
            let undo = crate::language::hint!("⌘Z");
            let msg = translated!(
                "Behandlet {count}  ·  Angre hele runden med {undo}",
                "Reviewed {count}  ·  Undo this round with {undo}"
            );
            self.agents.round = Some(Round {
                count,
                undone: false,
            });
            self.notify(msg);
        }
    }

    // Keep the rest of the editor's shortcuts disabled in the modal. Only
    // the completed round at this revision can be undone/redone here.
    pub(super) fn review_round(&self) -> Option<Round> {
        self.agents.round.filter(|r| {
            self.dialog == Some(Dialog::Feedback)
                && self.review.list
                && !self.review.done
                && !self.importing
                && !self.dirty
                && self.agents.run.is_none()
                && if r.undone {
                    self.can_redo
                } else {
                    self.can_undo
                }
        })
    }

    fn toggle_round(&mut self, round: Round) -> Result<()> {
        self.history(round.undone)?;
        self.agents.round = Some(Round {
            undone: !round.undone,
            ..round
        });
        Ok(())
    }

    fn round_button(&mut self, ui: &mut Ui, round: Round) -> bool {
        let count = round.count;
        let (info, label) = if round.undone {
            (
                tr("Runden er angret", "Review undone").to_owned(),
                crate::language::hint!("Gjør om  ⇧⌘Z", "Redo review  ⇧⌘Z"),
            )
        } else {
            (
                translated!("Behandlet {count}", "Reviewed {count}"),
                crate::language::hint!("Angre runden  ⌘Z", "Undo review  ⌘Z"),
            )
        };
        let clicked = ui
            .horizontal(|ui| {
                ui.colored_label(ACCENT, info);
                ui.button(label).clicked()
            })
            .inner;
        let ctx = ui.ctx();
        let shortcut = !ctx.wants_keyboard_input()
            && !Popup::is_any_open(ctx)
            && ctx.input(|i| {
                i.key_pressed(Key::Z)
                    && i.modifiers.command
                    && !i.modifiers.alt
                    && i.modifiers.shift == round.undone
            });
        if clicked || shortcut {
            self.perform(|s| s.toggle_round(round));
            return true;
        }
        false
    }

    pub(super) fn review_actions(&mut self, ui: &mut Ui, listening: bool) {
        let count = self.open_requests();
        if let Some(run) = &self.agents.run {
            if run.stopping() {
                ui.label(tr("Avbryter gjennomgangen …", "Cancelling the review…"));
                return;
            }
            let name = run.agent.name();
            let (step, total) = run.progress();
            let mut label = translated!(
                "{name} behandler {count} kommentarer",
                "{name} is reviewing {count} comments"
            );
            if total > 1 {
                label += &format!("   ·   {step}/{total}");
            }
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(label);
                if ui.button(tr("Avbryt", "Cancel")).clicked() {
                    self.cancel_review();
                }
            });
            caption(
                ui,
                tr(
                    "Vent med å redigere til gjennomgangen er ferdig.",
                    "Wait for the review to finish before editing.",
                ),
            );
            return;
        }
        if let Some((error, msg)) = &self.agents.outcome {
            ui.label(
                RichText::new(msg)
                    .size(13.)
                    .color(if *error { ALERT } else { ACCENT }),
            );
        }
        if let Some(round) = self.review_round()
            && self.round_button(ui, round)
        {
            return;
        }
        if count == 0 {
            return;
        }
        let mut agent = self.prefs.agent.unwrap_or_else(|| {
            Agent::ALL
                .into_iter()
                .find(|a| a.program().is_some())
                .unwrap_or_default()
        });
        ui.add_space(3.);
        let original = agent;
        let available = agent.program().is_some();
        let ready = available && !self.importing && !listening;
        let mut run = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 36.;
            ComboBox::from_id_salt("review_agent")
                .width(150.)
                .selected_text(agent.name())
                .show_ui(ui, |ui| {
                    for client in Agent::ALL {
                        ui.selectable_value(&mut agent, client, client.name());
                    }
                });
            let label = if count == 1 {
                tr("Behandle 1 kommentar", "Process 1 comment").to_owned()
            } else {
                translated!("Behandle {count} kommentarer", "Process {count} comments")
            };
            let r = ui.allocate_space(vec2(ui.available_width(), 36.)).1;
            #[cfg(all(feature = "ui-test", not(windows)))]
            self.test.remember_button(agent, r);
            run = action(
                ui,
                r,
                i::PLAY,
                &label,
                if ready { Btn::Primary } else { Btn::Disabled },
            )
            .clicked();
        });
        if agent != original {
            self.prefs.agent = Some(agent);
            self.perform(|s| s.prefs.save());
        }
        if listening {
            caption(
                ui,
                tr(
                    "En annen agent venter på kommentarer via MCP.",
                    "Another agent is waiting for feedback via MCP.",
                ),
            );
        } else if !available {
            let name = agent.name();
            caption(
                ui,
                &translated!(
                    "Fant ikke den lokale {name}-klienten. Velg en annen klient eller åpne prosjektmappen i {name} og be den behandle åpne kommentarer via MCP.",
                    "Local {name} client not found. Pick another client or open the folder in {name} and ask it to handle open feedback via MCP."
                ),
            );
        } else {
            ui.checkbox(
                &mut self.review.frames,
                tr(
                    "Legg ved et bildeark med markerte stillbilder",
                    "Include a contact sheet of marked frames",
                ),
            );
            caption(
                ui,
                crate::language::hint!(
                    "Bruker din innloggede klient og kvote. Sender tekst og klippinnstillinger. Endringer og svar lagres samlet. ⌘Z angrer hele runden.",
                    "Uses your signed-in client and quota. Sends text and clip settings. Edits and replies are saved together. ⌘Z undoes the round.",
                ),
            );
        }
        if run && ready && agent == original {
            self.perform(|s| s.start_review(agent));
        }
        ui.add_space(4.);
    }
}
