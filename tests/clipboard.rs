use anyhow::Result;
use fjordcut::{clipboard::Bundle, color::Look, model::*};

fn asset(path: &str, kind: Kind) -> Media {
    Media {
        id: 0,
        path: std::env::temp_dir().join(path),
        kind,
        duration_ms: 10000,
        width: 1280,
        height: 720,
        fps: 25.,
        has_audio: kind == Kind::Video,
        music: false,
        freetouse: None,
        prepared: false,
        sample: None,
    }
}

fn original() -> Result<Project> {
    let mut p = Project::new("Original");
    let v = p.import(asset("A.mov", Kind::Video));
    let lut = p.import(asset("camera.cube", Kind::Lut));
    let gif = p.import(asset("Arrow.gif", Kind::Gif));
    p.append(v, 500, Some(4500))?;
    p.clips[0].speed = 2.;
    p.clips[0].grade = Look::Travel.grade();
    p.clips[0].grade.lut = Some(lut);
    p.clips[0].fade_in_ms = 500;
    p.clips[0].pan_x = 0.6;
    p.clips[0].volume = 0.2;
    p.append(v, 5500, Some(8500))?;
    p.add_sound(v, 350, 1500, Some(2100))?;
    p.add_overlay(None, Some("Kayak".into()), 400, 1200);
    p.add_overlay(Some(gif), None, 1800, 2700);
    p.validate()?;
    Ok(p)
}

#[test]
fn pasting_a_catalogue_song_credits_an_already_imported_copy_of_the_file() -> Result<()> {
    let mut source = Project::new("First");
    let mut dest = original()?;
    let mut song = asset("Høst ved sjøen.mp3", Kind::Audio);
    song.has_audio = true;
    song.sample = Some((19520, 10));
    let existing = dest.import(song.clone());
    song.freetouse = Some(fjordcut::music::Credit {
        track_id: "01234567-abcd-4000-8000-123456789abc".into(),
        title: "Høst ved sjøen".into(),
        artists: "Åse".into(),
    });
    let media = source.import(song);
    let sound = source.add_sound(media, 0, 0, Some(2000))?;
    let bundle = Bundle::capture(&source, &[sound])?;
    // The destination can still have the old recording under the same path.
    // A matching duration alone must never silently discard the credit.
    for sample in [None, Some((19520, 11))] {
        let mut conflict = dest.clone();
        conflict.media.last_mut().unwrap().sample = sample;
        let before = conflict.clone();
        assert!(bundle.paste(&mut conflict, 0).is_err());
        assert_eq!(conflict, before);
    }
    bundle.paste(&mut dest, 0)?;
    assert_eq!(dest.sounds.last().unwrap().media, existing);
    assert_eq!(
        dest.music_credits(Codec::H264).as_deref(),
        Some("Music from Free To Use\nhttps://freetouse.com/music\nHøst ved sjøen by Åse")
    );
    dest.validate()
}

#[test]
fn copying_across_projects_keeps_items_grouped_and_avoids_locked_rows() -> Result<()> {
    let mut p = Project::new("Ålesund");
    let first = p.layers[0].id;
    let second = p.add_layer();
    let a = p.add_overlay_to(first, None, Some("A".into()), 100, 500)?;
    let b = p.add_overlay_to(first, None, Some("B".into()), 200, 300)?;
    let c = p.add_overlay_to(second, None, Some("C".into()), 700, 500)?;
    p.hide_layer(first, true)?;
    let copied = Bundle::capture(&p, &[b, c, a])?;
    p.hide_layer(first, false)?;
    let mut to = Project::new("Bergen");
    let protected = to.layers[0].id;
    to.lock_layer(protected, true)?;
    copied.paste(&mut to, 0)?;
    let rows = to.overlays.iter().map(|o| o.layer_id).collect::<Vec<_>>();
    assert!(!rows.contains(&protected));
    assert_eq!(rows[0], rows[1]);
    assert_ne!(rows[1], rows[2]);
    assert!(to.layer(rows[0])?.hidden);
    assert!(!to.layer(rows[2])?.hidden);
    assert!(!to.layer(protected)?.hidden);
    to.remove_layer(rows[0])?;
    assert_eq!(to.overlays.len(), 1);
    assert_eq!(to.overlays[0].text.as_deref(), Some("C"));
    to.validate()
}

#[test]
fn pasting_into_a_lower_row_preserves_locked_and_hidden_content() -> Result<()> {
    let mut p = Project::new("Plassering");
    let video = p.import(asset("Fjell.mov", Kind::Video));
    p.append(video, 0, Some(4000))?;
    let lower = p.layers[0].id;
    let upper = p.add_layer();
    let first = p.add_overlay_to(upper, Some(video), None, 0, 500)?;
    let second = p.add_overlay_to(upper, Some(video), None, 500, 500)?;
    p.overlays[1].offset_ms = 500;
    p.lock_layer(upper, true)?;
    let original = p.clone();
    let copied = Bundle::capture(&p, &[first, second])?;
    assert!(copied.paste_to(&mut p, 1000, Some(upper)).is_err());
    assert_eq!(p, original);
    copied.paste_to(&mut p, 1000, Some(lower))?;
    assert_eq!(&p.overlays[2..], original.overlays.as_slice());
    assert!(p.overlays[..2].iter().all(|o| o.layer_id == lower));
    assert_eq!((p.overlays[0].at_ms, p.overlays[1].at_ms), (1000, 1500));
    assert_eq!(p.layers, original.layers);
    p.hide_layer(lower, true)?;
    let target = p.add_layer();
    let hidden = Bundle::capture(&p, &[p.overlays[0].id])?;
    hidden.paste_to(&mut p, 2000, Some(target))?;
    let placed = p.overlays.last().unwrap();
    assert!(p.layer(placed.layer_id)?.hidden);
    assert!(!p.layer(target)?.hidden);
    assert_ne!(placed.layer_id, lower);
    p.validate()
}

#[test]
fn a_group_pasted_below_a_locked_row_preserves_paint_order_and_returns_matching_ids() -> Result<()>
{
    let mut src = Project::new("Titler");
    let row = src.layers[0].id;
    let mut ids = vec![];
    for n in 0..256 {
        ids.push(src.add_overlay_to(row, None, Some(format!("Tekst {n}")), n * 250, 300)?);
    }
    let front = src.add_layer();
    ids.push(src.add_overlay_to(front, None, Some("Logo".into()), 0, 500)?);
    ids.reverse();
    let group = Bundle::capture(&src, &ids)?;
    let mut dest = Project::new("Film");
    let bottom = dest.layers[0].id;
    dest.add_overlay_to(bottom, None, Some("Fra før".into()), 0, 500)?;
    let locked = dest.add_layer();
    dest.add_overlay_to(locked, None, Some("Låst".into()), 0, 500)?;
    dest.lock_layer(locked, true)?;
    let original = dest.overlays.clone();
    let pasted = group.paste_to(&mut dest, 0, Some(bottom))?;
    assert_eq!(pasted.len(), 257);
    assert_eq!(dest.overlays.len(), 259);
    assert_eq!(dest.overlays[0], original[0]);
    assert_eq!(dest.overlays[257], original[1]);
    for (n, o) in dest.overlays[1..257].iter().enumerate() {
        assert_eq!(o.id, pasted[n]);
        assert_eq!(o.layer_id, bottom);
        assert_eq!(o.text, src.overlays[n].text);
        assert_eq!(o.at_ms, src.overlays[n].at_ms);
    }
    assert_eq!(dest.overlays[258].id, pasted[256]);
    assert_eq!(dest.overlays[258].layer_id, dest.layers[2].id);
    dest.validate()
}

#[test]
fn duplicating_a_hidden_video_keeps_its_picture_and_sound_hidden() -> Result<()> {
    let mut p = Project::new("Duplikat");
    let media = p.import(asset("Bølge.mov", Kind::Video));
    let main = p.append(media, 0, Some(2000))?;
    let top = p.add_layer();
    let cutaway = p.add_overlay_to(top, Some(media), None, 0, 2000)?;
    p.overlays[0].volume = 0.7;
    p.hide_layer(top, true)?;
    Bundle::capture(&p, &[main, cutaway])?.duplicate(&mut p)?;
    assert_eq!(p.duration(), 4000);
    assert_eq!(p.overlays.len(), 2);
    assert_eq!(p.overlays[1].at_ms, 2000);
    assert_eq!(p.overlays[1].volume, 0.7);
    for o in &p.overlays {
        assert!(p.layer(o.layer_id)?.hidden);
    }
    assert!(!p.layers[0].hidden);
    p.validate()
}

#[test]
fn paste_inside_a_clip_splits_it_and_keeps_existing_absolute_tracks() -> Result<()> {
    let mut p = original()?;
    let old = p.clone();
    let payload = Bundle::capture(&p, &[8, 4, 7, 6])?;
    let ids = payload.paste(&mut p, 3000)?;
    assert_eq!(ids.len(), 4);
    assert_eq!(p.duration(), 7000);
    assert_eq!(p.clips.len(), 4);
    assert_eq!((p.clips[1].in_ms, p.clips[1].out_ms), (5500, 6500));
    assert_eq!((p.clips[3].in_ms, p.clips[3].out_ms), (6500, 8500));
    assert_eq!(
        p.clips[2],
        Clip {
            id: ids[0],
            ..old.clips[0].clone()
        }
    );
    assert_eq!(p.sounds[0], old.sounds[0]);
    assert_eq!(p.sounds[1].at_ms, 3350);
    assert_eq!(p.overlays[2].at_ms, 3400);
    assert_eq!(p.overlays[3].at_ms, 4800);
    assert_eq!(p.overlays[3].media, Some(3));
    assert_eq!(p.media.len(), 3);
    p.validate()
}

#[test]
fn cross_project_paste_translates_media_lut_ids_and_is_independent() -> Result<()> {
    let p = original()?;
    let mut q = Project::new("Cut");
    let v = q.import(asset("B.mov", Kind::Video));
    q.append(v, 0, Some(9000))?;
    let bundle = Bundle::capture(&p, &[8, 6, 7, 4])?;
    bundle.paste_grade(&mut q, &[2])?;
    assert_eq!(q.media.len(), 2);
    assert_eq!(q.clips[0].media, 1);
    assert_eq!(q.clips[0].grade.lut, Some(3));
    assert_eq!(q.clips[0].volume, 1.);
    let one = bundle.paste(&mut q, 9000)?;
    let two = bundle.paste(&mut q, 11000)?;
    assert_ne!(one, two);
    assert_eq!(q.media.len(), 4);
    assert_eq!(q.duration(), 13000);
    assert_eq!(q.media(q.clips[1].media)?.name(), "A.mov");
    assert_eq!(q.clips[2].grade.lut, Some(3));
    assert_eq!(q.media(q.sounds[0].media)?.name(), "A.mov");
    assert_eq!(q.media(q.overlays[1].media.unwrap())?.name(), "Arrow.gif");
    assert_eq!(q.overlays[2].text.as_deref(), Some("Kayak"));
    assert_eq!(p.duration(), 5000);
    q.validate()
}

#[test]
fn duplicate_in_order_and_paste_after_a_cut() -> Result<()> {
    let mut p = original()?;
    let payload = Bundle::capture(&p, &[5, 4])?;
    let ids = payload.duplicate(&mut p)?;
    assert_eq!(
        p.clips.iter().map(|c| c.id).collect::<Vec<_>>(),
        [4, 5, ids[0], ids[1]]
    );
    assert_eq!(p.clips[2].in_ms, 500);
    assert_eq!(p.clips[3].in_ms, 5500);
    let copy = Bundle::capture(&p, &[7, 6])?;
    p.remove_items(&[7, 6])?;
    assert_eq!(p.overlays.len(), 1);
    assert_eq!(p.sounds.len(), 0);
    copy.paste(&mut p, 100)?;
    assert_eq!(p.overlays[1].at_ms, 150);
    assert_eq!(p.sounds[0].at_ms, 100);
    p.validate()
}

#[test]
fn unsupported_operations_never_partially_mutate_state() -> Result<()> {
    let mut p = original()?;
    let old = p.clone();
    for ids in [&[][..], &[4, 4], &[4, 336], &[1]] {
        assert!(Bundle::capture(&p, ids).is_err());
        assert!(p.remove_items(ids).is_err());
    }
    let payload = Bundle::capture(&p, &[4, 6])?;
    for at in [-1, 5001, i64::MAX] {
        assert!(payload.paste(&mut p, at).is_err());
    }
    assert!(payload.paste_grade(&mut p, &[5, 8]).is_err());
    assert_eq!(old, p);
    p.media[0].duration_ms = DAY;
    p.clips[1].out_ms = DAY;
    p.clips[1].in_ms = 2000;
    p.validate()?;
    let maxed = p.clone();
    assert!(payload.paste(&mut p, 2400).is_err());
    assert_eq!(p, maxed);
    Ok(())
}

#[test]
fn split_sound_and_layers_at_timeline_time_retains_media_position() -> Result<()> {
    let mut p = original()?;
    p.sounds[0].fade_in_ms = 130;
    p.sounds[0].fade_out_ms = 100;
    let old = p.clone();
    for (id, time) in [
        (6, 349),
        (6, 950),
        (7, 400),
        (8, 4600),
        (4, 2030),
        (99, 890),
    ] {
        assert!(p.split_item(id, time).is_err());
    }
    assert_eq!(old, p);
    let audio = p.split_item(6, 530)?;
    let a = &p.sounds[0];
    let b = &p.sounds[1];
    assert_eq!(
        (a.at_ms, a.in_ms, a.out_ms, a.fade_in_ms, a.fade_out_ms),
        (350, 1500, 1680, 130, 0)
    );
    assert_eq!(
        (
            b.id,
            b.at_ms,
            b.in_ms,
            b.out_ms,
            b.fade_in_ms,
            b.fade_out_ms
        ),
        (audio, 530, 1680, 2100, 0, 100)
    );
    let title = p.split_item(7, 1300)?;
    assert_eq!(p.overlays[0].duration_ms, 900);
    assert_eq!(p.overlays[1].id, title);
    assert_eq!(p.overlays[1].duration_ms, 300);
    assert_eq!(p.overlays[1].text.as_deref(), Some("Kayak"));
    let gif = p.split_item(8, 2193)?;
    assert_eq!(p.overlays[3].id, gif);
    assert_eq!(p.overlays[3].offset_ms, 393);
    p.split_item(gif, 2300)?;
    assert_eq!(p.overlays[4].offset_ms, 500);
    assert_eq!(p.clips, old.clips);
    p.validate()
}

#[test]
fn marker_notes_stay_at_their_time_and_remain_accessible_after_shortening() -> Result<()> {
    let mut p = original()?;
    let b = p.set_marker(4800, "Closing line")?;
    let a = p.set_marker(0, "Opening")?;
    assert_eq!(p.set_marker(0, "  First view  ")?, a);
    assert_eq!(p.markers.len(), 2);
    assert_eq!(p.markers[0].label, "First view");
    let unchanged = p.clone();
    assert!(p.set_marker(5001, "Beyond").is_err());
    assert!(p.set_marker(123, &"x".repeat(121)).is_err());
    assert!(p.move_marker(a, 4800).is_err());
    assert_eq!(unchanged, p);
    p.move_marker(a, 1390)?;
    p.remove(5)?;
    assert_eq!(p.markers[1].at_ms, 4800);
    p.validate()?;
    p.remove(b)?;
    assert_eq!(p.markers.len(), 1);
    assert_eq!(p.markers[0].at_ms, 1390);
    let mut broken = p.clone();
    broken.markers[0].id = 4;
    assert!(broken.validate().is_err());
    p.validate()
}

#[test]
fn video_layer_keeps_grading_and_audio_across_projects() -> Result<()> {
    let mut p = original()?;
    let id = p.add_overlay(Some(1), None, 500, 1000);
    *p.grade_mut(id).unwrap() = *p.grade(4).unwrap();
    p.overlays.last_mut().unwrap().offset_ms = 2700;
    p.overlays.last_mut().unwrap().volume = 0.35;
    p.validate()?;
    let mut q = Project::new("New");
    let v = q.import(asset("New.mov", Kind::Video));
    let target = q.append(v, 0, Some(5000))?;
    let copy = Bundle::capture(&p, &[id])?;
    copy.paste_grade(&mut q, &[target])?;
    let pasted = copy.paste(&mut q, 2000)?[0];
    assert_eq!(q.grade(pasted), q.grade(target));
    assert_eq!(
        q.media(q.grade(pasted).unwrap().lut.unwrap())?.name(),
        "camera.cube"
    );
    assert_eq!(q.overlays[0].offset_ms, 2700);
    assert_eq!(q.overlays[0].volume, 0.35);
    assert_eq!(q.clips.len(), 1);
    q.validate()
}

#[test]
fn feedback_tracks_the_same_frame_after_split_reorder_trim_and_speed() -> Result<()> {
    use fjordcut::feedback::{Status, Target};
    let mut p = original()?;
    let mut target = Target::capture(&p, None, Some(1301), None)?;
    target.pin = Some([0.75, 0.25]);
    let first = p.comment(target, "Litt mer farge her")?;
    let second = p.comment(
        Target::capture(&p, None, Some(500), Some(3100))?,
        "Litt kortere",
    )?;
    let id = p.split(1200)?;
    assert_eq!(p.feedback[0].target.first.item_id, id);
    assert_eq!(p.feedback[0].target.first.source_ms(), Some(3102));
    assert_eq!(p.feedback[0].target.locate(&p).unwrap().at_ms, 1301);
    assert_eq!(p.feedback[1].target.locate(&p).unwrap().end_ms, Some(3100));
    p.reorder(id, 0)?;
    assert_eq!(p.feedback[0].target.locate(&p).unwrap().at_ms, 101);
    p.clips[0].speed = 0.5;
    assert_eq!(p.feedback[0].target.locate(&p).unwrap().at_ms, 404);
    p.clips[0].in_ms = 3101;
    assert_eq!(p.feedback[0].target.locate(&p).unwrap().at_ms, 2);
    p.clips[0].in_ms = 3103;
    assert_eq!(p.feedback[0].target.locate(&p), None);
    p.reply(first, "Fjernet delen med overeksponering", true)?;
    assert_eq!(p.feedback[0].status, Status::Answered);
    p.reply(first, "Litt lenger likevel", false)?;
    assert_eq!(p.feedback[0].status, Status::Open);
    assert_eq!(p.feedback[0].messages.len(), 3);
    p.note_mut(second)?.status = Status::Done;
    p.remove(second)?;
    assert_eq!(p.feedback.len(), 1);
    p.validate()
}

#[test]
fn feedback_is_occurrence_specific_and_keeps_mixed_track_positions() -> Result<()> {
    use fjordcut::feedback::Target;
    let mut p = original()?;
    let clip = p.clips[0].id;
    let duplicate = Bundle::capture(&p, &[clip])?.duplicate(&mut p)?[0];
    p.comment(
        Target::capture(&p, Some(clip), None, None)?,
        "Play the whole clip",
    )?;
    p.remove(clip)?;
    assert!(p.position(duplicate).is_some());
    assert!(p.feedback[0].target.locate(&p).is_none());
    let layer = p.add_overlay(Some(p.clips[0].media), None, 400, 1000);
    p.overlays[2].offset_ms = 930;
    for id in [p.sounds[0].id, p.overlays[0].id, layer] {
        p.comment(Target::capture(&p, Some(id), Some(800), None)?, "Fix it")?;
        let rhs = p.split_item(id, 600)?;
        let target = &p.feedback.last().unwrap().target;
        assert_eq!(target.first.item_id, rhs);
        assert_eq!(target.locate(&p).unwrap().at_ms, 800);
    }
    assert_eq!(p.feedback[3].target.first.source_ms(), Some(1330));
    p.overlays.last_mut().unwrap().at_ms = 1700;
    assert_eq!(p.feedback[3].target.locate(&p).unwrap().at_ms, 1900);
    let bad = [
        (Some(clip), None, None),
        (None, None, None),
        (None, Some(60), Some(20)),
        (None, Some(-1), None),
        (None, Some(p.duration()), None),
    ];
    for (id, at, end) in bad {
        assert!(Target::capture(&p, id, at, end).is_err());
    }
    let mut point = Target::capture(&p, None, Some(0), None)?;
    point.pin = Some([1.01, 0.]);
    assert!(p.comment(point, "Outside").is_err());
    assert!(
        p.comment(Target::capture(&p, None, Some(0), None)?, "   ")
            .is_err()
    );
    p.validate()
}

#[test]
fn feedback_round_trips_a_frame_in_slow_motion_and_saved_history() -> Result<()> {
    use fjordcut::{
        feedback::{Status, Target},
        store::Store,
    };
    let mut p = original()?;
    p.clips[0].speed = 0.25;
    for at in [0, 1, 2, 3, 319, 4901, 15999] {
        let target = Target::capture(&p, None, Some(at), None)?;
        assert_eq!(target.locate(&p).unwrap().at_ms, at);
    }
    let folder = tempfile::tempdir()?;
    let store = Store::new(&folder.path().join("Review.fjord"))?;
    let id = p.comment(Target::capture(&p, None, Some(803), None)?, "Longer")?;
    store.create(p.clone())?;
    p.reply(id, "Extended", true)?;
    store.save(1, p)?;
    let result = store.load()?;
    assert_eq!(result.project.feedback[0].status, Status::Answered);
    assert_eq!(result.project.feedback[0].messages[1].text, "Extended");
    let reverted = store.history(2, false, |_| Ok(()))?;
    assert_eq!(reverted.project.feedback[0].status, Status::Open);
    Ok(())
}
