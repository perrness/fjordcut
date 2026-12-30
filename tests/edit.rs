use anyhow::Result;
use fjordcut::{color::Look, library::*, model::*};

fn media(name: &str, kind: Kind, duration_ms: Ms) -> Media {
    Media {
        path: std::env::temp_dir().join(name),
        kind,
        duration_ms,
        id: 0,
        width: 3840,
        height: 2160,
        fps: 30.,
        has_audio: matches!(kind, Kind::Audio | Kind::Video),
        music: false,
        freetouse: None,
        prepared: false,
        sample: None,
    }
}

#[test]
fn moving_and_removing_a_whole_layer_keeps_cuts_and_undo_intact() -> Result<()> {
    use fjordcut::{feedback::Target, store::Store};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Øya med lag.fjord");
    let mut p = Project::new("Øya");
    let video = p.import(media("Blå båt.mov", Kind::Video, 5000));
    let image = p.import(media("Reise.png", Kind::Image, 0));
    p.append(video, 0, None)?;
    let bottom = p.add_overlay(Some(image), None, 0, 3000);
    let top = p.add_layer();
    p.rename_layer(top, "Detaljbilder")?;
    let first = p.add_overlay_to(top, Some(video), None, 100, 2400)?;
    let right = p.split_item(first, 1000)?;
    p.comment(Target::capture(&p, Some(right), Some(1340), None)?, "Her")?;
    let spare = p.add_layer();
    let store = Store::new(&path)?;
    let original = store.create(p.clone())?;
    p.move_layer(top, 0)?;
    assert_eq!(
        p.overlays.iter().map(|o| o.id).collect::<Vec<_>>(),
        [first, right, bottom]
    );
    assert_eq!(p.position(right), Some(1000));
    assert_eq!(p.overlays[1].offset_ms, 900);
    assert_eq!(p.feedback[0].target.locate(&p).unwrap().at_ms, 1340);
    assert_eq!(p.duration(), 5000);
    let moved = store.save(original.revision, p.clone())?;
    p.remove_layer(top)?;
    assert_eq!(p.overlays.len(), 1);
    assert_eq!(p.overlays[0].id, bottom);
    assert!(p.feedback[0].target.locate(&p).is_none());
    assert_eq!(p.media.len(), 2);
    let removed = store.save(moved.revision, p.clone())?;
    let reopened = Store::new(&path)?;
    assert_eq!(reopened.load()?.project, p);
    assert_eq!(p.layers.last().unwrap().id, spare);
    let undo = reopened.history(removed.revision, false, |_| Ok(()))?;
    assert_eq!(undo.project, moved.project);
    assert_eq!(
        reopened.history(undo.revision, true, |_| Ok(()))?.project,
        p
    );
    Ok(())
}

#[test]
fn locked_layers_reject_direct_and_mixed_edits_without_partial_changes() -> Result<()> {
    use fjordcut::clipboard::Bundle;
    let mut p = Project::new("Lag");
    let video = p.import(media("Tur.mov", Kind::Video, 5000));
    let main = p.append(video, 0, None)?;
    let item = p.add_overlay(Some(video), None, 100, 3000);
    let layer = p.overlays[0].layer_id;
    let second = p.add_layer();
    let other = p.add_overlay_to(second, Some(video), None, 100, 500)?;
    p.lock_layer(layer, true)?;
    let before = p.clone();
    assert!(p.remove_layer(layer).is_err());
    assert!(p.move_layer(layer, 1).is_err());
    assert!(p.hide_layer(layer, true).is_err());
    assert!(p.rename_layer(layer, "Ny").is_err());
    assert!(p.add_overlay_to(layer, Some(video), None, 0, 100).is_err());
    assert!(p.move_to_layer(item, second).is_err());
    assert!(p.move_to_layer(other, layer).is_err());
    assert!(p.split_item(item, 300).is_err());
    assert!(p.grade_mut(item).is_none());
    assert!(p.remove_items(&[main, item]).is_err());
    let copied = Bundle::capture(&p, &[other])?;
    assert!(copied.paste_grade(&mut p, &[main, item]).is_err());
    assert_eq!(p, before);
    p.lock_layer(layer, false)?;
    p.move_to_layer(other, layer)?;
    p.remove_layer(layer)?;
    assert!(p.overlays.is_empty());
    p.validate()
}

#[test]
fn sending_an_item_forward_keeps_it_visible_and_out_of_a_locked_group() -> Result<()> {
    let mut p = Project::new("Øya");
    let back = p.layers[0].id;
    let front = p.add_layer();
    let a = p.add_overlay_to(back, None, Some("A".into()), 0, 500)?;
    let b = p.add_overlay_to(back, None, Some("B".into()), 500, 500)?;
    let c = p.add_overlay_to(front, None, Some("C".into()), 0, 500)?;
    let d = p.add_overlay_to(front, None, Some("D".into()), 500, 500)?;
    p.hide_layer(front, true)?;
    p.lock_layer(front, true)?;
    assert!(p.reorder_overlay(b, 2).is_err());
    p.reorder_overlay(b, 3)?;
    assert_eq!(
        p.overlays.iter().map(|o| o.id).collect::<Vec<_>>(),
        [a, c, d, b]
    );
    let own = p.overlays[3].layer_id;
    assert_ne!(own, back);
    assert!(!p.layer(own)?.hidden);
    assert!(!p.item_locked(b));
    p.reorder_overlay(b, 1)?;
    assert_eq!(p.overlays[1].layer_id, own);
    assert_eq!(p.overlays[2].layer_id, front);
    p.validate()
}

#[test]
fn invalid_layer_ids_and_inconsistent_order_are_rejected() -> Result<()> {
    let mut p = Project::new("Lag");
    let lower = p.layers[0].id;
    let upper = p.add_layer();
    p.add_overlay_to(lower, None, Some("A".into()), 0, 500)?;
    p.add_overlay_to(upper, None, Some("B".into()), 0, 500)?;
    p.layers[1].id = lower;
    assert!(p.validate().is_err());
    p.layers[1].id = upper;
    p.overlays[0].layer_id = 99;
    assert!(p.validate().is_err());
    p.overlays[0].layer_id = lower;
    p.overlays.reverse();
    assert!(p.validate().is_err());
    p.overlays.reverse();
    assert!(p.rename_layer(upper, "1\n2").is_err());
    assert!(p.move_layer(upper, 2).is_err());
    p.validate()
}

#[test]
fn tracking_is_source_anchored_and_older_projects_stay_static() -> Result<()> {
    let mut p = Project::new("Tur");
    let source = p.import(media("På tur.mov", Kind::Video, 5000));
    p.append(source, 500, Some(4500))?;
    let old = serde_json::to_string(&p)?;
    assert!(!old.contains("tracking"));
    let mut p: Project = serde_json::from_str(&old)?;
    let c = &mut p.clips[0];
    assert!(c.tracking.is_empty());
    c.fill = true;
    c.tracking = vec![TrackPoint(500, 0.2, 0.4), TrackPoint(4000, 0.8, 0.6)];
    p.validate()?;
    let tracked = serde_json::to_string(&p)?;
    let mut copy: Project = serde_json::from_str(&tracked)?;
    copy.split(2000)?;
    assert_eq!(copy.clips.len(), 2);
    assert!(copy.clips.iter().all(|c| c.tracking == p.clips[0].tracking));
    copy.clips[1].speed = 2.;
    copy.validate()?;
    let m = copy.media(source)?.clone();
    copy.clips[0].center_subject(&m, Aspect::Portrait, [0.7, 0.5])?;
    assert!(copy.clips[0].tracking.is_empty());
    for bad in [
        TrackPoint(500, 0.5, 0.5),
        TrackPoint(5000, 0.5, 0.5),
        TrackPoint(3000, -0.1, 0.5),
        TrackPoint(3000, 0.5, f64::NAN),
    ] {
        copy.clips[1].tracking[1] = bad;
        assert!(copy.validate().is_err());
    }
    Ok(())
}

#[test]
fn mobile_copy_reframes_wide_shots_without_changing_the_edit() -> Result<()> {
    let mut original = Project::new("Fjell og sjø");
    original.fps_milli = 29970;
    let source = original.import(media("Kveld på fjorden.mov", Kind::Video, 4000));
    original.append(source, 300, Some(1300))?;
    original.append(source, 1600, Some(3100))?;
    original.clips[0].pan_x = -0.4;
    original.clips[1].zoom = 1.25;
    original.clips[1].grade = Look::Nordic.grade();
    original.clips[1].fill = true;
    original.add_overlay(None, Some("Lofoten".into()), 500, 1000);
    original.add_sound(source, 0, 0, None)?;

    let mut phone = original.clone().into_mobile(MobileFraming::Fill);
    assert_eq!(phone.aspect.size(1080), (1080, 1920));
    assert_eq!(original.aspect, Aspect::Landscape);
    assert!(!original.clips[0].fill);
    let mut expected = original.clone();
    expected.aspect = Aspect::Portrait;
    expected.clips[0].fill = true;
    assert_eq!(phone, expected);
    let fitted = original.into_mobile(MobileFraming::Fit);
    assert!(fitted.clips.iter().all(|clip| !clip.fill));

    // A finished portrait edit can mix Fill and Fit. Export it as edited.
    phone.clips[1].fill = false;
    assert_eq!(phone.clone().into_mobile(MobileFraming::Fill), phone);
    Ok(())
}

#[test]
fn mobile_fill_keeps_cutaways_full_screen_and_insets_small() -> Result<()> {
    let mut p = Project::new("B-roll");
    let video = p.import(media("sea.mov", Kind::Video, 3000));
    p.append(video, 0, None)?;
    p.add_overlay(Some(video), None, 0, 500);
    p.add_overlay(Some(video), None, 800, 500);
    p.overlays[1].width = 0.34;
    p.overlays[1].x = 0.7;
    p.add_overlay(None, Some("Havet".into()), 0, 1000);
    let phone = p.clone().into_mobile(MobileFraming::Fill);
    assert!((phone.overlays[0].width - 256. / 81.).abs() < 1e-9);
    assert_eq!(phone.overlays[1..], p.overlays[1..]);
    assert_eq!(
        p.clone().into_mobile(MobileFraming::Fit).overlays,
        p.overlays
    );
    phone.validate()
}

#[test]
fn mobile_fill_resizes_only_unlocked_cutaways() -> Result<()> {
    let mut p = Project::new("B-roll");
    let video = p.import(media("sea.mov", Kind::Video, 3000));
    p.append(video, 0, None)?;
    p.add_overlay(Some(video), None, 0, 500);
    p.add_overlay(Some(video), None, 0, 500);
    let locked = p.overlays[0].layer_id;
    assert_ne!(locked, p.overlays[1].layer_id);
    p.lock_layer(locked, true)?;

    let phone = p.clone().into_mobile(MobileFraming::Fill);
    assert_eq!(phone.overlays[0], p.overlays[0]);
    assert!((phone.overlays[1].width - 256. / 81.).abs() < 1e-9);
    assert_eq!(phone.layers, p.layers);
    phone.validate()
}

#[test]
fn dragging_the_picture_uses_visible_distance_and_stops_at_source_edges() -> Result<()> {
    let mut p = Project::new("Drag");
    let source = p.import(media("wide.mov", Kind::Video, 2000));
    p.append(source, 0, None)?;
    let m = p.media(source)?;
    let mut clip = p.clips[0].clone();
    clip.fill = true;
    // The 16:9 image covers 256/81 portrait widths. Drag half a frame
    // right to reveal the left of the source, with no vertical travel.
    let [x, y] = clip.dragged_pan(m, Aspect::Portrait, 0, [0.5, 0.4]);
    assert!((x + 81. / 175.).abs() < 1e-9);
    assert_eq!(y, 0.);
    assert_eq!(
        clip.dragged_pan(m, Aspect::Portrait, 0, [-4., 0.]),
        [1., 0.]
    );
    clip.zoom = 2.;
    assert_eq!(
        clip.dragged_pan(m, Aspect::Landscape, 0, [0.2, -0.25]),
        [-0.4, 0.5]
    );
    clip.zoom = 1.;
    clip.fill = false;
    // A fitted clip can move into its black bars, following the pointer.
    assert_eq!(
        clip.dragged_pan(m, Aspect::Portrait, 0, [0.5, 0.6]),
        [0., 1.]
    );
    assert_eq!(
        clip.dragged_pan(m, Aspect::Landscape, 0, [1., 1.]),
        [0., 0.]
    );
    Ok(())
}

#[test]
fn dragging_a_tracked_picture_back_from_an_edge_moves_immediately() -> Result<()> {
    let mut p = Project::new("Edge");
    let source = p.import(media("wide.mov", Kind::Video, 4000));
    p.append(source, 0, None)?;
    let m = p.media(source)?;
    let mut c = p.clips[0].clone();
    c.fill = true;
    c.zoom = 1.2;
    c.tracking = vec![TrackPoint(0, 0.5, 50. / 198.), TrackPoint(3000, 0.5, 0.75)];
    let drag = |c: &Clip, dy| c.dragged_pan(m, Aspect::Portrait, 0, [0., dy])[1];
    // The visible crop is flush with the top edge. A drag farther out
    // followed by a separate 4 px drag up in a 160 px viewer must move it.
    c.pan_y = drag(&c, 0.05);
    let back = drag(&c, -4. / 160.);
    assert!((back - 0.25).abs() < 1e-9, "out {}, back {back}", c.pan_y);
    assert_eq!(c.pan_y, 0.);

    // An offset set earlier is hidden when the subject reaches the
    // bottom edge. Drag down from that edge, keeping the other axis.
    c.in_ms = 500;
    c.speed = 2.;
    c.pan_x = -0.3;
    c.pan_y = 0.6;
    let at = |local, delta| c.dragged_pan(m, Aspect::Portrait, local, delta);
    assert_eq!(at(1250, [0.01, 0.])[1], 0.6);
    assert_eq!(at(1250, [0., -0.05]), [-0.3, 0.6]);
    let [x, y] = at(1250, [0., 0.025]);
    assert_eq!(x, -0.3);
    assert!((y + 0.25).abs() < 1e-9);
    // Halfway between keys, the same gesture starts at an interior crop.
    assert!((at(500, [0., 0.025])[1] - 0.35).abs() < 1e-9);
    Ok(())
}

#[test]
fn speed_aware_split_copies_grade_without_double_fades() -> Result<()> {
    let mut p = Project::new("Tur");
    let video = p.import(media("osmo.mov", Kind::Video, 8_000));
    p.append(video, 1_000, Some(7_000))?;
    p.clips[0].speed = 2.;
    p.clips[0].grade = Look::Nordic.grade();
    p.clips[0].fade_in_ms = 250;
    p.clips[0].fade_out_ms = 500;
    assert!(p.split(0).is_err());
    assert!(p.split(3000).is_err());
    let b = p.split(1000)?;
    assert_eq!(p.clips[0].out_ms, 3000);
    assert_eq!(p.clips[1].in_ms, 3000);
    assert_eq!(p.position(b), Some(1000));
    assert_eq!(p.duration(), 3000);
    assert_eq!(p.clips[0].grade, p.clips[1].grade);
    assert_eq!(p.clips[0].fade_out_ms + p.clips[1].fade_in_ms, 0);
    assert_eq!(p.clips[0].fade_in_ms + p.clips[1].fade_out_ms, 750);
    p.validate()
}

#[test]
fn change_speed_after_review_then_cut_at_the_displayed_time() -> Result<()> {
    use fjordcut::feedback::Target;
    for speed in [0.25, 0.42, 0.5, 0.75, 1.125, 1.5, 1.9, 2., 2.25, 3.8, 4.] {
        let mut p = Project::new("Change");
        p.fps_milli = 30000;
        let mut camera = media("rate.mp4", Kind::Video, 1000);
        camera.fps = 60.;
        let video = p.import(camera);
        let old = p.append(video, 0, None)?;
        let point = Target::capture(&p, None, Some(333), None)?;
        p.comment(point, "From here")?;
        let span = Target::capture(&p, None, Some(333), Some(334))?;
        p.comment(span, "One millisecond")?;
        p.clips[0].speed = speed;
        let at = p.feedback[0].target.locate(&p).unwrap().at_ms;
        let mut split = p.clone();
        let next = split.split(at)?;
        let reopened: Project = serde_json::from_slice(&serde_json::to_vec(&split)?)?;
        let mut after = p.clone();
        after.trim_video_at(at, true)?;
        let mut before = p;
        before.trim_video_at(at, false)?;
        for (project, id, pos) in [
            (&reopened, next, Some(at)),
            (&after, old, Some(0)),
            (&before, old, None),
        ] {
            project.validate()?;
            for n in &project.feedback {
                assert_eq!(n.target.first.item_id, id);
                assert!(n.target.last.is_none_or(|a| a.item_id == id));
                assert_eq!(
                    n.target.locate(project).map(|s| s.at_ms),
                    pos,
                    "rate {speed}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn retimed_cuts_keep_the_playhead_and_source_fraction_after_save_and_trim() -> Result<()> {
    use fjordcut::feedback::Target;
    for speed in [0.25, 0.42, 0.5, 0.75, 1.125, 1.5, 2.25, 3.8, 4.] {
        let mut p = Project::new("Retimed");
        p.fps_milli = 30000;
        let mut source = media("slow.mp4", Kind::Video, 3000);
        source.fps = 60.;
        let media = p.import(source);
        let original = p.append(media, 0, None)?;
        p.clips[0].speed = speed;
        let end = p.duration();
        let instants = [0, 332, 333, 334, 366, 367, 368, 530, end - 1];
        for at in instants {
            let pin = Target::capture(&p, None, Some(at), None)?;
            p.comment(pin, "Here")?;
        }
        let mut split = p.clone();
        let right = split.split(333)?;
        assert_eq!(split.position(right), Some(333), "speed {speed}");
        let last = split.split(367)?;
        for c in &split.clips {
            assert_eq!(c.source_time(0), c.in_ms);
            assert_eq!(c.source_time(c.duration()), c.out_ms);
        }
        assert_eq!(split.position(last), Some(367));
        let split: Project = serde_json::from_slice(&serde_json::to_vec(&split)?)?;
        assert_eq!(split.duration(), end);
        split.validate()?;
        for (i, at) in instants.into_iter().enumerate() {
            let pin = &split.feedback[i].target;
            let expected = if at < 333 {
                original
            } else if at < 367 {
                right
            } else {
                last
            };
            assert_eq!(pin.first.item_id, expected);
            assert_eq!(pin.locate(&split).unwrap().at_ms, at);
            assert_eq!(
                Target::capture(&split, None, Some(at), None)?.first,
                pin.first
            );
            assert_eq!(
                pin.first.source_ms(),
                p.feedback[i].target.first.source_ms()
            );
        }
        for trim_start in [true, false] {
            let mut edit = p.clone();
            let boundary = edit.trim_video_at(333, trim_start)?;
            assert_eq!(boundary, if trim_start { 0 } else { 333 });
            assert_eq!(edit.duration(), if trim_start { end - 333 } else { 333 });
            edit.validate()?;
            for (note, at) in edit.feedback.iter().zip(instants) {
                let expected = if trim_start {
                    (at >= 333).then_some(at - 333)
                } else {
                    (at < 333).then_some(at)
                };
                assert_eq!(note.target.locate(&edit).map(|s| s.at_ms), expected);
            }
        }
        // An opposite-edge trim or a new rate must not lose the pin
        // at the first retained sample of a fractional source interval.
        for rate in [speed, 1., 2.] {
            let mut changed = split.clone();
            changed.clips[1].out_ms -= 1;
            changed.clips[1].speed = rate;
            changed.validate()?;
            let target = &changed.feedback[2].target;
            assert_eq!(target.locate(&changed).unwrap().at_ms, 333);
            assert_eq!(
                Target::capture(&changed, None, Some(333), None)?.first,
                target.first
            );
        }
        let mut left = split.clips[0].clone();
        left.speed = 1.;
        assert_eq!(left.duration(), left.out_ms - left.in_ms);
        left.speed = speed;
        left.out_ms -= 5;
        assert_eq!(left.duration(), (left.out_ms as f64 / speed).round() as Ms);
    }
    Ok(())
}

#[test]
fn cutting_on_a_frame_preserves_the_source_after_ripple_and_reopen() -> Result<()> {
    use fjordcut::feedback::Target;
    for count in [3, 8, 13, 18, 24] {
        let mut p = Project::new("Frames");
        p.fps_milli = 59940;
        let mut source = media("ramp.mp4", Kind::Video, 334);
        source.fps = 60000.0 / 1001.;
        let video = p.import(source);
        for _ in 0..count {
            p.append(video, 0, None)?;
        }
        let old = p.clips.last().unwrap().id;
        let at = ((count - 1) * 20 + 1) * 1001;
        let cut = (at + 30) / 60;
        let pin = Target::capture(&p, None, Some(cut), None)?;
        p.comment(pin, "First frame after the cut")?;
        let duration = p.duration();
        let right = p.split(cut)?;
        assert_eq!(p.position(right), Some(cut));
        assert_eq!(p.duration(), duration);
        assert_eq!(p.clips.last().unwrap().in_ms, 17);
        assert_eq!(p.feedback[0].target.locate(&p).unwrap().at_ms, cut);
        let mut p: Project = serde_json::from_slice(&serde_json::to_vec(&p)?)?;
        assert_eq!(p.position(right), Some(cut));
        p.remove(old)?;
        p.reorder(right, 0)?;
        assert_eq!(p.feedback[0].target.locate(&p).unwrap().at_ms, 0);
        assert_eq!(p.clips[0].in_ms, 17);
        p.clips[0].in_ms = 67;
        assert_eq!(p.clips[0].duration(), 267);
        p.clips[0].speed = 2.;
        assert_eq!(p.clips[0].duration(), 134);
        p.validate()?;
    }
    Ok(())
}

#[test]
fn feedback_clock_round_trips_every_millisecond_in_repeated_and_subframe_shots() -> Result<()> {
    use fjordcut::feedback::Target;
    for rate in FPS {
        let fps = match rate {
            23976 => 24000. / 1001.,
            29970 => 30000. / 1001.,
            59940 => 60000. / 1001.,
            _ => f64::from(rate) / 1000.,
        };
        let length = (20000. / fps).round() as Ms;
        for (count, trim) in [(1, 0), (2, 0), (7, 0), (23, 0), (1, 7), (3, 11)] {
            let mut p = Project::new("Clock");
            p.fps_milli = rate;
            let mut ramp = media("steps.mov", Kind::Video, length);
            ramp.fps = fps;
            let video = p.import(ramp);
            for _ in 0..count {
                p.append(video, 0, Some(length - trim))?;
            }
            let start = p.duration();
            let left = p.append(video, 0, None)?;
            let mut last = -1;
            for t in start..p.duration() {
                let target = Target::capture(&p, None, Some(t), None)?;
                let source = target.first.source_ms().unwrap();
                assert!(
                    (last..length).contains(&source),
                    "{rate} {count} {trim} {t}: {last} -> {source}"
                );
                assert_eq!(
                    target.locate(&p).unwrap().at_ms,
                    t,
                    "{rate} {count} {trim} {t}"
                );
                last = source;
            }
            // A split one millisecond after a marked picture must keep
            // the note on the original occurrence, even after deletion.
            let at = step_frame(rate, p.duration(), start + 10, 2);
            p.comment(Target::capture(&p, None, Some(at), None)?, "Keep this")?;
            let right = p.split(at + 1)?;
            p.remove(right)?;
            let target = &p.feedback[0].target;
            assert_eq!(target.first.item_id, left, "{rate} {count} {trim}");
            assert_eq!(
                target.locate(&p).unwrap().at_ms,
                at,
                "{rate} {count} {trim}"
            );
        }
    }
    Ok(())
}

#[test]
fn repeated_cuts_between_frames_keep_every_pinned_picture_on_its_source_clock() -> Result<()> {
    use fjordcut::feedback::Target;
    for rate in FPS {
        let fps = match rate {
            23976 => 24000. / 1001.,
            29970 => 30000. / 1001.,
            59940 => 60000. / 1001.,
            _ => f64::from(rate) / 1000.,
        };
        let (period, ticks) = match rate {
            23976 => (1001, 24),
            29970 => (1001, 30),
            59940 => (1001, 60),
            _ => (1000, i64::from(rate) / 1000),
        };
        let label = |n: i64| (n * period + ticks / 2) / ticks;
        let mut p = Project::new("Nested");
        p.fps_milli = rate;
        let mut source = media("ramp.mp4", Kind::Video, label(20));
        source.fps = fps;
        let video = p.import(source);
        for _ in 0..3 {
            p.append(video, 0, None)?;
        }
        for n in 1..20 {
            p.comment(
                Target::capture(&p, None, Some(label(40 + n)), None)?,
                "Pinned",
            )?;
        }
        if rate == 60000 {
            // The rounded third shot starts at 666, the next cut at 667.
            // These consecutive pieces are still one decoded source run.
            p.split(667)?;
            p.split(700)?;
            p.clips[2].grade = Look::Nordic.grade();
        }
        // Cut at and between marked pictures, both forwards and backwards.
        for (n, offset) in [
            (41, -4),
            (45, 0),
            (54, 7),
            (49, -1),
            (53, 0),
            (43, 2),
            (58, 0),
            (45, -3),
            (41, 1),
        ] {
            p.split(label(n) + offset)?;
            for (i, note) in p.feedback.iter().enumerate() {
                let index = i as i64 + 1;
                let time = label(40 + index);
                let target = &note.target;
                let (_, clip) = p.clip_at(time).unwrap();
                assert_eq!(target.first.item_id, clip.id, "{rate} {n} {index}");
                assert_eq!(
                    target.first.source_ms(),
                    Some(label(index)),
                    "{rate} {n} {index}"
                );
                assert_eq!(target.locate(&p).unwrap().at_ms, time, "{rate} {n} {index}");
            }
        }
    }
    Ok(())
}

#[test]
fn moving_an_isolated_frame_at_the_duration_limit_remains_saveable() -> Result<()> {
    let mut p = Project::new("Long film");
    p.fps_milli = 30000;
    let video = p.import(media("long.mp4", Kind::Video, DAY));
    p.append(video, 0, Some(667))?;
    let shot = p.append(video, 0, Some(1000))?;
    p.append(video, 0, Some(DAY - 1667))?;
    let rest = p.split(733)?;
    assert_eq!(p.position(rest), Some(733));
    assert_eq!(p.duration(), DAY);
    p.reorder(rest, 3)?;
    assert!(p.duration() <= DAY);
    p.validate()?;
    p.reorder(shot, 0)?;
    p.validate()
}

#[test]
fn filtering_sorting_and_timeline_changes_are_independent() -> Result<()> {
    let mut p = Project::new("Tur");
    let a = p.import(media("Z.mov", Kind::Video, 5000));
    let b = p.import(media("A.mov", Kind::Video, 3000));
    let fx = p.import(media("bølge.wav", Kind::Audio, 1000));
    let song = p.import(media("Melodi.m4a", Kind::Audio, 6000));
    p.classify(song, true)?;
    assert!(p.classify(a, true).is_err());
    let ca = p.append(a, 0, None)?;
    let cb = p.append(b, 0, None)?;
    p.add_sound(fx, 2900, 0, None)?;
    p.add_sound(song, 0, 0, None)?;
    let title = p.add_overlay(None, Some("FJORD".into()), 3100, 2000);
    let second = p.add_overlay(None, Some("Byen".into()), 100, 1000);
    let saved = p.clone();
    assert_eq!(
        p.library(Category::Text, Sort::Timeline, false, "")[0].id,
        second
    );
    assert_eq!(p.library(Category::Text, Sort::Name, true, "")[0].id, title);
    assert_eq!(
        p.library(Category::Sound, Sort::Added, false, "BØ")[0].id,
        fx
    );
    assert_eq!(
        p.library(Category::Music, Sort::Added, false, "")[0].id,
        song
    );
    assert_eq!(
        p.library(Category::Video, Sort::Duration, true, "")[0].id,
        a
    );
    assert_eq!(p.library(Category::Video, Sort::Name, false, "")[0].id, b);
    assert_eq!(p, saved);
    p.reorder(cb, 0)?;
    assert_eq!(p.position(ca), Some(3000));
    assert_eq!(p.position(title), Some(3100));
    assert_eq!(p.sounds[0].at_ms, 2900);
    p.remove(cb)?;
    assert_eq!(p.position(ca), Some(0));
    assert_eq!(p.duration(), 5000);
    p.validate()
}

#[test]
fn excessive_import_preserves_edit_and_library() -> Result<()> {
    let mut p = Project::new("Day");
    let long = p.import(media("long.mov", Kind::Video, 18 * 3_600_000));
    let other = p.import(media("other.mov", Kind::Video, 7 * 3_600_000));
    p.append(long, 0, None)?;
    let before = p.clone();
    assert!(p.append(other, 0, None).is_err());
    assert_eq!(p, before);
    p.append(other, 0, Some(6 * 3_600_000))?;
    assert_eq!(p.duration(), DAY);
    p.validate()
}

#[test]
fn library_tracks_first_occurrence_after_reverse_inserts_and_moves() -> Result<()> {
    let mut p = Project::new("Repeats");
    let video = p.import(media("Sky.mov", Kind::Video, 10_000));
    p.append(video, 0, None)?;
    let effect = p.import(media("Ping.wav", Kind::Audio, 450));
    let gif = p.import(media("Bird.gif", Kind::Gif, 240));
    let late = p.add_sound(effect, 8_000, 0, None)?;
    let early = p.add_sound(effect, 2_000, 0, None)?;
    let moved = p.add_overlay(Some(gif), None, 8_000, 500);
    let first = p.add_overlay(Some(gif), None, 2_000, 500);
    let selection = |p: &Project, category| {
        let e = &p.library(category, Sort::Name, false, "")[0];
        let id = e.first_item_id.unwrap();
        assert_eq!(p.position(id), e.first_use_ms);
        (e.first_use_ms.unwrap(), id)
    };
    assert_eq!(selection(&p, Category::Sound), (2_000, early));
    assert_eq!(selection(&p, Category::Graphics), (2_000, first));
    p.sounds[0].at_ms = 700;
    p.overlays[0].at_ms = 800;
    assert_eq!(selection(&p, Category::Sound), (700, late));
    assert_eq!(selection(&p, Category::Graphics), (800, moved));
    p.validate()
}

#[test]
fn speed_change_that_exceeds_a_day_leaves_other_edits_intact() -> Result<()> {
    let mut p = Project::new("Timelapse");
    let id = p.import(media("long.mov", Kind::Video, 7 * 3_600_000));
    p.append(id, 0, None)?;
    p.clips[0].grade = Look::Travel.grade();
    let before = p.clone();
    let mut next = p.clips[0].clone();
    next.speed = 0.25;
    assert!(p.replace_clip(0, next.clone()).is_err());
    assert_eq!(p, before);
    next.speed = 0.5;
    p.replace_clip(0, next)?;
    assert_eq!(p.duration(), 14 * 3_600_000);
    assert_eq!(p.clips[0].grade, Look::Travel.grade());
    p.validate()
}

#[test]
fn youtube_target_rate_and_mp4_validation() -> Result<()> {
    use fjordcut::media::validate_output;
    let dir = tempfile::tempdir()?;
    let format = Quality::Youtube;
    assert_eq!(format.youtube_bitrate(Resolution::Uhd, 30000), 40_000_000);
    assert_eq!(format.youtube_bitrate(Resolution::Uhd, 59940), 60_000_000);
    assert_eq!(format.youtube_bitrate(Resolution::FullHd, 23976), 8_000_000);
    assert_eq!(format.youtube_bitrate(Resolution::Hd, 50000), 7_500_000);
    assert_eq!(
        Quality::Balanced.youtube_bitrate(Resolution::FullHd, 25000),
        0
    );
    validate_output(Codec::H264, format, &dir.path().join("trip.mp4"))?;
    assert!(validate_output(Codec::H264, format, &dir.path().join("trip.mov")).is_err());
    assert!(validate_output(Codec::Hevc10, format, &dir.path().join("trip.mp4")).is_err());
    Ok(())
}

#[test]
fn same_song_audition_keeps_trim_unless_explicitly_changed() -> Result<()> {
    use fjordcut::music::Song;
    let mut p = Project::new("Music");
    let video = p.import(media("film.mov", Kind::Video, 6500));
    let first = p.import(media("one.mp3", Kind::Audio, 80000));
    let second = p.import(media("two.mp3", Kind::Audio, 60000));
    p.append(video, 0, None)?;
    p.classify(first, true)?;
    let id = p.add_sound(first, 700, 12034, Some(16956))?;
    p.sounds[0].fade_in_ms = 200;
    p.sounds[0].fade_out_ms = 400;
    let old = p.clone();
    let proposal = Song {
        media: first,
        replace_id: Some(id),
        at_ms: None,
        in_ms: None,
        duration_ms: None,
        volume: None,
    };
    assert_eq!(proposal.apply(&mut p)?, id);
    assert_eq!(p.sounds, old.sounds);
    Song {
        volume: Some(0.66),
        ..proposal.clone()
    }
    .apply(&mut p)?;
    assert_eq!(
        p.sounds[0],
        Sound {
            volume: 0.66,
            ..old.sounds[0].clone()
        }
    );
    Song {
        media: second,
        ..proposal.clone()
    }
    .apply(&mut p)?;
    assert_eq!((p.sounds[0].in_ms, p.sounds[0].out_ms), (0, 4922));
    Song {
        in_ms: Some(333),
        ..proposal.clone()
    }
    .apply(&mut p)?;
    assert_eq!((p.sounds[0].in_ms, p.sounds[0].out_ms), (333, 5255));
    Song {
        in_ms: Some(0),
        ..proposal
    }
    .apply(&mut p)?;
    assert_eq!(p.sounds[0].in_ms, 0);
    p.sounds[0].out_ms = 14_000;
    let tail = p.sounds[0].clone();
    Song {
        media: first,
        replace_id: Some(id),
        at_ms: None,
        in_ms: Some(0),
        duration_ms: None,
        volume: Some(0.33),
    }
    .apply(&mut p)?;
    assert_eq!(
        p.sounds[0],
        Sound {
            volume: 0.33,
            ..tail
        }
    );
    p.validate()
}

#[test]
fn step_follows_the_exact_frame_grid_for_long_recordings() -> Result<()> {
    let mut project = Project::new("Clock");
    let src = project.import(media("Day.mov", Kind::Video, 5 * 3600000));
    project.append(src, 0, None)?;
    for (fps, per_second) in [(23976, 24), (29970, 30), (59940, 60)] {
        project.fps_milli = fps;
        let n = 4 * 3600 * per_second;
        let time = 4 * 3600 * 1001;
        assert_eq!(
            step_frame(project.fps_milli, project.duration(), 0, n),
            time
        );
        assert_eq!(
            step_frame(project.fps_milli, project.duration(), time, -n),
            0
        );
        let mut at = time;
        for _ in 0..per_second {
            let next = step_frame(project.fps_milli, project.duration(), at, 1);
            assert_eq!(
                step_frame(project.fps_milli, project.duration(), next, -1),
                at
            );
            at = next;
        }
        assert_eq!(at, time + 1001);
    }
    project.fps_milli = 30000;
    assert_eq!(step_frame(project.fps_milli, project.duration(), 32, 1), 33);
    assert_eq!(step_frame(project.fps_milli, project.duration(), 33, 1), 67);
    assert_eq!(
        step_frame(project.fps_milli, project.duration(), 67, -1),
        33
    );
    assert_eq!(step_frame(project.fps_milli, project.duration(), 0, -1), 0);
    project.clips[0].out_ms = 68;
    assert_eq!(
        step_frame(project.fps_milli, project.duration(), 68, -1),
        67
    );
    assert_eq!(step_frame(project.fps_milli, project.duration(), 67, 1), 68);
    Ok(())
}

#[test]
fn music_sequence_fits_the_exact_movie_and_credits_only_the_audible_sources() -> Result<()> {
    let mut p = Project::new("Turen");
    let video = p.import(media("sky.mov", Kind::Video, 25_000));
    p.append(video, 0, None)?;
    let ids: Vec<_> = ["Fjell", "Sol", "Hav"]
        .into_iter()
        .enumerate()
        .map(|(n, title)| {
            let mut song = media(&format!("{title}.mp3"), Kind::Audio, 12_000);
            song.freetouse = Some(fjordcut::music::Credit {
                track_id: format!("a8b1287b-292b-48ea-ab9c-{n:012}"),
                title: title.into(),
                artists: "Ægir & Øya".into(),
            });
            p.import(song)
        })
        .collect();
    let before = p.clone();
    assert!(p.music_sequence(&ids[..2], 0, None, 0.2, 800).is_err());
    assert_eq!(p, before);
    assert!(p.music_credits(Codec::H264).is_none());
    let placed = p.music_sequence(&ids, 0, None, 0.2, 800)?;
    assert_eq!(placed.len(), 3);
    assert_eq!(
        p.sounds
            .iter()
            .map(|s| (s.at_ms, s.duration()))
            .collect::<Vec<_>>(),
        [(0, 12_000), (12_000, 12_000), (24_000, 1_000)]
    );
    assert_eq!(p.sounds[2].fade_out_ms, 500);
    assert!(
        p.sounds
            .iter()
            .all(|s| s.volume == 0.2 && p.media(s.media).unwrap().music)
    );
    assert_eq!(p.clips, before.clips);
    let with_music = p.clone();
    assert!(p.music_sequence(&ids, 0, None, 0.5, 0).is_err());
    assert_eq!(p, with_music);
    p.sounds[2].volume = 0.;
    p.add_sound(ids[2], 25_000, 0, None)?;
    p.split_item(placed[0], 6_000)?;
    p.sounds.reverse();
    p.classify(ids[0], false)?;
    let credits = p.music_credits(Codec::H264).unwrap();
    assert_eq!(
        credits,
        "Music from Free To Use\nhttps://freetouse.com/music\nFjell by Ægir & Øya\nSol by Ægir & Øya"
    );
    assert!(p.music_credits(Codec::Gif).is_none());
    p.validate()
}

#[test]
fn music_can_set_the_pace_before_assembling_the_first_video() -> Result<()> {
    let mut p = Project::new("Draft");
    let a = p.import(media("one.mp3", Kind::Audio, 20_000));
    let b = p.import(media("two.mp3", Kind::Audio, 19_000));
    let items = p.music_sequence(&[a, b], 1500, Some(10_000), 0.25, 0)?;
    assert_eq!(items.len(), 1);
    assert_eq!(p.sounds[0].at_ms, 1500);
    assert_eq!(p.sounds[0].duration(), 10_000);
    assert_eq!(p.duration(), 0);
    assert!(!p.media(b)?.music);
    p.validate()
}

#[test]
fn an_unused_fallback_can_still_play_as_a_sound_effect() -> Result<()> {
    let mut p = Project::new("Draft");
    let song = p.import(media("song.mp3", Kind::Audio, 20_000));
    let effect = p.import(media("ocean.mp3", Kind::Audio, 19_000));
    p.add_sound(effect, 3000, 0, Some(800))?;
    let original = p.clone();
    assert!(
        p.music_sequence(&[song, effect], 0, Some(24_000), 0.25, 0)
            .is_err()
    );
    assert_eq!(p, original);
    let items = p.music_sequence(&[song, effect], 0, Some(10_000), 0.25, 0)?;
    assert_eq!(items.len(), 1);
    assert_eq!(p.sounds[0], original.sounds[0]);
    assert!(!p.media(effect)?.music);
    assert_eq!(p.sounds[1].media, song);
    p.validate()
}
