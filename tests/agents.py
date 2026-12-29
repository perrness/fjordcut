"""Real desktop input with private stub clients. Never launch a real model."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from unittest.mock import patch
from workflow import Client

CLIENT = r'''#!/usr/bin/python3
import json, os, pathlib, sys, time
folder = pathlib.Path(os.environ["FJORDCUT_SMOKE_DIR"])
mode = os.environ["FJORDCUT_SMOKE_MODE"]
args = sys.argv[1:]
text = sys.stdin.read()
if mode.startswith("batch-image-"):
    import base64
    if "--image" in args:
        image = pathlib.Path(args[args.index("--image")+1]).read_bytes()
    else:
        blocks = json.loads(text)["message"]["content"]
        text = blocks[0]["text"]
        assert blocks[1]["source"]["media_type"] == "image/jpeg"
        image = base64.b64decode(blocks[1]["source"]["data"])
        assert args[args.index("--input-format")+1] == "stream-json"
        assert args[args.index("--output-format")+1] == "stream-json"
    assert image.startswith(bytes([255,216])) and image.endswith(bytes([255,217]))
    assert "Attached thumbnails" in text
else:
    assert "--image" not in args and "--input-format" not in args and "Attached thumbnails" not in text
assert not any("Litt" in arg or "Mer farge" in arg for arg in args)
assert "sky.mov" not in text and "batch.fjord" not in text and str(folder) not in text
assert pathlib.Path.cwd() != folder
assert not any(key in os.environ for key in ("ANTHROPIC_API_KEY", "OPENAI_API_KEY"))
notes = json.loads(text.splitlines()[-1])
if mode=="batch-stop-sharing":
    if not (folder/"invoked").exists():
        assert len(notes)==20
        (folder/"invoked").write_text("codex")
        deadline=time.monotonic()+8
        while not (folder/"stopped").exists():
            assert time.monotonic() < deadline
            time.sleep(.02)
    else:
        assert len(notes)==1
        (folder/"second-page").touch()
    data=dict(answers=[dict(id=n["id"],reply="OK",changes=[]) for n in notes])
    pathlib.Path(args[args.index("--output-last-message")+1]).write_text(json.dumps(data))
    sys.exit(0)
if mode=="batch-page-change":
    if (folder/"invoked").exists():
        (folder/"late").touch()
        sys.exit(1)
    assert len(notes)==20
    (folder/"invoked").write_text("codex")
    file=folder/"batch.fjord"
    doc=json.loads(file.read_text())
    doc["project"]["name"]="External edit"
    file.write_text(json.dumps(doc))
    data=dict(answers=[dict(id=n["id"],reply="OK",changes=[]) for n in notes])
    pathlib.Path(args[args.index("--output-last-message")+1]).write_text(json.dumps(data))
    sys.exit(0)
if mode=="batch-home":
    assert len(notes)==20 and all(n["text"]=="Next page" for n in notes[2:])
    with (folder/"invoked").open("x") as f:f.write("codex")
    time.sleep(15)
    (folder/"late").touch()
    sys.exit(1)
assert [note["text"] for note in notes] == ["Litt lenger.", "Mer farge."]
assert all(abs(a-b)<0.001 for a,b in zip(notes[0]["pin"], [0.6, 0.4]))
assert notes[0]["at_ms"] == 400 and notes[0]["source_ms"] == 500
assert notes[0]["out_ms"] == 1300 and notes[1]["saturation"] == 1
assert notes[1]["at_ms"] == 850
codex = pathlib.Path(sys.argv[0]).name == "codex"
if codex:
    assert args[0] == "exec" and "--ephemeral" in args and "--ignore-user-config" in args
    assert args[args.index("--sandbox")+1] == "read-only"
    assert all(("--disable", k) in zip(args,args[1:]) for k in ("shell_tool", "view_image", "apps"))
    schema = json.loads(pathlib.Path(args[args.index("--output-schema")+1]).read_text())
else:
    assert "--print" in args and "--restricted" in args and "--strict-mcp-config" in args
    assert args[args.index("--tools")+1] == "" and "--no-session-persistence" in args
    schema = json.loads(args[args.index("--json-schema")+1])
assert schema["additionalProperties"] is False and schema["required"] == ["answers"]
assert "saturation_delta" in schema["properties"]["answers"]["items"]["properties"]["changes"]["items"]["properties"]["field"]["enum"]
assert "saturation_delta" in text
with (folder/"invoked").open("x") as f:
    f.write("codex" if codex else "claude")
if mode=="batch-inplace":
    file=folder/"batch.fjord"
    inode=file.stat().st_ino
    document=json.loads(file.read_text())
    assert document["revision"]==5
    document["project"]["name"]="External edit"
    file.write_text(json.dumps(document))
    assert file.stat().st_ino==inode
if mode in ("batch-cancel","batch-stale"):
    time.sleep(15)
    (folder/"late").touch()
answers = [dict(id=n["id"], reply="Updated", changes=[dict(field=k,value=v)])
           for n,(k,v) in zip(notes,[("out_ms","1750"),("saturation_delta","0.14")])]
if mode == "batch-bad":
    answers.pop()
if mode=="batch-silent":
    answers[0]["changes"]=[dict(field="volume",value="0.4")]
if "list-change-" in mode:
    answers[0]["changes"][0]=["out_ms","1750"]
if "list-answer-" in mode:
    answers[0]=list(answers[0].values())
data = [answers] if "list-round-" in mode else dict(answers=answers)
if codex:
    text=json.dumps(data)
    if mode=="batch-duplicate-codex":
        text='{"answers":[],'+text[1:]
    pathlib.Path(args[args.index("--output-last-message")+1]).write_text(text)
else:
    if "--input-format" in args:
        print(json.dumps(dict(type="system")))
    text=json.dumps(dict(type="result",subtype="success",is_error=False,structured_output=data))
    if "list-event-" in mode:
        text=json.dumps(["result","success",False,data])
    if mode=="batch-duplicate-key-claude":
        text='{"is_error":true,'+text[1:]
    if mode=="batch-image-duplicate-key-claude":
        text=text.replace('"field": "out_ms"', '"field": "remove","field": "out_ms"')
    print(text)
    if mode=="batch-image-truncated-claude":
        print('{"type":')
    if mode=="batch-image-duplicate-claude":
        print(json.dumps(dict(type="result",subtype="error",is_error=True)))
'''


def check(exe, root, case):
    with tempfile.TemporaryDirectory(prefix="Fjord 'ø ", dir=root) as tmp:
        folder = Path(tmp).resolve()/"My trip"
        folder.mkdir()
        home = folder.parent/"home"
        client = "claude" if case.endswith("claude") else "codex"
        binaries = home/".local/bin"
        binaries.mkdir(parents=True)
        for name in ["codex", "claude"]:
            stub = binaries/name
            stub.write_text(CLIENT)
            stub.chmod(0o700)
        state = home/"state"
        state.mkdir()
        (state/"preferences.json").write_text(json.dumps({"english": case.endswith("claude")}))
        (folder/".codex").mkdir()
        codex = folder/".codex/config.toml"
        claude = folder/".mcp.json"
        codex.write_text("# keep\n[mcp_servers.existing]\ncommand = 'original'\n")
        other = dict(mcpServers=dict(existing=dict(command="original")))
        claude.write_text(json.dumps(other))
        shutil.copyfile(root/"sky.mov",folder/"sky.mov")
        env = dict(os.environ,HOME=str(home),CODEX_HOME=str(home/".codex"),
                   CLAUDE_CONFIG_DIR=str(home/".claude"),FJORDCUT_STATE_DIR=str(state),
                   FJORDCUT_SMOKE_DIR=str(folder),FJORDCUT_SMOKE_MODE="batch-"+case,
                   OPENAI_API_KEY="test-removed",ANTHROPIC_API_KEY="test-removed")
        p = dict(project="batch.fjord")
        with Client(exe,folder) as c:
            c.call("create_project",**p)
            c.call("import_media",**p,revision=1,paths=["sky.mov"])
            c.call("edit_timeline",**p,revision=2,edits=[dict(op="append",media=1,in_ms=100,out_ms=1300)])
            subprocess.run([exe, folder/"batch.fjord"],env=env,check=True,timeout=42)
            if case.startswith("conflict-"):
                copied = case.endswith("copy")
                chosen = "Recovery.fjord" if copied else p["project"]
                original = c.call("get_project",**p,compact=False)
                assert original["project"]["name"]=="External"
                assert len(original["project"]["media"])==1
                if copied:
                    assert not original["project"].get("feedback")
                    assert len(c.call("get_project",project=chosen,compact=False)["project"]["media"])==2
                note,=c.call("get_feedback",project=chosen)["notes"]
                assert note["text"]=="Litt lenger." and not note["agent"] and "pin" in note
                assert not (folder/"invoked").exists()
                print(f"Pass: interrupted comment restored after {case}.",flush=True)
                return
            if case=="image-stall":
                assert (folder/"preparing").is_file() and not (folder/"invoked").exists()
            else:
                assert (folder/"invoked").read_text()==client and not (folder/"late").exists()
            assert not (home/".codex").exists() and not (home/".claude").exists()
            registered = (folder/"registered").read_text()
            assert str(exe) in registered and str(folder) in registered and "original" in registered
            if client=="codex":
                assert "[mcp_servers.fjordcut]" in registered and "FJORDCUT_CLIENT" in registered
            else:
                entry=json.loads(registered)["mcpServers"]["fjordcut"]
                assert entry==dict(command=str(exe),type="stdio",args=["mcp","--root",str(folder)],
                                   env={"FJORDCUT_CLIENT":"Claude Code"})
            assert "# keep" in codex.read_text() and "original" in codex.read_text()
            assert "fjordcut" not in codex.read_text() and json.loads(claude.read_text())==other
            feedback=c.call("get_feedback",limit=30,**p)
            assert int((folder/"complete").read_text())==feedback["revision"]
            if case=="stop-sharing":
                assert (folder/"second-page").exists()
                assert feedback["revision"]==8 and len(feedback["notes"])==21
            elif case in ("home","page-change"):
                assert feedback["revision"]==6 and len(feedback["notes"])==21
            elif case=="history":
                assert feedback["revision"]==6 and not feedback["notes"]
                assert json.loads((folder/"batch.fjord").read_text())["project"]["name"]=="Recovered"
            elif case in ("codex","claude","image-codex","image-claude","import"):
                assert feedback["revision"]==(12 if case=="import" else 8) and not feedback["notes"]
                if case=="import":
                    saved=json.loads((folder/"batch.fjord").read_text())["project"]
                    assert [Path(m["path"]).name for m in saved["media"]]==["sky.mov","arrival.mov","departure.mov"]
                assert len(c.call("get_feedback",status="answered",**p)["notes"])==2
            else:
                assert len(feedback["notes"])==2
                assert feedback["notes"][0]["out_ms"]==1300 and feedback["notes"][1]["saturation"]==1
                assert feedback["revision"]==(6 if case=="stale" else 5)
                if case=="inplace":
                    assert json.loads((folder/"batch.fjord").read_text())["project"]["name"]=="External edit"
        print(f"Pass: project MCP setup, queued review and disconnect ({case}).",flush=True)


def check_skill(exe, root, client):
    with tempfile.TemporaryDirectory(prefix="Fjord Øy ", dir=root) as tmp:
        folder = Path(tmp).resolve()
        state = folder/"state"
        state.mkdir()
        (state/"preferences.json").write_text(json.dumps({"english": client == "claude"}))
        env = dict(os.environ, FJORDCUT_STATE_DIR=str(state), FJORDCUT_SMOKE_DIR=str(folder),
                   FJORDCUT_SMOKE_MODE="skill-"+client)
        with Client(exe, folder) as session:
            session.call("create_project", project="skill.fjord")
        before = (folder/"skill.fjord").read_bytes()
        subprocess.run([exe, folder/"skill.fjord"], env=env, check=True, timeout=42)
        assert (folder/"skill.fjord").read_bytes() == before
        assert not (folder/".codex").exists() and not (folder/".mcp.json").exists()
        assert not (folder/(".agents" if client == "claude" else ".claude")).exists()
        target = folder/(".claude" if client == "claude" else ".agents")/"skills/fjordcut"
        source = Path(__file__).resolve().parents[1]/"skills/fjordcut"
        for relative in ["SKILL.md", "agents/openai.yaml", "references/music.md"]:
            assert (target/relative).read_bytes() == (source/relative).read_bytes()
        print(f"Pass: optional Fjordcut skill in the movie folder ({client}).", flush=True)


def check_listening(exe, root, english, manual=False):
    from feedback import background

    def read_marker(file, gui):
        deadline = time.monotonic() + 15
        while not file.exists() or not file.stat().st_size:
            assert gui.poll() is None and time.monotonic() < deadline, file.name
            time.sleep(.03)
        return file.read_text()

    with tempfile.TemporaryDirectory(prefix="Watch ", dir=root) as tmp:
        folder = Path(tmp).resolve()
        state = folder/"state"
        state.mkdir()
        (state/"preferences.json").write_text(json.dumps(dict(english=english)))
        if manual:
            # Previously supported manual setup, without a client marker.
            config = json.dumps(dict(mcpServers=dict(fjordcut=dict(
                command=str(exe),args=["mcp","--root",str(folder)]))))
            (folder/".mcp.json").write_text(config)
        elif english:
            (folder/"previous").mkdir()
        sub = folder/"My trip"
        sub.mkdir()
        project = str((sub/'Øya "A".fjord').relative_to(folder))
        shutil.copyfile(root/"sky.mov",sub/"sky.mov")
        (folder/"project.txt").write_text(project)
        with patch.dict(os.environ, FJORDCUT_STATE_DIR=str(state)):
            client = Client(exe,folder)
        env = dict(os.environ, FJORDCUT_STATE_DIR=str(state), FJORDCUT_SMOKE_DIR=str(folder),
                   FJORDCUT_SMOKE_MODE="listen")
        with client as c:
            p = dict(project=project)
            c.call("create_project",**p)
            c.call("import_media",**p,revision=1,paths=["My trip/sky.mov"])
            changes=[dict(op="append",media=1,in_ms=100,out_ms=1300)]
            # Old clients can reopen agent messages. Fill the entire first page.
            if english:
                for i in range(12):
                    changes += [dict(op="comment",at_ms=420,text=f"Old question {i}"),
                                dict(op="resolve",id=i+3,done=False)]
            c.call("edit_timeline",**p,revision=2,edits=changes)
            previous=c.call("get_feedback",**p)["notes"]
            assert len(previous)==(12 if english else 0) and all(n["agent"] for n in previous)
            assert c.call("get_feedback",**p,editor_only=True,wait_ms=70)==dict(revision=3,notes=[])
            sibling=Path(project).name
            c.call("create_project",project=sibling)
            untouched=(folder/sibling).read_bytes()
            with subprocess.Popen([exe],env=env) as gui:
                prompt = read_marker(folder/"prompt.txt",gui)
                assert str(folder) not in prompt and "sky.mov" not in prompt
                assert prompt.startswith("Listen" if english else "Lytt")
                args = json.loads(prompt.split("\n")[1])
                assert args==dict(project=project,editor_only=True,wait_ms=45000)
                first = c.call("get_feedback",**args)
                note, = first["notes"]
                assert "next_offset" not in first
                assert first["revision"]==4 and note["text"]=="Litt lenger." and not note["agent"]
                assert note["at_ms"]==400 and note["pin"]==[.6,.4]
                c.call("edit_timeline",**p,revision=first["revision"],edits=[
                    dict(op="trim",id=note["item_id"],out_ms=1750),
                    dict(op="reply",id=note["id"],text="Forlenget.")])
                second = c.call("get_feedback",**args)
                follow, = second["notes"]
                assert second["revision"]==6 and follow["text"]=="Mer farge."
                assert follow["id"]==note["id"] and follow["turns"]==3 and not follow["agent"]
                c.call("edit_timeline",**p,revision=second["revision"],edits=[
                    dict(op="grade",id=follow["item_id"],saturation=1.14),
                    dict(op="reply",id=follow["id"],text="Justert.")])
                seq = background(c,project,editor_only=True)
                read_marker(folder/"waiting",gui)
                c.request("notifications/cancelled",dict(requestId=seq))
                assert c.request("ping",{})=={}
                assert gui.wait(timeout=8)==0
            assert c.call("get_feedback",**p,editor_only=True)==dict(revision=7,notes=[])
            old=c.call("get_feedback",**p)["notes"]
            assert [n["id"] for n in old]==[n["id"] for n in previous]
            assert (folder/sibling).read_bytes()==untouched
            if manual:
                assert (folder/".mcp.json").read_text()==config
            config=json.loads((folder/".mcp.json").read_text())
            assert config["mcpServers"]["fjordcut"]["args"]==["mcp","--root",str(folder)]
            assert not (sub/".mcp.json").exists()
        variant = "manual" if manual else ("EN" if english else "NO")
        print("Pass: listening prompt, two live requests, replies and stop",variant,flush=True)


def blocked_export(exe, root, mode):
    # Pause inside the native reader for five seconds. Start the timer
    # only once we know the worker has reached the intended stage.
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        folder = Path(tmp)
        camera = mode.startswith("camera-")
        audio = mode.startswith("audio-")
        stream = mode.startswith("stream-")
        source = "delayed.mov" if camera or audio else "sky.mov"
        codec,output = ("vp9","clip.webm") if stream else ("wav","clip.wav") if audio else ("h264","clip.mp4")
        shutil.copyfile(root/source,folder/source)
        marker = folder/"stalled"
        with patch.dict(os.environ, FJORDCUT_TEST_STALL_READER=mode,FJORDCUT_TEST_STALL_ENTERED=str(marker)):
            client = Client(exe,folder)
        with client as c:
            p = dict(project="test.fjord")
            c.call("create_project",**p,fps_milli=25000)
            c.call("import_media",**p,revision=1,paths=[source])
            edits = [dict(op="append",media=1)]
            if camera:
                edits.append(dict(op="transform",id=2,speed=2.0))
            c.call("edit_timeline",**p,revision=2,edits=edits)
            job = c.call("export_video",**p,revision=3,output=output,resolution="sd",codec=codec)
            params = dict(job_id=job["job_id"])
            deadline = time.monotonic()+15
            while not marker.exists():
                state = c.call("export_status",**params,wait_ms=100)
                assert state["status"]=="rendering" and time.monotonic()<deadline, state
            start = time.monotonic()
            if mode.endswith("cancel"):
                state = c.call("cancel_export",**params,wait_ms=2500)
                assert state["status"]=="cancelled", state
            elif mode.endswith("timeout"):
                state = c.call("export_status",**params,wait_ms=2500)
                assert state["status"]=="failed", state
                assert any(word in state["message"] for word in ("Tidsavbrudd","Timed out")), state
        assert time.monotonic()-start < 3.5, mode
        assert not (folder/output).exists() and not list(folder.glob(".fjordcut-*"))
        print(f"Pass: stalled 25 fps export ({mode}).",flush=True)


def cancel_tracking_conversion(exe, root):
    # A previously imported MKV may need its working copy rebuilt on a new Mac.
    # Start directly from an agent's chosen point, with an empty media cache.
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        folder = Path(tmp)
        shutil.copyfile(root/"sky.mkv", folder/"sky.mkv")
        project = "Tracking.fjord"
        with Client(exe, folder) as c:
            c.call("create_project", project=project)
            c.call("import_media", project=project, revision=1, paths=["sky.mkv"])
            c.call("edit_timeline", project=project, revision=2, edits=[dict(op="append", media=1)])
            assert c.call("get_project", project=project)["project"]["media"][0]["prepared"]
        marker = folder/"converting"
        shim = folder/"slow-ffmpeg"
        shim.write_text("""#!/bin/sh
case " $* " in
    *" -map_chapters "*) : > "$TEST_CONVERTING"; exec /bin/sleep 6 ;;
esac
exec "$FFMPEG" "$@"
""")
        shim.chmod(0o700)
        with patch.dict(os.environ, FJORDCUT_FFMPEG=str(shim), TEST_CONVERTING=str(marker),
                        FJORDCUT_CACHE_DIR=str(folder/"empty")), Client(exe, folder) as c:
            job = c.call("track_subject", project=project, revision=3, id=2, subject=[0.5, 0.5])
            token = dict(tracking_id=job["tracking_id"])
            deadline = time.monotonic() + 15
            while not marker.exists():
                state = c.call("tracking_status", **token, wait_ms=100)
                assert state["status"] == "tracking" and time.monotonic() < deadline, state
            stopped = c.call("cancel_tracking", **token, wait_ms=2000)
            assert stopped["status"] == "cancelled", stopped
            assert c.call("get_project", project=project)["revision"] == 3
        print("Pass: cancelled subject tracking during media conversion.", flush=True)


def blocked_music_analysis(exe, root, action):
    # A reader waiting for a song must wake up even if the decoder still
    # holds its private copy of the output descriptor.
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        folder = Path(tmp)
        shutil.copyfile(root/"music.wav",folder/"music.wav")
        marker = folder/"stalled"
        with patch.dict(os.environ, FJORDCUT_TEST_STALL_READER="song-"+action,
                        FJORDCUT_TEST_STALL_ENTERED=str(marker)):
            client = Client(exe,folder)
        with client as c:
            job = c.call("analyze_music",path="music.wav",wait_ms=0)
            params = dict(analysis_id=job["analysis_id"])
            deadline = time.monotonic()+15
            while not marker.exists():
                state = c.call("analyze_music",**params,wait_ms=100)
                assert state["status"]=="analyzing" and time.monotonic()<deadline,state
            start = time.monotonic()
            if action=="cancel":
                state = c.call("analyze_music",**params,cancel=True,wait_ms=2500)
                assert state["status"]=="cancelled",state
            elif action=="timeout":
                result = c.request("tools/call",dict(name="analyze_music",arguments=dict(**params,wait_ms=2500)))
                assert result["isError"] and any(word in result["content"][0]["text"]
                                                 for word in ("Tidsavbrudd","Timed out")),result
        assert time.monotonic()-start < 3.5,action
        print(f"Pass: stalled song analysis ({action}).",flush=True)


if __name__=="__main__":
    if not sys.argv[3:] or sys.argv[3:] == ["skill"]:
        for client in ["codex", "claude"]:
            check_skill(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), client)
        if sys.argv[3:]:
            sys.exit(0)
    if not sys.argv[3:] or sys.argv[3:] == ["listen"]:
        for english in [False, True]:
            check_listening(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),english)
        check_listening(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),True,manual=True)
        if sys.argv[3:]:
            sys.exit(0)
    if not sys.argv[3:]:
        cancel_tracking_conversion(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
        for action in ("cancel", "disconnect", "timeout"):
            blocked_music_analysis(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),action)
            for stage in ("setup-", "", "camera-", "audio-", "stream-"):
                blocked_export(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),stage+action)
    for case in (sys.argv[3:] or ["codex","claude","image-codex","image-claude","image-stall","bad","cancel","stale","inplace","import","conflict-copy","conflict-reload",
                                "image-truncated-claude","image-duplicate-claude","home","page-change","stop-sharing","history",
                                "duplicate-codex","duplicate-key-claude","image-duplicate-key-claude","silent",
                                "list-change-codex","list-answer-codex","list-round-codex",
                                "list-change-claude","list-answer-claude","list-round-claude",
                                "list-event-claude","image-list-event-claude"]):
        check(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),case)
