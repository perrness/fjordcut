"""Only for a build with --features ui-test. All changes use private temp files."""
from pathlib import Path
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

from workflow import Client, decode
from formats import frame_pattern, wait
from fixtures import moving


def check_bridge(exe, root, folder, client, env):
    project = str((folder/"bridge.fjord").relative_to(root))
    client.call("create_project", name="Bridge", project=project)
    client.call("import_media", project=project, revision=1, paths=["Pocket 4K.mp4","sky.mov"])
    client.call("edit_timeline",project=project,revision=2,edits=[
        dict(op="append",media=1), dict(op="append",media=2)])
    with subprocess.Popen([exe, root/project], env=dict(env,FJORDCUT_SMOKE_MODE="sync")) as gui:
        start = time.monotonic()
        while not (folder/"ready").exists():
            assert gui.poll() is None and time.monotonic()-start<20, "Editor failed to play project"
            time.sleep(0.05)
        assert (folder/"ready").read_text()=="3"
        client.call("edit_timeline",project=project,revision=3,edits=[
            dict(op="grade",id=0,look="mono"),dict(op="format",name="MCP change")])
        assert gui.wait(timeout=35)==0, "GUI sync failed"
    assert (folder/"done").read_text()=="6"
    snapshot = client.call("get_project",project=project)
    assert snapshot["revision"] == 6 and snapshot["project"]["name"]=="Bridge"
    shots=snapshot["project"]["clips"]
    assert len(shots)==3 and shots[0]["out_ms"]==750 and shots[1]["in_ms"]==750
    assert shots[0]["grade"]["saturation"]==1
    assert json.loads((folder/"state/preferences.json").read_text())["english"]
    print("Pass: MCP grade and rename, desktop undo, desktop split visible over MCP, language saved.",flush=True)


def check_rounded_preview(exe, root, folder, client, env):
    project = str((folder/"preview.fjord").relative_to(root))
    client.call("create_project", project=project, fps_milli=29970)
    client.call("import_media", project=project, revision=1, paths=["sky.mov", "music.wav"])
    # 59 pictures end at 1968.633... ms. Music runs to the rounded edit end.
    edit = client.call("edit_timeline", project=project, revision=2, edits=[
        dict(op="append", media=1, out_ms=1969),
        dict(op="add_sound", media=2, at_ms=0, volume=0.05),
        dict(op="add_sound", media=2, at_ms=300, volume=0.05),
        dict(op="add_overlay", text="Sky", at_ms=0, duration_ms=1969)])
    assert edit["duration_ms"] == 1969
    # A still alone succeeds even when AVPlayer silently drops all video.
    client.call("preview_timeline", project=project, times_ms=[500])
    state = folder/"preview-state"
    state.mkdir()
    config = dict(env, FJORDCUT_SMOKE_MODE="scopes", FJORDCUT_SMOKE_DIR=str(state), FJORDCUT_STATE_DIR=str(state))
    subprocess.run([exe, root/project], env=config, check=True, timeout=40)
    assert (state/"editor.png").is_file(), "Missing editor screenshot with video scopes"
    # Covering the audio tail must not add another frame to the movie.
    job = client.call("export_video", project=project, revision=edit["revision"], resolution="sd",
                      output=str((folder/"preview.mp4").relative_to(root)), codec="h264")
    status = wait(client, job["job_id"])
    assert status["status"] == "complete" and status["file"]["frames"] == 59, status
    print("Pass: native playback, paused scopes and 59 frames with music through a rounded 29.97 fps cut.", flush=True)


def check_feedback(exe, root, folder, client, env):
    from feedback import background
    project=str((folder/"review.fjord").relative_to(root))
    p=dict(project=project)
    client.call("create_project",**p)
    client.call("import_media",**p,revision=1,paths=["sky.mov"])
    client.call("edit_timeline",**p,revision=2,edits=[dict(op="append",media=1,in_ms=100,out_ms=1300)])
    config=dict(env,FJORDCUT_SMOKE_MODE="feedback",FJORDCUT_STATE_DIR=os.environ["FJORDCUT_STATE_DIR"])
    seq=background(client,project)
    with subprocess.Popen([exe,root/project],env=config) as gui:
        result=json.loads(client.proc.stdout.readline())
        assert result["id"]==seq and not result["result"]["isError"],result
        data=json.loads(result["result"]["content"][0]["text"])
        assert data["revision"]==4,data
        msg=data["notes"][0]
        assert msg["text"]=="Litt lenger og litt mer farge" and msg["at_ms"]==610 and msg["source_ms"]==710,msg
        assert all(abs(a-b)<0.001 for a,b in zip(msg["pin"],[0.73,0.34]))
        client.call("edit_timeline",**p,revision=data["revision"],edits=[
            dict(op="trim",id=msg["item_id"],out_ms=1750),
            dict(op="grade",id=msg["item_id"],saturation=1.16),
            dict(op="reply",id=msg["id"],text="Holdt litt lenger.")])
        assert gui.wait(timeout=35)==0
    after=client.call("get_feedback",**p)
    first,second=after["notes"]
    assert first["turns"]==3 and first["text"]=="Takk, ser bra ut."
    assert second["scope"]=="range" and second["at_ms"]==390 and second["end_ms"]==1270,second
    print("Pass: delivered the editor's exact frame, pin and request over MCP without clipboard.",flush=True)


def check_controls(exe, root, folder, client, env):
    project=str((folder/"controls.fjord").relative_to(root))
    client.call("create_project", project=project)
    client.call("import_media",project=project, revision=1, paths=["sky.mov","music.wav"])
    client.call("edit_timeline",project=project,revision=2,edits=[dict(op="append",media=1)]*2)
    subprocess.run([exe,root/project],env=dict(env,FJORDCUT_SMOKE_MODE="controls",
        FJORDCUT_STATE_DIR=str(folder/"controls-state")),check=True,timeout=40)
    result=client.call("get_project",project=project)
    assert result["revision"]==8 and len(result["project"]["clips"])==2
    audio=result["project"]["sounds"]
    assert len(audio)==1 and audio[0]["media"]==2 and audio[0]["at_ms"]==450 and audio[0]["out_ms"]==900


class SharedMovie(Client):
    def __init__(self, exe, env):
        self.proc = subprocess.Popen([exe, "mcp", "--desktop"], env=env,
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.seq = 0


def check_mobile(exe, root, folder, client, env, container="mkv"):
    track = str((folder / "Moving.fjord").relative_to(root))
    video = folder / moving(folder)
    if sys.platform == "darwin":
        # AVPlayer starts on a monochrome original. Replace it under the
        # same name before tracking, both directly and via a local copy.
        subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-loglevel", "error", "-nostdin",
                        "-i", video, "-an", "-vf", "hue=s=0", "-c:v", "libx264",
                        folder / f"Moving.{container}", "-an", "-c:v", "copy",
                        folder / f"Replacement.{container}"], check=True, timeout=30)
        video = folder / f"Moving.{container}"
    video = str(video.relative_to(root))
    client.call("create_project", project=track, aspect="portrait", fps_milli=25000)
    client.call("import_media", project=track, revision=1, paths=[video])
    client.call("edit_timeline", project=track, revision=2, edits=[
        dict(op="append", media=1), dict(op="transform", id=2, zoom=1.7)])
    source = folder / "Wide.fjord"
    project = str(source.relative_to(root))
    client.call("create_project", project=project)
    client.call("import_media", project=project, revision=1, paths=["sky.mov"])
    client.call("edit_timeline", project=project, revision=2, edits=[dict(op="append", media=1)] * 2)
    before = source.read_bytes()
    config = dict(env, FJORDCUT_SMOKE_MODE="mobile", FJORDCUT_SMOKE_DIR=str(folder),
                  FJORDCUT_STATE_DIR=str(folder / "mobile-state"))
    with subprocess.Popen([exe, source], env=config) as gui:
        deadline = time.monotonic()+55
        def ready(marker):
            while not (folder / marker).exists():
                assert gui.poll() is None and time.monotonic() < deadline, marker
                time.sleep(.05)

        ready("tracking-ready")
        result = client.call("get_project", project=track)
        assert result["revision"] == 8 and result["duration_ms"] == 4000
        shot, = result["project"]["clips"]
        assert shot["fill"] and shot["zoom"] == 1.7 and shot["tracking_points"] > 3
        client.call("edit_timeline", project=track, revision=8, edits=[dict(op="trim", id=2, out_ms=3600)])
        ready("shared")
        with SharedMovie(exe, config) as agent:
            access = agent.call("get_shared_project")
            assert access["project"] == "Moving.fjord"
            movie = dict(project=access["project"], share_id=access["share_id"])

            def follow(rev):
                args = dict(**movie, revision=rev, id=2, at_ms=2000)
                assert agent.call("track_subject", **args)["status"] == "select_subject"
                token = agent.call("track_subject", **args, subject=[470/640, .5])["tracking_id"]
                status = agent.call("tracking_status", share_id=movie["share_id"],
                                    tracking_id=token, wait_ms=20000)
                assert status["status"] == "complete", status
                return token

            job = follow(9)
            agent.call("preview_timeline", **movie, times_ms=[0, 2000, 3160], tracking_id=job)
            applied = agent.call("apply_tracking", **movie, revision=9, tracking_id=job)
            assert applied["revision"] == 10 and applied["duration_ms"] == 3200
            ready("undone")
            pending = follow(11)
            (folder / "stop-share").touch()
            assert gui.wait(timeout=15) == 0
            for tool in ("apply_tracking", "preview_timeline"):
                args = dict(revision=11) if tool == "apply_tracking" else dict(times_ms=[0])
                result = agent.request("tools/call", dict(name=tool, arguments=dict(
                    **movie, **args, tracking_id=pending)))
                assert result["isError"] and all(p["type"] != "image" for p in result["content"])
    assert (folder / "mobile.png").is_file() and source.read_bytes() == before
    result = client.call("get_project", project=str((folder / "Phone.fjord").relative_to(root)))
    assert result["revision"] == 7 and result["project"]["aspect"] == "portrait"
    first, second = result["project"]["clips"]
    assert first["fill"] and abs(first["pan_x"] + 81 / 175) < 0.01
    assert not second["fill"] and second["pan_x"] == 0
    result = client.call("get_project", project=track)
    assert result["revision"] == 11 and result["duration_ms"] == 3200
    assert result["project"]["clips"][0]["tracking_points"] == shot["tracking_points"]
    assert (folder / "choose.png").is_file() and (folder / "tracked.png").is_file()
    concurrent = client.call("get_project", project=str((folder / "Concurrent.fjord").relative_to(root)))
    assert concurrent["revision"] == 3 and not concurrent["project"]["clips"]
    print("Pass: mobile copy, tracking, concurrent trim and deletion, desktop MCP, undo and revoke.", flush=True)


def check_updates(exe, root, folder, client, env):
    project = folder/"updates.fjord"
    client.call("create_project", project=str(project.relative_to(root)), name="A long project name at minimum width")
    state = folder/"updates"
    state.mkdir()
    (state/"release.json").write_text(json.dumps(dict(tag_name="v9.8.7", draft=False, prerelease=False,
        assets=[dict(name="Fjordcut-9.8.7-macOS-arm64.zip", state="uploaded", size=42),
                dict(name="appcast.xml", state="uploaded", size=1000)])))
    config = dict(env, FJORDCUT_SMOKE_MODE="updates", FJORDCUT_SMOKE_DIR=str(state), FJORDCUT_STATE_DIR=str(state))
    for english, args in [(True, [exe]), (False, [exe, project])]:
        (state/"preferences.json").write_text(json.dumps(dict(english=english)))
        subprocess.run(args, env=config, check=True, timeout=40)
        assert json.loads((state/"preferences.json").read_text())["automatic_updates"] is False
    version = subprocess.check_output([exe, "--version"], text=True).split()[1]
    restart = state/"update-restart.json"
    restart.write_text(json.dumps([version, str(project.resolve())]))
    subprocess.run([exe], env=dict(config, FJORDCUT_SMOKE_MODE="updates-manual"), check=True, timeout=40)
    assert not restart.exists()
    print("Pass: progress click, project reopened once, saved opt-out and manual check.", flush=True)


def check_menus(exe, root, folder, client, env):
    project=str((folder/"menu.fjord").relative_to(root))
    client.call("create_project",project=project)
    client.call("import_media",project=project,revision=1,paths=["sky.mov"])
    client.call("edit_timeline",project=project,revision=2,edits=[dict(op="append",media=1)])
    subprocess.run([exe,root/project],env=dict(env,FJORDCUT_SMOKE_MODE="menus",
        FJORDCUT_STATE_DIR=str(folder/"menu-state")),check=True,timeout=40)
    assert (folder/"quit-check").read_text()=="pass"
    result = client.call("get_project",project=project)
    assert result["project"]["name"]=="Vestavind"
    assert len(result["project"]["clips"])==2


def check_reconnect(exe, root, folder, client, env):
    project=str((folder/"moved.fjord").relative_to(root))
    media=folder/"old-location"
    media.mkdir()
    paths=[]
    for leaf in ("sky.mov","music.wav"):
        target=media/leaf
        shutil.copyfile(root/leaf,target)
        paths.append(str(target.relative_to(root)))
    client.call("create_project", project=project)
    client.call("import_media",project=project,revision=1,paths=paths)
    client.call("edit_timeline",project=project,revision=2,edits=[
        dict(op="append",media=1,out_ms=1333), dict(op="classify",media=2,music=True),
        dict(op="add_sound",media=2,at_ms=0), dict(op="grade",id=0,look="travel")])
    media.rename(folder/"new-location")
    assert client.call("relink_media",project=project)["missing"]==2
    subprocess.run([exe,root/project],env=dict(env,FJORDCUT_SMOKE_MODE="reconnect",
        FJORDCUT_STATE_DIR=str(folder/"move-state")),check=True,timeout=40)
    result=client.call("get_project",project=project)
    assert result["revision"]==6 and result["duration_ms"]==1333
    assert all("new-location" in m["path"] for m in result["project"]["media"])


def check_clipboard(exe, root, folder, client, env):
    project = str((folder/"clipboard.fjord").relative_to(root))
    client.call("create_project", project=project)
    client.call("import_media", project=project, revision=1, paths=["sky.mov"])
    client.call("edit_timeline",project=project,revision=2,edits=[
        *[dict(op="append",media=1,out_ms=1000) for _ in range(3)],
        dict(op="grade",id=2,look="travel")])
    for mode in ("clipboard", "resume", "notes"):
        subprocess.run([exe, root/project],env=dict(env,FJORDCUT_SMOKE_MODE=mode,
            FJORDCUT_STATE_DIR=str(folder/"travel-state")),check=True,timeout=40)
    state=client.call("get_project",project=project)
    assert [c["id"] for c in state["project"]["clips"]]==[2,3,7,8,4]
    notes = client.call("get_project", project=project, track="markers")
    assert notes["total"]==1 and notes["markers"][0]["label"]=="Sjekk lyd"
    assert notes["markers"][0]["at_ms"]==1333
    assert state["project"]["overlays"][0]["text"]=="Bryggen"
    assert len(state["project"]["overlays"])==1
    assert state["project"]["clips"][1]["grade"]["saturation"]==1.2
    cuts=client.call("project_versions",project=project,action="list")
    assert cuts["total"]==1 and cuts["versions"][0]["name"]=="Før eksport"


def check_reviewed_edges(exe, root, folder, client, env):
    movie=folder/"review-edges.mp4"
    subprocess.run([os.environ.get("FFMPEG","ffmpeg"),"-nostdin","-v","error",
                    "-f","lavfi","-i","testsrc2=s=320x180:r=60:d=1",
                    "-c:v","libx264","-pix_fmt","yuv420p",movie],check=True,timeout=30)
    for left in (True,False):
        mode="review-left" if left else "review-right"
        project=str((folder/(mode+".fjord")).relative_to(root))
        client.call("create_project",project=project,fps_milli=30000)
        client.call("import_media",project=project,revision=1,paths=[str(movie.relative_to(root))])
        state=client.call("edit_timeline",project=project,revision=2,edits=[
            dict(op="append",media=1),dict(op="comment",at_ms=333,text="Here"),
            dict(op="comment",at_ms=300,end_ms=334,text="Crossing the cut"),
            dict(op="comment",at_ms=333,end_ms=501,text="From here"),
            dict(op="transform",id=2,speed=2)])
        pins=state["created_ids_by_edit"][1:4]
        def positions():
            return [client.call("get_feedback",project=project,id=pin)["note"].get("at_ms") for pin in pins]
        before=positions()
        assert before==[167,150,167],before
        subprocess.run([exe,root/project],env=dict(env,FJORDCUT_SMOKE_MODE=mode,
                       FJORDCUT_STATE_DIR=str(folder/(mode+"-state"))),check=True,timeout=40)
        saved=client.call("get_project",project=project,limit=0)
        assert saved["duration_ms"]==(333 if left else 167),saved
        after=positions()
        assert after==([0,None,0] if left else [None,None,None]),after
        undo=client.call("undo_redo",project=project,revision=saved["revision"])
        assert positions()==before
        client.call("undo_redo",project=project,revision=undo["revision"],redo=True)
        assert positions()==after
    print("Pass: both video edges at 2x, drag back, pinned points and ranges, save, MCP undo and redo.",flush=True)


def check_drag_conflict(exe, root, folder, client, env):
    project = str((folder/"conflict.fjord").relative_to(root))
    client.call("create_project", project=project)
    client.call("import_media", project=project, revision=1, paths=["sky.mov"])
    client.call("edit_timeline",project=project,revision=2,edits=[
        dict(op="append",media=1,out_ms=1000) for _ in range(4)])
    with subprocess.Popen([exe, root/project], env=dict(env,FJORDCUT_SMOKE_MODE="conflict",
                          FJORDCUT_STATE_DIR=str(folder/"drag"))) as gui:
        start = time.monotonic()
        while not (folder/"dragging").exists():
            assert gui.poll() is None and time.monotonic()-start<20, "Drag never started"
            time.sleep(0.05)
        assert (folder/"dragging").read_text()=="2"
        client.call("edit_timeline",project=project,revision=3,edits=[dict(op="remove",id=2)])
        time.sleep(0.8)
        (folder/"release").touch()
        assert gui.wait(timeout=35)==0
    saved=client.call("get_project",project=project)
    actual=(saved["revision"], [x["id"] for x in saved["project"]["clips"]],
            (folder/"conflicted").read_text())
    assert actual==(4,[3,4,5],"true"),actual
    print("Pass: deleting the dragged clip over MCP leaves remaining clips untouched.",flush=True)


def check_uhd60(root,folder,client,source):
    project=str((folder/"color-cut.fjord").relative_to(root))
    output=str((folder/"graded.mp4").relative_to(root))
    client.call("create_project",project=project,fps_milli=60000)
    client.call("import_media",project=project,revision=1,paths=[str(source.relative_to(root))])
    result=client.call("edit_timeline",project=project,revision=2,edits=[
        dict(op="append",media=1,out_ms=1000),dict(op="split",at_ms=500)])
    right=result["created_ids_by_edit"][1]
    edited=client.call("edit_timeline",project=project,revision=result["revision"],edits=[
        dict(op="grade",id=right,look="mono")])
    job=client.call("export_video",project=project,revision=edited["revision"],output=output,
                    resolution="uhd",codec="hevc10")
    status=wait(client,job["job_id"])
    assert status["status"]=="complete" and status["file"]["frames"]==60,status
    result=decode(root/output,"-an","-vf","scale=160:90","-pix_fmt","rgb24",
                  "-fps_mode","passthrough","-f","rawvideo")
    header=result.stderr.decode().split("Stream mapping:")[0]
    for field in ["3840x2160","60 fps","hevc (Main 10)","yuv420p10le","Audio: aac"]:
        assert field in header,header
    size=160*90*3
    assert len(result.stdout)==60*size
    for index in range(60):
        frame=result.stdout[index*size:(index+1)*size]
        pixels=[frame[i:i+3] for i in range(0,size,36)]
        chroma=sum(max(rgb)-min(rgb) for rgb in pixels)/len(pixels)
        assert (chroma>80 if index<30 else chroma<6),(index,chroma)
        assert 90 < sum(frame)/size < 165, ("Unexpected luma in test chart",index,sum(frame)/size)
    print("Pass: 4K60 HEVC Main 10 and AAC, color frames 0–29, monochrome frames 30–59.",flush=True)


def bench(exe, root, folder, client, env, count):
    mov=folder/"Long 4K.mov"
    source=folder/"Short 4K.mov"
    multiple=env.get("FJORDCUT_BENCH_60")=="1"
    clips=int(env.get("FJORDCUT_BENCH_CLIPS","24"))
    assert 1<=clips<=196
    def make(*args):
        subprocess.run([env["FFMPEG"],"-hide_banner","-v","error","-nostdin",*args],
                       check=True,timeout=120)
    if multiple:
        make("-f","lavfi","-i","testsrc2=s=3840x2160:rate=60:d=2",
             "-f","lavfi","-i","sine=f=440:r=48000:d=2",
             "-c:v","libx265","-pix_fmt","yuv420p10le","-preset","ultrafast","-tag:v","hvc1",
             "-x265-params","log-level=error:pools=3:frame-threads=2:keyint=60:bframes=0:scenecut=0",
             "-color_primaries","bt709","-color_trc","bt709","-colorspace","bt709",
             "-c:a","pcm_s16le",source)
    else:
        # Exactly two seconds of PCM, so looping keeps the frame cadence
        # independent of AAC encoder delay and padding in the MP4.
        make("-i",root/"Pocket 4K.mp4","-t","2","-c:v","copy","-tag:v","hvc1",
             "-c:a","pcm_s16le",source)
    make("-stream_loop","5","-i",source,"-c","copy","-tag:v","hvc1",mov)
    project=str((folder/"bench.fjord").relative_to(root))
    paths=[str(mov.relative_to(root)),"music.wav","sticker.gif"]
    lut=0
    if (root/"pocket4.cube").exists():
        paths.append("pocket4.cube")
        lut=4
    if multiple and clips>1:
        # Independent files and AVURLAssets, all derived from the same short
        # synthetic source. Keep the total scratch space small.
        make("-stream_loop",str(clips//2+2),"-i",source,
             "-c","copy","-tag:v","hvc1","-f","segment","-segment_time","1",
             "-reset_timestamps","1",folder/"part-%03d.mov")
        segments=sorted(folder.glob("part-*.mov"))
        assert len(segments)>=clips-1, (len(segments),clips)
        start=len(paths)+1
        paths.extend(str(part.relative_to(root)) for part in segments[:clips-1])
        edits=[dict(op="append",media=1,out_ms=11000)]
        edits.extend(dict(op="append",media=start+i) for i in range(clips-1))
    else:
        edits=[dict(op="append",media=1,out_ms=11000) for _ in range(clips)]
    fps=60 if multiple else 30
    client.call("create_project", name="4K performance",project=project,fps_milli=fps*1000)
    client.call("import_media", project=project, revision=1, paths=paths)
    media=client.call("get_project",project=project,compact=False)["project"]["media"]
    videos=[m for m in media if m["kind"]=="video"]
    assert len(videos)==(clips if multiple else 1)
    assert all(m["width"]==3840 and m["height"]==2160 and abs(m["fps"]-fps)<0.2 for m in videos),set(m["fps"] for m in videos)
    print(f"Playback test, {clips} clips from {len(videos)} synthetic 4K{fps} files",flush=True)
    edits.extend([dict(op="add_overlay",text="Vestlandet",at_ms=0,duration_ms=11000,style="postcard"),
                  dict(op="add_overlay",media=3,at_ms=0,duration_ms=11000,width=0.08,x=0.2,y=0.2),
                  dict(op="add_sound",media=2,at_ms=0,volume=0.1),
                  dict(op="grade",id=0,look="travel",lut=lut)])
    client.call("edit_timeline",project=project,revision=2,edits=edits)
    for run_number in range(count):
        subprocess.run([exe,root/project],env=dict(env,FJORDCUT_SMOKE_MODE="performance",
                       FJORDCUT_STATE_DIR=str(folder/f"bench-{run_number}")),check=True,timeout=40)
        measurements=json.loads((folder/"bench.json").read_text())
        assert measurements["paused_color"]["count"]==20
        assert measurements["seek"]["count"]==20
        assert measurements["timeline_seek"]["count"]==20
        assert measurements["split_preview"]["count"]==6
        assert measurements["trim_preview"]["count"]==6
        # A regression that restarts the decoder can return plausible frames
        # without advancing. A starving worker can advance but never regrade.
        live=measurements["live_color"]
        assert live["playhead_ms"]>=0.9*live["wall_ms"],live
        assert live["distinct_exposures"]>10,live
        assert live["rendered_frames"]>=0.8*fps*live["wall_ms"]/1000,live
    if multiple:
        check_uhd60(root,folder,client,source)


def run(exe, root, command, count):
    # Close the folder client before removing files it opened on Windows.
    with tempfile.TemporaryDirectory(dir=root) as scratch, Client(exe,root) as c:
        folder=Path(scratch)
        env=dict(os.environ,FJORDCUT_STATE_DIR=str(folder/"state"),FJORDCUT_SMOKE_DIR=scratch)
        if command in ("gestures","all"):
            project=str((folder/"gestures.fjord").relative_to(root))
            c.call("create_project",name="Test window", project=project)
            c.call("import_media",project=project,revision=1,paths=["Pocket 4K.mp4","sky.mov"])
            c.call("edit_timeline",project=project,revision=2,edits=[
                dict(op="append",media=1),dict(op="append",media=2)])
            subprocess.run([exe,root/project],env=dict(env,FJORDCUT_SMOKE_MODE="gestures",
                           FJORDCUT_STATE_DIR=str(folder/"gestures")),check=True,timeout=40)
            doc=c.call("get_project",project=project)["project"]
            assert [clip["media"] for clip in doc["clips"]]==[1,2,1]
            grade = doc["clips"][0]["grade"]
            assert grade["saturation"]>1.0 and grade["wheels"]["lift"]["y"]>0.2
            assert len(grade["curves"]["master"])==5 and doc["presets"]["Arctic light"]==grade
            assert abs(doc["clips"][0]["out_ms"]-1500)<20
            assert len(doc["overlays"])==1
            layer=doc["overlays"][0]
            # Default-muted layers omit volume on disk and over the wire.
            assert abs(layer["width"]-0.34)<0.01 and "volume" not in layer
            assert layer["grade"]!=grade and layer["grade"]["saturation"]>1.0
        if command in ("layers", "all"):
            project = str((folder/"layers.fjord").relative_to(root))
            c.call("create_project", project=project)
            c.call("import_media", project=project, revision=1, paths=["sky.mov", "logo.png"])
            c.call("edit_timeline", project=project, revision=2, edits=[
                dict(op="append", media=1), dict(op="add_overlay", media=2, at_ms=0, duration_ms=1800)])
            subprocess.run([exe, root/project], env=dict(env, FJORDCUT_SMOKE_MODE="layers",
                           FJORDCUT_STATE_DIR=str(folder/"layer-state")), check=True, timeout=40)
            saved = c.call("get_project", project=project)
            doc = saved["project"]
            assert len(doc["clips"]) == 1 and len(doc["layers"]) == 2
            assert [o["media"] for o in doc["overlays"]] == [1, 2]
            assert doc["layers"][0]["name"] == "Blå sjø"
            assert doc["layers"][0]["id"] == doc["overlays"][0]["layer_id"]
            # Replay the final hidden title, empty row and library copy through MCP.
            for _ in range(3):
                saved = c.call("undo_redo", project=project, revision=saved["revision"], redo=True)
            stack = c.call("get_project", project=project)["project"]
            copy = stack["overlays"][4]
            assert copy["text"] == stack["overlays"][2]["text"]
            assert copy["at_ms"] == 1500
            active = c.call("get_project", project=project, at_ms=1550)
            assert active["overlay_ids"] == [o["id"] for o in doc["overlays"]]
            print("Pass: add, drop, reorder, scroll, lock, hide, rename, delete, undo, split and copy hidden titles.", flush=True)
        if command in ("library","all"):
            project=str((folder/"library.fjord").relative_to(root))
            c.call("create_project",project=project)
            c.call("import_media",project=project,revision=1,paths=["sky.mov","bell.wav"])
            c.call("edit_timeline",project=project,revision=2,edits=[
                *[dict(op="append",media=1)]*5,dict(op="add_sound",media=2,at_ms=2000)])
            subprocess.run([exe,root/project],env=dict(env,FJORDCUT_SMOKE_MODE="library",
                           FJORDCUT_STATE_DIR=str(folder/"library-state")),check=True,timeout=40)
            sounds=c.call("get_project",project=project,track="sounds")["sounds"]
            assert [s["at_ms"] for s in sounds]==[2000,8000], sounds
            print("Pass: click jumps to first use, double-click inserts a copy at the previous playhead.",flush=True)
        if command in ("extension","all"):
            from extension import check_extension
            check_extension(exe, root, folder, c, env)
        if command in ("feedback","all"):
            check_feedback(exe,root,folder,c,env)
        if command in ("controls","all"):
            check_controls(exe,root,folder,c,env)
        if command in ("mobile","all"):
            # The extension test also signals completion with an "undone" file.
            containers = ("mkv", "mp4") if sys.platform == "darwin" else ("mp4",)
            for container in containers:
                mobile = folder / f"mobile-{container}"
                mobile.mkdir()
                check_mobile(exe, root, mobile, c, env, container)
        if command in ("preview","all"):
            check_rounded_preview(exe,root,folder,c,env)
        if command in ("frames","all"):
            movie=folder/"steps.mp4"
            project=movie.with_suffix(".fjord")
            args=dict(project=str(project.relative_to(root)))
            frame_pattern(movie, "60000/1001")
            c.call("create_project", **args, fps_milli=59940)
            c.call("import_media", **args, revision=1, paths=[str(movie.relative_to(root))])
            c.call("edit_timeline", **args, revision=2, edits=[dict(op="append",media=1)]*3)
            subprocess.run([exe,project],env=dict(env,FJORDCUT_SMOKE_MODE="frames",
                           FJORDCUT_STATE_DIR=str(folder/"frames-state")),check=True,timeout=40)
            assert c.call("get_project",**args,limit=0)["revision"]==3
        if command in ("updates","all"):
            check_updates(exe,root,folder,c,env)
        if command in ("menus","all"):
            check_menus(exe,root,folder,c,env)
        if command in ("reconnect","all"):
            check_reconnect(exe,root,folder,c,env)
        if command in ("clipboard","all"):
            check_clipboard(exe,root,folder,c,env)
        if command in ("review-edges","all"):
            check_reviewed_edges(exe,root,folder,c,env)
        if command in ("conflict","all"):
            check_drag_conflict(exe,root,folder,c,env)
        if command in ("sync","all"):
            check_bridge(exe,root,folder,c,env)
        if command in ("bench","all"):
            bench(exe,root,folder,c,env,count)


if __name__=="__main__":
    run(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),sys.argv[3],int(sys.argv[4]))
