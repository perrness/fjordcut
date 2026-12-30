use anyhow::Result;
use fjordcut::mcp::Server;
use serde_json::{Value, json};
use std::io::Cursor;

fn send(s: &mut Server, messages: &[Value]) -> Result<Vec<Value>> {
    let mut buf = vec![];
    let lines = messages
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    s.run(Cursor::new(lines), &mut buf)?;
    Ok(std::str::from_utf8(&buf)?
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect())
}

fn call(s: &mut Server, name: &str, args: Value) -> Value {
    let res=send(s,&[json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":name,"arguments":args},"id":7})]).unwrap();
    let data = &res[0]["result"];
    let body = data["content"][0]["text"].as_str().unwrap();
    if data["isError"] == true {
        json!({"error":body})
    } else {
        serde_json::from_str(body).unwrap()
    }
}

fn init(s: &mut Server) -> Result<()> {
    let replies = send(
        s,
        &[
            json!({"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":"2025-06-18"},"id":1}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","method":"tools/list","id":2}),
            json!({"jsonrpc":"2.0","method":"ping","id":"P"}),
        ],
    )?;
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
    let tools = replies[1]["result"]["tools"].as_array().unwrap();
    let music = tools
        .iter()
        .find(|t| t["name"] == "analyze_music")
        .expect("analyze_music");
    assert_eq!(music["annotations"]["readOnlyHint"], true);
    let timeline = tools.iter().find(|t| t["name"] == "edit_timeline").unwrap();
    let grade = timeline["inputSchema"]["properties"]["edits"]["items"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|op| op["properties"]["op"]["const"] == "grade")
        .unwrap();
    assert!(
        grade["description"]
            .as_str()
            .unwrap()
            .contains("unlocked video layers")
    );
    assert_eq!(tools.len(), 31);
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        assert_eq!(
            tool["annotations"]["openWorldHint"],
            matches!(name, "search_music" | "download_music"),
            "{name}"
        );
    }
    for name in [
        "search_music",
        "download_music",
        "transcribe_timeline",
        "transcription_status",
        "add_subtitles",
        "cancel_transcription",
        "track_subject",
        "tracking_status",
        "cancel_tracking",
        "apply_tracking",
    ] {
        assert!(tools.iter().any(|t| t["name"] == name));
    }
    assert!(tools.iter().all(|t| t["inputSchema"]["type"] == "object"));
    assert_eq!(replies[2]["id"], "P");
    Ok(())
}

#[test]
fn catalog_rejects_invalid_requests_before_contacting_the_service() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = Server::new(dir.path())?;
    init(&mut s)?;
    let file = "Øy i havet.fjord";
    call(&mut s, "create_project", json!({"project":file}));
    for args in [
        json!({"limit":0}),
        json!({"related_to":"../../folder"}),
        json!({"query":"travel", "related_to":"a8b1287b-292b-48ea-ab9c-6a4c750ab749"}),
        json!({"url":"https://example.org"}),
    ] {
        assert!(call(&mut s, "search_music", args)["error"].is_string());
    }
    for (revision, id) in [(1, "../song"), (2, "a8b1287b-292b-48ea-ab9c-6a4c750ab749")] {
        let args = json!({"project":file,"revision":revision,"track_id":id});
        assert!(call(&mut s, "download_music", args)["error"].is_string());
    }
    let saved = call(&mut s, "get_project", json!({"project":file}));
    assert_eq!(saved["revision"], 1);
    assert_eq!(saved["project"]["media"], json!([]));
    assert_eq!(std::fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}

#[test]
fn edits_are_atomic_and_revisioned_across_clients() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = Server::new(dir.path())?;
    init(&mut s)?;
    let file = json!({"project":"Vlog.fjord"});
    assert_eq!(call(&mut s, "create_project", file.clone())["revision"], 1);
    let invalid = json!({"project":"Vlog.fjord","revision":1,"edits":[
        {"op":"format","name":"Endret"},{"op":"remove","id":42}
    ]});
    assert!(call(&mut s, "edit_timeline", invalid)["error"].is_string());
    let info = call(&mut s, "get_project", file.clone());
    assert_eq!(info["revision"], 1);
    assert_eq!(info["project"]["name"], "Vlog");
    let edits = json!({"project":"Vlog.fjord","revision":1,"edits":[
        {"op":"add_overlay","text":"Ålesund","duration_ms":1000,"at_ms":123},
        {"op":"add_overlay","text":"Bergen","duration_ms":1200,"at_ms":0}
    ]});
    assert_eq!(call(&mut s, "edit_timeline", edits.clone())["revision"], 2);
    assert!(call(&mut s, "edit_timeline", edits)["error"].is_string());
    let sorted = call(
        &mut s,
        "list_library",
        json!({"project":"Vlog.fjord","category":"text","sort":"timeline"}),
    );
    assert_eq!(sorted["items"][0]["name"], "Bergen");
    assert_eq!(
        call(
            &mut s,
            "undo_redo",
            json!({"project":"Vlog.fjord","revision":2})
        )["revision"],
        3
    );
    assert_eq!(
        call(&mut s, "get_project", file)["project"]["overlays"],
        json!([])
    );
    Ok(())
}

#[test]
fn layer_edits_use_the_same_stack_as_the_editor_and_obey_locks() -> Result<()> {
    use fjordcut::{model::Project, store::Store};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Lag.fjord");
    let mut expected = Project::new("Lag");
    let bottom = expected.layers[0].id;
    Store::new(&path)?.create(expected.clone())?;
    let mut s = Server::new(dir.path())?;
    init(&mut s)?;
    let edit = |s: &mut Server, revision: u64, edits: Value| {
        call(
            s,
            "edit_timeline",
            json!({"project":"Lag.fjord", "revision":revision, "edits":edits}),
        )
    };
    let top = expected.add_layer();
    expected.rename_layer(top, "Skilt")?;
    let result = edit(&mut s, 1, json!([{"op":"add_layer","name":"Skilt"}]));
    assert_eq!(result["created_ids_by_edit"], json!([top]));
    let a = expected.add_overlay_to(top, None, Some("Øya".into()), 400, 2000)?;
    let b = expected.add_overlay_to(bottom, None, Some("Havn".into()), 20, 500)?;
    expected.lock_layer(top, true)?;
    let result = edit(
        &mut s,
        2,
        json!([
            {"op":"add_overlay","layer_id":top,"text":"Øya","at_ms":400,"duration_ms":2000},
            {"op":"add_overlay","layer_id":bottom,"text":"Havn","at_ms":20,"duration_ms":500},
            {"op":"set_layer","layer_id":top,"locked":true}
        ]),
    );
    assert_eq!(result["created_ids_by_edit"], json!([a, b, null]));
    assert_eq!(Store::new(&path)?.load()?.project, expected);
    let rows = call(
        &mut s,
        "get_project",
        json!({"project":"Lag.fjord","track":"layers","offset":1}),
    );
    assert_eq!(rows["layers"], json!([expected.layer(top)?]));
    let blocked = edit(
        &mut s,
        3,
        json!([
            {"op":"copy", "ids":[b]},
            {"op":"paste", "at_ms":0, "layer_id":top}
        ]),
    );
    assert!(blocked["error"].is_string());
    for op in [
        json!({"op":"remove","id":a}),
        json!({"op":"move","id":a,"at_ms":50}),
        json!({"op":"split","id":a,"at_ms":500}),
        json!({"op":"overlay","id":a,"text":"Locked"}),
        json!({"op":"move_to_layer","id":b,"layer_id":top}),
        json!({"op":"move_layer","layer_id":top,"index":0}),
        json!({"op":"remove_layer","layer_id":top}),
        json!({"op":"add_overlay","layer_id":99,"text":"?","at_ms":0,"duration_ms":100}),
    ] {
        let failed = edit(&mut s, 3, json!([{"op":"add_layer"}, op]));
        assert!(failed["error"].is_string(), "{op}");
    }
    assert_eq!(Store::new(&path)?.load()?.project, expected);
    let moved = edit(
        &mut s,
        3,
        json!([
            {"op":"set_layer","layer_id":top,"locked":false},
            {"op":"move_layer","layer_id":top,"index":0},
            {"op":"move_to_layer","id":a,"layer_id":bottom},
            {"op":"overlay","id":a,"layer":1},
            {"op":"set_layer","layer_id":top,"name":"Tomt"}
        ]),
    );
    assert_eq!(moved["revision"], 4);
    expected.lock_layer(top, false)?;
    expected.move_layer(top, 0)?;
    expected.move_to_layer(a, bottom)?;
    expected.reorder_overlay(a, 1)?;
    expected.rename_layer(top, "Tomt")?;
    assert_eq!(expected.overlays[1].id, a);
    assert_eq!(Store::new(&path)?.load()?.project, expected);
    edit(&mut s, 4, json!([{"op":"remove_layer","layer_id":bottom}]));
    assert!(Store::new(&path)?.load()?.project.overlays.is_empty());
    call(
        &mut s,
        "undo_redo",
        json!({"project":"Lag.fjord","revision":5}),
    );
    assert_eq!(Store::new(&path)?.load()?.project, expected);
    let pasted = edit(
        &mut s,
        6,
        json!([
            {"op":"copy", "ids":[a]},
            {"op":"paste", "at_ms":0, "layer_id":top}
        ]),
    );
    assert_eq!(pasted["revision"], 7, "{pasted}");
    let copy = Store::new(&path)?.load()?.project;
    assert_eq!(copy.layers, expected.layers);
    assert_eq!(copy.overlays[0].text.as_deref(), Some("Øya"));
    assert_eq!(copy.overlays[0].at_ms, 0);
    assert_eq!(copy.overlays[0].layer_id, top);
    assert_eq!(&copy.overlays[1..], expected.overlays.as_slice());
    Ok(())
}

#[test]
fn mobile_edit_centres_the_subject_after_zoom_in_one_undo_step() -> Result<()> {
    use fjordcut::{
        model::{Kind, Media, Project},
        store::Store,
    };
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Båt på sjøen.mov");
    std::fs::write(&path, [])?;
    let path = path.canonicalize()?;
    #[cfg(windows)]
    let path = dunce::simplified(&path).to_owned();
    let mut p = Project::new("Film");
    let video = p.import(Media {
        id: 0,
        path,
        kind: Kind::Video,
        duration_ms: 4000,
        width: 1920,
        height: 1080,
        fps: 25.,
        has_audio: false,
        music: false,
        freetouse: None,
        prepared: false,
        sample: None,
    });
    let id = p.append(video, 0, Some(2000))?;
    p.append(video, 2000, None)?;
    let project = "Film.fjord";
    let store = Store::new(&dir.path().join(project))?;
    store.create(p.clone())?;
    let mut s = Server::new(dir.path())?;
    init(&mut s)?;
    for invalid in [
        json!({"op":"transform","id":id,"subject":[1.1,0.5]}),
        json!({"op":"transform","id":id,"subject":[0.1,0.5],"pan_y":0.2}),
        json!({"op":"transform","id":id,"subject":[0.1,0.5],"fill":false}),
        json!({"op":"format","aspect":"landscape","mobile":"fit"}),
    ] {
        let result = call(
            &mut s,
            "edit_timeline",
            json!({"project":project,"revision":1,
            "edits":[{"op":"format","mobile":"fill"}, invalid]}),
        );
        assert!(result["error"].is_string(), "{result}");
        assert_eq!(store.load()?.project, p);
    }
    let result = call(
        &mut s,
        "edit_timeline",
        json!({"project":project,"revision":1,"edits":[
            {"op":"format","mobile":"fill"},
            {"op":"transform","id":id,"zoom":2,"subject":[0.25,0.625]}
        ]}),
    );
    assert_eq!(result["revision"], 2, "{result}");
    let edited = store.load()?.project;
    assert_eq!(edited.aspect.label(), "9:16");
    assert!(edited.clips.iter().all(|c| c.fill));
    let first = &edited.clips[0];
    assert!((first.pan_x + 256. / 431.).abs() < 1e-9);
    assert_eq!(first.pan_y, 0.5);
    assert_eq!(edited.clips[1].pan_x, 0.);
    assert_eq!(
        call(&mut s, "undo_redo", json!({"project":project,"revision":2}))["revision"],
        3
    );
    assert_eq!(store.load()?.project, p);
    Ok(())
}

#[test]
fn root_confines_projects_and_media_including_symlinks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    let mut s = Server::new(dir.path())?;
    init(&mut s)?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(other.path(), dir.path().join("alias"))?;
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/j", "alias"])
            .arg(other.path())
            .current_dir(dir.path())
            .status()?;
        assert!(status.success());
        for file in [
            r"C:drive.fjord",
            "aux.fjord",
            "media:edit.fjord",
            r"..\outside.fjord",
        ] {
            assert!(call(&mut s, "create_project", json!({"project":file}))["error"].is_string());
        }
    }
    for file in ["../no.fjord", "alias/no.fjord", "/tmp/no.fjord", "no.png"] {
        assert!(call(&mut s, "create_project", json!({"project":file}))["error"].is_string());
    }
    assert!(!other.path().join("no.fjord").exists());
    assert!(call(&mut s, "list_files", json!({"folder":".."}))["error"].is_string());
    assert!(call(&mut s, "inspect_media", json!({"path":"/etc/passwd"}))["error"].is_string());
    for path in ["../song.wav", "alias/song.wav", "/tmp/song.wav"] {
        assert!(call(&mut s, "analyze_music", json!({"path":path}))["error"].is_string());
    }
    Ok(())
}
