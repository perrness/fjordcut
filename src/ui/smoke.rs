//! Optional Mac UI smoke test, excluded from production builds. Only saves
//! the editor's own egui surface. AVPlayerLayer is tested separately.
use super::{layer_smoke::timeline_x, *};

pub(super) struct Test {
    start: Instant,
    shot: bool,
    play: bool,
    pub(super) folder: Option<PathBuf>,
    mode: String,
    bench: Bench,
    revision: u64,
    before: Option<Project>,
    pub(super) poster: Option<TextureHandle>,
    input: usize,
    button: Option<egui::Pos2>,
}

impl Test {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            shot: false,
            play: false,
            mode: std::env::var("FJORDCUT_SMOKE_MODE").unwrap_or_default(),
            bench: Bench::new(),
            revision: 0,
            before: None,
            poster: None,
            input: 0,
            button: None,
            folder: std::env::var_os("FJORDCUT_SMOKE_DIR").map(Into::into),
        }
    }
}

impl Editor {
    pub(super) fn ui_test(&mut self, ctx: &Context) {
        let Some(folder) = self.test.folder.clone() else {
            return;
        };
        let movie = self.store.is_some() && !self.p.clips.is_empty();
        let elapsed = self.test.start.elapsed();
        ctx.request_repaint_after(Duration::from_millis(30));
        if elapsed.as_secs() > 30 {
            eprintln!(
                "UI timeout. AVPlayer ready = {}, UI shown = {}, at = {}, error = {:?}",
                self.player.ready(),
                self.shown,
                self.head,
                self.preview_error
            );
            eprintln!("mode {} step {}", self.test.mode, self.test.input);
            std::process::exit(1);
        }
        if matches!(self.test.mode.as_str(), "skill-codex" | "skill-claude") {
            let agent = self.test.agent();
            match self.test.input {
                0 => {
                    assert_eq!(
                        self.store.as_ref().unwrap().path,
                        folder.join("skill.fjord")
                    );
                    assert_eq!(self.root, folder);
                    self.show_dialog(Dialog::Connect);
                    self.test.input = 1;
                }
                7 if self.test.bench.phase.elapsed() >= Duration::from_millis(300) => {
                    assert!(!agent.skill_path(&folder).exists());
                    ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                    self.test.input = 8;
                }
                8 if Self::save_shot(ctx, &folder.join("preview.png")) => self.test.input = 9,
                12 => {
                    assert!(agent.skill_installed(&folder).unwrap());
                    assert!(!self.agents.sharing() && !self.dirty);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
            return;
        }
        if self.test.mode == "extension" {
            match self.test.input {
                0 => {
                    self.show_dialog(Dialog::Connect);
                    self.test.input = 1;
                }
                4 => {
                    assert!(self.agents.chatgpt && !self.agents.sharing());
                    assert!(!state_folder().join("extensions").exists());
                    self.test.input = 5;
                }
                8 => {
                    assert!(!self.agents.chatgpt);
                    self.test.input = 9;
                }
                12 => {
                    assert!(state_folder().join("extensions/Fjordcut.mcpb").is_file());
                    assert!(!self.agents.sharing());
                    // The driver installs our bundle into a disposable Claude profile.
                    // Keep the panel open until it notices, before sharing a movie.
                    if ctx
                        .data(|d| d.get_temp::<Rect>(egui::Id::new("manage-claude")))
                        .is_some()
                    {
                        self.test.input = 13;
                    }
                }
                16 => {
                    assert!(self.agents.sharing(), "{:?}", self.message);
                    self.dialog = None;
                    fs::write(folder.join("sharing"), "").unwrap();
                    self.test.input = 17;
                }
                17 if self.p.name == "From Claude" && !folder.join("history").exists() => {
                    self.history(false).unwrap();
                    assert!(self.p.clips.is_empty());
                    self.history(true).unwrap();
                    assert_eq!(self.p.clips.len(), 1);
                    assert!(self.agents.sharing());
                    fs::write(folder.join("history"), "").unwrap();
                }
                17 if folder.join("stop").exists() => {
                    self.show_dialog(Dialog::Connect);
                    self.test.input = 18;
                }
                21 => {
                    assert!(!self.agents.sharing());
                    fs::write(folder.join("stopped"), "").unwrap();
                    self.test.input = 22;
                }
                22 if folder.join("reshare").exists() => self.test.input = 23,
                26 => {
                    assert!(self.agents.sharing());
                    self.check_sharing();
                    fs::write(folder.join("reshared"), "").unwrap();
                    self.test.input = 27;
                }
                27 if folder.join("external").exists() => {
                    // A folder client saved after the share check but just
                    // before watch was due. Do not lose its new revision.
                    self.dialog = None;
                    self.watch_at = Instant::now() - Duration::from_secs(1);
                    self.watch();
                    self.test.bench.phase = Instant::now();
                    self.test.input = 28;
                }
                28 if self.revision == 6 || self.test.bench.phase.elapsed().as_secs() >= 3 => {
                    assert!(!self.agents.sharing());
                    assert_eq!(self.p.name, "Folder edit");
                    self.history(false).unwrap();
                    assert_eq!(self.p.name, "From Claude");
                    fs::write(folder.join("undone"), "").unwrap();
                    self.test.input = 29;
                }
                29 if folder.join("share-before-home").exists() => {
                    self.choose_agent_folder(folder.parent().unwrap()).unwrap();
                    self.show_dialog(Dialog::Connect);
                    self.test.input = 40;
                }
                33 => {
                    assert!(self.agents.sharing());
                    self.dialog = None;
                    fs::write(folder.join("shared-before-home"), "").unwrap();
                    self.test.input = 34;
                }
                34 if folder.join("home").exists() => self.test.input = 35,
                38 => {
                    assert!(self.store.is_none() && !self.agents.sharing());
                    assert!(self.has_agent_folder(), "Home lost the chosen MCP folder");
                    assert_eq!(self.root, folder.parent().unwrap());
                    fs::write(folder.join("returned"), "").unwrap();
                    self.test.input = 39;
                }
                39 if folder.join("done").exists() => {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
            return;
        }
        if self.test.mode == "listen" {
            self.listen_test(ctx, &folder);
            return;
        }
        if self.test.mode == "subtitles" {
            match self.test.input {
                0 if self.shown && self.player.ready() => {
                    self.test.revision = self.revision;
                    self.review.range = [Some(0), Some(5_000)];
                    assert!(unsafe { fc_choose_menu(c"subtitles".as_ptr()) });
                    self.test.input = 1;
                }
                1 | 4 if self.dialog == Some(Dialog::Subtitles) => {
                    let preview = self.test.input == 4;
                    if preview && !self.subtitle_preview_ready() {
                        return;
                    }
                    let file = if preview { "draft.png" } else { "speech.png" };
                    if Self::save_shot(ctx, &folder.join(file)) {
                        self.test.input += 1;
                        self.test.shot = false;
                    } else if !self.test.shot {
                        self.test.shot = true;
                        self.test.bench.phase = Instant::now();
                    } else if self.test.bench.phase.elapsed().as_millis() > 200 {
                        ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                        self.test.bench.phase = Instant::now();
                    }
                }
                7 if self.dialog.is_none() => {
                    assert_eq!(self.revision, self.test.revision + 1);
                    assert!(self.p.overlays.iter().any(|o| o.subtitle));
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
            return;
        }
        if self.test.mode.starts_with("updates") {
            use updates::Install;
            // A download must stay inside Fjordcut even if macOS can't open a browser.
            let mut links = vec![];
            ctx.output_mut(|o| {
                o.commands.retain(|cmd| {
                    if let egui::OutputCommand::OpenUrl(link) = cmd {
                        links.push(link.url.clone());
                        return false;
                    }
                    true
                });
            });
            assert!(links.is_empty(), "Unexpected browser handoff: {links:?}");
            match self.test.input {
                0 if self.test.mode == "updates-manual" => {
                    assert!(!self.prefs.automatic_updates && self.updates.due());
                    assert!(self.store.as_ref().unwrap().path.ends_with("updates.fjord"));
                    assert!(unsafe { fc_choose_menu(c"updates".as_ptr()) });
                    self.test.input = 4;
                }
                0 if self.updates.available.is_some() => {
                    let update = self.updates.available.as_mut().unwrap();
                    assert_eq!(
                        update.url,
                        "https://github.com/perrness/fjordcut/releases/download/v9.8.7/Fjordcut-9.8.7-macOS-arm64.zip"
                    );
                    // The signed updater test uses only a disposable bundle and a loopback server.
                    if self.test.mode == "updates-install" {
                        let port: u16 = std::env::var("FJORDCUT_SMOKE_PORT")
                            .unwrap()
                            .parse()
                            .unwrap();
                        update.url =
                            format!("http://127.0.0.1:{port}/Fjordcut-9.8.7-macOS-arm64.zip");
                        if std::env::var("FJORDCUT_SMOKE_CASE").unwrap() == "install" {
                            let store = Store::new(&folder.join("test.fjord")).unwrap();
                            let snap = store.create(Project::new("Before")).unwrap();
                            self.use_project(store, snap);
                        }
                    }
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(1050., 680.)));
                    self.test.input = 1;
                }
                3 if self.test.mode == "updates-install" => {
                    assert!(self.dialog == Some(Dialog::Updates));
                    let case = std::env::var("FJORDCUT_SMOKE_CASE").unwrap();
                    match &self.updates.install {
                        Install::Downloading(1..=99) if case == "cancel" => {
                            let retry = folder.join("cancelled").exists();
                            self.updates.cancel();
                            assert_eq!(self.updates.install, Install::Idle);
                            if retry {
                                self.test.input = 8;
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            } else {
                                self.dialog = None;
                                self.test.input = 17;
                            }
                        }
                        Install::Ready if case == "quit" => {
                            self.test.input = 8;
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        Install::Ready => {
                            assert_eq!(case, "install");
                            if !Self::save_shot(ctx, &folder.join("ready.png")) {
                                ctx.send_viewport_cmd(ViewportCommand::Screenshot(
                                    Default::default(),
                                ));
                                return;
                            }
                            self.dirty = true;
                            self.importing = true;
                            assert!(self.restart_for_update().is_err());
                            assert!(self.dirty);
                            self.importing = false;
                            let inode = self.saved_inode;
                            self.saved_inode = 0;
                            assert!(self.restart_for_update().is_err());
                            assert!(self.dialog == Some(Dialog::Conflict));
                            assert_eq!(self.updates.install, Install::Ready);
                            self.saved_inode = inode;
                            self.dirty = false;
                            self.show_dialog(Dialog::Updates);
                            self.test.input = 9;
                        }
                        Install::Failed(_) | Install::Rejected => {
                            eprintln!("Stopped update: {:?}", self.updates.install);
                            assert!(
                                matches!(case.as_str(), "bad-feed" | "bad-zip" | "wrong-url"),
                                "{case}"
                            );
                            self.test.input = 8;
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        Install::Idle | Install::Unavailable => panic!("Installer did not start"),
                        _ => {}
                    }
                }
                11 => {
                    assert_eq!(self.updates.install, Install::Installing);
                    assert!(!self.dirty);
                }
                // Wait for the test server to observe cancellation, then click again.
                17 if folder.join("cancelled").exists() => self.test.input = 1,
                3 => {
                    assert!(self.dialog == Some(Dialog::Updates));
                    assert_eq!(self.updates.install, Install::Unavailable);
                    self.dialog = None;
                    self.updates.install = Install::Downloading(23);
                    self.test.input = 13;
                }
                16 => {
                    assert!(
                        self.dialog == Some(Dialog::Updates),
                        "Lost click during progress"
                    );
                    assert_eq!(self.updates.install, Install::Downloading(42));
                    self.dialog = None;
                    self.updates.install = Install::Idle;
                    self.updates.available = None;
                    // AppKit menu availability is refreshed before ui_test on the next frame.
                    self.test.input = 12;
                }
                12 => {
                    assert!(unsafe { fc_choose_menu(c"updates".as_ptr()) });
                    self.test.input = 4;
                }
                4 if !self.updates.checking => {
                    assert!(self.dialog == Some(Dialog::Updates));
                    assert!(self.updates.available.is_some());
                    if self.test.mode == "updates-manual" {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    } else {
                        self.test.input = 5;
                    }
                }
                7 => {
                    assert!(!self.prefs.automatic_updates);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
            return;
        }
        if self.test.mode == "frames" {
            if self.test.input == 0 && self.shown && self.player.ready() {
                assert_eq!(
                    self.store.as_ref().unwrap().path,
                    folder.join("steps.fjord")
                );
                assert_eq!((self.p.fps_milli, self.p.duration()), (59940, 1002));
                self.test.input = 1;
            }
            return;
        }
        if self.test.mode == "controls" {
            if self.test.input == 0 && self.shown && self.player.ready() {
                assert_eq!(
                    self.store.as_ref().unwrap().path,
                    folder.join("controls.fjord")
                );
                self.test.before = Some(self.p.clone());
                self.test.input = 1;
            }
            return;
        }
        if self.test.mode.starts_with("batch-") {
            if self.test.input == 0 && self.shown && self.player.ready() {
                assert_eq!(
                    self.store.as_ref().unwrap().path,
                    folder.join("batch.fjord")
                );
                self.seek(400, true);
                self.agents.advanced = true;
                self.show_dialog(Dialog::Connect);
                self.test.bench.phase = Instant::now();
                self.test.input = 1;
            }
            return;
        }
        if self.test.mode == "feedback" {
            if self.test.input == 0 && self.shown && self.player.ready() {
                assert_eq!(
                    self.store.as_ref().unwrap().path,
                    folder.join("review.fjord")
                );
                self.seek(610, true);
                self.test.input = 1;
            }
            return;
        }
        if self.test.mode == "menus" {
            self.test_menus(ctx, &folder);
            return;
        }
        if self.test.mode == "reconnect" {
            assert_eq!(
                self.store.as_ref().unwrap().path,
                folder.join("moved.fjord")
            );
            if !self.test.shot && self.preview_error.is_some() {
                self.test.shot = true;
                self.find_links(None, folder.join("new-location")).unwrap();
            } else if self.dialog == Some(Dialog::Links) && !self.test.play {
                assert_eq!(self.links.found.len(), 2);
                self.apply_links().unwrap();
                self.save().unwrap();
                assert_eq!(self.revision, 4);
                self.test.play = true;
            } else if self.test.play && !self.loading && self.player.ready() && self.shown {
                assert_eq!(self.p.clips[0].grade.saturation, 1.2);
                assert!(self.p.media[1].music);
                self.history(false).unwrap();
                assert!(!self.p.media[0].path.exists());
                self.history(true).unwrap();
                assert!(self.p.media[0].path.is_file());
                eprintln!("Pass: offline project, relink two originals, preview, undo and redo.");
                ctx.send_viewport_cmd(ViewportCommand::Close);
                self.test.play = false;
            }
            return;
        }
        if matches!(self.test.mode.as_str(), "clipboard" | "resume" | "notes") {
            if self.test.input == 0 && self.player.ready() && self.shown {
                assert_eq!(
                    self.store.as_ref().unwrap().path,
                    folder.join("clipboard.fjord")
                );
                self.test.input = 1;
            }
            return;
        }
        if matches!(
            self.test.mode.as_str(),
            "gestures" | "conflict" | "library" | "review-left" | "review-right"
        ) {
            if self.test.input == 0 && self.player.ready() && self.shown {
                assert_eq!(
                    self.store.as_ref().unwrap().path,
                    folder.join(format!("{}.fjord", self.test.mode))
                );
                self.test.input = 1;
            }
            return;
        }
        if self.test.mode == "performance" {
            self.benchmark(ctx, &folder);
            return;
        }
        if movie && self.player.ready() && !self.test.play {
            self.test.play = true;
            eprintln!("First picture in {:.0} ms", elapsed.as_secs_f64() * 1000.);
            self.toggle();
        }
        if !self.test.shot
            && elapsed.as_millis() > 500
            && (!movie || (self.test.play && self.player.ready() && self.head > 300))
        {
            self.pause();
            self.test.shot = true;
            eprintln!("AVPlayer at {} ms", self.head);
            if self.test.mode == "sync" {
                assert_eq!(
                    self.store.as_ref().unwrap().path,
                    folder.join("bridge.fjord")
                );
                self.test.revision = self.revision;
                self.test.before = Some(self.p.clone());
                fs::write(folder.join("ready"), self.revision.to_string()).unwrap();
                return;
            }
            // Egui screenshots exclude the native AVPlayerLayer. For a
            // layout check we can render the actual same scene and playhead
            // into egui too. This never runs during the performance test.
            if movie
                && matches!(
                    self.test.mode.as_str(),
                    "layout" | "wheels" | "curves" | "presets" | "scopes" | "music"
                )
            {
                if self.test.mode == "music" {
                    self.open_music(None).unwrap();
                }
                if self.test.mode == "scopes" {
                    self.set_scopes(true);
                }
                self.color_panel.page = match self.test.mode.as_str() {
                    "wheels" | "scopes" => grading::Page::Wheels,
                    "curves" => grading::Page::Curves,
                    "presets" => grading::Page::Presets,
                    _ => grading::Page::Basic,
                };
                let frame = media::Scene::new(&self.p, self.quality, self.bypass)
                    .unwrap()
                    .frame(self.head)
                    .unwrap();
                let im = media::decode(&frame).unwrap();
                let img = egui::ColorImage::from_rgb(
                    [im.width() as usize, im.height() as usize],
                    im.as_raw(),
                );
                self.test.poster =
                    Some(ctx.load_texture("test_frame", img, TextureOptions::LINEAR));
                self.test.bench.phase = Instant::now();
                return;
            }
            if let Some(dialog) = match self.test.mode.as_str() {
                "export" => Some(Dialog::Export),
                "help" => Some(Dialog::Help),
                "shortcuts" => {
                    self.open_guide(true);
                    Some(Dialog::Help)
                }
                "search" => {
                    self.open_guide(false);
                    self.guide.query = "farge".to_string();
                    Some(Dialog::Help)
                }
                "connect" => Some(Dialog::Connect),
                "settings" => Some(Dialog::Project),
                "response" => {
                    self.show_feedback(None, true).unwrap();
                    self.open_thread(self.p.feedback[0].id);
                    Some(Dialog::Feedback)
                }
                "inbox" => {
                    self.show_feedback(None, true).unwrap();
                    Some(Dialog::Feedback)
                }
                "review" => {
                    self.show_feedback(Some([0.72, 0.58]), false).unwrap();
                    self.review.draft = tr(
                        "La dette spille litt lenger. Behold de varme fargene i himmelen.",
                        "Hold this shot a little longer. Keep the warm sky.",
                    )
                    .into();
                    Some(Dialog::Feedback)
                }
                "markers" => {
                    self.show_markers();
                    Some(Dialog::Markers)
                }
                "versions" => {
                    self.show_versions().unwrap();
                    Some(Dialog::Versions)
                }
                _ => None,
            } {
                self.show_dialog(dialog);
                self.test.bench.phase = Instant::now();
                return;
            }
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
        }
        if self.test.mode == "sync"
            && self.test.shot
            && self.revision == self.test.revision + 1
            && !self.loading
        {
            assert_eq!(self.p.name, "MCP change");
            assert!(self.p.clips.iter().all(|c| c.grade.saturation == 0.));
            self.history(false)
                .expect("Undo the external edit in the app");
            assert_eq!(self.test.before.as_ref(), Some(&self.p));
            self.seek(750, true);
            self.split();
            self.save().unwrap();
            self.switch_language();
            fs::write(folder.join("done"), self.revision.to_string()).unwrap();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if self.test.shot
            && (self.dialog.is_some() || self.test.poster.is_some())
            && (self.test.mode != "scopes" || self.scopes.ready())
            && !self.review.loading
            && self.test.bench.phase.elapsed().as_millis() > 250
        {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            self.test.bench.phase = Instant::now();
        }
        let file = if movie { "editor.png" } else { "welcome.png" };
        if Self::save_shot(ctx, &folder.join(file)) {
            eprintln!("Wrote {file}");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

unsafe extern "C" {
    pub(super) fn fc_choose_menu(verb: *const std::ffi::c_char) -> bool;
    fn fc_test_frames() -> u64;
    fn fc_test_grades() -> u64;
    fn fc_test_seeks() -> u64;
    fn fc_test_at() -> i64;
    fn fc_test_exposure() -> i32;
}

struct Bench {
    phase: Instant,
    stage: u8,
    prev: Instant,
    step: usize,
    head: Ms,
    frames: u64,
    grades: u64,
    seeks: u64,
    waiting: bool,
    samples: Vec<f64>,
    data: serde_json::Value,
}

impl Bench {
    fn new() -> Self {
        Self {
            phase: Instant::now(),
            prev: Instant::now(),
            stage: 0,
            step: 0,
            head: 0,
            frames: 0,
            grades: 0,
            seeks: 0,
            waiting: false,
            samples: vec![],
            data: serde_json::json!({}),
        }
    }
    fn next(&mut self, head: Ms) {
        self.phase = Instant::now();
        self.prev = self.phase;
        self.stage += 1;
        self.head = head;
        self.frames = unsafe { fc_test_frames() };
        self.grades = unsafe { fc_test_grades() };
        self.step = 0;
        self.waiting = false;
        self.samples.clear();
    }
    fn finish(&mut self, key: &str) {
        self.samples.sort_by(f64::total_cmp);
        let n = self.samples.len();
        self.data[key] = serde_json::json!({"count":n,"min_ms":self.samples[0],"median_ms":self.samples[n/2],
            "p95_ms":self.samples[(n*95/100).min(n-1)],"max_ms":self.samples[n-1]});
        eprintln!("{key} {}", self.data[key]);
    }
}

impl Editor {
    // Measure the real playback clock, frames completed by Core Image, time to
    // an exact AVPlayer seek callback, and time to a new exposure in a frame.
    fn benchmark(&mut self, ctx: &Context, dir: &Path) {
        ctx.request_repaint();
        let bench = &mut self.test.bench;
        let elapsed = bench.phase.elapsed();
        match bench.stage {
            0 if self.player.ready() && self.shown => {
                assert_eq!(self.store.as_ref().unwrap().path, dir.join("bench.fjord"));
                bench.data["first_picture_ms"] = serde_json::json!(elapsed.as_millis());
                bench.next(self.head);
                self.toggle();
            }
            1 if self.head >= 500 => bench.next(self.head),
            2 | 3 if elapsed.as_secs_f64() >= 2. => {
                let name = if bench.stage == 2 {
                    "play"
                } else {
                    "live_color"
                };
                let ms = elapsed.as_millis() as i64;
                bench.data[name] = serde_json::json!({"wall_ms":ms,"playhead_ms":self.head-bench.head,
                    "rendered_frames":unsafe{fc_test_frames()}-bench.frames,"changes":bench.step,"ahead_ms":unsafe{fc_test_at()}-self.player.position(),"distinct_exposures":unsafe{fc_test_grades()}-bench.grades});
                eprintln!("{name} {}", bench.data[name]);
                bench.next(self.head);
                if bench.stage == 4 {
                    self.pause();
                }
            }
            3 if bench.prev.elapsed().as_micros() >= 16_000 => {
                bench.step += 1;
                bench.prev = Instant::now();
                self.p.clips[0].grade.exposure = (bench.step as f32 * 0.09).sin() * 0.6;
                self.refresh();
            }
            4 if !self.loading && elapsed.as_millis() > 300 => bench.next(self.head),
            5 | 7 => {
                if !bench.waiting {
                    let target = if bench.stage == 5 {
                        200 + ((bench.step * 2927) % 8700) as Ms
                    } else {
                        (self.p.duration() - 100) * ((bench.step * 7 % 20) as Ms * 4 + 1) / 80
                    };
                    bench.seeks = unsafe { fc_test_seeks() };
                    bench.prev = Instant::now();
                    bench.waiting = true;
                    self.seek(target, true);
                } else if unsafe { fc_test_seeks() } > bench.seeks
                    && (self.player.position() - self.head).abs() < 8
                {
                    bench
                        .samples
                        .push(bench.prev.elapsed().as_secs_f64() * 1000.);
                    bench.waiting = false;
                    bench.step += 1;
                    if bench.step == 20 {
                        if bench.stage == 5 {
                            bench.finish("seek");
                        } else {
                            bench.finish("timeline_seek");
                            self.test.before = Some(self.p.clone());
                        }
                        bench.next(self.head);
                    }
                }
            }
            6 => {
                let target = 1000 + bench.step as i32 * 185;
                if !bench.waiting {
                    bench.prev = Instant::now();
                    self.p.clips[0].grade.exposure = target as f32 / 10000.;
                    bench.waiting = true;
                    self.refresh();
                } else if unsafe { fc_test_exposure() } == target {
                    bench
                        .samples
                        .push(bench.prev.elapsed().as_secs_f64() * 1000.);
                    bench.waiting = false;
                    bench.step += 1;
                    if bench.step == 20 {
                        bench.finish("paused_color");
                        bench.next(self.head);
                    }
                }
            }
            8 | 9 => {
                // Use the same preview path as split and trim. No writes to
                // the project, so all trials start from the same edit.
                if !bench.waiting {
                    bench.waiting = true;
                    bench.prev = Instant::now();
                    bench.frames = unsafe { fc_test_frames() };
                    self.p = self.test.before.as_ref().unwrap().clone();
                    self.head = 1500;
                    if bench.step.is_multiple_of(2) {
                        if bench.stage == 8 {
                            self.p.split(self.head).unwrap();
                        } else {
                            self.p.clips[0].in_ms = 600;
                        }
                    }
                    self.refresh();
                } else if !self.loading
                    && self.player.ready()
                    && unsafe { fc_test_frames() } > bench.frames
                    && (self.player.position() - self.head).abs() < 8
                {
                    bench
                        .samples
                        .push(bench.prev.elapsed().as_secs_f64() * 1000.);
                    bench.waiting = false;
                    bench.step += 1;
                    if bench.step == 6 {
                        if bench.stage == 8 {
                            bench.finish("split_preview");
                        } else {
                            bench.finish("trim_preview");
                            eprintln!("Measured {}", bench.data);
                            fs::write(dir.join("bench.json"), bench.data.to_string()).unwrap();
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        bench.next(self.head);
                    }
                }
            }
            _ => (),
        }
    }
}

impl Editor {
    // Feed the editor's own egui event loop. This does not move the system
    // pointer or send events to any other app. Only temporary projects.
    pub(super) fn test_input(&mut self, ctx: &Context, input: &mut egui::RawInput) {
        use egui::{Event, Modifiers, PointerButton, pos2};
        let step = self.test.input;
        if self.test.mode == "listen" {
            // A full page of threads changes the centered modal's height
            // during layout. Aim after the same settling time as batch_input.
            if matches!(step, 1 | 2 | 4 | 5)
                && self.test.bench.phase.elapsed() >= Duration::from_millis(350)
                && let Some(pos) = self.test.button
            {
                input.events.push(Event::PointerMoved(pos));
                if matches!(step, 2 | 5) {
                    for pressed in [true, false] {
                        input.events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        });
                    }
                }
                self.test.input += 1;
            }
            return;
        }
        if matches!(self.test.mode.as_str(), "menus" | "updates-manual") {
            return;
        }
        if step == 0 {
            return;
        }
        if self.test.mode == "feedback" {
            self.feedback_input(ctx, input, step);
            return;
        }
        if self.test.mode.starts_with("batch-") {
            self.batch_input(ctx, input, step);
            return;
        }
        if matches!(self.test.mode.as_str(), "controls" | "frames") {
            self.control_input(ctx, input, step);
            return;
        }
        let rect = ctx.content_rect();
        let w = rect.width();
        let h = rect.height();
        let left = (w * 0.228).clamp(264., 420.);
        let right = (w * 0.224).clamp(280., 354.);
        let target = (left + 160.).min(w - right - 435.);
        let bottom = ((h - 58.) * 0.385).clamp(248., 371.);
        let layers = self.p.layers.len() as f32;
        let line = ((bottom - 111.) / (layers + 3.)).floor().max(24.);
        let video_y = h - bottom + 71. + line * (layers + 0.5) + 13.;
        if matches!(self.test.mode.as_str(), "clipboard" | "resume" | "notes") {
            self.clipboard_input(ctx, input, video_y, w, step);
            return;
        }
        let edge = timeline_x(w, 1. / 3.) - 5.;
        let mut pointer = |x, y, pressed: Option<bool>| {
            let pos = pos2(x, y);
            input.events.push(Event::PointerMoved(pos));
            if let Some(pressed) = pressed {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
        };
        if matches!(self.test.mode.as_str(), "skill-codex" | "skill-claude") {
            let key = match step {
                1..=3 => egui::Id::new("skill-info"),
                4..=6 => egui::Id::new(("skill", self.test.agent().name())),
                9..=11 => egui::Id::new("skill-install"),
                _ => return,
            };
            if let Some(r) = ctx.data(|d| d.get_temp::<Rect>(key)) {
                let pos = r.center();
                pointer(pos.x, pos.y, None);
                if matches!(step, 3 | 6 | 11) {
                    pointer(pos.x, pos.y, Some(true));
                    pointer(pos.x, pos.y, Some(false));
                    self.test.bench.phase = Instant::now();
                }
                self.test.input += 1;
            }
            return;
        }
        if self.test.mode == "extension" {
            let key = match step {
                1..=3 | 5..=7 => "chatgpt-setup",
                9..=11 => "install-claude",
                13..=15 | 18..=20 | 23..=25 | 30..=32 => "share-movie",
                40..=42 => "share-music",
                35..=37 => {
                    pointer(135., 28., (step > 35).then_some(step == 36));
                    self.test.input += 1;
                    return;
                }
                _ => return,
            };
            let Some(r) = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(key))) else {
                return;
            };
            let pos = r.center();
            pointer(pos.x, pos.y, None);
            if matches!(step, 3 | 7 | 11 | 15 | 20 | 25 | 32 | 42) {
                pointer(pos.x, pos.y, Some(true));
                pointer(pos.x, pos.y, Some(false));
            }
            self.test.input = if step == 42 { 30 } else { step + 1 };
            return;
        }
        if self.test.mode == "subtitles" {
            if matches!(step, 2 | 3 | 5 | 6) {
                let panel = ctx.memory(|m| m.area_rect(egui::Id::new("modal"))).unwrap();
                // Transcribe is last. Add sits one button above Back.
                let y = panel.bottom() - if step <= 3 { 43. } else { 85. };
                pointer(panel.center().x, y, None);
                if matches!(step, 3 | 6) {
                    pointer(panel.center().x, y, Some(true));
                    pointer(panel.center().x, y, Some(false));
                }
                self.test.input += 1;
            }
            return;
        }
        if matches!(self.test.mode.as_str(), "updates" | "updates-install") {
            let pos = match step {
                1 | 2 | 13..=15 if (w - 1050.).abs() < 1. => {
                    pos2(w - if self.store.is_some() { 230. } else { 100. }, 30.)
                }
                5 | 6 => {
                    let panel = ctx.memory(|m| m.area_rect(egui::Id::new("modal"))).unwrap();
                    panel.left_bottom() + egui::vec2(40., -38.)
                }
                9 | 10 => {
                    if step == 10 {
                        self.p.name = "Saved on restart".into();
                        self.dirty = true;
                    }
                    let panel = ctx.memory(|m| m.area_rect(egui::Id::new("modal"))).unwrap();
                    pos2(panel.center().x, panel.bottom() - 115.)
                }
                _ => return,
            };
            // A background Mac window can wait longer than egui's click
            // timeout between repaints. Send a short click after hovering.
            pointer(pos.x, pos.y, None);
            if matches!(step, 2 | 6 | 10) {
                pointer(pos.x, pos.y, Some(true));
                pointer(pos.x, pos.y, Some(false));
            } else if step == 14 {
                pointer(pos.x, pos.y, Some(true));
            } else if step == 15 {
                self.updates.install = updates::Install::Downloading(42);
                pointer(pos.x, pos.y, Some(false));
            }
            self.test.input += 1;
            return;
        }
        if matches!(self.test.mode.as_str(), "review-left" | "review-right") {
            // The original take is one second, played at double speed.
            let left = self.test.mode == "review-left";
            let width = w - timeline::LABEL - 30.;
            let start = timeline_x(w, 0.) + if left { 3. } else { width - 5. };
            let end = start + width * (if left { 167. } else { -333. }) / 500.;
            match step {
                1 => {
                    assert_eq!(self.p.duration(), 500);
                    self.test.before = Some(self.p.clone());
                    pointer(start, video_y, None);
                }
                2 => pointer(start, video_y, Some(true)),
                3 | 6 => pointer(end, video_y, None),
                4 | 7 => {
                    let mut expected = self.test.before.clone().unwrap();
                    expected.trim_video_at(167, left).unwrap();
                    assert_eq!(self.p, expected);
                    if step == 4 {
                        pointer(start, video_y, None);
                    } else {
                        pointer(end, video_y, Some(false));
                    }
                }
                5 => {
                    assert_eq!(&self.p, self.test.before.as_ref().unwrap());
                    pointer((start + end) * 0.5, video_y, None);
                }
                8 => {
                    self.save().unwrap();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
            self.test.input += 1;
            return;
        }
        if self.test.mode == "library" {
            match step {
                1 => {
                    self.category = crate::library::Category::Sound;
                    self.seek(8000, true);
                    pointer(60., 222., None);
                }
                2..=5 => {
                    if step == 4 {
                        assert_eq!(self.head, 2000, "one click jumps to first use");
                    }
                    pointer(60., 222., Some(step.is_multiple_of(2)));
                }
                6 => {
                    self.save().unwrap();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
            self.test.input += 1;
            return;
        }
        if self.test.mode == "conflict" {
            let folder = self.test.folder.as_ref().unwrap();
            let start = timeline_x(w, 0.125);
            let end = timeline_x(w, 0.425);
            match step {
                1 => pointer(start, video_y, None),
                2 => pointer(start, video_y, Some(true)),
                3 => pointer(end, video_y, None),
                4 => {
                    fs::write(folder.join("dragging"), self.selected.unwrap().to_string()).unwrap()
                }
                5 if !folder.join("release").exists() => return,
                5 => pointer(end, video_y, Some(false)),
                6 => {
                    fs::write(
                        folder.join("conflicted"),
                        (self.dialog == Some(Dialog::Conflict)).to_string(),
                    )
                    .unwrap();
                    self.reload_conflict().unwrap();
                    assert!(self.selection().is_empty());
                    assert!(!self.can_split());
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
            self.test.input += 1;
            return;
        }
        let page_x = |index: f32| w - right + 14. + (right - 28.) * (index + 0.5) / 4.;
        let lift_x = w - right + 16. + (right - 39.) * 0.25;
        let lift_y = 197. + ((right - 65.) / 4.).min(60.);
        let knot_x = w - right * 0.52;
        let knot_y = 303.;
        let layer_y = h - bottom + 71. + line * 0.5;
        let layer_x = timeline_x(w, 0.15);
        match step {
            1 => pointer(left, 240., None),
            2 => pointer(left, 240., Some(true)),
            3 => pointer(left + 20., 240., None),
            4 => pointer(target, 240., None),
            5 => pointer(target, 240., Some(false)),
            6 => {
                assert!(
                    (self.prefs.panes[0] - target).abs() < 2.,
                    "divider {:?}",
                    self.prefs.panes
                );
                pointer(target - 121., 83., None);
            }
            7 | 8 => pointer(target - 121., 83., Some(step == 7)),
            9 => {
                assert!(!self.prefs.grid, "list");
                pointer(target - 149., 83., None);
            }
            10 | 11 => pointer(target - 149., 83., Some(step == 10)),
            12 => {
                assert!(self.prefs.grid, "grid");
                pointer(74., 223., None);
            }
            13 if self.skim_frame.is_none() => return,
            13 => assert!(self.skim_request.is_some_and(|(id, at)| id == 1 && at > 0)),
            14..=16 => pointer(
                timeline_x(w, 0.25),
                h - bottom + 58.,
                if step == 14 { None } else { Some(step == 15) },
            ),
            17 | 18 => {
                assert!((self.head - 1000).abs() < 7, "playhead {}", self.head);
                input.events.push(Event::Key {
                    key: Key::B,
                    physical_key: Some(Key::B),
                    pressed: step == 17,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            19 => {
                assert_eq!(self.p.clips.len(), 3);
                pointer(282., 28., None);
            }
            20 | 21 => pointer(282., 28., Some(step == 20)),
            22 => {
                assert_eq!(self.p.clips.len(), 2, "undo");
                assert_eq!(
                    self.selected,
                    Some(self.p.clips[0].id),
                    "selection after undoing a main cut"
                );
                pointer(w - right * 0.5, 255., None);
            }
            23 | 24 => pointer(w - right * 0.5, 255., Some(step == 23)),
            25 => {
                assert_eq!(self.p.clips[0].grade, crate::color::Look::Travel.grade());
                pointer(w - 359., 28., None);
            }
            26 | 27 => pointer(w - 359., 28., Some(step == 26)),
            28 => {
                assert!(self.prefs.english, "language");
                pointer(40., 221., None);
            }
            29 => pointer(40., 221., Some(true)),
            30 => pointer(75., 260., None),
            31 => pointer(w - 155., video_y, None),
            32 => pointer(w - 155., video_y, Some(false)),
            33 => {
                assert_eq!(self.p.clips.len(), 3, "video drop");
                assert_eq!(self.p.clips[2].media, 1);
                pointer(edge, video_y, None);
            }
            34 => pointer(edge, video_y, Some(true)),
            35 => pointer(edge - 28., video_y, None),
            36 => pointer(timeline_x(w, 0.25) - 5., video_y, None),
            37 if self.loading => return,
            37 => {
                assert!(
                    self.trim_source.is_some_and(|at| (at - 1499).abs() < 20),
                    "source {:?}",
                    self.trim_source
                );
                pointer(timeline_x(w, 0.25) - 5., video_y, Some(false));
            }
            38 => {
                assert!(self.trim_source.is_none());
                assert!((self.p.clips[0].out_ms - 1500).abs() < 20);
                assert_eq!(self.selected, Some(self.p.clips[0].id));
            }
            39 | 40 => {
                input.events.push(Event::Key {
                    key: Key::G,
                    physical_key: Some(Key::G),
                    pressed: step == 39,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            41 if !self.scopes.ready() => return,
            41..=43 => pointer(page_x(1.), 153., (step > 41).then_some(step == 42)),
            44 => {
                assert!(
                    self.color_panel.page == grading::Page::Wheels,
                    "switch to wheels"
                );
                pointer(lift_x, lift_y, None);
            }
            45 => pointer(lift_x, lift_y, Some(true)),
            46 => pointer(lift_x + 15., lift_y - 21., None),
            47 => pointer(lift_x + 15., lift_y - 21., Some(false)),
            48 => {
                let lift = self.p.clips[0].grade.wheels.lift;
                assert!(lift.x > 0.18 && lift.y > 0.2, "Lift {lift:?}");
                pointer(page_x(2.), 153., None);
            }
            49 | 50 => pointer(page_x(2.), 153., Some(step == 49)),
            51 => {
                assert!(self.color_panel.page == grading::Page::Curves);
                pointer(knot_x, knot_y, None);
            }
            52 | 53 => pointer(knot_x, knot_y, Some(step == 52)),
            54 => {
                let curve = self.p.clips[0].grade.curves.master;
                assert_eq!(
                    curve.points().len(),
                    5,
                    "Add a control point to the travel curve"
                );
                pointer(page_x(3.), 153., None);
            }
            55 | 56 => pointer(page_x(3.), 153., Some(step == 55)),
            57 => {
                assert!(self.color_panel.page == grading::Page::Presets);
                pointer(knot_x, 218., None);
            }
            58 | 59 => pointer(knot_x, 218., Some(step == 58)),
            60 => input.events.push(Event::Text("Arctic light".into())),
            61..=63 => pointer(w - 33., 218., (step > 61).then_some(step == 62)),
            64 => {
                assert_eq!(
                    self.p.presets.get("Arctic light"),
                    Some(&self.p.clips[0].grade)
                );
                self.save().unwrap();
                self.set_scopes(false);
            }
            65 => pointer(40., 221., None),
            66 => pointer(40., 221., Some(true)),
            67 => pointer(75., 260., None),
            68 => pointer(layer_x, layer_y, None),
            69 => pointer(layer_x, layer_y, Some(false)),
            70 => {
                assert_eq!(self.p.clips.len(), 3);
                let layer = self.p.overlays.first().expect("drop on video layer row");
                assert_eq!(layer.media, Some(1));
                assert_eq!(layer.volume, 0.);
                assert_eq!(self.selected, Some(layer.id));
                assert!(self.tab == Tab::Picture);
                pointer(w - right + 145., 186., None);
            }
            71..=72 => pointer(w - right + 145., 186., Some(step == 71)),
            73 => {
                let layer = &self.p.overlays[0];
                assert!((layer.width - 0.34).abs() < 0.01, "PIP {}", layer.width);
                pointer(w - right + 60., 119., None);
            }
            74..=75 => pointer(w - right + 60., 119., Some(step == 74)),
            76 => {
                assert!(self.tab == Tab::Grade);
                pointer(page_x(0.), 153., None);
            }
            77..=78 => pointer(page_x(0.), 153., Some(step == 77)),
            79..=81 => pointer(w - right * 0.5, 255., (step > 79).then_some(step == 80)),
            82 => {
                assert_eq!(
                    self.p.overlays[0].grade,
                    Some(crate::color::Look::Travel.grade())
                );
                assert_ne!(self.p.overlays[0].grade, Some(self.p.clips[0].grade));
                self.save().unwrap();
                self.prefs.panes = [265., 300., 253.];
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(1050., 680.)));
            }
            83 if (w - 1050.).abs() > 1. || (h - 680.).abs() > 1. => return,
            83..=86 => {
                input.modifiers = Modifiers::COMMAND;
                input.events.push(Event::Key {
                    key: Key::Plus,
                    physical_key: Some(Key::Plus),
                    pressed: step % 2 == 1,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                });
            }
            87 => {
                assert_eq!(ctx.zoom_factor(), 1.);
                assert!(self.preview_rect.is_positive());
                eprintln!(
                    "Pass: resize, list/grid, hover, scrub, split, undo, grade, scopes, wheel, curve, preset, language, drag/drop, edge trim, video layer, PIP, separate grade and keyboard zoom."
                );
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            _ => {}
        }
        self.test.input += 1;
    }
}

impl Editor {
    fn clipboard_input(
        &mut self,
        ctx: &Context,
        input: &mut egui::RawInput,
        y: f32,
        w: f32,
        step: usize,
    ) {
        use egui::{Event, Key, Modifiers, PointerButton, pos2};
        let command = Modifiers::COMMAND;
        let shifted = command | Modifiers::SHIFT;
        let options = command | Modifiers::ALT;
        let key = |input: &mut egui::RawInput, k, mods| {
            input.modifiers = mods;
            for pressed in [true, false] {
                input.events.push(Event::Key {
                    key: k,
                    physical_key: Some(k),
                    pressed,
                    repeat: false,
                    modifiers: mods,
                });
            }
        };
        let click = |input: &mut egui::RawInput, fraction: f32, mods: Modifiers, pressed: bool| {
            let pos = pos2(timeline_x(w, fraction), y);
            input.modifiers = mods;
            input.events.push(Event::PointerMoved(pos));
            input.events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: mods,
            });
        };
        input.modifiers = Modifiers::NONE;
        if self.test.mode == "notes" {
            let none = Modifiers::NONE;
            match step {
                1 => {
                    assert_eq!(self.head, 1250);
                    key(input, Key::ArrowDown, none);
                }
                2 => {
                    assert_eq!(self.head, 2000);
                    key(input, Key::ArrowUp, none);
                }
                3 => {
                    assert_eq!(self.head, 1000);
                    key(input, Key::ArrowRight, Modifiers::SHIFT);
                }
                4 => {
                    assert_eq!(self.head, 1333);
                    key(input, Key::M, none);
                }
                5 if !ctx.wants_keyboard_input() => return,
                5 => {
                    assert!(self.dialog == Some(Dialog::Markers));
                    input.events.push(Event::Paste("Sjekk lyd".into()));
                }
                6 => key(input, Key::Enter, none),
                7 => {
                    assert_eq!(self.p.markers[0].label, "Sjekk lyd");
                    assert!(self.dialog.is_none());
                    key(input, Key::Home, none);
                }
                8 => {
                    assert_eq!(self.head, 0);
                    key(input, Key::ArrowDown, Modifiers::SHIFT);
                }
                9 => {
                    assert_eq!(self.head, 1333);
                    key(input, Key::Q, none);
                }
                10 => {
                    assert_eq!(self.head, 1000);
                    assert_eq!(self.p.duration(), 4667);
                    key(input, Key::ArrowDown, Modifiers::SHIFT);
                }
                11 => {
                    assert_eq!(self.head, 1333);
                    key(input, Key::W, none);
                }
                12 => {
                    assert_eq!(self.p.duration(), 4333);
                    key(input, Key::Z, command);
                }
                13 => {
                    assert_eq!(self.p.duration(), 4667);
                    key(input, Key::Z, command);
                }
                14 => {
                    assert_eq!(self.p.duration(), 5000);
                    self.select(self.p.overlays[0].id, true);
                    key(input, Key::ArrowRight, Modifiers::SHIFT);
                }
                15 => key(input, Key::B, none),
                16 => {
                    assert_eq!(self.p.overlays.len(), 2);
                    assert_eq!(self.p.clips.len(), 5);
                    key(input, Key::Z, command);
                }
                17 => {
                    assert_eq!(self.p.overlays.len(), 1);
                    key(input, Key::Num0, command);
                }
                18 => {
                    assert_eq!(self.rail.zoom, 1.);
                    key(input, Key::Plus, command);
                }
                19 => {
                    assert!(self.rail.zoom > 1.);
                    assert_eq!(ctx.zoom_factor(), 1.);
                    assert_eq!(self.p.markers[0].at_ms, 1333);
                    eprintln!(
                        "Pass: edit navigation, note search, quick trims, title split and timeline zoom."
                    );
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => (),
            }
            self.test.input += 1;
            return;
        }
        if self.test.mode == "resume" {
            match step {
                1 => {
                    assert_eq!(self.head, 1250);
                    assert_eq!(self.selected, Some(3));
                    assert_eq!(self.rail.zoom, 2.);
                    assert_eq!(self.p.overlays.len(), 1);
                    assert_eq!(self.p.clips.len(), 5);
                    key(input, Key::Z, command);
                }
                2 => {
                    assert!(self.p.overlays.is_empty());
                    key(input, Key::Z, shifted);
                }
                3 => {
                    assert_eq!(self.p.overlays[0].text.as_deref(), Some("Bryggen"));
                    eprintln!("Pass: reopened edit with playhead, selection, zoom, undo and redo.");
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => (),
            }
            self.test.input += 1;
            return;
        }
        let hover = match step {
            1 | 15 => Some(0.5),
            4 => Some(0.15),
            13 => Some(0.1),
            _ => None,
        };
        if let Some(fraction) = hover {
            input
                .events
                .push(Event::PointerMoved(pos2(timeline_x(w, fraction), y)));
        }
        match step {
            1 => {
                assert_eq!(self.selected, Some(2));
                input.events.push(Event::Copy);
            }
            2 | 3 => click(input, 0.5, Modifiers::NONE, step == 2),
            4 => {
                assert_eq!(
                    self.selected,
                    Some(3),
                    "click point y={y} head={} selection={:?}",
                    self.head,
                    self.selection()
                );
                input.modifiers = options;
                input
                    .events
                    .push(Event::Paste(self.clipboard.marker.clone()));
            }
            5 | 6 => {
                assert_eq!(self.p.clips[1].grade, crate::color::Look::Travel.grade());
                click(input, 0.15, command, step == 5);
            }
            7 => {
                assert_eq!(self.selection().len(), 2);
                key(input, Key::D, command);
            }
            8 => {
                assert_eq!(self.p.clips.len(), 5);
                assert_eq!(self.selection().len(), 2);
                input.events.push(Event::Cut);
            }
            9 => {
                assert_eq!(self.p.clips.len(), 3);
                assert_eq!(self.head, 2000);
                input
                    .events
                    .push(Event::Paste(self.clipboard.marker.clone()));
            }
            10 => {
                assert_eq!(self.p.clips.len(), 5);
                key(input, Key::Z, command);
            }
            11 => {
                assert_eq!(self.p.clips.len(), 3);
                key(input, Key::Z, shifted);
            }
            12 => {
                assert_eq!(self.p.clips.len(), 5);
                key(input, Key::A, command);
            }
            13 => {
                assert_eq!(self.selection().len(), 5);
                key(input, Key::A, shifted);
            }
            14 | 15 => click(input, 0.1, Modifiers::NONE, step == 14),
            16 | 17 => click(input, 0.5, Modifiers::SHIFT, step == 16),
            18 => {
                assert_eq!(self.selection().len(), 3);
                input.events.push(Event::Paste("Bryggen".into()));
            }
            19 => {
                assert_eq!(self.p.overlays.len(), 1);
                key(input, Key::S, options);
            }
            20 if !ctx.wants_keyboard_input() => return,
            20 => {
                assert!(self.dialog == Some(Dialog::Versions));
                input.events.push(Event::Paste("Før eksport".into()));
            }
            21 => key(input, Key::Enter, Modifiers::NONE),
            22 => {
                assert_eq!(self.p.overlays.len(), 1);
                assert_eq!(
                    self.store.as_ref().unwrap().versions().unwrap()[0].name,
                    "Før eksport"
                );
                self.dialog = None;
                self.select(3, false);
                self.seek(1250, true);
                self.rail.zoom = 2.;
            }
            23 => key(input, Key::S, command),
            24 => {
                assert_eq!(self.p.clips.len(), 5);
                eprintln!(
                    "Pass: copy, paste grade, multi-select, duplicate, cut, paste, undo, redo, title and named version."
                );
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            _ => (),
        }
        self.test.input += 1;
    }
}

impl Editor {
    fn test_menus(&mut self, ctx: &Context, folder: &Path) {
        use egui::OutputCommand;
        // Simulate application-local macOS menu actions. Text field copy
        // commands are inspected before they reach the system pasteboard.
        let choose = |verb: &str| {
            let command = std::ffi::CString::new(verb).unwrap();
            assert!(
                unsafe { fc_choose_menu(command.as_ptr()) },
                "Menu command {verb} unavailable"
            );
        };
        let copied = ctx.output_mut(|o| {
            let mut data = None;
            o.commands.retain(|v| {
                if let OutputCommand::CopyText(s) = v {
                    data = Some(s.clone());
                    false
                } else {
                    true
                }
            });
            data
        });
        let step = self.test.input;
        match step {
            0 if !self.player.ready() || !self.shown => return,
            0 => {
                assert_eq!(self.store.as_ref().unwrap().path, folder.join("menu.fjord"));
                assert_eq!(self.p.clips.len(), 1);
                choose("cmd-c");
            }
            1 => {
                assert!(!self.clipboard.marker.is_empty());
                self.seek(self.p.duration(), true);
                choose("paste");
            }
            2 => {
                assert_eq!(self.p.clips.len(), 2);
                choose("cmd-z");
            }
            3 => {
                assert_eq!(self.p.clips.len(), 1);
                choose("redo");
            }
            4 => {
                assert_eq!(self.p.clips.len(), 2);
                choose("language");
            }
            5 => {
                assert!(self.prefs.english);
                choose("versions");
            }
            6 if !ctx.wants_keyboard_input() => return,
            6 => {
                assert!(self.dialog == Some(Dialog::Versions));
                choose("cmd-v");
            }
            7 => {
                assert_eq!(self.workspace.name, "Vestavind");
                choose("all");
            }
            8 => choose("copy"),
            9 => {
                assert_eq!(copied.as_deref(), Some("Vestavind"));
                choose("cut");
            }
            10 => {
                assert!(self.workspace.name.is_empty());
                choose("undo");
            }
            11 => {
                assert_eq!(self.workspace.name, "Vestavind");
                assert_eq!(self.p.clips.len(), 2);
                self.dialog = None;
            }
            12 if ctx.wants_keyboard_input() => return,
            12 => choose("settings"),
            13 if !ctx.wants_keyboard_input() => return,
            13 => {
                assert!(self.dialog == Some(Dialog::Project));
                choose("all");
            }
            14 => choose("cut"),
            15 => {
                assert_eq!(self.workspace.project_name.as_deref(), Some(""));
                assert!(!self.p.name.is_empty());
            }
            16 => {
                assert_eq!(self.workspace.project_name.as_deref(), Some(""));
                choose("cmd-v");
            }
            17 => {
                assert_eq!(self.p.name, "Vestavind");
                self.save().unwrap();
                self.dialog = None;
                self.importing = true;
                choose("quit");
            }
            18 if self.dialog != Some(Dialog::Close) => return,
            18 => {
                self.importing = false;
                self.dialog = None;
                self.focus_layer(self.p.layers[0].id);
            }
            19 => {
                assert!(self.layer_for_insert().is_some());
                assert!(!unsafe { fc_choose_menu(c"duplicate".as_ptr()) });
                choose("clear");
            }
            20 => {
                assert!(self.layer_for_insert().is_none());
                eprintln!(
                    "Pass: native editor menus, text copy, cut, paste, undo, rename, deselect empty layer and protected Quit."
                );
                fs::write(folder.join("quit-check"), "pass").unwrap();
                choose("quit");
            }
            _ => {}
        }
        self.test.input += 1;
    }
}

impl Editor {
    fn feedback_input(&mut self, ctx: &Context, input: &mut egui::RawInput, step: usize) {
        use egui::{Event, Modifiers, PointerButton};
        let press = |input: &mut egui::RawInput, k, mods| {
            input.modifiers = mods;
            for pressed in [true, false] {
                input.events.push(Event::Key {
                    key: k,
                    physical_key: Some(k),
                    pressed,
                    repeat: false,
                    modifiers: mods,
                });
            }
        };
        match step {
            1 if !crate::feedback::listening(&self.store.as_ref().unwrap().path) => return,
            1..=2 => {
                let pos = self.preview_rect.min + self.preview_rect.size() * egui::vec2(0.73, 0.34);
                input.events.push(Event::PointerMoved(pos));
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed: step == 1,
                    modifiers: Modifiers::NONE,
                });
            }
            3 if self.review.loading || !ctx.wants_keyboard_input() => return,
            3 => {
                assert!(self.dialog == Some(Dialog::Feedback));
                assert!(self.review.poster.is_some());
                input
                    .events
                    .push(Event::Text("Litt lenger og litt mer farge".into()));
            }
            4 => {
                assert!(self.review.draft.contains("farge"));
                press(input, Key::Enter, Modifiers::COMMAND);
            }
            5 => {
                assert!(self.dialog.is_none());
                assert_eq!(self.p.feedback[0].status, crate::feedback::Status::Open);
                assert_eq!(self.revision, 4);
            }
            6 if self.revision != 5 || ctx.wants_keyboard_input() => return,
            6 => {
                assert_eq!(self.p.feedback[0].status, crate::feedback::Status::Answered);
                assert_eq!(self.p.feedback[0].messages[1].text, "Holdt litt lenger.");
                assert_eq!(self.p.clips[0].out_ms, 1750);
                assert_eq!(self.p.clips[0].grade.saturation, 1.16);
                press(input, Key::R, Modifiers::SHIFT);
            }
            7 => {
                assert!(self.dialog == Some(Dialog::Feedback) && self.review.list);
                self.open_thread(self.p.feedback[0].id);
            }
            8 if !ctx.wants_keyboard_input() => return,
            8 => input.events.push(Event::Text("Takk, ser bra ut.".into())),
            9 => press(input, Key::Enter, Modifiers::COMMAND),
            10 if ctx.wants_keyboard_input() => return,
            10 => {
                assert_eq!(self.p.feedback[0].messages.len(), 3);
                assert_eq!(self.p.feedback[0].status, crate::feedback::Status::Open);
                self.seek(390, true);
                press(input, Key::I, Modifiers::NONE);
            }
            11 => {
                self.seek(1270, true);
                press(input, Key::O, Modifiers::NONE);
            }
            12 => press(input, Key::R, Modifiers::NONE),
            13 if !ctx.wants_keyboard_input() => return,
            13 => {
                assert_eq!(
                    self.review.target.as_ref().unwrap().scope,
                    crate::feedback::Scope::Range
                );
                input.events.push(Event::Text("Lavere lyd her.".into()));
            }
            14 => press(input, Key::Enter, Modifiers::COMMAND),
            15 => {
                assert_eq!(self.revision, 7);
                eprintln!(
                    "Pass: live MCP, right-click pin, in-app response, follow-up and I/O range."
                );
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            _ => (),
        }
        self.test.input += 1;
    }
}

impl Editor {
    fn control_input(&mut self, ctx: &Context, input: &mut egui::RawInput, step: usize) {
        use egui::{Event, Modifiers};
        let mut press = |key, modifiers| {
            input.modifiers = modifiers;
            for pressed in [true, false] {
                input.events.push(Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    modifiers,
                    repeat: false,
                });
            }
        };
        let none = Modifiers::NONE;
        let cmd = Modifiers::COMMAND;
        let shift = Modifiers::SHIFT;
        if self.test.mode == "frames" {
            // The third clip starts at 668 edit ms but picture 40 is at
            // 667.333... ms. Check both the editor and the native player.
            if step > 119 {
                return;
            }
            let frame = (step - 1).min(119 - step);
            let expected = if frame == 40 {
                668
            } else {
                (frame as i64 * 1001 + 30) / 60
            };
            assert_eq!(self.head, expected, "at frame {frame}");
            if step > 1 && unsafe { fc_test_seeks() } == self.test.bench.seeks {
                return;
            }
            assert_eq!(self.player.position(), expected, "player at frame {frame}");
            if step == 119 {
                self.test.input += 1;
                eprintln!(
                    "Pass: frame stepping both ways across all 60 pictures and two cuts at 59.94 fps."
                );
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            self.test.bench.seeks = unsafe { fc_test_seeks() };
            press(
                if step < 60 {
                    Key::ArrowRight
                } else {
                    Key::ArrowLeft
                },
                none,
            );
            self.test.input += 1;
            return;
        }
        match step {
            1 => press(Key::F1, none),
            2 => {
                assert!(self.dialog == Some(Dialog::Help) && self.guide.page == 0);
                press(Key::F, cmd);
            }
            3 if !ctx.wants_keyboard_input() => return,
            3 => input.events.push(Event::Text("D-Log".into())),
            4 => {
                assert_eq!(self.guide.query, "D-Log");
                press(Key::Escape, none);
            }
            5 if self.dialog.is_some() => {
                press(Key::Escape, none);
                return;
            }
            5 => press(Key::Slash, cmd),
            6 => {
                assert!(self.dialog == Some(Dialog::Help) && self.guide.page == 9);
                press(Key::Escape, none);
            }
            7 => {
                assert!(self.dialog.is_none());
                press(Key::F, cmd);
            }
            8 if !ctx.wants_keyboard_input() => return,
            8 => {
                press(Key::B, none);
                input.events.push(Event::Text("sky".into()));
            }
            9 => {
                assert_eq!(self.query, "sky");
                assert_eq!(self.p.clips.len(), 2);
                press(Key::Escape, none);
            }
            10 if ctx.wants_keyboard_input() => {
                press(Key::Escape, none);
                return;
            }
            10 => press(Key::S, none),
            11 => {
                assert!(!self.rail.snap);
                press(Key::Num2, shift);
            }
            12 => {
                assert!(self.color_panel.page == grading::Page::Wheels);
                press(Key::V, none);
            }
            13 => {
                assert!(self.bypass);
                press(Key::V, none);
            }
            14 if self.loading => return,
            14 => {
                assert!(!self.bypass);
                press(Key::ArrowRight, cmd);
            }
            15 => {
                assert_eq!(self.head, 4000);
                press(Key::J, none);
            }
            16 if self.head >= 3800 => return,
            16 => {
                assert_eq!(self.transport.rate, -1);
                press(Key::J, none);
            }
            17 => {
                assert_eq!(self.transport.rate, -2);
                press(Key::K, none);
            }
            18 => {
                assert!(!self.playing);
                press(Key::ArrowLeft, cmd);
            }
            19 => {
                assert_eq!(self.head, 0);
                press(Key::L, none);
            }
            20 => {
                assert_eq!(self.transport.rate, 1);
                press(Key::L, none);
            }
            21 if self.head <= 200 => return,
            21 => {
                assert_eq!(self.transport.rate, 2);
                press(Key::K, none);
            }
            22 => {
                assert!(!self.playing);
                self.seek(450, true);
                press(Key::I, none);
            }
            23 => {
                self.seek(1350, true);
                press(Key::O, none);
            }
            24 => {
                assert_eq!(self.review.range, [Some(450), Some(1350)]);
                press(Key::P, none);
            }
            25 if self.playing => return,
            25 => {
                assert_eq!(self.head, 1350);
                self.test.bench.phase = Instant::now();
                press(Key::P, shift);
            }
            26 if self.test.bench.phase.elapsed().as_millis() < 1280 => return,
            26 => {
                assert!(self.playing && self.transport.range == Some((450, 1350, true)));
                assert!((450..1350).contains(&self.head));
                press(Key::K, none);
            }
            27 => {
                self.seek(400, true);
                self.focused = Some(2);
                press(Key::U, none);
            }
            28 => {
                assert!(self.music.is_some());
                press(Key::B, none);
            }
            29 if self.loading || self.head < 620 => return,
            29 => {
                assert_eq!(self.revision, 3);
                assert_eq!(Some(&self.p), self.test.before.as_ref());
                press(Key::A, none);
            }
            30 if self.loading || self.head < 600 => return,
            30 => {
                assert_eq!(self.revision, 3);
                press(Key::Escape, none);
            }
            31 => {
                assert!(self.music.is_none());
                assert_eq!(self.head, 400);
                press(Key::U, none);
            }
            32 => press(Key::B, none),
            33 if self.loading => return,
            33 => press(Key::Enter, none),
            34 => {
                assert_eq!(self.revision, 4);
                assert_eq!(self.p.sounds.len(), 1);
                let a = &self.p.sounds[0];
                assert_eq!((a.media, a.at_ms, a.duration()), (2, 450, 900));
                press(Key::Z, cmd);
            }
            35 => {
                assert_eq!(self.revision, 5);
                assert_eq!(Some(&self.p), self.test.before.as_ref());
                press(Key::Z, cmd | shift);
            }
            36 => {
                assert_eq!(self.revision, 6);
                assert_eq!(self.p.sounds.len(), 1);
                eprintln!(
                    "Pass: manual search, typing guard, wheels, bypass, snapping, JKL, P, loop, A/B, apply, undo and redo."
                );
                // Reopening U on the song already under the playhead must
                // preserve a precise source trim, including after A/B.
                self.p.sounds[0].in_ms = 333;
                self.p.sounds[0].out_ms = 1233;
                self.change(true);
                self.save().unwrap();
                self.seek(600, true);
                self.focused = Some(2);
                press(Key::U, none);
            }
            37 => {
                assert!(self.music.is_some());
                press(Key::B, none);
            }
            38 if self.loading || self.head < 740 => return,
            38 => press(Key::Enter, none),
            39 => {
                let a = &self.p.sounds[0];
                assert_eq!((a.in_ms, a.out_ms, a.at_ms), (333, 1233, 450));
                assert_eq!(self.revision, 7);
                eprintln!("Pass: auditioning the same music preserves the existing source trim.");
                press(Key::Z, cmd);
            }
            40 => {
                assert_eq!(self.revision, 8);
                assert_eq!(self.p.sounds[0].in_ms, 0);
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            _ => (),
        }
        self.test.input += 1;
    }
}

impl Test {
    fn agent(&self) -> crate::agents::Agent {
        if self.mode.ends_with("claude") {
            crate::agents::Agent::Claude
        } else {
            crate::agents::Agent::Codex
        }
    }

    pub(super) fn remember_listen_button(&mut self, r: Rect) {
        if self.mode == "listen" {
            self.button = Some(r.center());
        }
    }

    pub(super) fn remember_button(&mut self, agent: crate::agents::Agent, r: Rect) {
        if self.mode.starts_with("batch-") && self.agent() == agent {
            self.button = Some(r.center());
        }
    }
}

impl Editor {
    // Intercept the app's clipboard command, never the user's clipboard.
    // The other end of the test issues the copied MCP request over stdio.
    fn listen_test(&mut self, ctx: &Context, folder: &Path) {
        let copied = ctx.output_mut(|out| {
            let mut result = None;
            out.commands.retain(|cmd| {
                if let egui::OutputCommand::CopyText(s) = cmd {
                    result = Some(s.clone());
                    false
                } else {
                    true
                }
            });
            result
        });
        let waiting = self
            .store
            .as_ref()
            .is_some_and(|store| crate::feedback::listening(&store.path));
        assert!(self.agents.run.is_none());
        let step = self.test.input;
        match step {
            0 if self.store.is_none() => {
                let movie = fs::read_to_string(folder.join("project.txt")).unwrap();
                let claude = crate::agents::Agent::Claude;
                let other = folder.join("previous");
                if folder.join(".mcp.json").exists() {
                    // A manual MCP client need not identify as a managed connection.
                    self.choose_agent_folder(folder).unwrap();
                    self.open(&folder.join(Path::new(&movie).file_name().unwrap()))
                        .unwrap();
                } else if other.is_dir() {
                    // Select a previously configured folder on Home, then
                    // switch between two films with identical names.
                    claude.configure(folder, true).unwrap();
                    self.choose_agent_folder(&other).unwrap();
                    self.registration(claude, true).unwrap();
                    self.choose_agent_folder(folder).unwrap();
                    self.open(&folder.join(Path::new(&movie).file_name().unwrap()))
                        .unwrap();
                } else {
                    self.choose_agent_folder(folder).unwrap();
                    self.registration(claude, true).unwrap();
                }
                self.open(&folder.join(movie)).unwrap();
                return;
            }
            0 if self.shown && self.player.ready() => {
                assert_eq!(
                    self.root, folder,
                    "Keep the folder connected on the welcome screen"
                );
                self.agents.advanced = true;
                self.show_dialog(Dialog::Connect);
                self.test.bench.phase = Instant::now();
            }
            3 | 6 => {
                let prompt = copied.unwrap_or_else(|| {
                    panic!(
                        "Copy the listening prompt at step {step}. {:?}",
                        self.message
                    )
                });
                assert!(!waiting);
                assert_eq!(self.revision, 3);
                self.test.button = None;
                if self.test.input == 3 {
                    fs::write(folder.join("connect.txt"), prompt).unwrap();
                    self.show_feedback(None, true).unwrap();
                    self.test.bench.phase = Instant::now();
                } else {
                    assert_eq!(
                        fs::read_to_string(folder.join("connect.txt")).unwrap(),
                        prompt
                    );
                    self.dialog = None;
                    self.seek(400, true);
                    fs::write(folder.join("prompt.txt"), prompt).unwrap();
                }
            }
            7 if waiting => {
                self.show_feedback(Some([0.6, 0.4]), false).unwrap();
            }
            8 if !self.review.loading && self.listening() => {
                assert!(self.test.button.is_none());
                self.review.draft = "Litt lenger.".into();
                self.post_feedback().unwrap();
                assert_eq!(self.open_requests(), 1);
            }
            9 if self.revision == 5 && waiting => {
                assert_eq!(self.p.clips[0].out_ms, 1750);
                assert_eq!(self.open_requests(), 0);
                self.show_feedback(None, true).unwrap();
                self.open_thread(self.p.feedback.last().unwrap().id);
            }
            10 if !self.review.loading && self.listening() => {
                self.review.draft = "Mer farge.".into();
                self.post_feedback().unwrap();
                assert_eq!(self.open_requests(), 1);
            }
            11 if self.revision == 7 && waiting => {
                assert_eq!(self.p.clips[0].grade.saturation, 1.14);
                assert_eq!(self.p.feedback.last().unwrap().messages.len(), 4);
                assert_eq!(self.open_requests(), 0);
                fs::write(folder.join("waiting"), "ready").unwrap();
            }
            12 if !self.listening() && !waiting => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            _ => return,
        }
        self.test.input += 1;
    }

    fn queue_finished_import(&mut self, path: PathBuf) {
        let mut source = self.p.media[0].clone();
        fs::copy(&source.path, &path).unwrap();
        source.path = path;
        self.importing = true;
        self.workers.finish_test_import(source);
    }

    fn batch_input(&mut self, ctx: &Context, input: &mut egui::RawInput, step: usize) {
        use egui::{Event, Modifiers, PointerButton};
        let key = |input: &mut egui::RawInput, k, modifiers| {
            input.modifiers = modifiers;
            for pressed in [true, false] {
                input.events.push(Event::Key {
                    key: k,
                    physical_key: Some(k),
                    pressed,
                    repeat: false,
                    modifiers,
                });
            }
        };
        // A background window can wait longer than the click timeout
        // between repaints. Hover first, then send a short click in one frame.
        let click = |input: &mut egui::RawInput, pos, button| {
            for pressed in [true, false] {
                input.events.push(Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
        };
        let agent = self.test.agent();
        let success = matches!(
            self.test.mode.as_str(),
            "batch-codex"
                | "batch-claude"
                | "batch-image-codex"
                | "batch-image-claude"
                | "batch-import"
        );
        let folder = self.test.folder.as_ref().unwrap().clone();
        let marker = folder.join("invoked");
        let imports = self.test.mode == "batch-import";
        let conflict = self.test.mode.starts_with("batch-conflict-");
        match step {
            1..=3 | 16..=18 | 22..=24 => {
                if self.test.bench.phase.elapsed() < Duration::from_millis(350) {
                    return;
                }
                let pos = self.test.button.expect("expected a client button");
                input.events.push(Event::PointerMoved(pos));
                if matches!(step, 3 | 18 | 24) {
                    click(input, pos, PointerButton::Primary);
                }
            }
            4 => {
                assert_eq!(self.prefs.agent, Some(agent), "{:?}", self.message);
                assert!(agent.configured(&folder).unwrap());
                assert!(
                    agent
                        .program()
                        .unwrap()
                        .starts_with(folder.parent().unwrap().join("home/.local/bin"))
                );
                fs::copy(folder.join(agent.config()), folder.join("registered")).unwrap();
                self.test.button = None;
                self.test.bench.phase = Instant::now();
                key(input, Key::Escape, Modifiers::NONE);
            }
            5..=6 => {
                assert!(self.dialog.is_none());
                let pos = self.preview_rect.min + self.preview_rect.size() * egui::vec2(0.6, 0.4);
                input.events.push(Event::PointerMoved(pos));
                if self.test.bench.phase.elapsed() < Duration::from_millis(210) {
                    return;
                }
                if step == 6 {
                    click(input, pos, PointerButton::Secondary);
                }
            }
            7 | 11 if self.review.loading || !ctx.wants_keyboard_input() => {
                assert!(
                    self.dialog == Some(Dialog::Feedback),
                    "Missing feedback dialog after step {}",
                    step - 1
                );
                return;
            }
            7 => input.events.push(Event::Text("Litt lenger.".into())),
            8 if self.test.mode == "batch-inplace" => {
                if self.test.revision == 0 {
                    // A same-revision restore can move the subject under a pin.
                    assert!(self.review.poster.is_some());
                    self.test.revision = self.review.request;
                    let path = folder.join("batch.fjord");
                    let mut saved: serde_json::Value =
                        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                    saved["project"]["clips"][0]["zoom"] = serde_json::json!(1.25);
                    fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
                    assert_eq!(self.inode(), self.saved_inode);
                    assert!(self.post_feedback().is_err());
                    assert_eq!(self.p.clips[0].zoom, 1.25);
                    assert_eq!(self.open_requests(), 0);
                    return;
                }
                assert_ne!(
                    self.review.request, self.test.revision,
                    "Reload the pinned frame"
                );
                if self.review.loading {
                    return;
                }
                assert!(self.review.poster.is_some());
                assert!(self.review.target.as_ref().unwrap().pin.is_some());
                assert_eq!(self.review.draft, "Litt lenger.");
                key(input, Key::Enter, Modifiers::COMMAND);
            }
            8 if conflict => {
                assert_eq!(self.review.draft, "Litt lenger.");
                let store = self.store.as_ref().unwrap();
                let mut other = self.p.clone();
                other.name = "External".into();
                store.save(self.revision, other).unwrap();
                self.queue_finished_import(folder.join("arrival.mov"));
                key(input, Key::Enter, Modifiers::COMMAND);
            }
            9 if conflict => {
                assert!(self.dialog == Some(Dialog::Conflict));
                assert_eq!(self.p.media.len(), 2);
                assert!(self.dirty);
                let target = self.review.target.clone();
                if self.test.mode.ends_with("copy") {
                    self.create_at(&folder.join("Recovery.fjord"), Some(self.p.clone()))
                        .unwrap();
                } else {
                    self.reload_conflict().unwrap();
                }
                assert!(
                    self.dialog == Some(Dialog::Feedback),
                    "Reopen the interrupted comment"
                );
                assert_eq!(self.review.draft, "Litt lenger.");
                assert!(self.review.target.as_ref().unwrap().pin.is_some());
                assert_eq!(self.review.target, target);
                assert_eq!(self.open_requests(), 0, "Wait for confirmation");
            }
            10 if conflict => {
                if self.review.loading || !ctx.wants_keyboard_input() {
                    return;
                }
                assert!(self.review.poster.is_some());
                key(input, Key::Enter, Modifiers::COMMAND);
            }
            11 if conflict => {
                assert!(self.dialog.is_none());
                assert_eq!(self.open_requests(), 1);
                assert!(!marker.exists());
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            8 if imports => {
                assert!(ctx.wants_keyboard_input());
                self.queue_finished_import(folder.join("arrival.mov"));
                key(input, Key::Enter, Modifiers::COMMAND);
            }
            8 | 12 => key(input, Key::Enter, Modifiers::COMMAND),
            9 if imports && self.p.media.len() != 2 => panic!("Lost the completed import on post"),
            9 if ctx.wants_keyboard_input() => return,
            9 => {
                assert_eq!(self.open_requests(), 1);
                if imports {
                    let disk = self.store.as_ref().unwrap().load().unwrap();
                    assert_eq!(disk.project, self.p);
                    assert_eq!(disk.project.media.len(), 2);
                    assert_eq!(disk.revision, 5);
                }
                self.seek(850, true);
            }
            10 => key(input, Key::R, Modifiers::NONE),
            11 => input.events.push(Event::Text("Mer farge.".into())),
            13 if ctx.wants_keyboard_input() => return,
            13 => {
                assert!(self.dialog.is_none());
                assert_eq!(self.open_requests(), 2);
                assert_eq!(self.revision, if imports { 6 } else { 5 });
                if imports {
                    let id = self.p.feedback[0].id;
                    self.queue_finished_import(folder.join("departure.mov"));
                    self.handle_workers();
                    assert!(self.dirty);
                    self.change_status(id, crate::feedback::Status::Done)
                        .unwrap();
                    let disk = self.store.as_ref().unwrap().load().unwrap();
                    assert_eq!(disk.project, self.p);
                    assert_eq!(disk.project.media.len(), 3);
                    assert_eq!(self.open_requests(), 1);
                    self.history(false).unwrap();
                    assert_eq!(self.p.media.len(), 3, "Undo only the status change");
                    assert_eq!(self.open_requests(), 2);
                    assert_eq!(self.revision, 9);
                }
                assert!(!marker.exists());
                if matches!(
                    self.test.mode.as_str(),
                    "batch-home" | "batch-page-change" | "batch-stop-sharing"
                ) {
                    let t = self.p.feedback[0].target.clone();
                    for _ in 2..21 {
                        self.p.comment(t.clone(), "Next page").unwrap();
                    }
                    self.dirty = true;
                    self.save().unwrap();
                }
                if self.test.mode == "batch-stop-sharing" {
                    self.toggle_share().unwrap();
                    assert!(self.agents.sharing());
                }
                self.test.before = Some(self.p.clone());
                key(input, Key::R, Modifiers::SHIFT);
            }
            14 => {
                assert!(self.review.list && self.dialog == Some(Dialog::Feedback));
                assert!(!self.review.frames);
                self.review.frames = self.test.mode.starts_with("batch-image-");
                self.test.bench.phase = Instant::now();
            }
            15 => assert!(!marker.exists()),
            19 => {
                let blocked = self.test.mode == "batch-image-stall";
                if self.agents.run.is_some() {
                    if blocked && folder.join("preparing").exists() {
                        if self.test.revision == 0 {
                            self.test.bench.phase = Instant::now();
                            self.test.revision = 1;
                            self.cancel_review();
                        }
                        assert!(
                            self.test.bench.phase.elapsed() < Duration::from_secs(2),
                            "Cancelling a contact sheet must release the editor"
                        );
                    }
                    if marker.exists() {
                        if self.test.mode == "batch-home" {
                            // A ready update must wait for the review to finish.
                            if self.test.revision == 0 {
                                self.updates.install = updates::Install::Ready;
                                assert!(self.work_in_progress());
                                assert!(self.restart_for_update().is_err());
                                assert!(self.updates.install == updates::Install::Ready);
                                self.updates.install = updates::Install::Idle;
                            }
                            match self.test.revision {
                                0 => key(input, Key::Escape, Modifiers::NONE),
                                1..=3 => {
                                    assert!(self.dialog.is_none());
                                    let pos = egui::pos2(140., 29.);
                                    input.events.push(Event::PointerMoved(pos));
                                    if self.test.revision > 1 {
                                        input.events.push(Event::PointerButton {
                                            pos,
                                            button: PointerButton::Primary,
                                            pressed: self.test.revision == 2,
                                            modifiers: Modifiers::NONE,
                                        });
                                    }
                                }
                                4 => {
                                    assert!(
                                        self.store.is_some(),
                                        "Home abandoned a running review"
                                    );
                                    assert_eq!(
                                        self.agents.run.as_ref().unwrap().progress(),
                                        (1, 2)
                                    );
                                    self.cancel_review();
                                }
                                _ => (),
                            }
                            self.test.revision += 1;
                        } else if self.test.mode == "batch-stop-sharing" && self.agents.sharing() {
                            self.stop_sharing();
                            fs::write(folder.join("stopped"), "").unwrap();
                        } else if self.test.mode == "batch-cancel" {
                            self.cancel_review();
                        } else if self.test.mode == "batch-stale" {
                            self.p.name = "Newer edit".into();
                            self.dirty = true;
                            self.save().unwrap();
                        }
                    }
                    return;
                }
                if blocked {
                    assert_eq!(self.test.revision, 1);
                    assert!(!self.work_in_progress());
                    assert!(!marker.exists(), "Agent started after cancellation");
                    assert!(self.check_project_switch().is_ok());
                } else {
                    assert!(marker.exists(), "agent did not run {:?}", self.message);
                }
                if self.test.mode == "batch-home" {
                    assert!(self.test.revision >= 5);
                    assert!(self.store.is_some());
                    assert_eq!(self.open_requests(), 21);
                    assert_eq!(self.p, self.test.before.clone().unwrap());
                } else if self.test.mode == "batch-stop-sharing" {
                    assert!(!self.agents.sharing());
                    assert_eq!(self.open_requests(), 0, "Complete both review pages");
                    assert_eq!(self.revision, 7);
                    key(input, Key::Z, Modifiers::COMMAND);
                } else if self.test.mode == "batch-page-change" {
                    assert!(
                        !folder.join("late").exists(),
                        "Client called after project changed"
                    );
                    assert_eq!(self.open_requests(), 21);
                    assert_eq!(self.revision, 6);
                    assert_eq!(self.p.name, "External edit");
                } else if self.test.mode == "batch-history" {
                    assert_eq!(self.open_requests(), 0);
                    assert_eq!(self.revision, 6);
                    key(input, Key::Escape, Modifiers::NONE);
                } else if self.test.mode == "batch-stale" {
                    assert_eq!(self.p.name, "Newer edit");
                    assert_eq!(self.open_requests(), 2);
                    assert_eq!(self.revision, 6);
                } else if self.test.mode == "batch-inplace" {
                    assert_eq!(self.p.name, "External edit", "Preserve same-inode edits");
                    assert_eq!(self.open_requests(), 2);
                    assert_eq!(self.revision, 5);
                } else if !success {
                    assert_eq!(
                        self.open_requests(),
                        2,
                        "Ignore incomplete or conflicting replies"
                    );
                    assert_eq!(self.p, self.test.before.clone().unwrap());
                    assert_eq!(self.revision, 5);
                } else {
                    assert!(!self.review.frames);
                    assert_eq!(
                        self.revision,
                        if imports { 10 } else { 6 },
                        "{:?}",
                        self.message
                    );
                    assert_eq!(self.open_requests(), 0);
                    assert_eq!(self.p.clips[0].out_ms, 1750);
                    assert_eq!(self.p.clips[0].grade.saturation, 1.14);
                    assert!(
                        self.p
                            .feedback
                            .iter()
                            .all(|n| n.status == crate::feedback::Status::Answered)
                    );
                    assert!(self.dialog == Some(Dialog::Feedback) && self.review.list);
                    if self.test.mode.ends_with("claude") {
                        assert!(unsafe { fc_choose_menu(c"cmd-z".as_ptr()) });
                        self.menu_input(input);
                    } else {
                        key(input, Key::Z, Modifiers::COMMAND);
                    }
                }
            }
            20 if self.test.mode == "batch-stop-sharing" => {
                assert_eq!(self.revision, 8);
                assert_eq!(self.open_requests(), 21);
                assert_eq!(self.p, self.test.before.clone().unwrap());
            }
            20 if self.test.mode == "batch-history" => {
                assert!(self.dialog.is_none());
                let path = folder.join("batch.fjord");
                let mut saved: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                saved["project"]["name"] = serde_json::json!("Recovered");
                fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
                assert_eq!(self.inode(), self.saved_inode);
                key(input, Key::Z, Modifiers::COMMAND);
            }
            20 => {
                if success {
                    assert_eq!(self.open_requests(), 2, "Undo from the feedback list");
                    assert_eq!(self.p, self.test.before.clone().unwrap());
                    if self.test.mode.ends_with("claude") {
                        assert!(unsafe { fc_choose_menu(c"redo".as_ptr()) });
                        self.menu_input(input);
                    } else {
                        key(input, Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
                    }
                }
            }
            21 => {
                if self.test.mode == "batch-history" {
                    assert_eq!(
                        self.p.name, "Recovered",
                        "Keep external edit on editor undo"
                    );
                    assert_eq!(self.revision, 6);
                }
                if success {
                    assert_eq!(self.open_requests(), 0, "Redo from the feedback list");
                    assert!(self.dialog == Some(Dialog::Feedback) && self.review.list);
                }
                self.test.button = None;
                self.agents.advanced = true;
                self.show_dialog(Dialog::Connect);
                self.test.bench.phase = Instant::now();
            }
            25 => {
                assert!(!agent.configured(&folder).unwrap());
                fs::write(folder.join("complete"), self.revision.to_string()).unwrap();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            _ => return,
        }
        self.test.input += 1;
    }
}
