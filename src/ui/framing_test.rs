//! Both desktops run this test through the editor's own input queue.
//! tests/desktop.py supplies a disposable folder and two 16:9 clips.
use super::*;
use egui::{Event, Modifiers, PointerButton};

pub(super) struct Test {
    folder: PathBuf,
    start: Instant,
    phase: Instant,
    step: usize,
    before: Option<Project>,
    pub(super) adjust: Option<egui::Pos2>,
    pub(super) follow: Option<egui::Pos2>,
    pub(super) pick: Option<egui::Pos2>,
    pub(super) scrub: Option<egui::Pos2>,
    pub(super) primary: Option<egui::Pos2>,
    pub(super) stop: Option<egui::Pos2>,
}

impl Test {
    pub fn new() -> Option<Self> {
        if std::env::var("FJORDCUT_SMOKE_MODE").ok()? != "mobile" {
            return None;
        }
        Some(Self {
            folder: std::env::var_os("FJORDCUT_SMOKE_DIR")?.into(),
            start: Instant::now(),
            phase: Instant::now(),
            step: 0,
            before: None,
            adjust: None,
            follow: None,
            pick: None,
            scrub: None,
            primary: None,
            stop: None,
        })
    }

    pub fn input(&mut self, ctx: &Context, input: &mut egui::RawInput, preview: Rect) {
        let step = self.step;
        let (pos, buttons): (_, &[bool]) = match step {
            1 | 2 if self.phase.elapsed() >= Duration::from_millis(350) => {
                let Some(panel) = ctx.memory(|m| m.area_rect(egui::Id::new("modal"))) else {
                    return;
                };
                (
                    panel.center_top() + egui::vec2(60., 114.),
                    if step == 1 { &[] } else { &[true, false] },
                )
            }
            6..=9 => {
                // Move right by half the frame, including movement on release.
                let x = [0.25, 0.25, 0.55, 0.75][step - 6];
                (
                    preview.lerp_inside(egui::vec2(x, 0.5)),
                    match step {
                        7 => &[true],
                        9 => &[false],
                        _ => &[],
                    },
                )
            }
            56..=59 | 61..=64 => {
                let phase = if step < 60 { step - 56 } else { step - 61 };
                let dy = if step < 60 { 0.05 } else { -0.025 };
                let y = if phase < 2 { 0.5 } else { 0.5 + dy };
                (
                    preview.lerp_inside(egui::vec2(0.5, y)),
                    match phase {
                        1 => &[true],
                        3 => &[false],
                        _ => &[],
                    },
                )
            }
            // The fresh 1050 × 680 layout has the viewer just after the
            // 264-point bin. Click Fit, then open the aspect picker.
            11 | 12 | 14 | 15 | 17 | 18 => {
                let pos = match step {
                    11 | 12 => egui::pos2(386., 78.),
                    14 | 15 => egui::pos2(310., 78.),
                    _ => egui::pos2(314., 134.),
                };
                (
                    pos,
                    if matches!(step, 12 | 15 | 18) {
                        &[true, false]
                    } else {
                        &[]
                    },
                )
            }
            20 | 21 if self.phase.elapsed() >= Duration::from_millis(350) => {
                let Some(pos) = self.adjust else { return };
                (pos, if step == 20 { &[] } else { &[true, false] })
            }
            25 | 26 | 28 | 31..=34 | 36 | 37 | 39 | 40 | 42 | 43 | 45 | 46
                if self.phase.elapsed() >= Duration::from_millis(350) =>
            {
                let Some(pos) = (match step {
                    25 | 26 | 28 | 31 | 32 => self.follow,
                    33 | 34 => self.pick,
                    39 | 40 => self.scrub,
                    45 | 46 => self.stop,
                    _ => self.primary,
                }) else {
                    return;
                };
                (
                    pos,
                    match step {
                        32 | 34 | 37 | 43 | 46 => &[true, false],
                        // Hold the pointer during an external edit or scrub.
                        26 | 39 => &[true],
                        28 | 40 => &[false],
                        _ => &[],
                    },
                )
            }
            _ => return,
        };
        input.events.push(Event::PointerMoved(pos));
        for &pressed in buttons {
            input.events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        self.step += 1;
        if step == 32 {
            self.phase = Instant::now();
        }
    }
}

impl Editor {
    pub(super) fn test_mobile(&mut self, ctx: &Context, test: &mut Test) {
        let folder = &test.folder;
        ctx.request_repaint_after(Duration::from_millis(30));
        assert!(
            test.start.elapsed() < Duration::from_secs(55),
            "Mobile step {}, error {:?}",
            test.step,
            self.preview_error
        );
        #[cfg(windows)]
        let ready = {
            // A new crop can replace the scene at the same playhead time.
            // Wait for a frame from that scene before interacting again.
            if self.loading {
                self.player.presented = None;
            }
            self.player.presented == Some(self.head.min(self.p.duration() - 1))
        };
        #[cfg(not(windows))]
        let ready = self.player.ready();
        match test.step {
            0 if self.shown && ready => {
                assert_eq!(self.store.as_ref().unwrap().path, folder.join("Wide.fjord"));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(1050., 680.)));
                self.seek(200, true);
                test.before = Some(self.p.clone());
                self.show_dialog(Dialog::Export);
                test.phase = Instant::now();
                test.step = 1;
            }
            3 if self
                .mobile
                .preview
                .as_ref()
                .is_some_and(|p| p.poster.is_some()) =>
            {
                assert!(self.mobile.active && !self.dirty);
                assert_eq!(test.before.as_ref(), Some(&self.p));
                assert_eq!(self.mobile.at, 200);
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                test.step = 4;
            }
            4 if Self::save_shot(ctx, &folder.join("mobile.png")) => {
                // Opening Export by shortcut is possible after deleting all clips.
                let clips = std::mem::take(&mut self.p.clips);
                self.dialog = None;
                self.show_dialog(Dialog::Export);
                assert!(self.mobile.preview.is_none());
                self.p.clips = clips;
                self.open_mobile_copy(
                    &folder.join("Phone.fjord"),
                    self.mobile.framing,
                    self.mobile.at,
                )
                .unwrap();
                test.step = 5;
            }
            5 if self.shown && ready && !self.loading => {
                assert!((self.preview_rect.aspect_ratio() - 9. / 16.).abs() < 0.001);
                assert!(self.brief.mobile);
                assert!(self.p.clips.iter().all(|c| c.fill));
                assert_eq!(self.head, 200);
                test.before = Some(self.p.clone());
                test.step = 6;
            }
            10 if !self.dirty && !self.loading && ready => {
                assert_eq!(self.revision, 2);
                assert!((self.p.clips[0].pan_x + 81. / 175.).abs() < 0.01);
                assert_eq!(self.p.clips[1].pan_x, 0.);
                self.history(false).unwrap();
                assert_eq!(test.before.as_ref(), Some(&self.p));
                self.history(true).unwrap();
                self.seek(self.p.duration(), true);
                self.select(self.p.clips[0].id, false);
                test.step = 11;
            }
            13 if !self.dirty && !self.loading && ready => {
                assert!(self.p.clips[0].fill && !self.p.clips[1].fill);
                assert_eq!(self.selected, Some(self.p.clips[1].id));
                test.before = Some(self.p.clone());
                test.step = 14;
            }
            16 if egui::Popup::is_any_open(ctx) => {
                if Self::save_shot(ctx, &folder.join("picker.png")) {
                    test.step = 17;
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                }
            }
            19 if !self.dirty && !self.loading => {
                assert_eq!(self.p.aspect, Aspect::Landscape);
                assert!(!self.brief.mobile);
                assert_eq!(self.revision, 6);
                self.history(false).unwrap();
                assert_eq!(test.before.as_ref(), Some(&self.p));
                assert!(self.brief.mobile);
                // Inspect a late shot with the timeline zoomed into the opening.
                self.seek(100, true);
                self.select_at(100);
                self.rail.zoom = 4.;
                self.rail.scroll = 0.;
                self.show_dialog(Dialog::Export);
                self.mobile.active = true;
                self.mobile.at = self.p.duration() - 100;
                test.phase = Instant::now();
                test.step = 20;
            }
            22 if self.dialog.is_none() => {
                assert_eq!(self.head, self.p.duration() - 100);
                assert_eq!(self.selected, Some(self.p.clips[1].id));
                test.step = 23;
            }
            23 if !self.loading && ready => {
                assert_eq!(self.rail.zoom, 4.);
                assert!(
                    self.rail.scroll > 0.,
                    "The selected shot is still off screen"
                );
                assert_eq!(self.revision, 7);
                let mut edge = self.p.clone();
                edge.clips.truncate(1);
                test.before = Some(edge.clone());
                let clip = &mut edge.clips[0];
                clip.zoom = 1.2;
                clip.tracking = vec![TrackPoint(0, 0.4, 0.25), TrackPoint(1900, 0.6, 0.25)];
                self.create_at(&folder.join("Edge.fjord"), Some(edge))
                    .unwrap();
                test.step = 55;
            }
            55 if self.shown && ready && !self.loading => {
                test.step = 56;
            }
            60 if !self.dirty && !self.loading && ready => {
                // Already flush with the top. Dragging down has no effect.
                assert_eq!(self.p.clips[0].pan_y, 0.);
                assert_eq!(self.revision, 1);
                test.step = 61;
            }
            65 if !self.dirty && !self.loading && ready => {
                // Release and drag 2.5% up. Only the second gesture is saved.
                let pan = self.p.clips[0].pan_y;
                assert!((pan - 0.25).abs() < 0.01, "pan {pan}");
                assert_eq!(self.revision, 2);
                self.history(false).unwrap();
                assert_eq!(self.p.clips[0].pan_y, 0.);
                self.create_at(&folder.join("Concurrent.fjord"), test.before.take())
                    .unwrap();
                self.tab = Tab::Picture;
                test.follow = None;
                test.step = 24;
            }
            24 if self.shown && !self.loading && ready => {
                test.phase = Instant::now();
                test.step = 25;
            }
            27 => {
                // Another client edits between mouse-down and mouse-up on
                // Track subject. The inspector still holds the old clip.
                assert!(ctx.input(|i| i.pointer.any_down()));
                let mut edit = self.p.clone();
                if self.revision == 1 {
                    edit.clips[0].out_ms -= 400;
                } else {
                    assert_eq!(self.revision, 2);
                    edit.clips.clear();
                }
                self.store
                    .as_ref()
                    .unwrap()
                    .save(self.revision, edit.clone())
                    .unwrap();
                test.before = Some(edit);
                test.step = 28;
            }
            29 => {
                assert!(ctx.input(|i| i.pointer.any_released()));
                assert_eq!(self.p.duration(), test.before.as_ref().unwrap().duration());
                assert_eq!(Some(&self.p), test.before.as_ref());
                assert!(!self.dirty && self.dialog.is_none());
                assert!(matches!(self.message, Some((_, _, true))));
                if !self.p.clips.is_empty() {
                    test.step = 24;
                    return;
                }
                assert_eq!(self.revision, 3);
                assert!(!self.shown);
                self.open(&folder.join("Moving.fjord")).unwrap();
                #[cfg(not(windows))]
                self.set_scopes(true);
                self.jump_to(2000);
                self.tab = Tab::Picture;
                test.follow = None;
                test.step = 30;
            }
            30 if !self.loading && ready => {
                #[cfg(not(windows))]
                {
                    let Some((2000, chroma)) = self.scopes.chroma() else {
                        return;
                    };
                    assert!(chroma < 2.);
                    let ext = self.p.media[0].path.extension().unwrap();
                    fs::rename(
                        folder.join("Replacement").with_extension(ext),
                        folder.join("Moving").with_extension(ext),
                    )
                    .unwrap();
                }
                test.before = Some(self.p.clone());
                test.phase = Instant::now();
                test.step = 31;
            }
            35 if test.primary.is_some() => {
                assert!(!self.dirty && self.dialog == Some(Dialog::Tracking));
                assert!(!matches!(self.message, Some((_, _, true))));
                if self.revision != 3 || Self::save_shot(ctx, &folder.join("choose.png")) {
                    test.step = 36;
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                }
            }
            38 if test.scrub.is_some() => {
                assert_eq!(test.before.as_ref(), Some(&self.p));
                test.phase = Instant::now();
                if self.revision == 6 {
                    // Apply exactly the same track a second time.
                    test.step = 42;
                } else if self.revision == 8 {
                    // Another client trims the clip while this draft is on screen.
                    std::fs::write(folder.join("tracking-ready"), "").unwrap();
                    test.step = 48;
                } else if self.revision == 9 {
                    // A sync utility overwrites the file in place instead of
                    // replacing it. Neither revision nor inode changes.
                    let path = folder.join("Moving.fjord");
                    let mut doc: serde_json::Value =
                        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                    doc["project"]["clips"][0]["out_ms"] = 3200.into();
                    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
                    assert_eq!(self.inode(), self.saved_inode);
                    test.step = 50;
                } else {
                    test.step = 39;
                }
            }
            41 if test.scrub.is_some() && test.primary.is_some() => {
                if Self::save_shot(ctx, &folder.join("tracked.png")) {
                    test.phase = Instant::now();
                    test.step = 42;
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                }
            }
            44 if self.dialog.is_none() && self.revision == 6 => {
                assert_eq!(test.before.as_ref(), Some(&self.p));
                let (_, message, error) = self.message.as_ref().unwrap();
                assert!(
                    !error && !message.contains(crate::language::hint!("⌘Z")),
                    "{message}"
                );
                test.phase = Instant::now();
                test.step = 45;
            }
            44 if self.dialog.is_none() && !self.loading && ready => {
                // Check the actual player, not just the tracking draft. Its
                // decoder must be reading the replacement in full color.
                #[cfg(not(windows))]
                if !matches!(self.scopes.chroma(), Some((600..1000, c)) if c > 20.) {
                    assert!(
                        test.phase.elapsed() < Duration::from_secs(5),
                        "Stale playback after tracking: {:?}",
                        self.scopes.chroma()
                    );
                    return;
                }
                assert_eq!(self.revision, 4);
                assert!((600..1000).contains(&self.head), "Head {}", self.head);
                assert!(self.p.clips[0].tracking.len() > 3);
                assert_eq!(self.p.clips.len(), 1);
                self.history(false).unwrap();
                assert_eq!(test.before.as_ref(), Some(&self.p));
                self.history(true).unwrap();
                test.step = 49;
            }
            47 if !self.dirty && !self.loading && ready => {
                assert!(self.p.clips[0].tracking.is_empty());
                self.history(false).unwrap();
                assert!(self.p.clips[0].tracking.len() > 3);
                assert_eq!(self.revision, 8);
                test.step = 49;
            }
            49 if !self.loading && ready => {
                self.jump_to(2000);
                self.open_tracking(self.p.clips[0].id).unwrap();
                test.before = Some(self.p.clone());
                test.pick = None;
                test.scrub = None;
                test.primary = None;
                test.phase = Instant::now();
                test.step = 33;
            }
            48 | 50 => {
                assert!(
                    test.phase.elapsed() < Duration::from_secs(10),
                    "Stale tracking preview at step {}, duration {}",
                    test.step,
                    self.p.duration()
                );
                if self.dialog.is_none() && self.revision == 9 {
                    assert!(self.tracking.is_none());
                    if test.step == 48 {
                        assert_eq!(self.p.duration(), 3600);
                        test.step = 49;
                    } else if self.p.duration() == 3200 {
                        self.open_tracking(self.p.clips[0].id).unwrap();
                        test.pick = None;
                        test.step = 51;
                    }
                }
            }
            51 if test.pick.is_some() => {
                assert!(self.dialog == Some(Dialog::Tracking));
                assert!(!matches!(self.message, Some((_, _, true))));
                self.dialog = None;
                test.before = Some(self.p.clone());
                self.toggle_share().unwrap();
                fs::write(folder.join("shared"), "").unwrap();
                test.step = 52;
            }
            52 if self.revision == 10 => {
                assert_eq!(self.p.clips[0].tracking.last().unwrap().0, 3199);
                self.history(false).unwrap();
                assert_eq!(test.before.as_ref(), Some(&self.p));
                fs::write(folder.join("undone"), "").unwrap();
                test.step = 53;
            }
            53 if folder.join("stop-share").exists() => {
                assert!(self.agents.sharing());
                self.stop_sharing();
                ctx.send_viewport_cmd(ViewportCommand::Close);
                test.step = 54;
            }
            _ => {}
        }
    }
}
