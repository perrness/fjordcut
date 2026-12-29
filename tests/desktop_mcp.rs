// Exercise the same entry point as the installed extension, before any editor is open.
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn extension_connects_without_granting_access_to_a_folder() -> Result<()> {
    let state = tempfile::tempdir()?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_fjordcut"))
        .args(["mcp", "--desktop"])
        .env("FJORDCUT_STATE_DIR", state.path())
        .current_dir(state.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    for (id, (method, params)) in [
        ("initialize", json!({"protocolVersion":"2025-11-25"})),
        ("notifications/initialized", json!({})),
        ("tools/list", json!({})),
        ("tools/call", json!({"name":"get_shared_project"})),
        (
            "tools/call",
            json!({"name":"create_project","arguments":{"project":"oops.fjord"}}),
        ),
        (
            "resources/read",
            json!({"uri":"fjordcut://feedback/oops.fjord"}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut message = json!({"jsonrpc":"2.0","method":method,"params":params});
        if !method.starts_with("notifications/") {
            message["id"] = json!(id);
        }
        writeln!(input, "{message}")?;
    }
    drop(input);
    let output = child.wait_with_output()?;
    assert!(output.status.success());
    let replies: Vec<Value> = std::str::from_utf8(&output.stdout)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    assert_eq!(replies.len(), 5);
    assert!(replies[0]["result"]["capabilities"]["resources"].is_null());
    let tools = replies[1]["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "get_shared_project"));
    assert!(tools.iter().any(|t| t["name"] == "edit_timeline"));
    for name in [
        "track_subject",
        "tracking_status",
        "cancel_tracking",
        "apply_tracking",
    ] {
        assert!(tools.iter().any(|t| {
            t["name"] == name
                && t["inputSchema"]["required"]
                    .as_array()
                    .is_some_and(|fields| fields.contains(&json!("share_id")))
        }));
    }
    assert!(!tools.iter().any(|t| t["name"] == "list_files"));
    assert_eq!(replies[2]["result"]["isError"], true);
    assert!(
        replies[2]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Share movie")
    );
    assert_eq!(replies[3]["result"]["isError"], true);
    assert!(replies[4]["error"].is_object());
    assert!(!state.path().join("oops.fjord").exists());
    Ok(())
}
