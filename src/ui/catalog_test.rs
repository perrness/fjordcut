//! Exercise the same online-library UI on both desktops. Events go only
//! into Fjordcut's own egui context. tests/catalog.py supplies the media.
use super::*;
use egui::{Event, Modifiers, PointerButton};

pub(super) struct Test {
    folder: PathBuf,
    changed: bool,
    range: bool,
    start: Instant,
    phase: Instant,
    revision: u64,
    before: Option<Project>,
    delayed: Option<std::sync::mpsc::Sender<Result<crate::music::catalog::Download>>>,
    step: usize,
}

impl Test {
    pub fn new() -> Option<Self> {
        let (changed, range) = match std::env::var("FJORDCUT_SMOKE_MODE").ok()?.as_str() {
            "catalog" => (false, false),
            "catalog-changed" => (true, false),
            "catalog-range" => (false, true),
            _ => return None,
        };
        Some(Self {
            folder: std::env::var_os("FJORDCUT_SMOKE_DIR")?.into(),
            changed,
            range,
            start: Instant::now(),
            phase: Instant::now(),
            revision: 0,
            before: None,
            delayed: None,
            step: 0,
        })
    }

    pub fn input(&mut self, ctx: &Context, input: &mut egui::RawInput) {
        if self.range || self.step == 0 || self.phase.elapsed() < Duration::from_millis(350) {
            return;
        }
        let Some(row) = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("catalog_row"))) else {
            // Reach the last result on page two before choosing a song.
            if self.step == 1 {
                input
                    .events
                    .push(Event::PointerMoved(ctx.content_rect().center()));
                input.events.push(Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., -240.),
                    modifiers: Modifiers::NONE,
                });
            }
            return;
        };
        let pos = match self.step {
            4..=6 if self.changed => ctx
                .data(|d| d.get_temp(egui::Id::new("music_card")))
                .unwrap(),
            1 | 2 | 17 | 18 if !self.changed => row.left_center() + egui::vec2(26., 0.),
            20 | 21 => ctx
                .data(|d| d.get_temp(egui::Id::new("catalog_toggle")))
                .unwrap(),
            4 | 5 => row.center(),
            1 | 2 | 8 | 9 | 11 | 12 => row.right_center() - egui::vec2(65., 0.),
            _ => return,
        };
        input.events.push(Event::PointerMoved(pos));
        if matches!(self.step, 2 | 5 | 9 | 12 | 18 | 21) || self.changed && self.step == 6 {
            for pressed in [true, false] {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        self.step += 1;
    }
}

impl Editor {
    fn check_audio_undo(&mut self, folder: &Path) {
        let original = self.p.clone();
        let effect = self
            .p
            .import(media::probe(&folder.join("song.mp3")).unwrap());
        self.p.add_sound(effect, 0, 0, Some(1000)).unwrap();
        self.change(true);
        self.save().unwrap();
        let both = self.p.clone();
        for index in [0, 1] {
            let mut sound = self.p.sounds[index].clone();
            assert_eq!(
                self.p.media(sound.media).unwrap().freetouse.is_some(),
                index == 0
            );
            self.select(sound.id, false);
            self.seek(400, true);
            sound.volume *= 0.5;
            self.update_sound(index, sound).unwrap();
            self.history(false).unwrap();
            self.edit_action(edit::Action::Delete);
            assert_eq!(self.p.clips, original.clips, "Delete after undoing volume");
            assert_eq!(self.p.sounds, [both.sounds[1 - index].clone()]);
            self.history(false).unwrap();
            assert_eq!(self.p, both);
        }
        self.history(false).unwrap();
        assert_eq!(self.p, original);
    }

    pub(super) fn test_catalog(&mut self, ctx: &Context, test: &mut Test) {
        let folder = &test.folder;
        let movie = self.store.is_some() && !self.p.clips.is_empty();
        ctx.request_repaint_after(Duration::from_millis(30));
        assert!(
            test.start.elapsed().as_secs() < 60,
            "Music test timed out at step {}, preview error {:?}",
            test.step,
            self.preview_error
        );
        if test.range {
            // The fixture replaces a song while an already prepared scene
            // is paused. Playback must not read ahead past the out point.
            assert!(self.preview_error.is_none(), "{:?}", self.preview_error);
            match test.step {
                0 if movie && self.shown && !self.loading => {
                    self.pause();
                    std::fs::write(folder.join("ready"), []).unwrap();
                    test.step = 1;
                }
                1 if folder.join("swapped").exists() => {
                    self.review.range = [Some(600), Some(1000)];
                    self.play_range(false);
                    assert!(self.playing);
                    test.step = 2;
                }
                2 if !self.playing => {
                    assert!(self.shown);
                    assert_eq!(self.head, 1000);
                    self.play_range(true);
                    test.step = 3;
                }
                3 if self.head >= 750 => test.step = 4,
                4 if self.head < 750 => {
                    assert!(self.playing && self.shown);
                    self.review.range = [Some(600), Some(1001)];
                    self.play_range(false);
                    assert!(!self.playing && self.shown);
                    self.shuttle(false);
                    assert!(self.playing, "Silent reverse has a valid scene");
                    self.pause();
                    test.step = 5;
                    std::fs::write(folder.join("range-passed"), []).unwrap();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
            return;
        }
        if test.changed {
            match test.step {
                0 if movie && !self.loading => {
                    let track = self.p.media(self.p.sounds[0].media).unwrap();
                    let title = track.freetouse.as_ref().unwrap().title.clone();
                    let error = media::waveform(track).unwrap_err();
                    assert!(error.to_string().contains(&title));
                    test.revision = self.revision;
                    test.before = Some(self.p.clone());
                    self.seek(0, true);
                    let controls: [fn(&mut Self); 4] = [
                        Self::toggle,
                        |s| s.shuttle(true),
                        |s| s.shuttle(false),
                        |s| s.play_range(true),
                    ];
                    for play in controls {
                        self.message = None;
                        play(self);
                        assert!(!self.playing, "Playback accepted another recording");
                        assert!(
                            matches!(&self.message, Some((_, text, true)) if text.contains(&title))
                        );
                    }
                    // The bad recording starts halfway through this movie.
                    // A valid early selection must not start an empty player.
                    self.review.range = [Some(0), Some(900)];
                    self.play_range(false);
                    assert!(!self.playing, "No scene is loaded");
                    self.review.range = [None, None];
                    let id = self.p.sounds[0].media;
                    assert!(self.add_entry(id, 0, None, None).is_err());
                    let matches =
                        reconnect::Links::find(&self.p.media, None, folder.join("Originals"))
                            .unwrap();
                    assert_eq!(matches.found.len(), 1);
                    assert_eq!(matches.found[0].before.id, id);
                    self.open_catalog().unwrap();
                    test.step = 1;
                }
                3 => {
                    assert!(self.dialog == Some(Dialog::Catalog), "Lost the song error");
                    assert!(self.music.is_none());
                    let track = self.p.media(self.p.sounds[0].media).unwrap();
                    let title = &track.freetouse.as_ref().unwrap().title;
                    assert!(self.catalog.as_ref().unwrap().test_error().contains(title));
                    self.dialog = None;
                    self.open_music(None).unwrap();
                    assert!(self.start_music(true).is_err());
                    assert!(self.keep_music().is_err());
                    self.close_music(true);
                    let mut sound = self.p.sounds[0].clone();
                    self.select(sound.id, false);
                    self.seek(sound.at_ms + 500, true);
                    self.split();
                    sound.volume = 0.4;
                    assert!(self.update_sound(0, sound.clone()).is_err());
                    assert!(!self.dirty);
                    assert_eq!(self.revision, test.revision);
                    assert_eq!(Some(&self.p), test.before.as_ref());
                    // Removing the bad source from the mix is still possible.
                    sound.volume = 0.;
                    self.update_sound(0, sound).unwrap();
                    self.save().unwrap();
                    assert_eq!(self.revision, test.revision + 1);
                    assert!(self.p.music_credits(Codec::H264).is_none());
                    self.history(false).unwrap();
                    assert_eq!(self.revision, test.revision + 2);
                    assert_eq!(Some(&self.p), test.before.as_ref());
                    // Double-clicking the library song selects its first
                    // use, then fails to insert the replaced recording.
                    self.history(true).unwrap();
                    self.focus_layer(self.p.layers[0].id);
                    test.phase = Instant::now();
                    test.step = 4;
                }
                6 => {
                    assert_eq!(self.selection(), vec![self.p.sounds[0].id]);
                    assert_eq!(self.rail.layer_focus, None);
                    self.message = None;
                }
                7 => {
                    let mut muted = test.before.clone().unwrap();
                    muted.sounds[0].volume = 0.;
                    let sound = &muted.sounds[0];
                    let song = muted
                        .media(sound.media)
                        .unwrap()
                        .freetouse
                        .as_ref()
                        .unwrap();
                    assert!(
                        matches!(&self.message, Some((_, msg, true)) if msg.contains(&song.title))
                    );
                    assert_eq!(self.p, muted);
                    assert_eq!(self.selection(), vec![sound.id]);
                    self.seek(sound.at_ms + 500, true);
                    assert_eq!(
                        (self.rail.layer_focus, self.split_target()),
                        (None, Some(sound.id))
                    );
                    self.split();
                    assert_eq!(self.p.sounds.len(), 2);
                    self.history(false).unwrap();
                    assert_eq!(self.p, muted);
                    self.history(false).unwrap();
                    assert_eq!(Some(&self.p), test.before.as_ref());
                    test.step = 8;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
            return;
        }
        let at = self
            .catalog
            .as_ref()
            .map_or(0, catalog::Browser::test_position);
        match test.step {
            0 if movie && self.shown => {
                test.revision = self.revision;
                test.before = Some(self.p.clone());
                #[cfg(not(windows))]
                assert!(unsafe { smoke::fc_choose_menu(c"find_music".as_ptr()) });
                #[cfg(windows)]
                self.open_catalog().unwrap();
                test.phase = Instant::now();
                test.step = 1;
            }
            3 if at > 250 => {
                test.delayed = Some(self.catalog.as_mut().unwrap().test_delay_download());
                test.step = 17;
            }
            19 => {
                self.catalog.as_ref().unwrap().test_playback(false);
                test.step = 20;
            }
            22 => {
                self.catalog.as_mut().unwrap().test_end_delay();
                test.delayed = None;
                test.step = 4;
            }
            6 if at > 5000 => {
                assert_eq!(test.before.as_ref(), Some(&self.p));
                assert_eq!(test.revision, self.revision);
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                test.step = 7;
            }
            7 if Self::save_shot(ctx, &folder.join("catalog.png")) => test.step = 8,
            10 if self.revision > test.revision => {
                assert_eq!(self.revision, test.revision + 1);
                assert!(self.p.music_credits(Codec::H264).is_none());
                let track = self.p.media(self.focused.unwrap()).unwrap();
                assert!(track.music && track.freetouse.is_some() && track.path.is_file());
                assert!(
                    media::waveform(track)
                        .unwrap()
                        .iter()
                        .any(|peak| *peak > 0.)
                );
                test.step = 11;
            }
            13 if self.music.is_some() && self.playing => {
                assert!(self.catalog.is_none() && self.dialog.is_none());
                self.keep_music().unwrap();
                assert_eq!(self.revision, test.revision + 2);
                let credit = self.p.music_credits(Codec::H264).unwrap();
                self.history(false).unwrap();
                assert!(self.p.music_credits(Codec::H264).is_none());
                self.history(true).unwrap();
                self.check_audio_undo(folder);
                self.show_dialog(Dialog::Export);
                let job = Job::start(
                    self.p.clone(),
                    Resolution::Sd,
                    Codec::H264,
                    Quality::Balanced,
                    folder.join("film.mp4"),
                )
                .unwrap();
                assert_eq!(job.music_credits, Some(credit));
                self.render = Some(job);
                test.step = 14;
            }
            14 if !self.render.as_ref().unwrap().running() => {
                assert!(matches!(
                    self.render.as_ref().unwrap().status(),
                    Status::Complete { .. }
                ));
                test.phase = Instant::now();
                test.step = 15;
            }
            15 if test.phase.elapsed() > Duration::from_millis(350) => {
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                test.step = 16;
            }
            16 if Self::save_shot(ctx, &folder.join("credits.png")) => {
                self.dialog = None;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            _ => {}
        }
    }
}
