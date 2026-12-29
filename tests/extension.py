"""Use a real Fjordcut window and its generated Claude bundle, without a Claude account."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import zipfile

from catalog import fixtures as music_fixtures
from feedback import background
from workflow import Client


def check_host_streams(node, server, state):
    # Claude's embedded Node supplies JS streams, not the host's file descriptors.
    # Keep the worker's input open until we get a reply through its output.
    host = """
        const { Worker } = require("node:worker_threads");
        const worker = new Worker(process.argv[1], { stdin: true, stdout: true });
        worker.stdout.pipe(process.stdout);
        worker.stdout.once("data", () => worker.stdin.end());
        worker.stdin.write(process.argv[2] + "\\n");
    """
    request = dict(jsonrpc="2.0", id=0, method="initialize", params=dict(protocolVersion="2025-11-25"))
    result = subprocess.run([node, "-e", host, str(server), json.dumps(request)],
                            stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=10,
                            env=dict(os.environ, FJORDCUT_STATE_DIR=str(state)), check=True)
    assert result.stdout, "No initialize response through the host's Node streams"
    reply = json.loads(result.stdout)
    assert reply["id"] == 0 and reply["result"]["serverInfo"]["name"] == "fjordcut"


class Extension(Client):
    def __init__(self, exe, state):
        package = state/"extensions/Fjordcut.mcpb"
        with zipfile.ZipFile(package) as bundle:
            entry = json.loads(bundle.read("manifest.json"))["server"]
            assert Path(json.loads(bundle.read("server/fjordcut.json"))) == exe
            assert entry["mcp_config"] == dict(command="node", args=["${__dirname}/server/index.js"])
            installed = state/"Claude/Claude Extensions/local.mcpb.fjordcut.fjordcut"
            bundle.extractall(installed)
            self.server = installed/entry["entry_point"]
        self.node = shutil.which("node")
        command = [self.node, self.server] if self.node else [exe, "mcp", "--desktop"]
        if not self.node:
            print("No Node installed, testing the desktop server without the launcher.")
        self.proc = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     text=True, env=dict(os.environ, FJORDCUT_STATE_DIR=str(state),
                                                         FJORDCUT_MUSIC_FIXTURES=str(state)))
        self.seq = 0
        self.state = None


def check_extension(exe, root, folder, client, env):
    state = folder/"Claude test ø"
    state.mkdir()
    songs = music_fixtures(state)
    (state/"preferences.json").write_text(json.dumps(dict(automatic_updates=False)))
    selected = "Sjøen dag 2.fjord"
    movies = folder/"Mine filmer"
    movies.mkdir()
    shortcut = folder/"Snarvei"
    shortcut.symlink_to(movies, target_is_directory=True)
    project = movies/selected
    video = movies/"Sjøen.mov"
    shutil.copyfile(root/"sky.mov", video)
    relative = str(project.relative_to(root))
    client.call("create_project", project=relative)
    client.call("import_media", project=relative, revision=1, paths=[str(video.relative_to(root))])
    config = dict(env, FJORDCUT_SMOKE_MODE="extension", FJORDCUT_STATE_DIR=str(state))
    # Open through an alias to the folder, never a symlink to the film itself.
    with subprocess.Popen([exe, shortcut/selected], env=config) as gui:
        def wait(name):
            deadline = time.monotonic() + 15
            while not (folder/name).exists():
                assert gui.poll() is None and time.monotonic() < deadline, name
                time.sleep(0.05)

        wait(state.relative_to(folder)/"extensions/Fjordcut.mcpb")
        for directory in [folder, movies]:
            assert not (directory/".codex").exists() and not (directory/".mcp.json").exists()
        with Extension(exe, state) as claude:
            wait("sharing")
            shared = claude.call("get_shared_project")
            assert shared["project"] == selected and str(folder) not in json.dumps(shared)
            movie = dict(project=selected, share_id=shared["share_id"])
            snap = claude.call("get_project", **shared, limit=0)
            assert snap["media_count"] == 1 and snap["revision"] == 2
            assert snap["music_catalog"] is False
            assert snap["project_ref"] == shared["project_ref"]
            wrong = dict(movie, project_ref="another-movie", limit=0)
            assert claude.request("tools/call", dict(name="get_project", arguments=wrong))["isError"]
            result = claude.call("edit_timeline", **movie, revision=2, edits=[
                dict(op="append", media=1), dict(op="format", name="From Claude", mobile="fill"),
                dict(op="transform", id=2, subject=[0.08, 0.12])])
            assert result["revision"] == 3
            wait("history")
            after = claude.call("get_project", **movie, limit=0)
            assert after["revision"] == 5 and after["clip_count"] == 1
            edited = claude.call("get_project", **movie)["project"]
            assert edited["aspect"] == "portrait" and edited["clips"][0]["pan_x"] == -1
            assert "create_project" not in claude.tools and "export_video" not in claude.tools
            assert {"track_subject", "tracking_status", "cancel_tracking", "apply_tracking"} <= set(claude.tools)
            args = dict(movie, revision=5, id=2, at_ms=600)
            assert claude.call("track_subject", **args)["status"] == "select_subject"
            pending_track = claude.call("track_subject", **args, subject=[0.16, 0.24])["tracking_id"]
            claude.call("preview_timeline", **movie, times_ms=[0])
            pending = background(claude, **movie, editor_only=True)
            assert claude.request("ping", {}) == {}
            (folder/"stop").touch()
            wait("stopped")
            reply = json.loads(claude.proc.stdout.readline())
            assert reply["id"] == pending and reply["result"]["isError"]
            assert claude.request("tools/call", dict(name="tracking_status",
                arguments=dict(share_id=movie["share_id"], tracking_id=pending_track)))["isError"]
            for name in ["get_shared_project", "get_project", "undo_redo"]:
                args = {} if name == "get_shared_project" else dict(movie)
                if name == "undo_redo":
                    args["revision"] = 5
                assert claude.request("tools/call", dict(name=name, arguments=args))["isError"]
            (folder/"reshare").touch()
            wait("reshared")
            next_share = claude.call("get_shared_project")
            assert next_share["share_id"] != movie["share_id"]
            share_id = next_share["share_id"]
            assert claude.request("tools/call", dict(name="apply_tracking", arguments=dict(
                project=selected, share_id=share_id, revision=5, tracking_id=pending_track)))["isError"]
            scan = claude.call("scan_footage", project=selected, revision=5,
                               share_id=share_id, vision=False)
            page = dict(scan_id=scan["scan_id"], offset=0, share_id=share_id)
            ready = claude.call("scan_status", **page, wait_ms=5000)
            assert ready["status"] == "complete" and ready["samples"] > 0
            client.call("edit_timeline", project=relative, revision=5,
                        edits=[dict(op="format", name="Folder edit")])
            # The old scan is still in memory when the project is replaced.
            late = claude.request("tools/call", dict(name="scan_status", arguments=page))
            (folder/"external").touch()
            wait("undone")
            assert claude.request("tools/call", dict(name="get_shared_project"))["isError"]
            (folder/"share-before-home").touch()
            wait("shared-before-home")
            last = claude.call("get_shared_project")
            summary = claude.call("get_project", **last, limit=0)
            assert summary["revision"] == 7 and summary["music_catalog"] is True
            movie = dict(project=selected, share_id=last["share_id"])
            page = claude.call("search_music", share_id=movie["share_id"], query="ambient", offset=12)
            track = page["tracks"][-1]["track_id"]
            assert track == songs[-1]["id"]
            song = claude.call("download_music", **movie, track_id=track, revision=7)
            assert song["revision"] == 8 and len(list((movies/"Free To Use").glob("*.mp3"))) == 1
            placed = claude.call("edit_timeline", **movie, revision=8,
                                 edits=[dict(op="music_sequence", media_ids=[song["media"]])])
            assert placed["revision"] == 9
            assert claude.call("get_project", **last, limit=0)["music_credits"] == song["music_credits"]
            for revision in [9, 10]:
                claude.call("undo_redo", **movie, revision=revision)
            assert claude.call("get_project", **last, limit=0)["media_count"] == 1
            job = claude.call("track_subject", **movie, revision=11, id=2, subject=[0.16, 0.24])
            token = dict(share_id=movie["share_id"], tracking_id=job["tracking_id"])
            assert claude.call("tracking_status", **token, wait_ms=10000)["status"] == "complete"
            saved = claude.call("apply_tracking", **token, project=selected, revision=11)
            assert saved["revision"] == 12
            assert claude.call("get_project", **last)["project"]["clips"][0]["tracking_points"] >= 2
            claude.call("undo_redo", **movie, revision=12)
            (folder/"home").touch()
            wait("returned")
            assert claude.request("tools/call", dict(name="get_project", arguments=last))["isError"]
            assert claude.request("tools/call", dict(name="get_shared_project"))["isError"]
        (folder/"done").touch()
        assert gui.wait(timeout=10) == 0
        assert late["isError"] and all(p["type"] != "image" for p in late["content"]), \
            "Cached footage returned after an external edit"
    # Claude can start the extension even when the editor is closed.
    if claude.node:
        check_host_streams(claude.node, claude.server, state)
    after = client.call("get_project", project=relative, limit=0)
    assert after["revision"] == 13 and after["clip_count"] == 1
    client.call("undo_redo", project=relative, revision=13)
    assert client.call("get_project", project=relative, limit=0)["clip_count"] == 0
    print("Pass: ChatGPT setup, Claude install detection, sharing, edit, preview, revoke, folder sync, music opt-in, undo and Home.", flush=True)
