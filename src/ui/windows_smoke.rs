//! Exercise the real viewer in a test build, using a fresh copy of the example.
//! Capture only the application's own render surface.
use super::*;

pub(super) struct Test {
    folder: Option<PathBuf>,
    start: Instant,
    step: u8,
    opened: Option<Instant>,
    capture: Option<&'static str>,
    update_case: Option<String>,
}

impl Test {
    pub fn new() -> Self {
        Self {
            folder: std::env::var_os("FJORDCUT_SMOKE_DIR").map(PathBuf::from),
            start: Instant::now(),
            step: 0,
            opened: None,
            capture: None,
            update_case: std::env::var_os("FJORDCUT_SMOKE_DIR")
                .and_then(|dir| fs::read_to_string(Path::new(&dir).join("update-case")).ok()),
        }
    }
}

impl Editor {
    pub(super) fn ui_test(&mut self, ctx: &Context) {
        let Some(dir) = self.test.folder.clone() else {
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(30));
        if let Some(case) = self.test.update_case.clone() {
            self.test_windows_update(ctx, &dir, case.trim());
            return;
        }
        if self.test.start.elapsed() > Duration::from_secs(60) {
            fs::write(
                dir.join("timeout"),
                format!(
                    "step {} at {} ms, frame {:?}",
                    self.test.step, self.head, self.player.presented
                ),
            )
            .unwrap();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if let Some(name) = self.test.capture {
            let Some(frame) = ctx.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            }) else {
                return;
            };
            let pixels: Vec<u8> = frame.pixels.iter().flat_map(|p| p.to_array()).collect();
            image::save_buffer(
                dir.join(name),
                &pixels,
                frame.width() as u32,
                frame.height() as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
            self.test.capture = None;
            self.test.step += 1;
            return;
        }
        let name = match self.test.step {
            0 if self.store.is_none() && self.test.start.elapsed() > Duration::from_millis(900) => {
                self.test.step = 5;
                "home.png"
            }
            0 if self.shown && self.player.presented.is_some() => {
                self.seek(0, true);
                self.toggle();
                self.test.step = 1;
                return;
            }
            1 if self.playing
                && self
                    .player
                    .presented
                    .is_some_and(|t| (900..=self.head + 100).contains(&t)) =>
            {
                "play.png"
            }
            2 => {
                self.seek(5700, true);
                self.test.step = 3;
                return;
            }
            3 if self
                .player
                .presented
                .is_some_and(|t| (t - 5700).abs() <= 40) =>
            {
                "seek.png"
            }
            4 => {
                self.open_guide(true);
                self.test.opened = Some(Instant::now());
                self.test.step = 5;
                return;
            }
            5 if self.dialog == Some(Dialog::Help)
                && self.test.opened.unwrap().elapsed() > Duration::from_millis(400) =>
            {
                "keys.png"
            }
            6 => {
                let report = if self.store.is_some() {
                    "play, seek, keyboard guide"
                } else {
                    "home"
                };
                fs::write(dir.join("done"), report).unwrap();
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            _ => return,
        };
        self.test.capture = Some(name);
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
    }

    fn test_windows_update(&mut self, ctx: &Context, dir: &Path, case: &str) {
        use updates::Install;
        assert!(
            self.test.start.elapsed() < Duration::from_secs(220),
            "Update timed out at {} in {:?}",
            self.test.step,
            self.updates.install
        );
        let finish = |message: &str| {
            fs::write(dir.join("done"), message).unwrap();
            ctx.send_viewport_cmd(ViewportCommand::Close);
        };
        match self.test.step {
            0 => {
                assert!(self.store.is_some() && !self.prefs.automatic_updates);
                self.show_dialog(Dialog::Updates);
                self.updates.start(&self.workers);
                self.test.step = 1;
            }
            1 if !self.updates.checking => {
                assert!(self.updates.available.is_some());
                self.updates.download();
                self.test.step = 2;
            }
            2 => match self.updates.install {
                Install::Rejected if matches!(case, "bad-signature" | "bad-zip") => finish(case),
                Install::Downloading(_) if case == "cancel" => {
                    self.updates.cancel();
                    self.test.step = 3;
                }
                Install::Ready => {
                    assert!(matches!(case, "restart" | "quit"));
                    self.importing = true;
                    assert!(self.restart_for_update().is_err());
                    self.importing = false;
                    self.head = 1234;
                    self.p
                        .set_marker(self.head, "Lagret før oppdatering")
                        .unwrap();
                    self.dirty = true;
                    if case == "restart" {
                        self.restart_for_update().unwrap();
                        assert!(!self.dirty);
                        fs::write(dir.join("done"), case).unwrap();
                    } else {
                        self.save().unwrap();
                        finish(case);
                    }
                    self.test.step = 4;
                }
                Install::Connecting | Install::Downloading(_) | Install::Preparing => (),
                _ => panic!("Unexpected update status {:?}", self.updates.install),
            },
            3 if self.updates.install == Install::Idle => finish("cancel"),
            _ => (),
        }
    }
}
