//! The same pointer and keyboard sequence runs against both editor windows.
//! Only enabled by tests/desktop.py in an isolated ui-test build.
use super::*;

pub(super) fn timeline_x(width: f32, fraction: f32) -> f32 {
    timeline::LABEL + 9. + (width - timeline::LABEL - 30.) * fraction
}

fn drag_right(c: egui::Pos2, step: usize, mut pointer: impl FnMut(f32, f32, Option<bool>)) {
    pointer(
        c.x + if step >= 2 { 35. } else { 0. },
        c.y,
        match step {
            1 => Some(true),
            3 => Some(false),
            _ => None,
        },
    );
}

pub(super) struct Case {
    project: PathBuf,
    start: Instant,
    phase: Instant,
    step: usize,
    setup: usize,
    before: Option<Project>,
    pub(super) at_top: bool,
    pub(super) at_bottom: bool,
    pub(super) highlighted: Option<Id>,
}

impl Case {
    pub(super) fn new() -> Option<Self> {
        if std::env::var("FJORDCUT_SMOKE_MODE").ok()?.as_str() != "layers" {
            return None;
        }
        let dir = PathBuf::from(std::env::var_os("FJORDCUT_SMOKE_DIR")?);
        Some(Self {
            project: dir.join("layers.fjord"),
            start: Instant::now(),
            phase: Instant::now(),
            step: 1,
            setup: 0,
            before: None,
            at_top: false,
            at_bottom: false,
            highlighted: None,
        })
    }
}

impl Editor {
    fn layer_lut(&self) -> Media {
        media::probe(&self.p.media[0].path.with_file_name("invert.cube")).unwrap()
    }

    fn add_grade_pair(&mut self, row: Id, video_first: bool, two_videos: bool) -> (Id, Id) {
        let source = self.p.clips[0].media;
        let other = self
            .p
            .add_overlay_to(
                row,
                two_videos.then_some(source),
                (!two_videos).then(|| "A".into()),
                0,
                900,
            )
            .unwrap();
        let video = self
            .p
            .add_overlay_to(row, Some(source), None, 600, 1000)
            .unwrap();
        if video_first {
            let n = self.p.overlays.len();
            self.p.overlays.swap(n - 1, n - 2);
        }
        self.change(true);
        self.save().unwrap();
        (other, video)
    }

    fn check_layer_lut(&mut self) {
        let original = self.p.clone();
        for video_first in [false, true] {
            let lut = self.p.import(self.layer_lut());
            let row = self.p.add_layer();
            self.focus_layer(row);
            assert!(self.add_entry(lut, self.insert_at(), None, None).is_err());
            assert_eq!(self.p.clips, original.clips);
            let (title, video) = self.add_grade_pair(row, video_first, false);
            let before = self.p.clone();
            // Apply at the playhead, drop at another time, or select the
            // video itself to resolve an overlap.
            for (head, drop_at) in [(1200, None), (300, Some(1200)), (700, None)] {
                self.layer_action(layers::LayerAction::Select(row)).unwrap();
                self.seek(head, true);
                if head == 700 {
                    self.select(video, false);
                }
                self.add_entry(lut, drop_at.unwrap_or(head), drop_at.map(|_| 0), None)
                    .unwrap();
                assert_eq!(
                    self.p.grade(video).unwrap().lut,
                    Some(lut),
                    "video first={video_first}"
                );
                assert_eq!(self.p.clips, original.clips);
                self.history(false).unwrap();
                assert_eq!(self.p, before);
            }
            self.select(title, false);
            assert!(self.add_entry(lut, self.insert_at(), None, None).is_err());
            self.choose(vec![before.overlays[0].id, video], false);
            assert!(self.add_entry(lut, 1200, None, None).is_err());
            assert_eq!(self.p, before);
            self.layer_action(layers::LayerAction::Select(row)).unwrap();
            assert!(self.is_selected(title) && self.is_selected(video));
            // Title only, ambiguous overlap and empty time.
            for at in [300, 700, 1700] {
                self.seek(at, true);
                assert!(
                    self.add_entry(lut, self.insert_at(), None, None).is_err(),
                    "at {at}"
                );
                assert_eq!(self.p, before);
            }
            self.layer_action(layers::LayerAction::Lock(row, true))
                .unwrap();
            let locked = self.p.clone();
            self.seek(1200, true);
            assert!(self.add_entry(lut, self.insert_at(), None, None).is_err());
            assert_eq!(self.p, locked);
            self.history(false).unwrap();
            self.history(false).unwrap();
            assert_eq!(self.p, original);
        }
    }

    // Keep the worker response queued until undo has finished. Only an
    // unrelated undo should let the import grade the original video.
    fn start_lut_before_undo(&mut self, case: usize) {
        let row = self.p.layers[0].id;
        let source = self.p.clips[0].media;
        let id = self
            .p
            .add_overlay_to(row, Some(source), None, 1000, 1000)
            .unwrap();
        self.change(true);
        self.save().unwrap();
        if case == 1 {
            self.layer_action(layers::LayerAction::Add).unwrap();
            self.save().unwrap();
        } else if case == 2 {
            // A named version and a different placement on another branch
            // can use the same video, at the same time, with the same ID.
            let store = self.store.clone().unwrap();
            let version = store
                .save_version(self.revision, "Videolag", |_| Ok(()))
                .unwrap();
            self.history(false).unwrap();
            assert_eq!(
                self.p
                    .add_overlay_to(row, Some(source), None, 1000, 1000)
                    .unwrap(),
                id
            );
            self.p.overlays[1].x = 0.4;
            self.change(true);
            self.save().unwrap();
            let restored = store.version(&version.file).unwrap().load().unwrap();
            self.open_timeline(store.save_restored(self.revision, None, restored).unwrap());
        }
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
        self.seek(1850, true);
        self.import(vec![self.layer_lut().path], true).unwrap();
        assert_eq!(self.apply_lut_to, Some(id));
        self.edit_action(edit::Action::Clear);
        self.discard_preview();
        self.history(false).unwrap();
        if case == 0 {
            self.add_entry(source, 0, None, None).unwrap();
            assert_eq!(self.p.clips[1].id, id);
        }
    }

    // Undo and save a different edit before the window's next file check.
    fn replace_last_edit(&mut self, edit: impl FnOnce(&mut Project)) {
        let store = self.store.as_ref().unwrap();
        let mut undo = store.history(self.revision, false, |_| Ok(())).unwrap();
        edit(&mut undo.project);
        store.save(undo.revision, undo.project).unwrap();
        self.watch_at = Instant::now() - Duration::from_secs(1);
        self.watch();
        assert_eq!(self.revision, undo.revision + 1);
    }

    fn check_reused_ids(&mut self) {
        let original = self.p.clone();
        let row = self.p.layers[0].id;
        let logo = self.p.overlays[0].id;
        let video = self.p.clips[0].media;
        self.select(self.p.clips[0].id, false);
        self.seek(1000, true);
        self.split();
        assert_eq!(self.selected, Some(self.p.clips[1].id));
        self.history(false).unwrap();
        assert_eq!(self.selected, Some(self.p.clips[0].id));
        self.p
            .add_overlay_to(row, None, Some("A".into()), 0, 500)
            .unwrap();
        self.change(true);
        self.save().unwrap();
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
        self.replace_last_edit(|p| {
            p.append(video, 0, None).unwrap();
        });
        let selected = self.selection();
        let store = self.store.clone().unwrap();
        let version = store
            .save_version(self.revision, "To klipp", |_| Ok(()))
            .unwrap();
        self.history(false).unwrap();

        // Restoring the other branch of the edit reuses the title's ID
        // for the second main clip, even in a single new revision.
        self.p
            .add_overlay_to(row, None, Some("B".into()), 0, 500)
            .unwrap();
        self.change(true);
        self.save().unwrap();
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
        let restored = store.version(&version.file).unwrap().load().unwrap();
        store.save_restored(self.revision, None, restored).unwrap();
        self.watch_at = Instant::now() - Duration::from_secs(1);
        self.watch();
        assert_eq!(self.p.clips.len(), 2);
        let restored_selection = self.selection();
        self.edit_action(edit::Action::Delete);
        let remaining_clips = self.p.clips.len();
        assert_eq!(restored_selection, vec![logo]);
        assert_eq!(remaining_clips, 2);
        self.history(false).unwrap();
        // Going back through the same version locally must never turn
        // selection of its second main clip into selection of title B.
        let second = self.p.clips[1].id;
        self.select(second, false);
        self.history(false).unwrap();
        assert_eq!(self.p.overlays[1].id, second);
        assert!(
            !self.is_selected(second),
            "undo selected an unrelated title"
        );
        self.history(false).unwrap();
        assert_eq!(self.p, original);

        self.layer_action(layers::LayerAction::Add).unwrap();
        self.save().unwrap();
        let gap = self.p.layers[1].id;
        self.seek(400, true);
        let mut other = self.p.clone();
        for i in 0..2 {
            let target = crate::feedback::Target::capture(&other, None, Some(400), None).unwrap();
            other.comment(target, "Keep this shot").unwrap();
            store.save(self.revision + i, other.clone()).unwrap();
        }
        self.watch_at = Instant::now() - Duration::from_secs(1);
        self.watch();
        assert_eq!(self.p.feedback.len(), 2);
        assert_eq!(self.split_target(), None);
        assert_eq!(self.layer_for_insert(), Some(gap));
        // The other writer corrects the last note between two file
        // checks. The selected empty layer predates both versions.
        self.replace_last_edit(|p| {
            let target = crate::feedback::Target::capture(p, None, Some(400), None).unwrap();
            p.comment(target, "Keep this shot a little longer").unwrap();
        });
        self.insert_text("Kysten").unwrap();
        assert_eq!(self.p.overlays.last().unwrap().layer_id, gap);
        self.history(false).unwrap();
        self.history(false).unwrap();
        self.history(false).unwrap();
        self.external_layer_edit(|p| p.move_layer(row, 1).unwrap());
        self.watch();
        assert_eq!(self.p.layers[0].id, gap);
        let moved = (self.split_target(), self.layer_for_insert());
        self.history(false).unwrap();
        assert_eq!(
            self.layer_for_insert(),
            Some(gap),
            "undo of a different row's move"
        );
        self.history(true).unwrap();
        assert_eq!(
            self.layer_for_insert(),
            Some(gap),
            "redo of a different row's move"
        );
        self.history(false).unwrap();
        self.p.rename_layer(gap, "Tekstfelt").unwrap();
        self.change(false);
        self.save().unwrap();
        self.focus_layer(gap);
        let mut other = self.p.clone();
        other.move_layer(row, 1).unwrap();
        store.save(self.revision, other.clone()).unwrap();
        let target = crate::feedback::Target::capture(&other, None, Some(400), None).unwrap();
        other.comment(target, "Keep this shot").unwrap();
        store.save(self.revision + 1, other).unwrap();
        self.watch_at = Instant::now() - Duration::from_secs(1);
        self.watch();
        assert_eq!(self.p.feedback.len(), 1);
        assert_eq!(self.p.layers[0].id, gap);
        self.insert_text("Ny tittel").unwrap();
        let title_row = self
            .p
            .overlays
            .iter()
            .find(|o| o.text.is_some())
            .unwrap()
            .layer_id;
        assert_eq!(
            title_row, gap,
            "row move and comment lost the insertion point"
        );
        for _ in 0..4 {
            self.history(false).unwrap();
        }
        self.focus_layer(gap);
        self.replace_last_edit(|p| {
            let id = p.add_layer();
            p.rename_layer(id, "Annet lag").unwrap();
            p.move_layer(id, 0).unwrap();
        });
        assert_eq!((selected, self.rail.layer_focus), (vec![logo], None));
        let lost = self.split_target();
        self.history(false).unwrap();
        assert_eq!(self.p, original);
        self.check_restored_layer_focus();
        let title = self.check_reused_content(false);
        let picture = self.check_reused_content(true);
        assert_eq!(
            (moved, lost, title, picture),
            ((None, Some(gap)), None, 1, 1)
        );
        assert_eq!(self.p, original);
    }

    fn check_restored_layer_focus(&mut self) {
        let store = self.store.clone().unwrap();
        // Local undo changes the label on this same empty layer. Text
        // should still land here, even with another edit in between.
        self.layer_action(layers::LayerAction::Add).unwrap();
        self.save().unwrap();
        let row = self.layer_for_insert().unwrap();
        self.p.rename_layer(row, "Lokal tittel").unwrap();
        self.change(false);
        self.save().unwrap();
        self.layer_action(layers::LayerAction::Lock(row, true))
            .unwrap();
        self.history(false).unwrap();
        self.history(false).unwrap();
        assert!(self.p.layer(row).unwrap().name.is_empty());
        assert_eq!(
            self.layer_for_insert(),
            Some(row),
            "undo lost the renamed layer"
        );
        self.history(true).unwrap();
        self.insert_text("Ny tittel").unwrap();
        assert_eq!(self.p.overlays.last().unwrap().layer_id, row);
        for _ in 0..3 {
            self.history(false).unwrap();
        }

        // A named version, by contrast, can give this ID to a different row.
        let titles = self.p.add_layer();
        self.p.rename_layer(titles, "Titler").unwrap();
        self.change(false);
        self.save().unwrap();
        let version = store
            .save_version(self.revision, "Titler", |_| Ok(()))
            .unwrap();
        self.history(false).unwrap();
        let background = self.p.add_layer();
        assert_eq!(background, titles);
        self.p.rename_layer(background, "Bakgrunn").unwrap();
        self.change(false);
        self.save().unwrap();
        let restored = store.version(&version.file).unwrap().load().unwrap();
        store.save_restored(self.revision, None, restored).unwrap();
        self.watch_at = Instant::now() - Duration::from_secs(1);
        self.watch();
        self.focus_layer(titles);
        self.history(false).unwrap();
        assert_eq!(self.p.layer(background).unwrap().name, "Bakgrunn");
        self.insert_text("Ny tittel").unwrap();
        assert_ne!(self.p.overlays.last().unwrap().layer_id, background);
        self.history(false).unwrap();
        self.history(false).unwrap();
    }

    // Two branches of the same project may allocate the same numbers
    // to unrelated titles, or even to two different image files.
    fn check_reused_content(&mut self, picture: bool) -> usize {
        let store = self.store.clone().unwrap();
        let row = self.p.layers[0].id;
        let insert = |p: &mut Project, name: &str| {
            if picture {
                let path = store.path.with_extension(format!("{name}.png"));
                let color = if name == "A" {
                    [0, 0, 255]
                } else {
                    [0, 255, 0]
                };
                image::RgbImage::from_pixel(32, 32, image::Rgb(color))
                    .save(&path)
                    .unwrap();
                let media = p.import(media::probe(&path).unwrap());
                p.add_overlay_to(row, Some(media), None, 0, 500).unwrap()
            } else {
                let layer = if name == "A" { row } else { p.add_layer() };
                p.add_overlay_to(layer, None, Some(name.into()), 0, 500)
                    .unwrap()
            }
        };
        let id = insert(&mut self.p, "A");
        self.change(true);
        self.save().unwrap();
        let version = store
            .save_version(self.revision, if picture { "PNG" } else { "Tekst" }, |_| {
                Ok(())
            })
            .unwrap();
        self.history(false).unwrap();
        assert_eq!(insert(&mut self.p, "B"), id);
        self.change(true);
        self.save().unwrap();
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
        let restored = store.version(&version.file).unwrap().load().unwrap();
        store.save_restored(self.revision, None, restored).unwrap();
        self.watch_at = Instant::now() - Duration::from_secs(1);
        self.watch();
        if !picture {
            self.layer_action(layers::LayerAction::Select(row)).unwrap();
            // Both stacks contain the same visible project after another
            // client undoes Show. Undo Hide, then cross the version boundary.
            for hidden in [true, false] {
                self.layer_action(layers::LayerAction::Hide(row, hidden))
                    .unwrap();
                self.save().unwrap();
            }
            store.history(self.revision, false, |_| Ok(())).unwrap();
            self.watch_at = Instant::now() - Duration::from_secs(1);
            self.watch();
            assert!(self.p.layer(row).unwrap().hidden);
            self.history(false).unwrap();
            assert!(!self.p.layer(row).unwrap().hidden);
            self.history(false).unwrap();
            assert!(!self.is_selected(id), "title B inherited A's selection");
        }
        self.edit_action(edit::Action::Delete);
        let remaining = self.p.overlays.len();
        for _ in 0..(2 + usize::from(picture)) {
            self.history(false).unwrap();
        }
        remaining
    }

    fn check_viewer_drag(&mut self, step: usize, mut pointer: impl FnMut(f32, f32, Option<bool>)) {
        let row = self.p.layers[0].id;
        match step {
            0 => {
                self.check_reused_ids();
                self.p
                    .add_overlay_to(row, Some(self.p.clips[0].media), None, 1000, 1000)
                    .unwrap();
                self.change(true);
                self.save().unwrap();
                self.layer_action(layers::LayerAction::Select(row)).unwrap();
                self.seek(1850, true);
            }
            1..=4 | 6..=9 => drag_right(self.preview_rect.center(), step % 5 - 1, pointer),
            5 => {
                assert!(self.p.overlays[1].x > 0.5, "missed active second item");
                assert_eq!(self.p.overlays[0].x, 0.5);
                self.save().unwrap();
                let selected = self.selection();
                self.history(false).unwrap();
                assert_eq!(
                    self.selection(),
                    selected,
                    "undo of position lost layer selection"
                );
                self.history(true).unwrap();
                assert_eq!(self.selection(), selected);
                self.seek(1400, true);
            }
            10 => {
                assert_eq!(self.saved_project.as_ref(), Some(&self.p), "ambiguous drag");
                self.seek(1850, true);
                self.tab = Tab::Picture;
            }
            // The inspector must follow the image moved in the viewer, even
            // after undo/redo, without dropping the rest of the selection.
            11..=13 => {
                let r = self
                    .ctx
                    .data(|d| d.get_temp::<Rect>(egui::Id::new("horizontal")))
                    .unwrap();
                pointer(
                    r.left() + r.width() * 0.25,
                    r.center().y,
                    (step != 11).then_some(step == 12),
                );
            }
            14 => {
                let (first, second) = (&self.p.overlays[0], &self.p.overlays[1]);
                assert_eq!(first.x, 0.5, "inspector moved the wrong item");
                assert!(
                    (second.x - 0.25).abs() < 0.02,
                    "inspector missed the active item"
                );
                self.history(false).unwrap();
                assert_eq!(self.selected, Some(self.p.overlays[1].id));
                assert!(self.extra.contains(&self.p.overlays[0].id));
                assert!(self.p.overlays[1].x > 0.5);
                self.seek(1400, true);
            }
            15 => {
                assert!(self.player.has_scene());
                self.toggle();
                self.external_layer_edit(|p| {
                    let right = p.split_item(p.overlays[1].id, 1500).unwrap();
                    let hidden = p.add_layer();
                    p.hide_layer(hidden, true).unwrap();
                    p.move_to_layer(right, hidden).unwrap();
                });
                self.watch();
                assert_eq!(self.p.overlays.len(), 3);
                assert!(
                    self.loading && !self.shown && !self.player.has_scene(),
                    "hidden tail is still playable"
                );
                for _ in 0..3 {
                    self.history(false).unwrap();
                }
                self.seek(0, true);
            }
            16..=19 => self.check_replaced_preview(step),
            _ => unreachable!(),
        }
    }

    fn check_replaced_preview(&mut self, step: usize) {
        let picture = step >= 18;
        let project = self.store.as_ref().unwrap().path.clone();
        let add = |p: &mut Project, row, name: &str| {
            let media = picture.then(|| {
                let path = project.with_extension(format!("{name}.png"));
                p.import(media::probe(&path).unwrap())
            });
            p.add_overlay_to(row, media, (!picture).then(|| name.into()), 0, 500)
                .unwrap()
        };
        if step.is_multiple_of(2) {
            self.choose(vec![], false);
            let row = self.p.add_layer();
            add(&mut self.p, row, "A");
            self.change(true);
            self.save().unwrap();
            return;
        }
        assert!(self.player.has_scene());
        let old = self.p.overlays[1].clone();
        self.replace_last_edit(|p| {
            let row = p.add_layer();
            let other = p.add_layer();
            let (visible, hidden) = if picture { (row, other) } else { (other, row) };
            assert_eq!(add(p, visible, "B"), old.id);
            add(p, hidden, "A");
            p.hide_layer(hidden, true).unwrap();
        });
        let visible = self.p.visible_overlays().find(|o| o.id == old.id).unwrap();
        assert_eq!(old.media, visible.media);
        assert!(
            self.loading && !self.shown && !self.player.has_scene(),
            "hidden {} remains playable on ID reuse",
            if picture { "image" } else { "title" }
        );
        self.history(false).unwrap();
    }

    fn check_layer_selection(&mut self) {
        let original = self.p.clone();
        let row = self.p.add_layer();
        let first = self
            .p
            .add_overlay_to(row, None, Some("A".into()), 0, 600)
            .unwrap();
        let head = self.head;
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
        for (at, target) in [(0, None), (300, Some(first)), (600, None), (1000, None)] {
            self.head = at;
            assert_eq!(self.split_target(), target, "single title at {at} ms");
        }
        self.head = head;
        let second = self
            .p
            .add_overlay_to(row, None, Some("B".into()), 1000, 600)
            .unwrap();
        self.change(true);
        self.save().unwrap();
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
        let both = vec![first, second];
        assert_eq!(self.selection(), both);
        self.p.overlays[1].duration_ms = 800;
        self.change(true);
        self.save().unwrap();
        self.external_layer_comment();
        self.watch();
        assert_eq!(self.p.feedback.len(), 1);
        self.history(false).unwrap();
        assert!(self.p.feedback.is_empty());
        assert_eq!(self.selection(), both);
        self.history(false).unwrap();
        assert_eq!(self.p.overlays[1].duration_ms, 600);
        assert_eq!(self.selection(), both, "undo of duration");
        self.history(true).unwrap();
        assert_eq!(self.p.overlays[1].duration_ms, 800);
        assert_eq!(self.selection(), both, "redo of duration");
        let store = self.store.clone().unwrap();
        self.open(&store.path).unwrap();
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
        self.history(false).unwrap();
        assert_eq!(self.p.overlays[1].duration_ms, 600);
        assert_eq!(self.selected, Some(first), "undo after reopening");
        assert_eq!(self.selection(), both);
        store.history(self.revision, true, |_| Ok(())).unwrap();
        self.watch_at = Instant::now() - Duration::from_secs(1);
        self.watch();
        assert_eq!(self.p.overlays[1].duration_ms, 800);
        assert_eq!(self.selected, Some(first), "redo from another client");
        assert_eq!(self.selection(), both);
        let active = self
            .p
            .overlays
            .iter_mut()
            .find(|o| Some(o.id) == self.selected)
            .unwrap();
        active.text = Some("A2".into());
        assert_eq!(self.p.overlays[1].text.as_deref(), Some("A2"));
        assert_eq!(self.p.overlays[2].text.as_deref(), Some("B"));
        self.change(true);
        self.history(false).unwrap();
        assert_eq!(self.selection(), both, "undo of title edit");
        self.select(first, false);
        self.p.move_to_layer(first, original.layers[0].id).unwrap();
        self.change(true);
        self.history(false).unwrap();
        assert_eq!(self.selected, Some(first));
        assert_eq!(
            self.selected_layer(),
            Some(row),
            "undo of move between layers"
        );
        self.history(false).unwrap();
        self.history(false).unwrap();
        assert_eq!(self.p, original);

        // Same numeric ID, same default name, another edit branch.
        self.layer_action(layers::LayerAction::Add).unwrap();
        self.save().unwrap();
        let gap = self.layer_for_insert().unwrap();
        self.replace_last_edit(|p| {
            let replacement = p.add_layer();
            assert_eq!(replacement, gap);
            p.add_overlay_to(replacement, p.overlays[0].media, None, 0, 500)
                .unwrap();
            p.move_layer(replacement, 0).unwrap();
        });
        assert_eq!(self.layer_for_insert(), None, "replacement inherited focus");
        self.insert_text("Ny tittel").unwrap();
        let inserted = self
            .p
            .overlays
            .iter()
            .find(|o| o.text.is_some())
            .unwrap()
            .layer_id;
        assert_ne!(
            inserted, gap,
            "inserted into a different layer with the same ID"
        );
        self.history(false).unwrap();
        self.history(false).unwrap();
        assert_eq!(self.p, original);
    }

    fn check_branch_selection(&mut self) {
        let before = self.p.clone();
        let banner = self.p.add_layer();
        self.p
            .add_overlay_to(banner, None, Some("Banner".into()), 0, 1000)
            .unwrap();
        self.change(true);
        self.save().unwrap();
        let original = self.p.clone();
        let logo = original.overlays[0].id;
        let title = |p: &mut Project, name: &str, x: f64| {
            let row = p.add_layer();
            p.rename_layer(row, name).unwrap();
            let id = p
                .add_overlay_to(row, None, Some("2026".into()), 0, 1000)
                .unwrap();
            p.overlays.last_mut().unwrap().x = x;
            id
        };
        // The two new titles can be visually identical, even at the
        // same position in the stack. Only the logo in the selection
        // predates the fork.
        for (name, x, behind) in [
            ("Høyre", 0.75, false),
            ("Venstre", 0.75, false),
            ("Høyre", 0.25, false),
            ("Venstre", 0.25, true),
            ("Venstre", 0.25, false),
        ] {
            let id = title(&mut self.p, "Venstre", 0.25);
            self.change(true);
            self.save().unwrap();
            self.select(id, false);
            self.extend_selection(logo, false);
            assert_eq!(self.selection(), vec![logo, id]);
            self.replace_last_edit(|p| {
                assert_eq!(title(p, name, x), id);
                if behind {
                    p.move_layer(p.layers.last().unwrap().id, 1).unwrap();
                }
            });
            assert_eq!(self.selection(), vec![logo], "replacement on {name} at {x}");
            self.edit_action(edit::Action::Delete);
            assert_eq!(self.p.overlays.len(), 2);
            assert!(self.p.position(id).is_some());
            assert!(self.p.position(logo).is_none());
            self.history(false).unwrap();
            self.history(false).unwrap();
            assert_eq!(self.p, original);
        }
        // A named version can also bring back a different title, even
        // when nothing on screen distinguishes it from the selected one.
        let store = self.store.clone().unwrap();
        let id = title(&mut self.p, "Venstre", 0.25);
        self.change(true);
        self.save().unwrap();
        let version = store
            .save_version(self.revision, "Lik tittel", |_| Ok(()))
            .unwrap();
        self.history(false).unwrap();
        assert_eq!(title(&mut self.p, "Venstre", 0.25), id);
        self.p.name.push_str(" B");
        self.change(true);
        self.save().unwrap();
        self.choose(vec![logo, id], false);
        let named = store.version(&version.file).unwrap().load().unwrap();
        store.save_restored(self.revision, None, named).unwrap();
        self.watch_at = Instant::now() - Duration::from_secs(1);
        self.watch();
        assert_eq!(self.selection(), vec![logo]);
        self.history(false).unwrap();
        self.history(false).unwrap();
        assert_eq!(self.p, original);
        self.history(false).unwrap();
        assert_eq!(self.p, before);
    }

    fn check_branch_draft(&mut self) {
        let original = self.p.clone();
        let row = self.p.add_layer();
        let a = self
            .p
            .add_overlay_to(row, None, Some("A".into()), 0, 900)
            .unwrap();
        self.change(true);
        self.save().unwrap();
        let b = self
            .p
            .add_overlay_to(row, None, Some("B".into()), 900, 600)
            .unwrap();
        self.change(true);
        self.save().unwrap();
        // Splitting before the pinned frame leaves the ID on the wrong
        // half. Splitting after it should keep the original target and pin.
        for cut in [1300, 1100] {
            self.layer_action(layers::LayerAction::Select(row)).unwrap();
            self.head = 1200;
            self.show_feedback(Some([0.2, 0.4]), false).unwrap();
            self.review.draft = "Etter deling".into();
            self.external_layer_edit(|p| {
                p.split_item(b, cut).unwrap();
            });
            self.watch();
            let mut expected = b;
            if cut < self.head {
                assert!(self.post_feedback().is_err());
                self.dialog = None;
                expected = self.p.overlays.last().unwrap().id;
                self.select(expected, false);
                self.show_feedback(None, false).unwrap();
            }
            assert_eq!(self.review.draft, "Etter deling");
            self.post_feedback().unwrap();
            let target = &self.p.feedback[0].target;
            assert_eq!(target.first.item_id, expected);
            assert_eq!(target.locate(&self.p).unwrap().at_ms, 1200);
            assert_eq!(target.pin, (expected == b).then_some([0.2, 0.4]));
            self.history(false).unwrap();
            self.history(false).unwrap();
        }
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
        self.head = 1200;
        self.show_feedback(Some([0.2, 0.4]), false).unwrap();
        let target = self.review.target.clone().unwrap();
        assert_eq!(target.first.item_id, b);
        self.review.draft = "Endre tittelen".into();
        self.replace_last_edit(|p| {
            assert_eq!(
                p.add_overlay_to(row, None, Some("C".into()), 900, 600)
                    .unwrap(),
                b
            );
        });
        assert_eq!(self.selection(), vec![a]);
        assert!(self.post_feedback().is_err());
        assert!(self.review.target.is_none());
        assert!(self.copy_reference(&target).is_err());
        assert_eq!(self.review.draft, "Endre tittelen");
        assert!(self.p.feedback.is_empty());
        self.dialog = None;
        self.select(a, true);
        self.head = 600;
        self.show_feedback(None, false).unwrap();
        assert_eq!(self.review.draft, "Endre tittelen");
        self.post_feedback().unwrap();
        assert_eq!(self.p.feedback[0].target.first.item_id, a);
        self.check_interrupted_reply(row, a);
        let note = self.p.feedback[0].clone();
        // A reply must not follow a reused conversation ID, even when
        // the new thread points at exactly the same surviving title.
        self.show_feedback(None, true).unwrap();
        self.open_thread(note.id);
        self.review.draft = "Svar på den første".into();
        self.replace_last_edit(|p| {
            p.comment(note.target.clone(), "Et annet spørsmål").unwrap();
        });
        assert_eq!(self.p.feedback[0].id, note.id);
        assert!(self.post_feedback().is_err());
        self.dialog = None;
        self.show_feedback(None, true).unwrap();
        self.open_thread(note.id);
        assert_eq!(self.review.thread, None);
        assert_eq!(self.review.draft, "Svar på den første");
        self.dialog = None;
        self.select(a, true);
        self.show_feedback(None, false).unwrap();
        self.post_feedback().unwrap();
        assert_eq!(self.p.feedback.len(), 2);
        for _ in 0..4 {
            self.history(false).unwrap();
        }
        assert_eq!(self.p, original);
    }

    fn check_interrupted_reply(&mut self, row: Id, title: Id) {
        let before = self.p.clone();
        let note = &before.feedback[0];
        // An import finishes during a reply. The same conversation survives
        // a deleted layer or a split that moved its pin to the new half.
        for action in ["delete", "split", "undo"] {
            self.importing = true;
            self.show_feedback(None, true).unwrap();
            self.open_thread(note.id);
            self.review.draft = "Fortsett samtalen".into();
            match action {
                "delete" => self.external_layer_edit(|p| p.remove_layer(row).unwrap()),
                "split" => self.external_layer_edit(|p| {
                    p.split_item(title, 300).unwrap();
                }),
                _ => {
                    self.store
                        .as_ref()
                        .unwrap()
                        .history(self.revision, false, |_| Ok(()))
                        .unwrap();
                }
            }
            self.workers.finish_test_import(self.layer_lut());
            self.handle_workers();
            assert!(!self.importing && self.dirty);
            assert!(self.post_feedback().is_err() && self.dialog == Some(Dialog::Conflict));
            self.reload_conflict().unwrap();
            assert!(self.dialog == Some(Dialog::Feedback));
            assert_eq!(self.review.draft, "Fortsett samtalen");
            if action == "undo" {
                // The thread itself disappeared. Require a fresh target.
                assert!(self.review.thread.is_none() && self.post_feedback().is_err());
                self.dialog = None;
                self.history(true).unwrap();
                self.select(title, true);
                self.show_feedback(None, false).unwrap();
                assert_eq!(self.review.draft, "Fortsett samtalen");
                self.post_feedback().unwrap();
                assert_eq!(self.p.feedback.len(), 2);
            } else {
                assert_eq!(self.review.thread, Some(note.id), "{action}");
                self.post_feedback().unwrap();
                assert_eq!(self.p.feedback.len(), 1);
                assert_eq!(self.p.feedback[0].messages[1].text, "Fortsett samtalen");
                self.history(false).unwrap();
            }
            self.history(false).unwrap();
            assert_eq!(self.p, before);
        }
    }

    fn check_removed_layer(&mut self) {
        let original = self.p.clone();
        self.head = 400;
        for clear in [false, true] {
            self.layer_action(layers::LayerAction::Add).unwrap();
            self.save().unwrap();
            let empty = self.layer_for_insert().unwrap();
            if clear {
                self.edit_action(edit::Action::Clear);
                assert_eq!(self.selected_layer(), None);
            }
            // The three-dot menu can delete a layer without selecting it.
            self.layer_action(layers::LayerAction::Delete(empty))
                .unwrap();
            if !clear {
                assert_eq!(self.split_target(), None);
            }
            self.history(false).unwrap();
            assert!(self.p.layer(empty).is_ok());
            self.edit_action(edit::Action::Delete);
            assert_eq!(
                self.p.clips, original.clips,
                "Delete after undo, clear={clear}"
            );
            assert!(self.selected.is_none());
            self.history(false).unwrap();
            assert_eq!(self.p, original);
        }

        // A first clip arriving on an empty timeline still opens its inspector,
        // even if an empty row was added and removed before the first cut.
        for removal in ["none", "local", "external", "batch", "retained"] {
            self.edit_action(edit::Action::SelectAll);
            self.edit_action(edit::Action::Delete);
            assert!(self.p.clips.is_empty());
            self.save().unwrap();
            if removal != "none" {
                self.layer_action(layers::LayerAction::Add).unwrap();
                self.save().unwrap();
                let row = self.layer_for_insert().unwrap();
                if removal == "local" {
                    self.layer_action(layers::LayerAction::Delete(row)).unwrap();
                } else if removal == "external" {
                    self.external_layer_edit(|p| p.remove_layer(row).unwrap());
                    self.watch();
                }
            }
            let target = self.layer_for_insert();
            self.external_layer_edit(|p| {
                if removal == "batch" {
                    p.remove_layer(target.unwrap()).unwrap();
                }
                p.append(original.clips[0].media, 0, None).unwrap();
            });
            self.watch();
            if removal == "retained" {
                assert_eq!(self.layer_for_insert(), target);
                assert!(self.selected.is_none() && !self.can_split());
            } else {
                assert_eq!(
                    self.selected,
                    Some(self.p.clips[0].id),
                    "first clip, removal={removal}"
                );
                self.seek(400, true);
                assert!(self.can_split());
                self.split();
                assert_eq!(self.p.clips.len(), 2);
                self.history(false).unwrap();
            }
            let steps = match removal {
                "none" => 2,
                "local" | "external" => 4,
                _ => 3,
            };
            for _ in 0..steps {
                self.history(false).unwrap();
            }
            assert_eq!(self.p, original);
        }

        // Delete on a selected row clears its contents. Another press
        // should leave the main video alone, including after undo.
        let row = original.layers[0].id;
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
        self.edit_action(edit::Action::Delete);
        assert_eq!(self.layer_for_insert(), Some(row));
        assert_eq!(self.split_target(), None);
        self.edit_action(edit::Action::Delete);
        assert_eq!(self.p.clips, original.clips);
        self.history(false).unwrap();
        self.edit_action(edit::Action::Delete);
        assert_eq!(self.p, original);
    }

    fn check_discard_conflict(&mut self) {
        let original = self.p.clone();
        let store = self.store.clone().unwrap();
        let mut other = original.clone();
        let background = other.add_layer();
        other.rename_layer(background, "Bakgrunn").unwrap();
        other.move_layer(background, 0).unwrap();
        store.save(self.revision, other).unwrap();
        // The watcher has not run yet. Both editors allocate the same ID.
        self.layer_action(layers::LayerAction::Add).unwrap();
        assert_eq!(self.layer_for_insert(), Some(background));
        assert!(self.save().is_err() && self.dialog == Some(Dialog::Conflict));
        self.reload_conflict().unwrap();
        assert_eq!(self.layer_for_insert(), None);
        self.insert_text("Etter konflikten").unwrap();
        assert_ne!(self.selected_layer(), Some(background));
        self.history(false).unwrap();
        self.history(false).unwrap();
        assert_eq!(self.p, original);

        let row = original.layers[0].id;
        let mut other = original.clone();
        let title = other
            .add_overlay_to(row, None, Some("Ekstern".into()), 0, 500)
            .unwrap();
        self.focus_layer(row);
        self.insert_text("Lokal").unwrap();
        assert_eq!(self.selected, Some(title));
        store.save(self.revision, other.clone()).unwrap();
        assert!(self.save().is_err() && self.dialog == Some(Dialog::Conflict));
        self.reload_conflict().unwrap();
        assert!(self.selection().is_empty());
        assert!(!self.can_split());
        self.edit_action(edit::Action::Delete);
        assert_eq!(self.p, other, "Slett fjernet den andre klientens tittel");
        self.history(false).unwrap();
        assert_eq!(self.p, original);

        // Discarding an unsaved deletion must not select the other editor's
        // work, even though the local timeline went from empty to populated.
        self.edit_action(edit::Action::SelectAll);
        self.edit_action(edit::Action::Delete);
        assert!(self.p.clips.is_empty());
        store.save(self.revision, other.clone()).unwrap();
        assert!(self.save().is_err() && self.dialog == Some(Dialog::Conflict));
        self.reload_conflict().unwrap();
        assert!(self.selection().is_empty() && !self.can_split());
        self.edit_action(edit::Action::Delete);
        assert_eq!(self.p, other);
        self.history(false).unwrap();
        assert_eq!(self.p, original);
    }

    // Simulate another client saving between a click and a shortcut. Let
    // the editor's file watcher read the change on the next idle frame.
    fn external_layer_edit(&mut self, edit: impl FnOnce(&mut Project)) {
        self.save().unwrap();
        if self.inode() == self.saved_inode {
            let mut other = self.p.clone();
            edit(&mut other);
            self.store
                .as_ref()
                .unwrap()
                .save(self.revision, other)
                .unwrap();
        }
        self.watch_at = Instant::now() - Duration::from_secs(1);
    }

    fn external_layer_comment(&mut self) {
        let at = self.head;
        self.external_layer_edit(|p| {
            let target = crate::feedback::Target::capture(p, None, Some(at), None).unwrap();
            p.comment(target, "Keep this shot").unwrap();
        });
    }

    fn check_layer_overlap(&mut self) {
        let row = self.p.layers[2].id;
        let middle = self.p.overlays[3].id;
        let last = self
            .p
            .add_overlay_to(row, None, Some("Over".into()), 1300, 500)
            .unwrap();
        self.change(true);
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
        self.head = 1300;
        let split = self.split_target();
        self.head = 1500;
        let pin = self.show_feedback(Some([0.5, 0.5]), false).is_ok();
        self.dialog = None;
        self.choose(vec![middle, last], false);
        let comment = self.show_feedback(None, false).is_ok();
        self.dialog = None;
        assert_eq!(
            (split, pin, comment),
            (None, false, false),
            "ambiguous layer selection"
        );
        assert!(self.quick_reference().is_err());
        self.show_feedback(None, true).unwrap();
        assert!(self.review.list && self.review.target.is_none());
        self.dialog = None;
        self.select(middle, false);
        assert_eq!(self.split_target(), Some(middle));
        self.show_feedback(None, false).unwrap();
        assert_eq!(self.review.target.as_ref().unwrap().first.item_id, middle);
        self.dialog = None;
        self.history(false).unwrap();
        self.layer_action(layers::LayerAction::Select(row)).unwrap();
    }

    fn check_layer_drag(
        &mut self,
        phase: usize,
        x: f32,
        top: f32,
        line: f32,
        mut pointer: impl FnMut(f32, f32, Option<bool>),
    ) {
        let middle = top + line;
        let bottom = top + 2. * line;
        if phase == 0 {
            self.p.add_layer();
            let row = self.p.add_layer();
            // Start within snapping distance of the first cut.
            self.p
                .add_overlay_to(row, None, Some("A".into()), 4, 1000)
                .unwrap();
            self.change(true);
            self.save().unwrap();
            self.layer_test.as_mut().unwrap().before = Some(self.p.clone());
            return;
        }
        let case = (phase - 1) / 5;
        let step = (phase - 1) % 5;
        if step < 4 {
            if matches!(case, 0 | 1 | 4) {
                // Press on A and move over B in the same frame, then
                // release on C. Repeat with A locked, then with B
                // locked and no intermediate frame before the release.
                match step {
                    0 => pointer(14., top, None),
                    1 => {
                        pointer(14., top, Some(true));
                        pointer(14., middle, None);
                    }
                    2 if case == 4 => pointer(14., bottom, Some(false)),
                    3 if case == 4 => (),
                    _ => pointer(14., bottom, (step == 3).then_some(false)),
                }
            } else {
                match step {
                    0 | 1 => pointer(x, top, (step == 1).then_some(true)),
                    2 => pointer(x + if case == 2 { 0. } else { 5. }, middle, None),
                    _ => pointer(x, middle, Some(false)),
                }
            }
            return;
        }
        let original = self.layer_test.as_ref().unwrap().before.clone().unwrap();
        let a = original.layers[2].id;
        let mut expected = original.clone();
        match case {
            0 => expected.move_layer(a, 0).unwrap(),
            1 => expected.lock_layer(a, true).unwrap(),
            4 => {
                expected.lock_layer(original.layers[1].id, true).unwrap();
                expected.move_layer(a, 0).unwrap();
            }
            _ => {
                assert!(self.rail.snap);
                expected
                    .move_to_layer(original.overlays[1].id, original.layers[1].id)
                    .unwrap();
            }
        }
        assert_eq!(self.p.layers, expected.layers, "layer grip, case {case}");
        assert_eq!(
            self.p.overlays, expected.overlays,
            "layer timing, case {case}"
        );
        self.history(false).unwrap();
        if case == 4 {
            self.history(false).unwrap();
        }
        assert_eq!(self.p, original);
        if matches!(case, 0 | 3) {
            let lock = if case == 0 { a } else { original.layers[1].id };
            self.p.lock_layer(lock, true).unwrap();
            self.change(false);
            self.save().unwrap();
        } else if case == 4 {
            self.layer_test.as_mut().unwrap().before = None;
            self.history(false).unwrap();
        }
    }

    pub(super) fn layer_input(&mut self, ctx: &Context, input: &mut egui::RawInput) {
        use egui::{Event, Modifiers, PointerButton, pos2};
        let test = self.layer_test.as_mut().unwrap();
        let step = test.step;
        assert!(
            test.start.elapsed() < Duration::from_secs(35),
            "Layer UI timeout at {step}, setup {}, loading {}, shown {}, error {:?}",
            test.setup,
            self.loading,
            self.shown,
            self.preview_error
        );
        if step == 1 {
            if !self.shown || self.loading && matches!(test.setup, 0 | 1 | 6 | 11 | 15..=23) {
                return;
            }
            assert_eq!(self.store.as_ref().unwrap().path, test.project);
        }
        // Use only the scripted pointer events for this test window.
        input.events.retain(|event| {
            !matches!(
                event,
                Event::PointerButton { .. } | Event::PointerMoved(_) | Event::PointerGone
            )
        });
        let (w, h) = (ctx.content_rect().width(), ctx.content_rect().height());
        let height = ((h - 58.) * 0.385).clamp(248., 371.);
        let bar = h - height;
        let line = ((height - 111.) / 5.).floor().max(24.);
        let top = bar + 71. + 0.5 * line;
        let bottom = top + line;
        let title_height = ((height - 111.) / 6.).floor().max(24.);
        let title_y = bar + 71. + title_height / 2.;
        let x = timeline_x(w, 0.3);
        input.modifiers = match step {
            136..=138 | 140..=142 => Modifiers::COMMAND,
            144..=146 => Modifiers::SHIFT,
            _ => Modifiers::NONE,
        };
        let mut pointer = |x, y, pressed: Option<bool>| {
            let pos = pos2(x, y);
            input.events.push(Event::PointerMoved(pos));
            if let Some(pressed) = pressed {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: input.modifiers,
                });
            }
        };
        let key = |input: &mut egui::RawInput, key, modifiers| {
            input.modifiers = modifiers;
            for pressed in [true, false] {
                input.events.push(Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers,
                });
            }
        };
        if test.setup < 20 {
            let setup = test.setup;
            test.setup += 1;
            return self.check_viewer_drag(setup, pointer);
        }
        if test.setup == 20 {
            test.setup += 1;
            self.focus_layer(self.p.layers[0].id);
            assert!(!self.can_edit(edit::Action::Copy));
            assert!(!self.can_edit(edit::Action::Duplicate));
            return key(input, Key::A, Modifiers::COMMAND | Modifiers::SHIFT);
        }
        if test.setup == 21 {
            test.setup += 1;
            assert_eq!(self.layer_for_insert(), None, "deselect kept row focus");
            return;
        }
        if test.setup == 22 {
            test.setup += 1;
            self.check_branch_selection();
            self.check_branch_draft();
            self.check_layer_lut();
            self.check_removed_layer();
            self.check_discard_conflict();
            return self.check_layer_selection();
        }
        // Use the actual keyboard route and async camera LUT import. Try
        // both title/video orders, then a layer with two video clips.
        if (23..39).contains(&test.setup) {
            if self.importing {
                return;
            }
            let case = (test.setup - 23) / 4;
            let phase = (test.setup - 23) % 4;
            test.setup += 1;
            if phase == 0 {
                test.before = Some(self.p.clone());
                let row = self.p.add_layer();
                self.add_grade_pair(row, case == 1, case == 2);
                // A title, overlap, gap or lock must not redirect a shortcut.
                self.seek([300, 700, 1700, 1200][case], true);
                self.layer_action(layers::LayerAction::Select(row)).unwrap();
                if case == 3 {
                    self.layer_action(layers::LayerAction::Lock(row, true))
                        .unwrap();
                }
                self.tab = Tab::Picture;
                let shortcut = [Key::Num1, Key::Num2, Key::Num3, Key::Num4][case];
                return key(input, shortcut, Modifiers::SHIFT);
            }
            if phase == 1 {
                assert!(self.tab == Tab::Picture && self.extra.len() == 1);
                assert_eq!(self.selected_layer(), Some(self.p.layers[1].id));
                if case == 3 {
                    self.history(false).unwrap();
                }
                self.seek(1200, true);
                return key(input, Key::Num1, Modifiers::NONE);
            }
            let video = self.p.overlays.iter().find(|o| o.at_ms == 600).unwrap().id;
            assert_eq!(self.selected, Some(video), "color shortcut, case={case}");
            assert!(self.tab == Tab::Grade && self.extra.len() == 1);
            if phase == 2 {
                self.import(vec![self.layer_lut().path], true).unwrap();
                return;
            }
            let original = test.before.take().unwrap();
            assert_eq!(self.p.clips, original.clips);
            let lut = self
                .p
                .media
                .iter()
                .find(|m| m.kind == Kind::Lut)
                .unwrap()
                .id;
            assert_eq!(self.p.grade(video).unwrap().lut, Some(lut));
            assert!(
                self.p
                    .overlays
                    .iter()
                    .filter(|o| o.id != video)
                    .all(|o| o.grade.is_none_or(|g| g.lut.is_none()))
            );
            self.history(false).unwrap();
            self.history(false).unwrap();
            assert_eq!(self.p, original);
            return;
        }
        if (39..45).contains(&test.setup) {
            if self.importing {
                return;
            }
            let phase = test.setup - 39;
            test.setup += 1;
            if phase.is_multiple_of(2) {
                test.before = Some(self.p.clone());
                return self.start_lut_before_undo(phase / 2);
            }
            let original = test.before.take().unwrap();
            let lut = self
                .p
                .media
                .iter()
                .find(|m| m.kind == Kind::Lut)
                .unwrap()
                .id;
            assert!(
                self.p.clips.iter().all(|c| c.grade.lut.is_none()),
                "late LUT on main"
            );
            if phase != 1 {
                let target = self.p.overlays[1].grade.unwrap();
                assert_eq!(target.lut, (phase == 3).then_some(lut));
                self.history(false).unwrap();
            }
            self.history(false).unwrap();
            assert_eq!(self.p, original);
            return;
        }
        if (45..52).contains(&test.setup) {
            // A small wobble inside the second line of the top layer must
            // not move B to the hidden row as B slides past A.
            let phase = test.setup - 45;
            test.setup += 1;
            let y = title_y + title_height;
            let end = timeline_x(w, 0.77);
            match phase {
                0 => {
                    test.before = Some(self.p.clone());
                    self.p.hide_layer(self.p.layers[0].id, true).unwrap();
                    let row = self.p.add_layer();
                    for (title, at) in [("A", 0), ("B", 500)] {
                        self.p
                            .add_overlay_to(row, None, Some(title.into()), at, 1000)
                            .unwrap();
                    }
                    self.change(true);
                    self.save().unwrap();
                }
                1 | 2 => pointer(timeline_x(w, 0.5), y, (phase == 2).then_some(true)),
                3 => pointer(end, y + 6., None),
                4 => pointer(timeline_x(w, 0.755), y, None),
                5 => {
                    pointer(end, y, Some(false));
                    // The pointer can already be over the other layer when
                    // the OS delivers this release and move in one frame.
                    pointer(x, y + title_height, None);
                }
                _ => {
                    let original = test.before.take().unwrap();
                    let b = self
                        .p
                        .overlays
                        .iter()
                        .find(|o| o.text.as_deref() == Some("B"))
                        .unwrap();
                    assert_eq!(b.layer_id, self.p.layers[1].id, "B changed layer");
                    assert!((b.at_ms - 1040).abs() <= 2, "B at {}", b.at_ms);
                    self.history(false).unwrap();
                    assert_eq!(self.p.overlays[2].at_ms, 500);
                    self.history(false).unwrap();
                    assert_eq!(self.p, original);
                }
            }
            return;
        }
        if (52..60).contains(&test.setup) {
            // Start on line 7, inside the bottom scroll zone. Moving up
            // slightly, then horizontally along this line, must not scroll
            // down into the hidden row below.
            let phase = test.setup - 52;
            test.setup += 1;
            let y = h - 21.;
            if (3..=6).contains(&phase) {
                // Match four frames at 60 Hz on either platform.
                input.time = None;
                input.predicted_dt = 1. / 60.;
            }
            match phase {
                0 => {
                    test.before = Some(self.p.clone());
                    self.prefs.panes[2] = 248.;
                    for _ in 0..13 {
                        self.p.add_layer();
                    }
                    self.p.hide_layer(self.p.layers[6].id, true).unwrap();
                    self.p
                        .add_overlay_to(self.p.layers[7].id, None, Some("B".into()), 500, 1000)
                        .unwrap();
                    self.change(true);
                    self.save().unwrap();
                }
                1 | 2 => pointer(timeline_x(w, 0.4), y, (phase == 2).then_some(true)),
                3 => pointer(timeline_x(w, 0.51), y - 6., None),
                4..=6 => pointer(
                    timeline_x(w, 0.42 + phase as f32 * 0.03),
                    y,
                    (phase == 6).then_some(false),
                ),
                _ => {
                    let original = test.before.take().unwrap();
                    self.prefs.panes[2] = 0.;
                    let b = &self.p.overlays[1];
                    assert!((b.at_ms - 900).abs() <= 2, "B at {}", b.at_ms);
                    assert_eq!(b.layer_id, self.p.layers[7].id, "edge drag changed layer");
                    assert!(test.at_top, "horizontal drag scrolled the timeline");
                    self.history(false).unwrap();
                    self.history(false).unwrap();
                    assert_eq!(self.p, original);
                }
            }
            return;
        }
        if (60..72).contains(&test.setup) {
            // Release on the exact edge target shown on the previous frame,
            // before an automatic scroll could expose another row.
            let phase = test.setup - 60;
            if phase == 9 && !test.at_bottom {
                pointer(x, h - 16., None);
                return;
            }
            if matches!(phase, 4 | 10) {
                let index = if phase == 4 { 7 } else { 2 };
                assert_eq!(
                    test.highlighted,
                    Some(self.p.layers[index].id),
                    "highlight before release {phase}"
                );
            }
            test.setup += 1;
            match phase {
                0 => {
                    test.before = Some(self.p.clone());
                    self.prefs.panes[2] = 248.;
                    for _ in 0..13 {
                        self.p.add_layer();
                    }
                    self.p.hide_layer(self.p.layers[6].id, true).unwrap();
                    self.p
                        .add_overlay_to(self.p.layers[13].id, None, Some("A".into()), 500, 1000)
                        .unwrap();
                    self.change(true);
                    self.save().unwrap();
                }
                1 | 2 | 6 | 7 => pointer(x, h - 165., matches!(phase, 2 | 7).then_some(true)),
                3 | 4 => {
                    input.time = None;
                    input.predicted_dt = 1. / 60.;
                    pointer(x, h - 16., (phase == 4).then_some(false));
                }
                8 => pointer(x, h - 16., None),
                9 | 10 => {
                    input.time = None;
                    input.predicted_dt = 1. / 30.;
                    pointer(x, h - 175., (phase == 10).then_some(false));
                }
                _ => {
                    // Down at 161 of 163 visible points hits line 7. Up
                    // at scroll offset 271 plus 2 points hits line 12.
                    let index = if phase == 5 { 7 } else { 2 };
                    let target = self.p.layers[index].id;
                    let a = &self.p.overlays[1];
                    assert_eq!(a.layer_id, target, "wrong edge target in phase {phase}");
                    assert_eq!(a.at_ms, 500);
                    let original = (phase == 11).then(|| test.before.take().unwrap());
                    self.history(false).unwrap();
                    if let Some(original) = original {
                        self.prefs.panes[2] = 0.;
                        self.history(false).unwrap();
                        assert_eq!(self.p, original);
                    }
                }
            }
            return;
        }
        if (72..98).contains(&test.setup) {
            let phase = test.setup - 72;
            test.setup += 1;
            return self.check_layer_drag(phase, x, title_y, title_height, pointer);
        }
        match step {
            1..=3 => pointer(
                timeline::LABEL - 47.,
                bar + 22.,
                (step > 1).then_some(step == 2),
            ),
            4 => {
                assert_eq!(self.p.layers.len(), 2);
                assert_eq!(self.p.overlays.len(), 1);
                pointer(40., 221., None);
            }
            5 => {
                pointer(40., 221., Some(true));
                pointer(202., 221., None);
            }
            6 => pointer(75., 260., None),
            7 | 8 => {
                pointer(
                    timeline_x(w, if step == 7 { 0.12 } else { 0.1 }),
                    top,
                    (step == 8).then_some(false),
                );
                if step == 8 {
                    pointer(x, bottom, None);
                }
            }
            9 => {
                assert_eq!(self.p.overlays.len(), 2, "{:?}", self.message);
                assert_eq!(
                    self.p.overlays[1].media,
                    Some(self.p.clips[0].media),
                    "library drag source"
                );
                assert_eq!(self.p.overlays[1].layer_id, self.p.layers[1].id);
                assert!((self.p.overlays[1].at_ms - 200).abs() <= 2);
                test.before = Some(self.p.clone());
                pointer(14., top, None);
            }
            10 => pointer(14., top, Some(true)),
            11 | 12 => {
                pointer(14., bottom, (step == 12).then_some(false));
                if step == 12 {
                    pointer(14., top, None);
                }
            }
            13 => {
                let original = test.before.as_ref().unwrap();
                assert_eq!(self.p.overlays[0], original.overlays[1]);
                assert_eq!(self.p.overlays[1], original.overlays[0]);
                pointer(timeline::LABEL - 42., bottom, None);
            }
            14 | 15 | 23 | 24 => pointer(
                timeline::LABEL - 42.,
                bottom,
                Some(step == 14 || step == 23),
            ),
            16 => {
                assert!(self.p.layers[0].locked);
                test.before = Some(self.p.clone());
                pointer(x, bottom, None);
            }
            17 => pointer(x, bottom, Some(true)),
            18 | 19 => pointer(x + 60., top, (step == 19).then_some(false)),
            20 => key(input, Key::Delete, Modifiers::NONE),
            21 => assert_eq!(Some(&self.p), test.before.as_ref()),
            22 => pointer(timeline::LABEL - 42., bottom, None),
            25..=29 => {
                assert!(!self.p.layers[0].locked);
                if step == 28 {
                    assert!(self.p.layers[0].hidden);
                }
                if step == 29 {
                    test.phase = Instant::now();
                }
                pointer(
                    timeline::LABEL - 68.,
                    bottom,
                    (step > 25).then_some(step.is_multiple_of(2)),
                );
            }
            // Don't count clicks on the eye as part of the double-click.
            30 if test.phase.elapsed() < Duration::from_millis(650) => return,
            30..=34 => {
                assert!(!self.p.layers[0].hidden);
                pointer(44., bottom, (step > 30).then_some(!step.is_multiple_of(2)));
            }
            35 if !ctx.wants_keyboard_input() => {
                assert!(matches!(self.dialog, Some(Dialog::RenameLayer(_))));
                return;
            }
            35 => input.events.push(Event::Text("Blå sjø".into())),
            36 => key(input, Key::Enter, Modifiers::NONE),
            37 => {
                assert_eq!(self.p.layers[0].name, "Blå sjø");
                test.before = Some(self.p.clone());
                pointer(timeline::LABEL - 16., bottom, None);
                // The menu can be used while a gap on this row has focus.
                test.step += 1;
                self.focus_layer(self.p.layers[0].id);
                return;
            }
            38 | 39 => pointer(timeline::LABEL - 16., bottom, Some(step == 38)),
            40 | 44 => test.phase = Instant::now(),
            41..=43 | 45..=47 => {
                let name = if step <= 43 {
                    "delete-layer"
                } else {
                    "confirm-layer"
                };
                let Some(r) = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(name))) else {
                    return;
                };
                if test.phase.elapsed() < Duration::from_millis(260) {
                    return;
                }
                pointer(
                    r.center().x,
                    r.center().y,
                    (step != 41 && step != 45).then_some(step == 42 || step == 46),
                );
            }
            48 => {
                assert_eq!(self.p.layers.len(), 1);
                assert_eq!(self.p.overlays.len(), 1);
                assert_eq!(self.rail.layer_focus, None, "removed layer kept focus");
                test.step += 1;
                assert_eq!(self.split_target(), None, "no target after layer removal");
                return key(input, Key::Z, Modifiers::COMMAND);
            }
            49 => {
                assert_eq!(Some(&self.p), test.before.as_ref());
                test.step += 1;
                self.edit_action(edit::Action::Delete);
                assert!(
                    !self.dirty,
                    "Delete after undo should not touch the main clip"
                );
                return pointer(14., bottom, None);
            }
            50 => pointer(14., bottom, Some(true)),
            51 | 52 => pointer(14., top, (step == 52).then_some(false)),
            53 => {
                assert_eq!(self.p.layers[1].name, "Blå sjø");
                key(input, Key::Z, Modifiers::COMMAND);
            }
            54 | 55 | 56 | 62 | 63 | 64 => {
                pointer(
                    timeline::LABEL - 42.,
                    bottom,
                    match step {
                        54 | 62 => None,
                        _ => Some(step == 55 || step == 63),
                    },
                );
            }
            57 | 65 => {
                assert_eq!(self.p.layers[0].locked, step == 57);
                pointer(x, top, None);
            }
            58 => pointer(x, top, Some(true)),
            66 => {
                // The first move can arrive together with the press.
                pointer(x, top, Some(true));
                pointer(x, bottom, None);
            }
            59 | 60 => pointer(x + 60., bottom, (step == 60).then_some(false)),
            61 => {
                // The rejected drop must roll back the horizontal drag too.
                let original = test.before.as_ref().unwrap();
                assert_eq!(self.p.overlays, original.overlays);
            }
            67 | 68 => {
                assert_eq!(self.selected, Some(self.p.overlays[1].id), "drag source");
                pointer(x, bottom, (step == 68).then_some(false));
            }
            69 => {
                assert_eq!(self.p.overlays[1].layer_id, self.p.layers[0].id);
                assert_eq!(self.p.overlays[1].at_ms, 0);
                test.step += 1;
                self.choose(self.p.overlays.iter().map(|o| o.id).collect(), false);
                self.head = 600;
                assert!(!self.can_split(), "Two selected items overlap the playhead");
                key(input, Key::Z, Modifiers::COMMAND);
                return;
            }
            70..=72 => pointer(
                timeline::LABEL - 47.,
                bar + 22.,
                (step > 70).then_some(step == 71),
            ),
            // Place the playhead *inside* the new row. Shortcuts should
            // stay on this row, including after a scrub and an undo.
            73..=75 | 80..=82 => pointer(
                if step == 81 { x - 36. } else { x },
                title_y,
                (!matches!(step, 73 | 80)).then_some(matches!(step, 74 | 81)),
            ),
            76 | 126 if self.p.feedback.is_empty() => return self.external_layer_comment(),
            83 if self.p.feedback.len() == 1 => return self.external_layer_comment(),
            76 => key(input, Key::B, Modifiers::NONE),
            77 => {
                assert_eq!(
                    self.p.clips,
                    test.before.as_ref().unwrap().clips,
                    "empty row split main track"
                );
                key(input, Key::Delete, Modifiers::NONE);
            }
            78 => {
                assert_eq!(
                    self.p.clips,
                    test.before.as_ref().unwrap().clips,
                    "empty row deleted main track"
                );
                assert_eq!(self.rail.layer_focus, Some(self.p.layers[2].id));
                key(input, Key::T, Modifiers::COMMAND);
            }
            79 => {
                assert_eq!(self.p.layers.len(), 3);
                let title = &self.p.overlays[2];
                assert_eq!(title.layer_id, self.p.layers[2].id);
                assert!(title.text.is_some() && (title.at_ms - 600).abs() <= 2);
                test.step += 1;
                self.edit_action(edit::Action::Copy);
                key(input, Key::Z, Modifiers::COMMAND);
                return;
            }
            83 => input
                .events
                .push(Event::Paste(self.clipboard.marker.clone())),
            84 => {
                assert_eq!(self.p.layers.len(), 3, "paste created a stray layer");
                let title = &self.p.overlays[2];
                assert_eq!(title.layer_id, self.p.layers[2].id);
                assert!(title.text.is_some() && (title.at_ms - 600).abs() <= 2);
                key(input, Key::Z, Modifiers::COMMAND);
            }
            85 if !self.p.feedback.is_empty() => {
                key(input, Key::Z, Modifiers::COMMAND);
                return;
            }
            85 => key(input, Key::Z, Modifiers::COMMAND),
            86 => {
                assert_eq!(Some(&self.p), test.before.as_ref());
                key(input, Key::A, Modifiers::COMMAND);
            }
            87 => key(input, Key::Delete, Modifiers::NONE),
            // The first video dropped anywhere still starts the main track.
            88 => {
                assert!(self.p.clips.is_empty() && self.p.overlays.is_empty());
                pointer(40., 221., None);
            }
            89 => pointer(40., 221., Some(true)),
            90 => pointer(75., 260., None),
            91 | 92 => pointer(x, top, (step == 92).then_some(false)),
            93 => {
                assert_eq!(self.p.clips.len(), 1, "{:?}", self.message);
                assert!(self.p.overlays.is_empty());
                test.step += 1;
                self.history(false).unwrap();
                assert!(self.p.clips.is_empty());
                self.history(true).unwrap();
                assert_eq!(
                    self.selected,
                    Some(self.p.clips[0].id),
                    "first clip after redo"
                );
                self.seek(400, true);
                assert!(self.can_split());
                self.split();
                assert_eq!(self.p.clips.len(), 2);
                self.history(false).unwrap();
                return key(input, Key::Z, Modifiers::COMMAND);
            }
            94 => key(input, Key::Z, Modifiers::COMMAND),
            95 => {
                assert_eq!(Some(&self.p), test.before.as_ref());
                // Put twelve empty rows between the two items. The source
                // and destination no longer fit in the viewport together.
                let logo = self.p.overlays[1].layer_id;
                for _ in 0..12 {
                    self.p.add_layer();
                }
                self.p.move_layer(logo, self.p.layers.len() - 1).unwrap();
                test.step += 1;
                self.change(false);
                return;
            }
            96 | 97 => pointer(x, bar + 83., (step == 97).then_some(true)),
            98 => {
                assert_eq!(self.selected, Some(self.p.overlays[1].id));
                pointer(x, h - 16., None);
            }
            99 if !test.at_bottom => {
                pointer(x, h - 16., None);
                return;
            }
            // At the lower scroll limit the back layer sits immediately
            // above the three fixed tracks and horizontal scrollbar.
            99 | 100 => pointer(x, h - 124., (step == 100).then_some(false)),
            101 => {
                assert_eq!(self.p.overlays[1].layer_id, self.p.layers[0].id);
                assert_eq!(self.p.overlays[1].at_ms, 0);
                key(input, Key::Z, Modifiers::COMMAND);
            }
            102 => {
                assert_eq!(self.p.layers.len(), 14);
                assert_eq!(self.p.overlays, test.before.as_ref().unwrap().overlays);
                pointer(x, h - 124., None);
            }
            103 => pointer(x, h - 124., Some(true)),
            104 => {
                assert_eq!(self.selected, Some(self.p.overlays[0].id));
                pointer(x, bar + 73., None);
            }
            105 if !test.at_top => {
                pointer(x, bar + 73., None);
                return;
            }
            // After scrolling up, the starting screen position is another row.
            105 | 106 => pointer(x, h - 124., (step == 106).then_some(false)),
            107 => {
                let video = &test.before.as_ref().unwrap().overlays[0];
                assert_ne!(self.p.overlays[0].layer_id, video.layer_id);
                assert_eq!(self.p.overlays[0].at_ms, video.at_ms);
                key(input, Key::Z, Modifiers::COMMAND);
            }
            108 => {
                assert_eq!(self.p.overlays, test.before.as_ref().unwrap().overlays);
                key(input, Key::Z, Modifiers::COMMAND);
            }
            109 if self.loading => return,
            109 if self.shown => {
                // Force a preparation error on both platforms. Before the
                // worker can reply, try to play the old, now hidden video.
                assert!(self.player.has_scene());
                let video = self.p.overlays[0].layer_id;
                self.p.hide_layer(video, true).unwrap();
                let quality = self.quality;
                self.quality = 1;
                self.refresh();
                self.quality = quality;
                self.toggle();
                assert!(
                    self.loading && !self.shown && !self.player.has_scene(),
                    "stale scene after hiding video"
                );
                return;
            }
            109 => {
                assert!(self.preview_error.is_some() && !self.playing && !self.player.has_scene());
                let video = self.p.overlays[0].layer_id;
                self.p.hide_layer(video, false).unwrap();
                assert_eq!(Some(&self.p), test.before.as_ref());
                let row = self.p.add_layer();
                for (at, title) in [(0, "Før"), (1000, "Etter")] {
                    self.p
                        .add_overlay_to(row, None, Some(title.into()), at, 1000)
                        .unwrap();
                }
                self.p.hide_layer(row, true).unwrap();
                self.category = Category::Text;
                self.head = 1500;
                test.step += 1;
                self.toggle();
                assert!(!self.playing, "playback restarted after preparation failed");
                self.change(true);
                return;
            }
            // The library's copy button should keep a hidden title hidden.
            110..=112 | 175..=177 => {
                if step == 175 {
                    assert_eq!(self.rail.layer_focus, Some(self.p.layers[3].id));
                }
                let id = egui::Id::new(("copy-title", self.p.overlays[2].id));
                let Some(r) = ctx.data(|d| d.get_temp::<Rect>(id)) else {
                    return;
                };
                pointer(
                    r.center().x,
                    r.center().y,
                    (!matches!(step, 110 | 175)).then_some(matches!(step, 111 | 176)),
                );
            }
            113 | 178 | 188 => {
                test.phase = Instant::now();
                let copy = &self.p.overlays[4];
                assert_eq!(copy.text, self.p.overlays[2].text);
                assert_eq!(copy.at_ms, 1500);
                assert!(self.p.layer(copy.layer_id).unwrap().hidden);
                key(input, Key::Z, Modifiers::COMMAND);
            }
            // Dragging to a visible row explicitly chooses its visibility.
            114 | 115 => pointer(40., 221., (step == 115).then_some(true)),
            116 => pointer(75., 260., None),
            117 | 118 => pointer(x, title_y + title_height, (step == 118).then_some(false)),
            119 => {
                let copy = &self.p.overlays[2];
                assert!(copy.text.is_some());
                assert_eq!(copy.layer_id, self.p.layers[1].id);
                assert!(!self.p.layers[1].hidden);
                key(input, Key::Z, Modifiers::COMMAND);
            }
            120 if test.phase.elapsed() < Duration::from_millis(700) => return,
            120..=122 => {
                pointer(
                    timeline::LABEL - 68.,
                    title_y,
                    (step > 120).then_some(step == 121),
                );
            }
            // Click the label immediately after its eye. They are separate controls.
            128 if test.phase.elapsed() < Duration::from_millis(550) => return,
            123..=125 | 128..=130 => pointer(
                44.,
                title_y,
                (!matches!(step, 123 | 128)).then_some(matches!(step, 124 | 129)),
            ),
            126 => {
                assert!(!self.p.layers[2].hidden);
                assert!(self.dialog.is_none(), "eye then label opened rename");
                assert_eq!(
                    self.extra.len(),
                    1,
                    "comment lost the second selected title"
                );
                test.phase = Instant::now();
                test.step += 1;
                self.check_layer_overlap();
                self.head = 1000;
                assert!(!self.can_split(), "The titles already meet here");
                // A pin at the cut belongs to the incoming title. It is
                // also the target halfway through, even with the row selected.
                for at in [1000, 1500] {
                    self.head = at;
                    self.show_feedback(Some([0.5, 0.5]), false).unwrap();
                    assert_eq!(
                        self.review.target.as_ref().unwrap().first.item_id,
                        self.p.overlays[3].id,
                        "pin on selected layer at {at} ms"
                    );
                    self.dialog = None;
                }
                assert_eq!(self.split_target(), Some(self.p.overlays[3].id));
                key(input, Key::B, Modifiers::NONE);
                return;
            }
            127 => {
                assert_eq!(self.p.clips, test.before.as_ref().unwrap().clips);
                assert_eq!(self.p.overlays.len(), 5);
                assert_eq!(self.p.overlays[4].at_ms, 1500);
                assert_eq!(self.p.overlays[4].duration_ms, 500);
                key(input, Key::Z, Modifiers::COMMAND);
            }
            131 if self.p.overlays.len() == 4 => {
                let first = self.p.overlays[2].id;
                assert_eq!(self.selected, Some(first));
                assert!(self.extra.contains(&self.p.overlays[3].id));
                return self.external_layer_edit(|p| p.remove_items(&[first]).unwrap());
            }
            131 => {
                let remaining = self.p.overlays[2].id;
                assert_eq!(self.selected, Some(remaining), "lost the surviving title");
                assert!(self.extra.is_empty());
                pointer(timeline::LABEL - 42., title_y, None);
                test.step += 1;
                assert_eq!(self.split_target(), Some(remaining));
                let clips = self.p.clips.clone();
                self.edit_action(edit::Action::Delete);
                assert_eq!(self.p.clips, clips);
                assert_eq!(self.p.overlays.len(), 2);
                // Undo Delete, the external deletion and the comment.
                for _ in 0..3 {
                    self.history(false).unwrap();
                }
                self.layer_action(layers::LayerAction::Select(self.p.layers[2].id))
                    .unwrap();
                return;
            }
            132 | 133 => pointer(timeline::LABEL - 42., title_y, Some(step == 132)),
            134 => {
                assert!(self.p.layers[2].locked);
                assert_eq!(self.extra.len(), 1);
                test.step += 1;
                assert!(!self.can_split());
                key(input, Key::B, Modifiers::NONE);
                return;
            }
            // Select across the lock in both directions, then extend a
            // range between the two locked titles.
            135 | 139 | 143 => {
                let logo = self.p.overlays[1].id;
                let title = self.p.overlays[2].id;
                test.step += 1;
                if step != 135 {
                    assert!(self.is_selected(logo) && self.is_selected(title));
                    assert!(!self.can_edit(edit::Action::Delete));
                    assert!(!self.can_edit(edit::Action::Cut));
                    let before = self.p.clone();
                    self.edit_action(edit::Action::Copy);
                    self.head = 0;
                    self.edit_action(edit::Action::Paste);
                    assert_eq!(self.p.overlays.len(), 6);
                    assert_eq!(self.p.overlays[4].media, before.overlays[1].media);
                    assert_eq!(self.p.overlays[5].text, before.overlays[2].text);
                    self.history(false).unwrap();
                    assert_eq!(self.p, before);
                }
                self.select(if step == 135 { logo } else { title }, false);
                return;
            }
            136..=138 | 140..=142 | 144..=146 => {
                let offset = (step - 136) % 4;
                let y = if (140..=142).contains(&step) {
                    title_y + title_height
                } else {
                    title_y
                };
                let x = timeline_x(w, if step >= 144 { 0.75 } else { 0.25 });
                pointer(x, y, (offset > 0).then_some(offset == 1));
            }
            147 => {
                assert_eq!(self.selected, Some(self.p.overlays[2].id));
                assert!(self.extra.contains(&self.p.overlays[3].id));
                assert_eq!(self.p.clips, test.before.as_ref().unwrap().clips);
                assert_eq!(self.p.overlays.len(), 4);
                // Starting from the main video, click the locked name.
                // Neither split nor delete may hit the old selection.
                test.step += 1;
                self.edit_action(edit::Action::SelectAll);
                assert_eq!(self.selection().len(), 3);
                assert!(!self.is_selected(self.p.overlays[2].id));
                assert!(!self.is_selected(self.p.overlays[3].id));
                self.select(self.p.clips[0].id, false);
                self.head = 1500;
                return;
            }
            148..=150 | 165..=167 | 179..=181 => {
                if matches!(step, 165 | 179) && test.phase.elapsed() < Duration::from_millis(550) {
                    return;
                }
                pointer(
                    44.,
                    title_y,
                    (!matches!(step, 148 | 165 | 179)).then_some(matches!(step, 149 | 166 | 180)),
                );
            }
            151 | 168 => key(input, Key::B, Modifiers::NONE),
            152 => {
                assert_eq!(
                    self.p.clips,
                    test.before.as_ref().unwrap().clips,
                    "split after locked row click"
                );
                assert_eq!(self.extra.len(), 1);
                key(input, Key::Delete, Modifiers::NONE);
            }
            153 => {
                assert_eq!(self.p.clips, test.before.as_ref().unwrap().clips);
                assert_eq!(self.p.overlays.len(), 4);
                key(input, Key::Z, Modifiers::COMMAND);
            }
            154..=156 | 172..=174 => pointer(
                timeline::LABEL - 47.,
                bar + 22.,
                (!matches!(step, 154 | 172)).then_some(matches!(step, 155 | 173)),
            ),
            // A title card seeks on click. A double-click should still
            // use the previous playhead and the selected empty layer.
            157 if self.p.layers[0].name != "Bakgrunn" => {
                let removed = self.p.layers[3].id;
                assert_eq!(self.rail.layer_focus, Some(removed));
                return self.external_layer_edit(|p| {
                    p.remove_layer(removed).unwrap();
                    let replacement = p.add_layer();
                    p.rename_layer(replacement, "Bakgrunn").unwrap();
                    p.move_layer(replacement, 0).unwrap();
                });
            }
            157 | 182 => {
                if step == 157 {
                    assert_eq!(self.rail.layer_focus, None, "replacement inherited focus");
                    test.step += 1;
                    test.phase = Instant::now();
                    self.history(false).unwrap();
                    self.focus_layer(self.p.layers[3].id);
                    self.head = 1500;
                    return;
                }
                assert_eq!(self.rail.layer_focus, Some(self.p.layers[3].id));
                assert_eq!(self.p.layers[2].hidden, step == 182);
                self.head = 1500;
                test.phase = Instant::now();
            }
            158..=162 | 183..=187 => {
                // Try both a deliberate pause and a fast switch between widgets.
                if step == 158 && test.phase.elapsed() < Duration::from_millis(700) {
                    return;
                }
                let offset = if step < 183 { step - 158 } else { step - 183 };
                if offset == 3 {
                    assert_eq!(self.selected, Some(self.p.overlays[2].id));
                    assert_eq!(self.head, 0);
                }
                pointer(60., 222., (offset > 0).then_some(offset % 2 == 1));
            }
            163 => {
                assert_eq!(self.p.overlays.len(), 5, "title double-click");
                let copy = &self.p.overlays[4];
                assert_eq!(copy.text, self.p.overlays[2].text);
                assert_eq!(copy.at_ms, 1500);
                assert_eq!(self.p.layers.len(), 4, "extra row after double-click");
                assert_eq!(copy.layer_id, self.p.layers[3].id);
                key(input, Key::Z, Modifiers::COMMAND);
            }
            164 => {
                test.phase = Instant::now();
                test.step += 1;
                let id = self.p.layers[3].id;
                self.layer_action(layers::LayerAction::Hide(id, true))
                    .unwrap();
                self.select(self.p.clips[0].id, false);
                self.head = 1500;
                return;
            }
            169 => {
                assert_eq!(
                    self.p.clips,
                    test.before.as_ref().unwrap().clips,
                    "split after hidden empty row click"
                );
                assert_eq!(self.rail.layer_focus, Some(self.p.layers[3].id));
                key(input, Key::Z, Modifiers::COMMAND);
            }
            170 | 171 | 189 | 190 => key(input, Key::Z, Modifiers::COMMAND),
            191 => {
                assert_eq!(Some(&self.p), test.before.as_ref());
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(1050., 680.)));
            }
            192 if (w - 1050.).abs() > 2. || (h - 680.).abs() > 2. => return,
            // Reusing a layer ID in another project must start a new text
            // undo session, while edits within this session remain undoable.
            192 | 195 => {
                let name = if step == 192 { "Fjell" } else { "Hav" };
                let store =
                    Store::new(&test.project.with_file_name(format!("{name}.fjord"))).unwrap();
                let mut p = test.before.clone().unwrap();
                test.step += 1;
                p.name = name.into();
                let row = p.layers[0].id;
                p.rename_layer(row, name).unwrap();
                let snap = store.create(p).unwrap();
                self.use_project(store, snap);
                return self.layer_action(layers::LayerAction::Rename(row)).unwrap();
            }
            193 | 196 | 202 | 209 if !ctx.wants_keyboard_input() => return,
            194 | 200 => key(input, Key::Escape, Modifiers::NONE),
            197 | 203 | 210 => key(input, Key::Z, Modifiers::COMMAND),
            198 => {
                assert_eq!(self.rail.layer_name.as_deref(), Some("Hav"));
                input.events.push(Event::Text(" og fjord".into()));
            }
            199 => {
                assert_eq!(self.rail.layer_name.as_deref(), Some("Hav og fjord"));
                key(input, Key::Z, Modifiers::COMMAND);
            }
            201 | 208 => {
                if step == 201 {
                    assert_eq!(self.rail.layer_name.as_deref(), Some("Hav"));
                }
                // Detach a draft in each project by undoing its title.
                let name = if step == 201 { "Fjell" } else { "Hav" };
                let path = test.project.with_file_name(format!("{name}.fjord"));
                test.step += 1;
                self.open(&path).unwrap();
                let id = self.p.add_overlay(None, Some("Tittel".into()), 0, 900);
                self.change(true);
                self.select(id, true);
                self.show_feedback(None, false).unwrap();
                self.review.draft = format!("{name}\n").repeat(80);
                self.history(false).unwrap();
                assert!(self.review.target.is_none());
                return;
            }
            204..=206 | 211..=213 => {
                // At the smallest window size both buttons must stay on
                // screen, even when the note is taller than the window.
                assert_eq!(self.review.draft, format!("{}\n", self.p.name).repeat(80));
                let modal = ctx.memory(|m| m.area_rect(egui::Id::new("modal"))).unwrap();
                assert!(
                    ctx.content_rect().contains_rect(modal),
                    "Draft modal {modal:?} in {w} x {h}"
                );
                let discard = step >= 211;
                let y = modal.bottom()
                    - 43.
                    - if discard {
                        0.
                    } else {
                        36. + ctx.style().spacing.item_spacing.y
                    };
                let offset = step - if discard { 211 } else { 204 };
                pointer(modal.center().x, y, (offset > 0).then_some(offset == 1));
            }
            207 => {
                assert!(self.dialog.is_none(), "Back to timeline");
                test.step += 1;
                self.select(self.p.clips[0].id, true);
                self.show_feedback(None, false).unwrap();
                assert_eq!(self.review.draft, "Fjell\n".repeat(80));
                self.dialog = None;
                return;
            }
            214 => {
                assert!(
                    self.review.list && self.review.draft.is_empty(),
                    "Discard draft"
                );
                // The same viewer drag should pan the main video only after
                // selecting it, even when the selected layer cannot move.
                test.step += 1;
                self.dialog = None;
                self.p.clips[0].zoom = 2.;
                self.p.lock_layer(self.p.layers[0].id, true).unwrap();
                self.p.hide_layer(self.p.layers[1].id, true).unwrap();
                self.change(true);
                self.save().unwrap();
                self.seek(500, true);
                self.select(self.p.overlays[0].id, false);
                return;
            }
            215 if self.loading || !self.shown => return,
            215..=218 | 220..=223 | 225..=228 => {
                drag_right(self.preview_rect.center(), step % 5, pointer);
            }
            219 | 224 => {
                assert_eq!(self.saved_project.as_ref(), Some(&self.p));
                let id = if step == 219 {
                    self.p.overlays[1].id
                } else {
                    self.p.clips[0].id
                };
                test.step += 1;
                self.select(id, false);
                return;
            }
            229 => {
                assert!(self.p.clips[0].pan_x < 0., "main clip did not pan");
                assert_eq!(
                    self.p.overlays,
                    self.saved_project.as_ref().unwrap().overlays
                );
                let original = test.project.clone();
                test.step += 1;
                self.open(&original).unwrap();
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            _ => {}
        }
        test.step += 1;
    }
}
