//! Project-scoped MCP setup and the explicit "run open comments" action.
use super::{Dialog, Editor, platform, style::*};
use crate::{
    agents::{Agent, Link, Run, extension, share::Share},
    feedback,
    language::{tr, translated},
    store::FileStamp,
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
    share: Option<Share>,
    checked_share: Option<(Instant, FileStamp)>,
    pub(super) chatgpt: bool,
    pub(super) advanced: bool,
    bundle: Option<PathBuf>,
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
    pub(super) fn sharing(&self) -> bool {
        self.share.is_some()
    }

    pub fn clear_outcome(&mut self) {
        self.outcome = None;
        self.round = None;
    }
}

fn caption(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).color(SUB).size(13.));
}

impl Editor {
    pub(super) fn has_agent_folder(&self) -> bool {
        self.store.is_some() || self.agents.chosen
    }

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

    fn install_claude(&mut self) -> Result<()> {
        let file = extension::create()?;
        self.agents.bundle = Some(file.clone());
        #[cfg(feature = "ui-test")]
        if std::env::var_os("FJORDCUT_SMOKE_DIR").is_some() {
            return Ok(());
        }
        if extension::open(&file) {
            return Ok(());
        }
        platform::reveal(&file);
        self.notify(tr(
            "Åpne Fjordcut.mcpb i Claude Desktop for å installere utvidelsen.",
            "Open Fjordcut.mcpb in Claude Desktop to install the extension.",
        ));
        Ok(())
    }

    pub(super) fn stop_sharing(&mut self) {
        self.agents.share = None;
        self.agents.checked_share = None;
        if let Some(store) = &mut self.store {
            store.shared = None;
        }
    }

    pub(super) fn check_sharing(&mut self) {
        if !self.agents.sharing()
            || self
                .agents
                .checked_share
                .is_some_and(|(at, _)| at.elapsed() < Duration::from_millis(600))
        {
            return;
        }
        if let Some(store) = &self.store
            && let Some(stamp) = store.stamp()
            && (self
                .agents
                .checked_share
                .is_some_and(|(_, previous)| stamp == previous)
                || store.verify_shared().is_ok())
        {
            self.agents.checked_share = Some((Instant::now(), stamp));
            return;
        }
        self.stop_sharing();
        self.notify(tr(
            "Filmfilen er endret utenfra. Delingen er avsluttet.",
            "The movie file changed externally. Sharing stopped.",
        ));
    }

    pub(super) fn toggle_share(&mut self) -> Result<()> {
        if self.agents.sharing() {
            self.stop_sharing();
            self.notify(tr("Deling avsluttet", "Sharing stopped"));
            return Ok(());
        }
        self.save()?;
        let store = self
            .store
            .as_mut()
            .context(tr("Åpne en film først.", "Open a movie first."))?;
        ensure!(
            store.load()?.file_id == self.saved_file_id,
            tr(
                "Filmen er endret. Åpne den på nytt før du deler.",
                "The movie changed. Reopen it before sharing."
            )
        );
        let share = Share::start(&store.path, self.saved_file_id)?;
        store.shared = Some(share.grant.clone());
        self.agents.share = Some(share);
        Ok(())
    }

    fn desktop_settings(&mut self, ui: &mut Ui) {
        let sharing = self.agents.sharing();
        let row = ui.allocate_space(vec2(ui.available_width(), 48.)).1;
        ui.painter()
            .rect_filled(row, 8, if sharing { ACTIVE } else { RAISED });
        text(
            ui,
            row.left_center() + vec2(14., 0.),
            Align2::LEFT_CENTER,
            "Claude Desktop",
            bold(15.),
            MAIN,
        );
        let project = self.store.is_some();
        let outside = self.store.as_ref().is_some_and(|store| {
            let parent = store.path.parent().unwrap();
            self.p.media.iter().any(|m| !m.path.starts_with(parent))
        });
        let install = inside(
            row,
            row.width() - if project { 265. } else { 139. },
            7.,
            122.,
            34.,
        );
        if action(
            ui,
            install,
            i::DOWNLOAD_SIMPLE,
            tr("Installer", "Install"),
            Btn::Quiet,
        )
        .clicked()
        {
            self.perform(Self::install_claude);
        }
        let share = inside(row, row.width() - 139., 7., 132., 34.);
        if project
            && action(
                ui,
                share,
                if sharing {
                    i::STOP_CIRCLE
                } else {
                    i::SHARE_NETWORK
                },
                if sharing {
                    tr("Stopp deling", "Stop sharing")
                } else {
                    tr("Del film", "Share movie")
                },
                if sharing {
                    Btn::Soft
                } else if outside || self.importing {
                    Btn::Disabled
                } else {
                    Btn::Primary
                },
            )
            .clicked()
        {
            self.perform(Self::toggle_share);
        }
        if !self.agents.sharing()
            && let Some(file) = &self.agents.bundle
        {
            ui.horizontal_wrapped(|ui| {
                caption(
                    ui,
                    tr(
                        "Fullfør installasjonen i Claude Desktop.",
                        "Finish installing in Claude Desktop.",
                    ),
                );
                if ui
                    .link(tr("Vis Fjordcut.mcpb", "Show Fjordcut.mcpb"))
                    .clicked()
                {
                    platform::reveal(file);
                }
            });
        }
        caption(
            ui,
            if self.agents.sharing() {
                tr(
                    "Lukk panelet og spør Claude om filmen. Delingen stopper når du lukker eller bytter film.",
                    "Close this panel and ask Claude about your movie. Closing or switching movies stops sharing.",
                )
            } else if outside {
                tr(
                    "Legg opptakene i mappen med filmfilen eller i en undermappe og koble dem til igjen før du deler.",
                    "Move your media into the movie file’s folder or a subfolder and relink it before sharing.",
                )
            } else if project {
                tr(
                    "Installer utvidelsen én gang. Velg «Del film» for å la Claude lese og redigere filmen med opptakene i biblioteket.",
                    "Install the extension once. Choose Share movie to let Claude read and edit this movie using its library.",
                )
            } else {
                tr(
                    "Installer utvidelsen én gang. Åpne deretter en film og velg Del film.",
                    "Install the extension once. Then open a movie and choose Share movie.",
                )
            },
        );

        let row = ui.allocate_space(vec2(ui.available_width(), 48.)).1;
        ui.painter().rect_filled(row, 8, RAISED);
        text(
            ui,
            row.left_center() + vec2(14., 0.),
            Align2::LEFT_CENTER,
            "ChatGPT",
            bold(15.),
            MAIN,
        );
        let guide = inside(row, row.width() - 139., 7., 132., 34.);
        if action(
            ui,
            guide,
            if self.agents.chatgpt {
                i::CARET_UP
            } else {
                i::CARET_DOWN
            },
            if self.agents.chatgpt {
                tr("Skjul oppsett", "Hide setup")
            } else {
                tr("Vis oppsett", "Show setup")
            },
            Btn::Quiet,
        )
        .clicked()
        {
            self.agents.chatgpt = !self.agents.chatgpt;
        }
        #[cfg(feature = "ui-test")]
        ui.ctx().data_mut(|d| {
            for (key, rect) in [
                ("install-claude", install),
                ("share-movie", share),
                ("chatgpt-setup", guide),
            ] {
                d.insert_temp(Id::new(key), rect);
            }
        });
        if self.agents.chatgpt {
            ui.label(tr(
                "Bruk Codex via MCP i ChatGPT-appen.",
                "Use Codex via MCP in the ChatGPT desktop app.",
            ));
            caption(
                ui,
                tr(
                    "1. Velg prosjektmappen. Trykk Koble til ved Codex hvis den ikke er klar.\n2. Velg Codex i ChatGPT. Åpne samme mappe i en ny lokal økt. Godkjenn bare mapper du stoler på.\n3. Godkjenn Fjordcut og lim inn instruksen fra filmen.",
                    "1. Choose the project folder. Click Connect next to Codex if needed.\n2. Select Codex in ChatGPT. Open the same folder in a new local session. Only trust folders you know.\n3. Approve Fjordcut and paste the prompt from your movie.",
                ),
            );
        }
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
        self.desktop_settings(ui);
        caption(
            ui,
            tr(
                "KI-tjenesten kan få tekst, filnavn, bilder og lydutdrag.",
                "Your AI service may receive text, file names, images and audio clips.",
            ),
        );
        if !self.agents.chatgpt {
            if super::chrome::btn(
                ui,
                if self.agents.advanced {
                    i::CARET_UP
                } else {
                    i::CARET_DOWN
                },
                tr(
                    "MCP-innstillinger · Codex og Claude Code",
                    "MCP settings · Codex and Claude Code",
                ),
                Btn::Quiet,
            ) {
                self.agents.advanced = !self.agents.advanced;
            }
            if !self.agents.advanced {
                return;
            }
        }
        let selected = self.has_agent_folder();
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
        // This independent review rechecks the film before each page.
        // Closing a Desktop share must not revoke the editor's own reader.
        let store = self
            .store
            .as_ref()
            .context(tr("Åpne et prosjekt først", "Open a project first"))?;
        self.agents.run = Some(Run::start(
            agent,
            crate::store::Store::new(&store.path)?,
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
