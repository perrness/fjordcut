use super::{Dialog, Editor, Job, Status, platform, style::*};
use crate::language::tr;
use crate::model::{self, Codec, FPS, Quality, Resolution};
use eframe::egui::*;
use egui_phosphor::regular as i;
use std::time::Duration;

fn drag_window(ui: &Ui, r: Rect) {
    let drag = ui.interact(r, ui.id().with("window"), Sense::drag());
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn shade(ui: &Ui, r: Rect, colors: [Color32; 4]) {
    let mut mesh = Mesh::default();
    for (p, c) in [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
    .into_iter()
    .zip(colors)
    {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}
pub(super) fn btn(ui: &mut Ui, symbol: &str, label: &str, style: Btn) -> bool {
    let r = ui.allocate_space(vec2(ui.available_width(), 36.)).1;
    action(ui, r, symbol, label, style).clicked()
}

impl Editor {
    pub(super) fn home_screen(&mut self, ui: &mut Ui, r: Rect) {
        cover(ui, &self.welcome, r, 0);
        let left = Color32::from_black_alpha(125);
        let right = Color32::from_black_alpha(5);
        shade(ui, r, [left, right, right, left]);
        shade(
            ui,
            at(0., r.height() * 0.6, r.width(), r.height() * 0.4),
            [
                Color32::TRANSPARENT,
                Color32::TRANSPARENT,
                Color32::from_black_alpha(155),
                Color32::from_black_alpha(140),
            ],
        );
        drag_window(ui, inside(r, 0., 0., r.width(), 64.));
        self.update_badge(ui, r.right() - 24., 19.);
        let x = (r.width() * 0.079).round();
        let y = r.height() * (if self.recent.is_empty() { 0.35 } else { 0.24 });
        let size = (r.width() * 0.065).clamp(72., 100.);
        logo(ui, at(x - 3., y - 67., 56., 56.));
        text(
            ui,
            pos2(x - 3., y + size * 0.48),
            Align2::LEFT_CENTER,
            "Fjordcut",
            display(size),
            MAIN,
        );
        let ay = y + size + 35.;
        if action(
            ui,
            at(x, ay, 175., 48.),
            i::PLUS,
            tr("Nytt prosjekt", "New project"),
            Btn::Primary,
        )
        .clicked()
        {
            self.perform(|s| s.create(false, None).map(drop));
        }
        if action(
            ui,
            at(x + 187., ay, 184., 48.),
            i::FOLDER_OPEN,
            tr("Åpne prosjekt", "Open project"),
            Btn::Soft,
        )
        .clicked()
        {
            self.perform(Self::open_dialog);
        }
        let import = hit(ui, "import_home", at(x, ay + 60., 375., 40.));
        let col = if import.hovered() { ACCENT } else { SOFT };
        icon(ui, pos2(x + 10., ay + 80.), i::TRAY_ARROW_UP, 19., col);
        text(
            ui,
            pos2(x + 30., ay + 80.),
            Align2::LEFT_CENTER,
            tr(
                "Slipp videoer her, eller velg filer",
                "Drop videos here or browse files",
            ),
            body(15.),
            col,
        );
        if import.clicked() {
            self.perform(|s| s.import_panel(false));
        }
        let bottom = r.bottom() - 51.;
        if action(
            ui,
            at(r.right() - 157., bottom - 16., 110., 34.),
            i::GLOBE,
            tr("English", "Norsk"),
            Btn::Soft,
        )
        .clicked()
        {
            self.switch_language();
        }
        if !self.recent.is_empty() {
            let sy = bottom - 190.;
            text(
                ui,
                pos2(x, sy),
                Align2::LEFT_CENTER,
                tr("Sist åpnet", "Recent projects"),
                bold(16.),
                MAIN,
            );
            let mut open = None;
            for (j, path) in self.recent.iter().take(3).enumerate() {
                let row = at(x, sy + 23. + j as f32 * 46., 382., 43.);
                let res = hit(ui, ("recent", j), row);
                ui.painter().rect_filled(
                    row,
                    7,
                    if res.hovered() {
                        HOVER
                    } else {
                        Color32::from_rgba_unmultiplied(30, 36, 43, 170)
                    },
                );
                icon(
                    ui,
                    row.left_center() + vec2(22., 0.),
                    i::FILM_SLATE,
                    19.,
                    ACCENT,
                );
                fit_text(
                    ui,
                    inside(row, 43., 0., 295., 43.),
                    &path.file_stem().unwrap_or_default().to_string_lossy(),
                    body(15.),
                    MAIN,
                );
                icon(
                    ui,
                    row.right_center() - vec2(21., 0.),
                    i::CARET_RIGHT,
                    15.,
                    SOFT,
                );
                if res.on_hover_text(path.display().to_string()).clicked() {
                    open = Some(path.clone());
                }
            }
            if let Some(path) = open {
                self.perform(|s| s.open(&path));
            }
        }
        if action(
            ui,
            at(x - 12., bottom - 16., 145., 34.),
            i::BOOK_OPEN,
            tr("Håndbok", "Manual"),
            Btn::Quiet,
        )
        .clicked()
        {
            self.open_guide(false);
        }
        if action(
            ui,
            at(x + 145., bottom - 16., 136., 34.),
            i::SPARKLE,
            tr("KI-assistent", "AI assistant"),
            Btn::Quiet,
        )
        .clicked()
        {
            self.show_dialog(Dialog::Connect);
        }
        if crate::example::available()
            && action(
                ui,
                at(x + 290., bottom - 16., 192., 34.),
                i::FILM_STRIP,
                if self.importing {
                    tr("Åpner …", "Opening …")
                } else {
                    tr("Prøv eksempelet", "Try sample project")
                },
                if self.importing {
                    Btn::Disabled
                } else {
                    Btn::Quiet
                },
            )
            .on_hover_text(tr(
                "Velg hvor du vil lagre en ny kopi av eksempelfilmen.",
                "Choose where to save a fresh copy of the example project.",
            ))
            .clicked()
        {
            self.perform(|s| {
                if let Some(path) = platform::panel("folder", Some(&s.root), "")?
                    .into_iter()
                    .next()
                {
                    s.importing = true;
                    s.workers.example(path);
                }
                Ok(())
            });
        }
        if ui.ctx().input(|inp| !inp.raw.hovered_files.is_empty()) {
            ui.painter().rect_stroke(
                r.shrink(10.),
                16,
                Stroke::new(3., ACCENT),
                StrokeKind::Inside,
            );
        }
    }

    pub(super) fn workspace(&mut self, ui: &mut Ui, r: Rect) {
        let top = inside(r, 0., 0., r.width(), 57.);
        self.header(ui, top);
        let body = inside(r, 0., 58., r.width(), r.height() - 58.);
        if self.focus_viewer {
            self.viewer(ui, body);
            return;
        }
        let (w, h) = (body.width(), body.height());
        let right = if self.prefs.panes[1] == 0. {
            (w * 0.224).clamp(280., 354.)
        } else {
            self.prefs.panes[1].clamp(264., (w * 0.31).max(264.))
        };
        let left = if self.prefs.panes[0] == 0. {
            (w * 0.228).clamp(264., 420.)
        } else {
            // Leave space for the transport controls even when the bin is wide.
            self.prefs.panes[0].clamp(252., (w - right - 430.).max(252.))
        };
        let bottom = if self.prefs.panes[2] == 0. {
            (h * 0.385).clamp(248., 371.)
        } else {
            self.prefs.panes[2].clamp(213., (h - 310.).max(213.))
        };
        let upper = h - bottom;
        let lib = inside(body, 0., 0., left, upper - 1.);
        let viewer = inside(body, left + 1., 0., w - left - right - 2., upper - 1.);
        let inspect = inside(body, w - right, 0., right, upper - 1.);
        let timeline = inside(body, 0., upper, w, bottom);
        if self.music.is_some() {
            self.music_panel(&mut child(ui, "audition", lib), lib);
        } else if self.scopes.active {
            self.scope_panel(&mut child(ui, "video_scopes", lib), lib);
        } else {
            self.library(&mut child(ui, "lib", lib), lib);
        }
        self.viewer(&mut child(ui, "viewer", viewer), viewer);
        self.inspector(&mut child(ui, "inspect", inspect), inspect);
        self.timeline(&mut child(ui, "rail", timeline), timeline);
        for (j, rect) in [
            at(lib.right() - 2., lib.top(), 5., lib.height()),
            at(inspect.left() - 2., inspect.top(), 5., inspect.height()),
            at(0., timeline.top() - 2., w, 5.),
        ]
        .into_iter()
        .enumerate()
        {
            let res = ui
                .interact(rect, ui.id().with(("divider", j)), Sense::click_and_drag())
                .on_hover_cursor(if j == 2 {
                    CursorIcon::ResizeVertical
                } else {
                    CursorIcon::ResizeHorizontal
                });
            if res.dragged()
                && let Some(pt) = res.interact_pointer_pos()
            {
                self.prefs.panes[j] = match j {
                    0 => pt.x,
                    1 => w - pt.x,
                    _ => body.bottom() - pt.y,
                };
            }
            if res.double_clicked() {
                self.prefs.panes[j] = 0.;
            }
            if res.drag_stopped() || res.double_clicked() {
                self.perform(|s| s.prefs.save());
            }
            let color = if res.dragged() || res.hovered() {
                ACCENT
            } else {
                BORDER
            };
            ui.painter().line_segment(
                if j == 2 {
                    [rect.left_center(), rect.right_center()]
                } else {
                    [rect.center_top(), rect.center_bottom()]
                },
                Stroke::new(
                    if res.dragged() || res.hovered() {
                        2.
                    } else {
                        1.
                    },
                    color,
                ),
            );
            if j == 0 {
                let c = rect.center();
                ui.painter().line_segment(
                    [c - vec2(0., 14.), c + vec2(0., 14.)],
                    Stroke::new(
                        3.,
                        if res.dragged() || res.hovered() {
                            ACCENT
                        } else {
                            MUTED
                        },
                    ),
                );
            }
        }
    }

    fn header(&mut self, ui: &mut Ui, r: Rect) {
        drag_window(ui, r);
        ui.painter().rect_filled(r, 0, rgb(23, 24, 29));
        line(ui, r);
        logo(ui, inside(r, 82., 13., 31., 31.));
        text(
            ui,
            pos2(119., 28.),
            Align2::LEFT_CENTER,
            "Fjordcut",
            display(21.),
            MAIN,
        );
        let home = hit(ui, "home", inside(r, 79., 9., 126., 40.))
            .on_hover_text(tr("Til startskjermen", "Home"));
        if home.clicked() {
            self.perform(|s| {
                s.check_project_switch()?;
                anyhow::ensure!(
                    !s.importing && !s.render.as_ref().is_some_and(Job::running),
                    tr(
                        "Vent til jobben er ferdig",
                        "Wait for the current job to finish"
                    )
                );
                s.save()?;
                s.pause();
                s.remember_position(true);
                s.stop_sharing();
                s.store = None;
                s.saved_project = None;
                s.player.load(None, 0, None);
                s.shown = false;
                s.ctx
                    .send_viewport_cmd(ViewportCommand::Title("Fjordcut".into()));
                Ok(())
            });
        }
        rule(ui, pos2(217., 18.), pos2(217., 39.));
        if tool(
            ui,
            at(229., 12., 33., 33.),
            i::FOLDER_OPEN,
            crate::language::hint!("Åpne prosjekt  ⌘O", "Open project  ⌘O"),
            false,
            true,
        ) {
            self.perform(Self::open_dialog);
        }
        if tool(
            ui,
            at(266., 12., 33., 33.),
            i::ARROW_U_UP_LEFT,
            crate::language::hint!("Angre  ⌘Z", "Undo  ⌘Z"),
            false,
            self.can_undo,
        ) {
            self.perform(|s| s.history(false));
        }
        if tool(
            ui,
            at(301., 12., 33., 33.),
            i::ARROW_U_UP_RIGHT,
            crate::language::hint!("Gjør om  ⇧⌘Z", "Redo  ⇧⌘Z"),
            false,
            self.can_redo,
        ) {
            self.perform(|s| s.history(true));
        }
        if tool(
            ui,
            at(338., 12., 33., 33.),
            i::CLOCK_COUNTER_CLOCKWISE,
            crate::language::hint!("Arbeidsversjoner  ⌥⌘S", "Project versions  ⌥⌘S"),
            false,
            true,
        ) {
            self.perform(Self::show_versions);
        }
        let export_end = r.right() - 15.;
        let end = export_end - self.update_badge(ui, export_end - 142., 12.);
        let show_saved = r.width() > 1220.;
        let title_right = end - if show_saved { 464. } else { 384. };
        let width = (r.width() - 795.).clamp(180., 365.).min(title_right - 379.);
        let cx = r.center().x.min(title_right - width / 2.);
        let title = Rect::from_center_size(pos2(cx, 28.), vec2(width, 38.));
        let response = hit(ui, "project", title);
        if response.hovered() {
            ui.painter().rect_filled(title, 6, RAISED);
        }
        let full_width = ui
            .painter()
            .layout_no_wrap(self.p.name.clone(), bold(15.), MAIN)
            .size()
            .x;
        // On a narrow window the caret needs room on the right only.
        let name_width = (full_width + 2.).min(title.width() - 30.);
        let name_x = cx.min(title.right() - 25. - name_width / 2.);
        let name = Rect::from_center_size(pos2(name_x, 28.), vec2(name_width, 28.));
        fit_text(ui, name, &self.p.name, bold(15.), MAIN);
        icon(
            ui,
            name.right_center() + vec2(15., 0.),
            i::CARET_DOWN,
            13.,
            SUB,
        );
        if response
            .on_hover_ui(|ui| {
                if name_width < full_width {
                    ui.strong(&self.p.name);
                }
                ui.label(tr("Prosjektinnstillinger", "Project settings"));
            })
            .clicked()
        {
            self.show_dialog(Dialog::Project);
        }
        if show_saved {
            let col = if self.dirty { SOFT } else { ACCENT };
            icon(
                ui,
                pos2(end - 448., 28.),
                if self.dirty {
                    i::CLOCK
                } else {
                    i::CHECK_CIRCLE
                },
                16.,
                col,
            );
            text(
                ui,
                pos2(end - 434., 28.),
                Align2::LEFT_CENTER,
                if self.dirty {
                    tr("Lagrer", "Saving")
                } else {
                    tr("Lagret", "Saved")
                },
                body(13.),
                SUB,
            );
        }
        if action(
            ui,
            at(end - 376., 12., 64., 33.),
            i::GLOBE,
            tr("EN", "NO"),
            Btn::Quiet,
        )
        .on_hover_text(tr("Switch to English", "Bytt til norsk"))
        .clicked()
        {
            self.switch_language();
        }
        if tool(
            ui,
            at(end - 308., 12., 32., 33.),
            i::KEYBOARD,
            crate::language::hint!(
                "Hurtigtaster  ⌘/  ·  Håndbok  F1",
                "Shortcuts  ⌘/  ·  Manual  F1",
            ),
            false,
            true,
        ) {
            self.open_guide(true);
        }
        let listening = self.listening();
        let sharing = self.agents.sharing();
        if action_with_id(
            ui,
            "connect_mcp",
            at(end - 268., 12., 126., 33.),
            if listening { "" } else { i::SPARKLE },
            if sharing && listening {
                tr("Deler og lytter", "Sharing · listening")
            } else if sharing {
                tr("Deler film", "Sharing movie")
            } else if listening {
                tr("MCP lytter", "MCP listening")
            } else {
                tr("KI-assistent", "AI assistant")
            },
            if sharing || listening {
                Btn::Active
            } else {
                Btn::Soft
            },
        )
        .on_hover_text(if sharing && listening {
            tr(
                "En agent venter på kommentarer. Høyreklikk i bildet for å skrive. Åpne KI-assistent for å stoppe delingen.",
                "An agent is waiting for comments. Right-click the viewer to leave one. Open AI assistant to stop sharing.",
            )
        } else if sharing {
            tr(
                "Åpne KI-assistent for å stoppe delingen.",
                "Open AI assistant to stop sharing.",
            )
        } else if listening {
            tr(
                "En agent venter. Høyreklikk i bildet og skriv en kommentar.",
                "An agent is waiting. Right-click the viewer to leave a comment.",
            )
        } else {
            tr(
                "Koble til en agent eller kopier en lytteprompt.",
                "Connect an agent or copy a listening prompt.",
            )
        })
        .clicked()
        {
            self.show_dialog(Dialog::Connect);
        }
        let label = if let Some(job) = &self.render {
            match job.status() {
                Status::Rendering { percent } => format!("{percent:.0} %"),
                Status::Complete { .. } => tr("Ferdig", "Done").into(),
                Status::Failed { .. } => tr("Feil", "Error").into(),
                Status::Cancelled => tr("Avbrutt", "Cancelled").into(),
            }
        } else {
            tr("Eksporter", "Export").into()
        };
        let enabled = !self.p.clips.is_empty() || self.render.is_some();
        if action(
            ui,
            at(export_end - 131., 11., 131., 35.),
            i::EXPORT,
            &label,
            if enabled { Btn::Primary } else { Btn::Disabled },
        )
        .clicked()
        {
            self.show_dialog(Dialog::Export);
        }
    }

    fn viewer(&mut self, ui: &mut Ui, r: Rect) {
        let top = inside(r, 0., 0., r.width(), 40.);
        let bottom = inside(r, 0., r.height() - 54., r.width(), 54.);
        let area = inside(r, 0., 40., r.width(), r.height() - 94.);
        ui.painter().rect_filled(r, 0, BG);
        ui.painter().rect_filled(area, 0, rgb(11, 12, 15));
        let aspect = self.p.aspect;
        let (w, h) = aspect.size(self.quality);
        let fit = ((area.width() - 18.) / w as f32).min((area.height() - 14.) / h as f32);
        let surface = Rect::from_center_size(area.center(), vec2(w as f32 * fit, h as f32 * fit));
        self.preview_rect = surface;
        #[cfg(windows)]
        if self.shown {
            self.player.draw(ui, surface, self.scopes.active);
        }
        #[cfg(all(feature = "ui-test", not(windows)))]
        if let Some(frame) = &self.test.poster {
            ui.painter().image(
                frame.id(),
                surface,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        let small = top.width() < 467.;
        let space = top.width() - if small { 155. } else { 252. };
        self.framing_bar(ui, top, space);
        let review = inside(
            top,
            top.width() - if small { 155. } else { 252. },
            5.,
            31.,
            30.,
        );
        let pending = self.open_requests();
        let answers = self
            .p
            .feedback
            .iter()
            .any(|n| n.status == crate::feedback::Status::Answered);
        if tool(
            ui,
            review,
            i::CHAT_TEXT,
            crate::language::hint!(
                "Tilbakemelding til agenten  R  ·  Samtaler  ⇧R",
                "Agent feedback  R  ·  Threads  ⇧R",
            ),
            answers || pending > 0,
            !self.p.clips.is_empty() || !self.p.feedback.is_empty(),
        ) {
            self.perform(|s| s.show_feedback(None, answers || pending > 0));
        }
        if pending > 0 {
            let center = review.right_top() + vec2(-1., 5.);
            ui.painter().circle_filled(center, 8.5, ACCENT);
            let badge = if pending > 9 {
                "9+".into()
            } else {
                pending.to_string()
            };
            text(
                ui,
                center,
                Align2::CENTER_CENTER,
                badge,
                bold(10.5),
                ON_ACCENT,
            );
        } else if answers {
            ui.painter()
                .circle_filled(review.right_top() + vec2(-1., 3.), 4., ACCENT);
        }
        if !self.focus_viewer
            && tool(
                ui,
                inside(
                    top,
                    top.width() - if small { 118. } else { 215. },
                    5.,
                    31.,
                    30.,
                ),
                i::CHART_LINE,
                tr("Fargemåling  G", "Video scopes  G"),
                self.scopes.active,
                !self.p.clips.is_empty(),
            )
        {
            self.set_scopes(!self.scopes.active);
        }
        let quality = if self.quality == 720 {
            tr("Skarp", "Sharp")
        } else if self.quality == 540 {
            "Normal"
        } else {
            tr("Lett", "Light")
        };
        let q = inside(top, top.width() - 179., 5., 92., 30.);
        if !small
            && action(ui, q, i::MONITOR, quality, Btn::Quiet)
                .on_hover_text(tr(
                    "Bytt visningskvalitet. Påvirker ikke eksport.",
                    "Change preview quality. Export quality stays the same.",
                ))
                .clicked()
        {
            self.quality = match self.quality {
                360 => 540,
                540 => 720,
                _ => 360,
            };
            self.refresh();
        }
        if tool(
            ui,
            inside(top, top.width() - 80., 5., 31., 30.),
            i::CIRCLE_HALF,
            tr("Vis originalfarger  V", "Show original colors  V"),
            self.bypass,
            !self.p.clips.is_empty(),
        ) {
            self.bypass = !self.bypass;
            self.refresh();
        }
        if tool(
            ui,
            inside(top, top.width() - 42., 5., 31., 30.),
            if self.focus_viewer {
                i::CORNERS_IN
            } else {
                i::CORNERS_OUT
            },
            tr("Stor visning  F", "Expand viewer  F"),
            self.focus_viewer,
            true,
        ) {
            self.focus_viewer = !self.focus_viewer;
        }
        if self.bypass && space > 382. {
            text(
                ui,
                top.left_center() + vec2((space + 290.) * 0.5, 0.),
                Align2::CENTER_CENTER,
                "Original",
                bold(12.),
                ACCENT,
            );
        }
        if self.shown {
            // Mark the canvas even where black bars meet the dark viewer.
            ui.painter()
                .rect_stroke(surface, 0, Stroke::new(1., BORDER), StrokeKind::Outside);
            let at = self.displayed_at();
            let layer = self.selected_layer();
            let selected = layer
                .and_then(|id| self.p.layer(id).ok())
                .filter(|row| !row.locked && !row.hidden)
                .and_then(|row| self.selected_layer_item_at(row.id, at).ok().flatten())
                .map(|o| o.id);
            // A locked or ambiguous row must not redirect a drag to the main clip.
            let pan = layer.is_none() && !self.rail.lost_selection && self.trim_source.is_none();
            let resp = ui
                .interact(surface, ui.id().with("surface"), Sense::click_and_drag())
                .on_hover_cursor(if selected.is_some() || pan {
                    CursorIcon::Move
                } else {
                    CursorIcon::PointingHand
                });
            if resp.dragged_by(PointerButton::Primary)
                || resp.drag_stopped_by(PointerButton::Primary)
            {
                if let Some(id) = selected
                    && resp.dragged()
                    && resp.drag_delta() != Vec2::ZERO
                    && let Some(o) = self.p.overlays.iter_mut().find(|o| o.id == id)
                {
                    let delta = resp.drag_delta() / surface.size();
                    o.x = (o.x + delta.x as f64).clamp(0., 1.);
                    o.y = (o.y + delta.y as f64).clamp(0., 1.);
                    self.make_primary(id);
                    self.pause();
                    self.change(true);
                } else if pan {
                    self.drag_clip(&resp, surface);
                }
            } else if (resp.secondary_clicked()
                || (resp.clicked() && ui.input(|i| i.modifiers.command)))
                && let Some(position) = resp.interact_pointer_pos()
            {
                let pin = (position - surface.min) / surface.size();
                self.perform(|s| {
                    s.show_feedback(Some([pin.x.clamp(0., 1.), pin.y.clamp(0., 1.)]), false)
                });
            } else if resp.clicked() {
                self.toggle();
            }
        } else if self.loading || self.importing {
            ui.put(
                Rect::from_center_size(area.center(), vec2(27., 27.)),
                Spinner::new().color(ACCENT),
            );
            if self.load_started.elapsed().as_secs() >= 3 {
                text(
                    ui,
                    area.center() + vec2(0., 36.),
                    Align2::CENTER_CENTER,
                    tr(
                        "Klargjør medier. Sjekk om du må gi tilgang til filene.",
                        "Preparing media. Check for a file access prompt.",
                    ),
                    body(13.),
                    SOFT,
                );
            }
        } else if let Some(err) = &self.preview_error {
            text(
                ui,
                area.center() - vec2(0., 29.),
                Align2::CENTER_CENTER,
                tr("Forhåndsvisning utilgjengelig", "Preview unavailable"),
                bold(15.),
                ALERT,
            );
            fit_text(ui, area.shrink2(vec2(20., 0.)), err, body(13.), SOFT);
            if action(
                ui,
                Rect::from_center_size(area.center() + vec2(-79., 45.), vec2(128., 34.)),
                i::ARROWS_CLOCKWISE,
                tr("Prøv igjen", "Try again"),
                Btn::Soft,
            )
            .clicked()
            {
                self.refresh();
            }
            if action(
                ui,
                Rect::from_center_size(area.center() + vec2(70., 45.), vec2(156., 34.)),
                i::LINK,
                tr("Finn originaler", "Locate originals"),
                if self.importing {
                    Btn::Disabled
                } else {
                    Btn::Soft
                },
            )
            .clicked()
            {
                self.perform(|s| s.choose_link(None));
            }
        } else {
            let y = area.center().y;
            let x = area.center().x;
            icon(ui, pos2(x, y - 64.), i::FILM_SLATE, 48., ACCENT);
            text(
                ui,
                pos2(x, y - 14.),
                Align2::CENTER_CENTER,
                tr("Legg til den første videoen", "Add your first video"),
                display(21.),
                MAIN,
            );
            text(
                ui,
                pos2(x, y + 13.),
                Align2::CENTER_CENTER,
                crate::language::hint!(
                    "Dra filer hit fra Finder, eller velg dem selv.",
                    "Drop files here from Finder or browse your Mac.",
                ),
                body(14.),
                SOFT,
            );
            if action(
                ui,
                at(x - 87., y + 42., 174., 37.),
                i::PLUS,
                tr("Importer video", "Import video"),
                Btn::Primary,
            )
            .clicked()
            {
                self.perform(|s| s.import_panel(false));
            }
        }
        let duration = self.p.duration();
        let y = bottom.center().y;
        let x = bottom.center().x;
        let scrub = inside(bottom, 0., -3., bottom.width(), 10.);
        let pointer = ui
            .interact(scrub, ui.id().with("scrub"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        let height = if pointer.hovered() || pointer.dragged() {
            4.
        } else {
            2.
        };
        let progress = self.head as f32 / duration.max(1) as f32;
        ui.painter()
            .rect_filled(inside(bottom, 0., 0., bottom.width(), height), 1, RAISED);
        ui.painter().rect_filled(
            inside(bottom, 0., 0., bottom.width() * progress, height),
            1,
            ACCENT,
        );
        if (pointer.clicked() || pointer.dragged() || pointer.drag_stopped())
            && let Some(pt) = pointer.interact_pointer_pos()
        {
            self.seek(
                (((pt.x - scrub.left()) / scrub.width()) * duration as f32) as i64,
                !pointer.dragged(),
            );
        }
        let active = duration > 0;
        let tc = if small {
            clock(self.head)
        } else {
            precise(self.head)
        };
        text(
            ui,
            pos2(bottom.left() + 16., y),
            Align2::LEFT_CENTER,
            tc,
            mono(13.),
            if active { ACCENT } else { SUB },
        );
        text(
            ui,
            pos2(bottom.right() - 16., y),
            Align2::RIGHT_CENTER,
            clock(duration),
            mono(13.),
            SUB,
        );
        for (delta, sym, hint) in [
            (-2i32, i::SKIP_BACK, tr("Forrige klipp", "Previous clip")),
            (
                -1,
                i::CARET_LEFT,
                tr("Forrige bilde  ←", "Previous frame  ←"),
            ),
            (1, i::CARET_RIGHT, tr("Neste bilde  →", "Next frame  →")),
            (2, i::SKIP_FORWARD, tr("Neste klipp", "Next clip")),
        ] {
            if small && delta.abs() == 2 {
                continue;
            }
            let dx = delta as f32 * 36. + if delta < 0 { -9. } else { 9. };
            if tool(
                ui,
                at(x + dx - 15., y - 15., 30., 30.),
                sym,
                hint,
                false,
                active,
            ) {
                match delta {
                    -2 => {
                        let dest = self
                            .p
                            .positions()
                            .filter(|(at, _)| *at < self.head - 100)
                            .map(|(at, _)| at)
                            .last()
                            .unwrap_or(0);
                        self.seek(dest, true);
                    }
                    2 => {
                        let dest = self
                            .p
                            .positions()
                            .find(|(at, _)| *at > self.head)
                            .map_or(duration, |(at, _)| at);
                        self.seek(dest, true);
                    }
                    d => self.step(d),
                }
            }
        }
        let play = hit(ui, "play", at(x - 20., y - 20., 40., 40.));
        ui.painter().circle_filled(
            pos2(x, y),
            17.,
            if !active {
                RAISED
            } else if play.hovered() {
                ACCENT
            } else {
                MAIN
            },
        );
        if self.playing {
            for l in [-5., 1.] {
                ui.painter().rect_filled(at(x + l, y - 6., 4., 12.), 1, BG);
            }
        } else {
            ui.painter().add(Shape::convex_polygon(
                vec![pos2(x - 4., y - 7.), pos2(x + 7., y), pos2(x - 4., y + 7.)],
                if active { BG } else { MUTED },
                Stroke::NONE,
            ));
        }
        if play
            .on_hover_text(tr("Spill av / pause  Mellomrom", "Play / pause  Space"))
            .clicked()
        {
            self.toggle();
        }
    }

    pub(super) fn toast(&mut self, ctx: &Context, r: Rect) {
        let Some((when, message, is_error)) = &self.message else {
            return;
        };
        if when.elapsed() > Duration::from_secs(if *is_error { 12 } else { 4 }) {
            self.message = None;
            return;
        }
        let mut close = false;
        Area::new(Id::new("toast"))
            .order(Order::Tooltip)
            // A new Area starts with a sizing pass. The default size can
            // blanket the timeline on the frame immediately after ⌘C.
            .default_size(vec2(200., 44.))
            .interactable(*is_error)
            .anchor(Align2::CENTER_BOTTOM, vec2(0., -18.))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(RAISED)
                    .stroke(Stroke::new(1., BORDER))
                    .corner_radius(9)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_max_width(r.width().min(610.) - 60.);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if *is_error {
                                    i::WARNING_CIRCLE
                                } else {
                                    i::CHECK_CIRCLE
                                })
                                .size(18.)
                                .color(if *is_error {
                                    ALERT
                                } else {
                                    ACCENT
                                }),
                            );
                            ui.add(
                                Label::new(
                                    RichText::new(
                                        message.lines().take(4).collect::<Vec<_>>().join("\n"),
                                    )
                                    .color(MAIN),
                                )
                                .wrap(),
                            );
                            if *is_error {
                                close = ui.small_button(i::X).clicked();
                            }
                        });
                    });
            });
        if close {
            self.message = None;
        }
    }

    pub(super) fn modal(&mut self, ctx: &Context) {
        let dialog = self.dialog.unwrap();
        let can_close = dialog != Dialog::Conflict;
        let can_close = can_close && self.updates.install != super::updates::Install::Installing;
        let title = match dialog {
            Dialog::Catalog => tr("Finn musikk  ·  Free To Use", "Find music  ·  Free To Use"),
            Dialog::RenameLayer(_) => tr("Gi laget nytt navn", "Rename layer"),
            Dialog::DeleteLayer(_) => tr("Slett lag", "Delete layer"),
            Dialog::Export => tr("Eksporter film", "Export movie"),
            Dialog::Subtitles => tr("Lag undertekster", "Generate subtitles"),
            Dialog::Tracking => tr("Følg motiv", "Track subject"),
            Dialog::Help => tr("Fjordcut-håndbok", "Fjordcut manual"),
            Dialog::Updates => tr("Oppdateringer", "Updates"),
            Dialog::Versions => tr("Arbeidsversjoner", "Project versions"),
            Dialog::Markers => tr("Merker og notater", "Markers and notes"),
            Dialog::Feedback => tr("Tilbakemelding", "Feedback"),
            Dialog::Links => tr("Finn originalfiler", "Locate originals"),
            Dialog::Project => tr("Prosjektinnstillinger", "Project settings"),
            Dialog::Connect => tr("KI-assistent", "AI assistant"),
            Dialog::Conflict => tr("Endringer som ikke er lagret", "Unsaved changes"),
            Dialog::Close => tr("Jobb pågår", "Work in progress"),
        };
        let modal = Modal::new(Id::new("modal"))
            .frame(
                Frame::new()
                    .fill(PANEL)
                    .inner_margin(24)
                    .corner_radius(16)
                    .stroke(Stroke::new(1., BORDER)),
            )
            .show(ctx, |ui| {
                ui.set_width(if matches!(dialog, Dialog::Help | Dialog::Catalog) {
                    754.
                } else if dialog == Dialog::Tracking {
                    600.
                } else if matches!(
                    dialog,
                    Dialog::Feedback | Dialog::Connect | Dialog::Subtitles
                ) {
                    536.
                } else if matches!(dialog, Dialog::Versions | Dialog::Markers | Dialog::Links) {
                    500.
                } else {
                    420.
                });
                ui.set_max_height(ctx.content_rect().height() - 96.);
                let heading = ui.allocate_space(vec2(ui.available_width(), 34.)).1;
                text(
                    ui,
                    heading.left_center(),
                    Align2::LEFT_CENTER,
                    title,
                    display(23.),
                    MAIN,
                );
                if can_close
                    && tool(
                        ui,
                        at(heading.right() - 28., heading.top() + 2., 28., 28.),
                        i::X,
                        tr("Lukk", "Close"),
                        false,
                        true,
                    )
                {
                    self.dialog = None;
                }
                ui.add_space(7.);
                match dialog {
                    Dialog::Catalog => self.catalog_modal(ui),
                    Dialog::RenameLayer(id) => self.rename_layer_modal(ui, id),
                    Dialog::DeleteLayer(id) => self.delete_layer_modal(ui, id),
                    Dialog::Help => self.help_modal(ui),
                    Dialog::Updates => self.updates_modal(ui),
                    Dialog::Project => self.project_modal(ui),
                    Dialog::Versions => self.versions_modal(ui),
                    Dialog::Markers => self.markers_modal(ui),
                    Dialog::Feedback => self.feedback_modal(ui),
                    Dialog::Links => self.links_modal(ui),
                    Dialog::Connect => self.connect_modal(ui, ctx),
                    Dialog::Export => self.export_modal(ui),
                    Dialog::Subtitles => self.subtitles_modal(ui),
                    Dialog::Tracking => self.tracking_modal(ui),
                    Dialog::Conflict => self.conflict_modal(ui),
                    Dialog::Close => self.close_modal(ui),
                }
            });
        if modal.should_close() && can_close && self.dialog == Some(dialog) {
            self.dialog = None;
        }
    }

    fn project_modal(&mut self, ui: &mut Ui) {
        let mut changed = false;
        ui.label(tr("Navn i appen", "Project name"));
        // A cut or select-all/delete can leave the text field temporarily
        // empty. Keep the last valid project name until typing resumes.
        let focus = self.workspace.project_name.is_none();
        let name = self
            .workspace
            .project_name
            .get_or_insert_with(|| self.p.name.clone());
        let id = ("project_name", self.store.as_ref().map(|s| &s.path));
        let field = ui.add(
            text_field(ui, id, name, false)
                .char_limit(64)
                .desired_width(f32::INFINITY),
        );
        if focus {
            field.request_focus();
        }
        if field.changed() && !name.trim().is_empty() && self.p.name != *name {
            self.p.name.clone_from(name);
            changed = true;
        }
        if field.lost_focus() && name.trim().is_empty() {
            name.clone_from(&self.p.name);
        }
        changed |= self.format_options(ui);
        if changed {
            self.change(true);
        }
        ui.add_space(5.);
        if let Some(store) = &self.store {
            ui.label(
                RichText::new(store.path.display().to_string())
                    .color(SUB)
                    .size(12.5),
            );
            if btn(
                ui,
                i::FOLDER,
                crate::language::hint!("Vis i Finder", "Show in Finder"),
                Btn::Soft,
            ) {
                platform::reveal(&store.path);
            }
        }
        if btn(
            ui,
            i::CLOCK_COUNTER_CLOCKWISE,
            tr("Arbeidsversjoner", "Project versions"),
            Btn::Soft,
        ) {
            self.perform(Self::show_versions);
        }
        if !self.p.media.is_empty()
            && btn(
                ui,
                i::LINK,
                tr(
                    "Finn manglende filer i en mappe",
                    "Find missing files in a folder",
                ),
                Btn::Soft,
            )
        {
            self.perform(|s| s.choose_link(None));
        }
        if btn(ui, i::COPY, tr("Lagre en kopi", "Save a copy"), Btn::Soft) {
            self.perform(|s| s.create(true, None).map(drop));
        }
        if btn(ui, i::PLUS, tr("Nytt prosjekt", "New project"), Btn::Soft) {
            self.perform(|s| s.create(false, None).map(drop));
        }
    }

    fn conflict_modal(&mut self, ui: &mut Ui) {
        ui.label(tr("Originalen er bevart. Du kan lagre redigeringen som et eget prosjekt eller åpne versjonen på disken.","Your original is safe. Save your edits as a copy or reopen the version on disk."));
        if btn(
            ui,
            i::COPY,
            tr("Lagre som kopi", "Save as a copy"),
            Btn::Primary,
        ) {
            self.perform(|s| s.create(true, None).map(drop));
        }
        if btn(
            ui,
            i::ARROWS_CLOCKWISE,
            tr(
                "Forkast mine endringer og les fra disk",
                "Discard my edits and reload",
            ),
            Btn::Danger,
        ) {
            self.perform(Self::reload_conflict);
        }
    }

    fn close_modal(&mut self, ui: &mut Ui) {
        if self.agents.run.is_some() {
            ui.label(tr(
                "Agenten behandler kommentarene dine.",
                "Your agent is reviewing the comments.",
            ));
            if btn(
                ui,
                i::X,
                tr("Avbryt gjennomgang", "Cancel review"),
                Btn::Danger,
            ) {
                self.cancel_review();
                self.dialog = None;
            }
            return;
        }
        ui.label(tr(
            "Vent til jobben er ferdig, eller avbryt eksporten før du lukker prosjektet.",
            "Wait for the job to finish or cancel the export before closing the project.",
        ));
        if self.render.as_ref().is_some_and(Job::running)
            && btn(ui, i::X, tr("Avbryt eksport", "Cancel export"), Btn::Danger)
        {
            self.render.as_ref().unwrap().cancel();
            self.dialog = Some(Dialog::Export);
        }
        if btn(
            ui,
            i::CHECK,
            tr("Tilbake til filmen", "Back to movie"),
            Btn::Soft,
        ) {
            self.dialog = None;
        }
    }

    fn format_options(&mut self, ui: &mut Ui) -> bool {
        ui.add_space(4.);
        ui.label(tr("Bildeformat", "Aspect ratio"));
        let mut changed = false;
        ui.horizontal(|ui| {
            for (aspect, label) in super::framing::aspects() {
                changed |= ui
                    .selectable_value(&mut self.p.aspect, aspect, label)
                    .changed();
            }
        });
        if changed {
            self.mobile.active = false;
        }
        ui.horizontal(|ui| {
            ui.label(tr("Bilder per sekund", "Frames per second"));
            ComboBox::from_id_salt("fps")
                .selected_text(model::fps_label(self.p.fps_milli))
                .show_ui(ui, |ui| {
                    for fps in FPS {
                        changed |= ui
                            .selectable_value(&mut self.p.fps_milli, fps, model::fps_label(fps))
                            .changed();
                    }
                });
        });
        changed
    }

    fn export_modal(&mut self, ui: &mut Ui) {
        if let Some(job) = &self.render {
            match job.status() {
                Status::Rendering { percent } => {
                    ui.label(tr(
                        "Du kan lukke dette panelet og fortsette å redigere under eksporten.",
                        "You can close this panel and keep editing during export.",
                    ));
                    ui.add(
                        ProgressBar::new(percent as f32 / 100.)
                            .show_percentage()
                            .fill(ACCENT),
                    );
                    if btn(ui, i::X, tr("Avbryt eksport", "Cancel export"), Btn::Danger) {
                        job.cancel();
                    }
                    return;
                }
                Status::Complete { file } => {
                    ui.colored_label(ACCENT, tr("Filmen er klar.", "Your movie is ready."));
                    ui.label(file.path.display().to_string());
                    if let Some(credits) = &job.music_credits {
                        Frame::new().fill(RAISED).inner_margin(12).corner_radius(9).show(ui, |ui| {
                            ui.colored_label(ACCENT, tr("Husk å kreditere musikken", "Remember to credit the music"));
                            ui.label(tr(
                                "Du har brukt musikk fra Free To Use. Lim inn dette i beskrivelsen når du deler på YouTube, Instagram eller andre sosiale medier.",
                                "You used music from Free To Use. Paste these credits into the description when sharing on YouTube, Instagram or other social platforms."));
                            ScrollArea::vertical().max_height(90.).show(ui, |ui| {
                                ui.label(RichText::new(credits).color(SOFT).size(13.));
                            });
                            if btn(ui, i::COPY_SIMPLE, tr("Kopier kreditering", "Copy credits"), Btn::Primary) {
                                ui.ctx().copy_text(credits.clone());
                            }
                        });
                    }
                    let mut details = file.codec.label().to_string();
                    if !file.codec.audio_only() {
                        details.push_str(&format!("   ·   {} × {}", file.width, file.height));
                    }
                    ui.label(format!("{details}   ·   {:.1} MB", file.bytes as f64 / 1e6));
                    if btn(
                        ui,
                        i::FOLDER_OPEN,
                        crate::language::hint!("Vis i Finder", "Show in Finder"),
                        Btn::Primary,
                    ) {
                        platform::reveal(&file.path);
                    }
                }
                Status::Cancelled => {
                    ui.label(tr("Eksporten ble avbrutt.", "Export cancelled."));
                }
                Status::Failed { message } => {
                    ui.colored_label(ALERT, message);
                }
            }
            if btn(
                ui,
                i::ARROWS_CLOCKWISE,
                tr("Ny eksport", "New export"),
                Btn::Soft,
            ) {
                self.render = None;
            }
            return;
        }
        ui.label(format!(
            "{}   ·   {} fps",
            precise(self.p.duration()),
            model::fps_label(self.p.fps_milli),
        ));
        ui.horizontal(|ui| {
            let w = ui.available_width();
            for (mobile, width, symbol, label) in [
                (
                    false,
                    144.,
                    i::FILM_STRIP,
                    format!("{}  {}", tr("Prosjekt", "Project"), self.p.aspect.label()),
                ),
                (
                    true,
                    w - 144. - ui.spacing().item_spacing.x,
                    i::DEVICE_MOBILE,
                    tr(
                        "Mobil 9:16  ·  Reels, Shorts, TikTok",
                        "Mobile 9:16  ·  Reels, Shorts, TikTok",
                    )
                    .to_owned(),
                ),
            ] {
                let rect = ui.allocate_space(vec2(width, 33.)).1;
                if action(
                    ui,
                    rect,
                    symbol,
                    &label,
                    if mobile == self.mobile.active {
                        Btn::Active
                    } else {
                        Btn::Soft
                    },
                )
                .clicked()
                {
                    self.mobile.active = mobile;
                }
            }
        });
        ui.add_space(5.);
        let (resolution, codec, container, quality) = if self.mobile.active {
            self.mobile_options(ui);
            (Resolution::FullHd, Codec::H264, "mp4", Quality::Youtube)
        } else {
            self.custom_export_options(ui);
            (
                self.resolution,
                self.codec,
                self.container,
                self.export_quality,
            )
        };
        if let Some(credits) = self.p.music_credits(codec) {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(
                        "Husk kreditering i beskrivelsen",
                        "Credit music in the description",
                    ))
                    .color(ACCENT),
                );
                if ui
                    .button(tr("Kopier kreditering", "Copy credits"))
                    .clicked()
                {
                    ui.ctx().copy_text(credits);
                }
            });
        }
        ui.add_space(9.);
        if btn(
            ui,
            i::EXPORT,
            tr("Velg fil og eksporter", "Choose file and export"),
            if self.p.clips.is_empty() {
                Btn::Disabled
            } else {
                Btn::Primary
            },
        ) {
            self.perform(|s| {
                s.save()?;
                let suffix = if s.mobile.active && s.p.aspect != model::Aspect::Portrait {
                    " 9x16"
                } else {
                    ""
                };
                let name = format!("{}{suffix}.{container}", s.p.name.replace('/', "-"));
                if let Some(path) = platform::panel("export", s.folder(), &name)?
                    .into_iter()
                    .next()
                {
                    let mut snapshot = s.p.clone();
                    if s.mobile.active {
                        snapshot.set_mobile(s.mobile.framing);
                    }
                    let job = Job::start(snapshot, resolution, codec, quality, path)?;
                    s.remind_credits = job.music_credits.is_some();
                    s.render = Some(job);
                }
                Ok(())
            });
        }
    }

    fn custom_export_options(&mut self, ui: &mut Ui) {
        let available = ui.available_width();
        ui.strong(tr("Filformat", "File format"));
        let label = |c: Codec, ext: &str| format!("{}    ·    {}", ext.to_uppercase(), c.label());
        ComboBox::from_id_salt("export_format")
            .width(available)
            .height(306.)
            .selected_text(label(self.codec, self.container))
            .show_ui(ui, |ui| {
                for group in [false, true] {
                    if group {
                        ui.separator();
                    }
                    ui.label(
                        RichText::new(if group {
                            tr("Bare lyd", "Audio only")
                        } else {
                            "Video"
                        })
                        .color(SUB),
                    );
                    for codec in Codec::ALL.into_iter().filter(|c| c.audio_only() == group) {
                        for ext in codec.extensions() {
                            if ui
                                .selectable_label(
                                    self.codec == codec && self.container == *ext,
                                    label(codec, ext),
                                )
                                .clicked()
                            {
                                if codec == Codec::Gif && self.codec != codec {
                                    self.resolution = Resolution::Sd;
                                }
                                self.codec = codec;
                                self.container = ext;
                            }
                        }
                    }
                }
            });
        ui.add_space(4.);
        if !self.codec.audio_only() {
            ui.strong(tr("Oppløsning", "Resolution"));
            for (res, name) in [
                (Resolution::Sd, "SD"),
                (Resolution::Hd, "HD"),
                (Resolution::FullHd, "Full HD"),
                (Resolution::Qhd, "QHD"),
                (Resolution::Uhd, "4K UHD"),
            ] {
                let (w, h) = self.p.aspect.size(res.pixels());
                let row = ui.allocate_space(vec2(available, 32.)).1;
                let on = res == self.resolution;
                let res_click = hit(ui, name, row);
                ui.painter().rect_filled(
                    row,
                    7,
                    if on {
                        ACTIVE
                    } else if res_click.hovered() {
                        HOVER
                    } else {
                        RAISED
                    },
                );
                text(
                    ui,
                    row.left_center() + vec2(13., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    bold(14.),
                    if on { ACCENT } else { MAIN },
                );
                text(
                    ui,
                    row.right_center() - vec2(15., 0.),
                    Align2::RIGHT_CENTER,
                    format!("{w} × {h}"),
                    mono(13.),
                    SOFT,
                );
                if res_click.clicked() {
                    self.resolution = res;
                }
            }
        }
        let youtube = self.codec == Codec::H264 && self.container == "mp4";
        if !youtube && self.export_quality == Quality::Youtube {
            self.export_quality = Quality::Balanced;
        }
        if self.codec.supports_quality() {
            ui.add_space(3.);
            ui.strong(tr("Kvalitet", "Quality"));
            ui.horizontal(|ui| {
                let qualities = [
                    Quality::Compact,
                    Quality::Balanced,
                    Quality::High,
                    Quality::Youtube,
                ];
                let count = if youtube { 4 } else { 3 };
                let width =
                    (available - ui.spacing().item_spacing.x * (count - 1) as f32) / count as f32;
                for &q in &qualities[..count] {
                    let r = ui.allocate_space(vec2(width, 32.)).1;
                    if action(
                        ui,
                        r,
                        "",
                        q.label(),
                        if q == self.export_quality {
                            Btn::Active
                        } else {
                            Btn::Soft
                        },
                    )
                    .clicked()
                    {
                        self.export_quality = q;
                    }
                }
            });
        }
        let note = match self.codec {
            Codec::H264 if self.export_quality == Quality::Youtube => tr(
                "Rec.709 SDR   ·   Tilpasset bildefrekvens og oppløsning.",
                "Rec.709 SDR   ·   Matched to frame rate and resolution.",
            ),
            Codec::H264 => tr(
                "Rec.709 SDR   ·   God kompatibilitet for deling.",
                "Rec.709 SDR   ·   Widely supported for sharing.",
            ),
            Codec::Hevc10 => tr(
                "Rec.709 SDR   ·   Bevarer flere nyanser fra 10-bits opptak.",
                "Rec.709 SDR   ·   Preserves more shades from 10-bit footage.",
            ),
            Codec::Prores422 | Codec::ProresHq => tr(
                "Rec.709 SDR   ·   For videre redigering. Store filer.",
                "Rec.709 SDR   ·   For further editing. Large files.",
            ),
            Codec::Vp9 | Codec::Av1 => tr(
                "Rec.709 SDR   ·   Kompakte filer. Tar mer tid å eksportere.",
                "Rec.709 SDR   ·   Compact files. Slower to encode.",
            ),
            Codec::Gif => tr(
                "Gjentas uten lyd. Velg kort varighet og lav oppløsning.",
                "Silent loop. Use a short duration and low resolution.",
            ),
            Codec::Mpeg4 => tr(
                "Rec.709 SDR   ·   For eldre avspillere.",
                "Rec.709 SDR   ·   For older players.",
            ),
            _ => tr(
                "48 kHz   ·   Stereo   ·   Samlet lyd fra alle aktive spor.",
                "48 kHz   ·   Stereo   ·   Mix of all active tracks.",
            ),
        };
        ui.label(RichText::new(note).color(SUB));
    }
}
