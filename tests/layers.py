"""Cutaways with camera sound, by a client connected over MCP."""
import array
import base64
import math
from pathlib import Path
import sys
import tempfile

from formats import wait
from workflow import Client, decode


def stacked_layers(c, root, tmp):
    project = str((Path(tmp)/"Øya med lag.fjord").relative_to(root))
    c.call("create_project", project=project)
    c.call("import_media", project=project, revision=1,
           paths=["sky.mov", "delayed.mov", "logo.png", "bell.wav"])
    c.call("edit_timeline", project=project, revision=2, edits=[
        dict(op="append", media=1), dict(op="add_sound", media=4, at_ms=0),
        dict(op="add_overlay", media=2, at_ms=0, duration_ms=2000, volume=1),
        dict(op="add_overlay", media=3, at_ms=0, duration_ms=2000, width=0.8)])
    video, logo = c.call("get_project", project=project, track="layers")["layers"]

    def center(path, start=0):
        seek = ["-ss", str(start)] if start else []
        rgb = decode(path, *seek, "-an", "-vf", "scale=32:18", "-frames:v", "1",
                     "-pix_fmt", "rgb24", "-f", "rawvideo").stdout
        i = (9*32+16)*3
        return tuple(rgb[i:i+3])

    def check(revision, yellow, audible, start=0):
        result = c.request("tools/call", dict(name="preview_timeline", arguments=dict(
            project=project, times_ms=[start * 1000])))
        assert not result["isError"], result["content"][0]
        still = Path(tmp)/"preview.jpg"
        still.write_bytes(base64.b64decode(next(x["data"] for x in result["content"]
                                               if x["type"] == "image")))
        out = Path(tmp)/f"stack-{revision}.mp4"
        job = c.call("export_video", project=project, revision=revision,
                     output=str(out.relative_to(root)), resolution="sd", codec="h264")
        info = wait(c, job["job_id"])
        assert info["status"] == "complete", info
        for path in (still, out):
            r, g, b = center(path, start if path == out else 0)
            assert (min(r, g) > 200 and b < 50 if yellow else
                    max(r, g) < 50 and b > 200), (path, r, g, b)
        # The bell ends at 0.4 s. Only the blue video can sound at 1.4 s.
        audio = array.array("h", decode(out, "-vn", "-ar", "48000", "-ac", "1", "-f", "s16le").stdout)
        audio = audio[start * 48000:]
        assert max(map(abs, audio[:9600])) > 100
        peak = max(map(abs, audio[67200:72000]), default=0)
        assert (peak > 1000 if audible else peak < 20), peak

    check(3, True, True)
    c.call("edit_timeline", project=project, revision=3,
           edits=[dict(op="move_layer", layer_id=logo["id"], index=0)])
    check(4, False, True)
    c.call("edit_timeline", project=project, revision=4,
           edits=[dict(op="set_layer", layer_id=video["id"], hidden=True)])
    check(5, True, False)
    state = c.call("get_project", project=project)["project"]
    item = state["overlays"][1]
    assert item["id"] not in c.call("get_project", project=project, at_ms=500)["overlay_ids"]
    c.call("edit_timeline", project=project, revision=5, edits=[
        dict(op="set_layer", layer_id=video["id"], locked=True),
        dict(op="grade", id=0, exposure=0.5)])
    for op in [dict(op="grade", id=item["id"], exposure=1),
               dict(op="mix", id=item["id"], volume=0.2)]:
        result = c.request("tools/call", dict(name="edit_timeline", arguments=dict(
            project=project, revision=6, edits=[op])))
        assert result["isError"], op
    graded = c.call("get_project", project=project)["project"]
    assert graded["clips"][0]["grade"]["exposure"] == 0.5
    assert graded["overlays"][1] == item
    # Duplicate the whole edit. The hidden cutaway must not cover the logo
    # or add camera sound in the second half of the movie.
    ids = [o["id"] for track in ("clips", "sounds", "overlays") for o in graded[track]]
    c.call("edit_timeline", project=project, revision=6, edits=[
        dict(op="set_layer", layer_id=video["id"], locked=False),
        dict(op="duplicate", ids=ids)])
    duplicate = c.call("get_project", project=project)["project"]
    assert [o["media"] for o in duplicate["overlays"]] == [3, 2, 3, 2]
    active = c.call("get_project", project=project, at_ms=2500)["overlay_ids"]
    assert active == [duplicate["overlays"][2]["id"]], active
    check(7, True, False, start=2)
    print("Pass: preview and export follow layer order and preserve hidden picture and sound on duplicate.")


def shortened_layer(c,root,tmp):
    project=str((Path(tmp)/"Short.fjord").relative_to(root))
    c.call("create_project",project=project)
    c.call("import_media",project=project,revision=1,paths=["sky.mov","delayed.mov"])
    # A blue four-second overlay has camera tone from seconds 1 to 2.
    ids=c.call("edit_timeline",project=project,revision=2,edits=[
        dict(op="append",media=1),dict(op="append",media=1),
        dict(op="add_overlay",media=2,at_ms=0,duration_ms=4000,volume=1,fade_out_ms=1000)
    ])["created_ids_by_edit"]
    c.call("edit_timeline",project=project,revision=3,edits=[dict(op="remove",id=ids[1])])
    out=Path(tmp)/"short.mp4"
    job=c.call("export_video",project=project,revision=4,output=str(out.relative_to(root)),
               resolution="sd",codec="h264")
    info=wait(c,job["job_id"])
    assert info["status"]=="complete" and info["file"]["frames"]==60,info
    rgb=decode(out,"-an","-vf","scale=16:8","-pix_fmt","rgb24","-f","rawvideo")
    green=rgb.stdout[3*72+1::3*128]
    audio=memoryview(decode(out,"-vn","-ar","48000","-ac","1","-f","s16le").stdout).cast("h")
    def level(t):
        at=int(48000*t)
        return math.sqrt(sum(v*v for v in audio[at:at+2400])/2400)
    # The image underneath has much more green. Both fades must end at 2 s.
    assert green[30]+15<green[45] and green[45]+10<green[57],list(green[30::3])
    assert level(1.05)>2000 and 800<level(1.5)<2000 and level(1.9)<400
    layer=c.call("get_project",project=project,track="overlays")["overlays"][0]
    assert (layer["duration_ms"],layer["fade_out_ms"])==(4000,1000)
    print("Pass: shortening the movie fades picture and camera sound together, preserving layer length.")


def run(exe,root):
    with tempfile.TemporaryDirectory(dir=root) as tmp, Client(exe,root) as c:
        stacked_layers(c,root,tmp)
        shortened_layer(c,root,tmp)
        project = str((Path(tmp)/"Layers.fjord").relative_to(root))
        c.call("create_project",project=project)
        c.call("import_media",project=project,revision=1,paths=["sky.mov","Pocket 4K.mp4","invert.cube"])
        edits=[dict(op="append",media=1),
               dict(op="add_overlay",media=2,at_ms=400,offset_ms=250,duration_ms=1200)]
        result=c.call("edit_timeline",project=project,revision=2,edits=edits)
        main,layer=result["created_ids_by_edit"]
        assert c.call("get_project",project=project,at_ms=400)["overlay_ids"]==[layer]
        assert c.call("get_project",project=project,at_ms=1600)["overlay_ids"]==[]
        failed=c.request("tools/call",dict(name="edit_timeline",arguments=dict(
            project=project,revision=3,edits=[dict(op="overlay",id=layer,offset_ms=1600)])))
        assert failed["isError"]
        edits=[dict(op="grade",id=layer,look="mono",lut=3),
               dict(op="save_preset",id=layer,name="Layer test"),
               dict(op="mix",id=layer,volume=0.65),
               dict(op="split",id=layer,at_ms=1000)]
        result=c.call("edit_timeline",project=project,revision=3,edits=edits)
        right=result["created_ids_by_edit"][-1]
        c.call("edit_timeline",project=project,revision=4,edits=[
            dict(op="overlay",id=right,width=0.5,x=0.25,y=0.5),
            dict(op="grade",id=right,copy_from=layer)])
        cut=c.call("get_project",project=project)["project"]
        assert len(cut["clips"])==1 and cut["clips"][0]["id"]==main
        assert cut["overlays"][1]["offset_ms"]==850
        assert cut["overlays"][1]["grade"]==cut["presets"]["Layer test"]
        c.call("preview_timeline",project=project,times_ms=[300,500,1010,1590,1700])
        out=Path(tmp)/"layers.mp4"
        job=c.call("export_video",project=project,revision=5,output=str(out.relative_to(root)),resolution="uhd",codec="h264")
        info=wait(c,job["job_id"])
        assert info["status"]=="complete" and info["file"]["frames"]==60,info
        rgb=decode(out,"-an","-vf","scale=160:90","-pix_fmt","rgb24","-fps_mode","passthrough","-f","rawvideo")
        assert len(rgb.stdout)==60*160*90*3
        assert "3840x2160" in rgb.stderr.decode()
        for i in range(60):
            def gray_at(x):
                start=((i*90+44)*160+x)*3
                color=rgb.stdout[start:start+3]
                return max(color)-min(color)<15
            assert gray_at(36)==(12<=i<48),("Left side",i)
            assert gray_at(117)==(12<=i<30),("Right side",i)
        audio=array.array("h",decode(out,"-vn","-ar","48000","-ac","1","-f","s16le").stdout)
        def rms(t):
            at=int(48000*t)
            return math.sqrt(sum(x*x for x in audio[at:at+4800])/4800)
        assert rms(0.1)<10 and rms(0.55)>500 and rms(1.3)>500 and rms(1.75)<10
        print("Pass: 4K video layer to picture-in-picture, 60 frames, camera sound, grade, split and source offset.")

if __name__=="__main__":
    run(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve())
