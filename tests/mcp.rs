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
    assert_eq!(tools.len(), 27);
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
