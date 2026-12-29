"""Exercise the public MCP export options, then decode each result with FFmpeg."""
from base64 import b64decode
import json
import math
import os
import subprocess
from pathlib import Path
from fractions import Fraction
import sys
import tempfile
import time

from workflow import Client, decode
from fixtures import moving

# The base H.264 and HEVC MP4 cases, including UHD, live in workflow.py.
FORMATS = [
    ("h264","mov","h264","aac"), ("hevc10","mov","hevc (Main 10)","aac"),
    ("prores422","mov","prores (Standard)","pcm_s16le"),
    ("prores_hq","mov","prores (HQ)","pcm_s16le"),
    ("h264","mkv","h264","aac"), ("hevc10","mkv","hevc (Main 10)","aac"),
    ("vp9","webm","vp9","opus"), ("vp9","mkv","vp9","opus"),
    ("av1","mp4","av1","aac"), ("av1","mkv","av1","opus"), ("av1","webm","av1","opus"),
    ("mpeg4","avi","mpeg4","mp3"), ("gif","gif","gif",None),
    ("wav","wav",None,"pcm_s16le"), ("flac","flac",None,"flac"),
    ("mp3","mp3",None,"mp3"), ("aac","m4a",None,"aac"),
]


def validate(path, video, audio):
    if video:
        out = decode(path, "-an", "-vf", "scale=160:90", "-pix_fmt", "rgb24",
                     "-fps_mode", "passthrough", "-f", "rawvideo")
        header = out.stderr.decode().split("Stream mapping:")[0]
        assert "854x480" in header and "Video: " + video in header, header
        assert len(out.stdout) == 60*160*90*3, (len(out.stdout), header)
        if video == "av1":
            assert "yuv420p10le" in header, header
        if not audio:
            assert "Audio:" not in header, header
        # Center of the animated overlay during the red, green and red frames.
        for frame, channel in [(3,0), (9,1), (15,0)]:
            idx = 3*((frame*90 + 45)*160+80)
            assert out.stdout[idx+channel]>170, (frame, out.stdout[idx:idx+3])
    if audio:
        out = decode(path, "-vn", "-ac", "1", "-ar", "48000", "-f", "s16le")
        header = out.stderr.decode().split("Stream mapping:")[0]
        if not video:
            assert "Video:" not in header, header
        assert "Audio: " + audio in header, header
        signal = memoryview(out.stdout).cast("h")
        assert 94000 <= len(signal) <= 99500, (len(signal), header)
        for t, freq in [(0.1,440),(0.6,1320),(1.55,880)]:
            window = signal[int(t*48000):int(t*48000)+4800]
            energy = sum(x*complex(math.cos(i*freq*math.tau/48000),math.sin(i*freq*math.tau/48000))
                         for i,x in enumerate(window))
            assert abs(energy)/len(window)>70, (t, freq, header)


def wait(client, job_id):
    start = time.monotonic()
    last = 0
    while time.monotonic()-start < 120:
        status = client.call("export_status", job_id=job_id)
        if status["status"] != "rendering":
            return status
        assert last <= status["percent"] <= 100
        last = status["percent"]
        time.sleep(0.075)
    raise AssertionError("Render timed out")


def layouts(client, root, folder):
    project=str(folder/"Portrait.fjord")
    client.call("create_project",project=project,aspect="portrait",fps_milli=23976)
    client.call("import_media",project=project,revision=1,paths=["vertical.mov","sky.webm","sky.avi"])
    rev=client.call("edit_timeline",project=project,revision=2,edits=[
        dict(op="append",media=1),dict(op="transform",id=4,speed=2.0)])["revision"]
    output=folder/"Portrait.mp4"
    job=client.call("export_video",project=project,revision=rev,output=str(output),resolution="qhd",codec="hevc10")
    status=wait(client,job["job_id"])
    assert status["status"]=="complete",status
    assert status["file"]["duration_ms"]==1000 and status["file"]["frames"]==24,status

    def still(path,w,h):
        return decode(path,"-an","-frames:v","1","-vf",f"scale={w}:{h}","-pix_fmt","rgb24","-f","rawvideo")

    source=still(root/"vertical.mov",90,160)
    result=still(root/output,90,160)
    info=result.stderr.decode().split("Stream mapping:")[0]
    assert "1440x2560" in info and "23.98 fps" in info,info
    assert "Audio:" not in info,info
    def red_corners(data):
        pts=[(5,5),(84,5),(5,154),(84,154)]
        return [data[3*(90*y+x)]>150 for x,y in pts]
    assert sum(red_corners(source.stdout))==1
    assert red_corners(source.stdout)==red_corners(result.stdout),red_corners(result.stdout)
    print("  Pass 1440x2560, 23.976 fps, 2x speed, rotated picture",flush=True)
    job=client.call("export_video",project=project,revision=rev,output=str(folder/"silent.wav"),
                    resolution="sd",codec="wav")
    assert wait(client,job["job_id"])["status"]=="failed"
    assert not (root/folder/"silent.wav").exists()
    rev=client.call("edit_timeline",project=project,revision=rev,edits=[
        dict(op="format",aspect="square",fps_milli=59940),
        dict(op="transform",id=4,fill=True,zoom=1.2),
        dict(op="append",media=2,out_ms=500),
        dict(op="append",media=3,out_ms=500)])["revision"]
    output=folder/"Square.mp4"
    job=client.call("export_video",project=project,revision=rev,output=str(output),resolution="hd",codec="h264")
    status=wait(client,job["job_id"])
    assert status["status"]=="complete",status
    assert status["file"]["frames"]==120,status
    picture=still(root/output,64,64)
    info=picture.stderr.decode().split("Stream mapping:")[0]
    assert "720x720" in info and "59.94 fps" in info and "Audio: aac" in info,info
    assert min(picture.stdout[2::3])>125,"fill should cover black bars with blue"
    print("  Pass 720x720, 59.94 fps, fill, zoom, WebM + AVI + MOV",flush=True)


def mobile(client, root, folder):
    # The red box is at the far left of sky.mov, outside a centred 9:16 crop.
    source = str(folder / "Fjell og sjø.fjord")
    client.call("create_project", project=source, fps_milli=25000)
    client.call("import_media", project=source, revision=1, paths=["sky.mov", "music.wav"])
    client.call("edit_timeline", project=source, revision=2, edits=[
        dict(op="append", media=1, out_ms=1000), dict(op="add_sound", media=2, at_ms=0)])
    original = (root / source).read_bytes()
    phone = str(folder / "Mobil 9x16.fjord")
    client.call("create_project", project=phone, from_project=source, revision=3, mobile="fill")
    before = client.call("get_project", project=phone)["project"]
    assert before["aspect"] == "portrait" and before["clips"][0]["fill"]

    def image(tool, **arguments):
        result = client.request("tools/call", dict(name=tool, arguments=arguments))
        assert not result["isError"], result["content"][0]
        path = root / folder / "preview.jpg"
        path.write_bytes(b64decode(next(p["data"] for p in result["content"] if p["type"] == "image")))
        return json.loads(result["content"][0]["text"]), path

    def pixels(path):
        return decode(path, "-an", "-vf", "scale=90:160", "-pix_fmt", "rgb24", "-f", "rawvideo")

    def corner(raw, frame=0):
        offset = 3 * (90 * (160 * frame + 12) + 12)
        return tuple(raw[offset:offset+3])

    for framing in ["fit", "fill"]:
        _, path = image("preview_timeline", project=source, times_ms=[120], mobile=framing)
        preview = pixels(path)
        assert "540x960" in preview.stderr.decode()
        rgb = corner(preview.stdout)
        assert (max(rgb) < 16 if framing == "fit" else rgb[2] > 120), rgb

    def render(project, revision, filename, **args):
        output = folder / filename
        job = client.call("export_video", project=project, revision=revision, output=str(output),
                          resolution="full_hd", codec="h264", quality="youtube", **args)
        result = wait(client, job["job_id"])
        assert result["status"] == "complete" and result["file"]["frames"] == 25, result
        video = pixels(root / output)
        header = video.stderr.decode().split("Stream mapping:")[0]
        assert all(s in header for s in ("1080x1920", "25 fps", "h264", "Audio: aac")), header
        audio = decode(root / output, "-vn", "-ac", "1", "-ar", "48000", "-f", "s16le")
        samples = memoryview(audio.stdout).cast("h")
        assert 47000 < len(samples) < 51000 and max(samples) > 500
        return video.stdout

    direct = render(source, 3, "Mobil direkte.mp4", mobile="fill")
    assert corner(direct)[2] > 120
    scan = client.call("scan_footage", project=phone, revision=1, interval_ms=1000, vision=False)
    sid = scan["scan_id"]
    assert client.call("scan_status", scan_id=sid, wait_ms=20000)["status"] == "complete"
    draft, sheet = image("assemble_vlog", project=phone, revision=1, scan_id=sid, target_ms=1000,
                         picks=[dict(sample_id=1, duration_ms=480, subject=[0.08, 0.12]), 2],
                         mobile="fill", dry_run=True, storyboard=2)
    assert draft["aspect"] == "portrait" and draft["would_replace"] == 1
    board = pixels(sheet).stdout
    assert corner(board)[0] > 180 and corner(board)[2] < 60
    assert client.call("get_project", project=phone)["project"] == before
    cut = client.call("assemble_vlog", project=phone, revision=1, draft_id=draft["draft_id"], replace_video=True)
    clips = client.call("get_project", project=phone)["project"]["clips"]
    assert clips[0]["pan_x"] == -1 and clips[1]["pan_x"] == 0
    _, path = image("preview_timeline", project=phone, times_ms=[120])
    assert corner(pixels(path).stdout)[0] > 180
    final = render(phone, cut["revision"], "Utsnitt sjø.mp4")
    assert corner(final, 3)[0] > 180 and corner(final, 17)[2] > 120
    undo = client.call("undo_redo", project=phone, revision=cut["revision"])
    assert client.call("get_project", project=phone)["project"] == before
    assert undo["can_redo"] and (root / source).read_bytes() == original

    # A second pass can reframe an existing edit. With 3x zoom the red box
    # reaches the centre only if the crop is correct on both axes.
    adjusted = client.call("edit_timeline", project=phone, revision=undo["revision"], edits=[
        dict(op="transform", id=before["clips"][0]["id"], zoom=3, subject=[0.08, 0.12])])
    _, path = image("preview_timeline", project=phone, times_ms=[120])
    # An already composed portrait project keeps its crop under either preset.
    rendered = render(phone, adjusted["revision"], "Motiv.mp4", mobile="fit")
    center = 3 * (90 * 80 + 45)
    for raw in [pixels(path).stdout, rendered]:
        assert raw[center] > 180 and raw[center + 2] < 60
    audio_only = folder / "Lyd.wav"
    invalid = client.request("tools/call", dict(name="export_video", arguments=dict(
        project=phone, revision=adjusted["revision"], mobile="fill", output=str(audio_only),
        codec="wav", resolution="full_hd")))
    assert invalid["isError"] and not (root / audio_only).exists()
    assert (root / source).read_bytes() == original
    print("  Pass mobile export, 9:16 preview, off-centre subject, audio, editable draft and undo", flush=True)


def tracking(c, root, folder):
    movie = folder / moving(root / folder)
    project = str(folder / "Følg motivet.fjord")
    c.call("create_project", project=project, aspect="portrait", fps_milli=25000)
    c.call("import_media", project=project, revision=1, paths=[str(movie)])
    c.call("edit_timeline", project=project, revision=2, edits=[
        dict(op="append", media=1), dict(op="transform", id=2, zoom=1.7)])
    before = c.call("get_project", project=project)["project"]
    args = dict(project=project, revision=3, id=2, at_ms=1000)
    point = [0.5, 230/360]

    def reject(tool, **kwargs):
        assert c.request("tools/call", dict(name=tool, arguments=kwargs))["isError"], tool

    reject("track_subject", **args, subject=[1.5, 0])
    reject("track_subject", **dict(args, at_ms=4000))
    source = c.request("tools/call", dict(name="track_subject", arguments=args))
    assert not source["isError"] and source["content"][1]["type"] == "image"
    assert json.loads(source["content"][0]["text"])["source_ms"] == 1000
    # Keep the same visible revision and clip ID while replacing the file
    # behind the inspected frame. New coordinates require a fresh inspection.
    other = str(folder / "Annen film.fjord")
    c.call("create_project", project=other, from_project=project, revision=3)
    for path in (root / movie, root / project):
        # Inspecting another shot must not forget the first selection.
        c.call("track_subject", project=other, revision=1, id=2, at_ms=2000)
        replacement = path.with_name("new-" + path.name)
        replacement.write_bytes(path.read_bytes())
        replacement.replace(path)
        reject("track_subject", **args, subject=point)
        # An agent may inspect several frames before picking one. Seeing
        # the new shot at 2000 ms must not validate old points at 1000 ms.
        assert c.call("track_subject", **dict(args, at_ms=2000))["status"] == "select_subject"
        reject("track_subject", **args, subject=point)
        assert c.call("get_project", project=project)["project"] == before
        assert c.call("track_subject", **args)["status"] == "select_subject"
    # Comparing another frame of the same recording keeps the first usable.
    assert c.call("track_subject", **dict(args, at_ms=2000))["status"] == "select_subject"
    cancelled = c.call("track_subject", **args, subject=point)["tracking_id"]
    assert c.call("cancel_tracking", tracking_id=cancelled, wait_ms=20000)["status"] == "cancelled"
    reject("apply_tracking", project=project, revision=3, tracking_id=cancelled)
    job = c.call("track_subject", **args, subject=point)["tracking_id"]
    status = c.call("tracking_status", tracking_id=job, wait_ms=20000)
    # Fifty regular samples plus both off-grid clip boundaries.
    assert status["status"] == "complete" and status["samples"] == 52, status
    assert status["missed_samples"] == 0 and status["tracking_points"] > 3, status
    assert c.call("get_project", project=project)["project"] == before
    def pixels(path):
        return decode(path, "-an", "-vf", "scale=90:160", "-pix_fmt", "rgb24",
                      "-fps_mode", "passthrough", "-f", "rawvideo")

    def centered(data, frame):
        # The subject travels left-to-right and back, changing height too.
        # A static crop or a stale seek loses it on both sides of the seed.
        start = frame * 90 * 160 * 3
        image = data[start:start+90*160*3]
        marks = [i//3 for i in range(0, len(image), 3)
                 if image[i] > 165 and image[i+1] < 85 and image[i+2] < 85]
        assert len(marks) > 500, (frame, len(marks))
        x = sum(p % 90 for p in marks)/len(marks)
        y = sum(p // 90 for p in marks)/len(marks)
        assert abs(x-48) < 6 and abs(y-84) < 6, (frame, x, y)

    def previews(times, **draft):
        result = c.request("tools/call", dict(name="preview_timeline",
            arguments=dict(project=project, times_ms=times, **draft)))
        assert not result["isError"], result["content"][0]
        images = [p for p in result["content"] if p["type"] == "image"]
        assert len(images) == len(times)
        for p in images:
            path = root / folder / "tracked.jpg"
            path.write_bytes(b64decode(p["data"]))
            centered(pixels(path).stdout, 0)

    previews([0, 2000, 3960], tracking_id=job)
    assert c.call("get_project", project=project)["project"] == before
    saved = c.call("apply_tracking", project=project, revision=3, tracking_id=job)
    assert saved["duration_ms"] == 4000 and saved["revision"] == 4 and saved["changed"]
    reject("apply_tracking", project=project, revision=4, tracking_id=job)
    tracked = c.call("get_project", project=project)["project"]
    clip, = tracked["clips"]
    assert clip["fill"] and clip["zoom"] == 1.7 and clip["tracking_points"] == status["tracking_points"]
    assert c.call("get_project", project=project, ids=[2])["items"][0]["clip"] == {
        k: v for k, v in clip.items() if k not in ("duration_ms", "at_ms")}

    reject("preview_timeline", project=project, tracking_id=job, times_ms=[0])
    previews([2000, 0, 3000, 1000, 3960])
    output = folder / "Sporing.mp4"
    export = c.call("export_video", project=project, revision=4, output=str(output),
                    resolution="full_hd", codec="h264", quality="youtube")
    result = wait(c, export["job_id"])
    assert result["status"] == "complete" and result["file"]["frames"] == 100, result
    video = pixels(root / output)
    assert "1080x1920" in video.stderr.decode() and len(video.stdout) == 100 * 90 * 160 * 3
    for index in range(100):
        centered(video.stdout, index)
    audio = decode(root / output, "-vn", "-ac", "1", "-ar", "48000", "-f", "s16le")
    samples = memoryview(audio.stdout).cast("h")
    assert 191000 <= len(samples) <= 194000 and max(samples) > 500
    c.call("undo_redo", project=project, revision=4)
    assert c.call("get_project", project=project)["project"] == before
    c.call("undo_redo", project=project, revision=5, redo=True)
    assert c.call("get_project", project=project)["project"] == tracked
    # An identical result must not invite the agent to undo a previous edit.
    again = c.call("track_subject", **dict(args, revision=6), subject=point)["tracking_id"]
    assert c.call("tracking_status", tracking_id=again, wait_ms=20000)["status"] == "complete"
    unchanged = (root / project).read_bytes()
    repeated = c.call("apply_tracking", project=project, revision=6, tracking_id=again)
    assert not repeated["changed"] and repeated["revision"] == 6
    assert (root / project).read_bytes() == unchanged
    c.call("edit_timeline", project=project, revision=6, edits=[
        dict(op="trim", id=2, in_ms=400, out_ms=3600), dict(op="transform", id=2, speed=2)])
    previews([0, 200, 800, 1320])
    c.call("edit_timeline", project=project, revision=7, edits=[dict(op="transform", id=2, stop_tracking=True)])
    assert "tracking_points" not in c.call("get_project", project=project)["project"]["clips"][0]
    # Source 1000 ms is now at (1000 - 400) / 2 on the trimmed timeline.
    stale = c.call("track_subject", **dict(args, revision=8, at_ms=300), subject=point)["tracking_id"]
    result = c.call("tracking_status", tracking_id=stale, wait_ms=20000)
    assert result["status"] == "complete", result
    path = root / movie
    old = path.stat()
    os.utime(path, ns=(old.st_atime_ns, old.st_mtime_ns + 2_000_000_000))
    reject("preview_timeline", project=project, tracking_id=stale, times_ms=[0])
    reject("apply_tracking", project=project, revision=8, tracking_id=stale)
    assert c.call("get_project", project=project)["revision"] == 8
    print("  Pass subject tracking, seeks, 100 portrait frames, audio, undo, retiming and stop", flush=True)


def tracking_edges(c, root, folder):
    movie = folder / "Edges.mp4"
    subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-nostdin", "-v", "error",
        "-f", "lavfi", "-i", "color=blue:s=352x198:r=50:d=1",
        "-f", "lavfi", "-i", "color=red:s=12x16:r=50:d=1,drawbox=x=0:y=0:w=2:h=16:c=white:t=fill",
        "-filter_complex", "overlay=x=72+4*t*50:y=42", "-c:v", "libx264", "-pix_fmt", "yuv420p",
        root / movie], check=True, timeout=30)
    project = str(folder / "Kanter.fjord")
    c.call("create_project", project=project, aspect="portrait", fps_milli=50000)
    c.call("import_media", project=project, revision=1, paths=[str(movie)])
    c.call("edit_timeline", project=project, revision=2, edits=[
        dict(op="append", media=1), dict(op="transform", id=2, speed=.25, zoom=6)])

    def follow(rev, seed, end):
        point = [(78+4*(seed//20))/352, 50/198]
        token = c.call("track_subject", project=project, revision=rev, id=2,
                       at_ms=4*seed, subject=point)["tracking_id"]
        state = c.call("tracking_status", tracking_id=token, wait_ms=20000)
        assert state["status"] == "complete" and state["missed_samples"] == 0, state
        result = c.request("tools/call", dict(name="preview_timeline", arguments=dict(
            project=project, times_ms=[0, 4*seed, 4*end-20], tracking_id=token)))
        images = [p for p in result["content"] if p["type"] == "image"]
        assert len(images) == 3, result["content"][0]
        for i, image in enumerate(images):
            path = root / folder / "edge.jpg"
            path.write_bytes(b64decode(image["data"]))
            raw = decode(path, "-vf", "scale=90:160", "-pix_fmt", "rgb24", "-f", "rawvideo").stdout
            middle = 3 * (80 * 90 + 45)
            assert raw[middle] > 165 and raw[middle+2] < 90, (seed, i, raw[middle:middle+3])
        return token

    # An 80 ms grid around 700 ms misses the subject at the first picture
    # and the last. In a very short shot the grid would sample just the seed.
    follow(3, 700, 1000)
    c.call("edit_timeline", project=project, revision=3, edits=[dict(op="trim", id=2, out_ms=120)])
    token = follow(4, 60, 120)
    c.call("apply_tracking", project=project, revision=4, tracking_id=token)

    # At 1.2x the crop is pinned at the top. Pan by half the remaining
    # control range. The subject should move up 8 pixels at 160px height.
    def height(path, frame=0):
        raw = decode(path, "-vf", "scale=90:160", "-pix_fmt", "rgb24",
                     "-fps_mode", "passthrough", "-f", "rawvideo").stdout
        start = frame * 90 * 160 * 3
        image = raw[start:start+90*160*3]
        red = [i//270 for i in range(0, len(image), 3)
               if image[i] > 165 and image[i+1] < 85 and image[i+2] < 85]
        assert len(red) > 50, (frame, len(red))
        return sum(red)/len(red)

    def offset(revision, pan):
        c.call("edit_timeline", project=project, revision=revision, edits=[
            dict(op="transform", id=2, zoom=1.2, pan_y=pan)])
        preview = c.request("tools/call", dict(name="preview_timeline", arguments=dict(
            project=project, times_ms=[240])))
        path = root / folder / "offset.jpg"
        image, = [p for p in preview["content"] if p["type"] == "image"]
        path.write_bytes(b64decode(image["data"]))
        return height(path)

    before = offset(5, 0)
    after = offset(6, .5)
    assert abs(before-48) < 2 and abs(after-40) < 2, (before, after)
    output = folder / "offset.mp4"
    job = c.call("export_video", project=project, revision=7, output=str(output),
                 resolution="sd", codec="h264")
    assert wait(c, job["job_id"])["status"] == "complete"
    assert abs(height(root / output, 12) - after) < 1.5
    print("  Pass tracking both edges at 6x zoom, quarter speed, a 120 ms shot and pan at the boundary", flush=True)


def frame_pattern(movie, fps):
    subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-nostdin", "-v", "error",
                    "-f", "lavfi", "-i", "nullsrc=s=192x108:r="+fps,
                    "-vf", "geq=lum='20+N*10':cb=128:cr=128", "-frames:v", "20",
                    "-c:v", "libx264", "-g", "20", "-bf", "3", "-pix_fmt", "yuv420p",
                    "-colorspace", "bt709", "-color_trc", "bt709", "-color_primaries", "bt709",
                    movie], check=True, timeout=30)


def cadence(client, root, folder):
    # Distinct ascending luma lets us detect a duplicated first frame even
    # if the muxer silently trims the final sample and frame counts match.
    for rate, fps in [(59940, "60000/1001"), (29970, "30000/1001"), (23976, "24000/1001"),
                      (30000, "30"), (25000, "25"), (24000, "24"), (50000, "50"), (60000, "60")]:
        movie = folder / f"steps-{rate}.mp4"
        frame_pattern(root/movie, fps)
        project = str(movie.with_suffix(".fjord"))
        client.call("create_project", project=project, fps_milli=rate)
        client.call("import_media", project=project, revision=1, paths=[str(movie)])
        client.call("edit_timeline", project=project, revision=2, edits=[dict(op="append", media=1)])
        def levels(path):
            # The pattern is neutral. Read the center RGB pixel to avoid
            # the x86 YUV-to-gray scaler clipping adjacent dark steps.
            raw = decode(root/path, "-an", "-vf", "scale=16:8", "-pix_fmt", "rgb24",
                         "-fps_mode", "passthrough", "-f", "rawvideo").stdout
            assert len(raw) % (128*3) == 0
            return [sum(raw[i:i+3]) // 3 for i in range(72*3, len(raw), 128*3)]
        expected = levels(movie)
        assert len(expected)==20 and all(a < b for a,b in zip(expected,expected[1:]))
        step = 1000 / Fraction(fps)
        times = [int(n * step + Fraction(1,2)) for n in range(20)]
        source=client.request("tools/call",dict(name="inspect_media",arguments=dict(
            path=str(movie),times_ms=times,view="stats")))
        assert not source["isError"], source
        luma=[json.loads(b["text"])["mean_luma_pct"] for b in source["content"][1:]]
        assert len(luma)==20 and all(a+1<b for a,b in zip(luma,luma[1:])),(fps,luma)
        for codec, ext in ([("h264","mp4"),("vp9","webm")] if rate==59940 else [("h264","mp4")]):
            output = folder / f"result-{rate}.{ext}"
            job = client.call("export_video", project=project, revision=3, output=str(output),
                              resolution="sd", codec=codec)
            status = wait(client,job["job_id"])
            assert status["status"]=="complete",status
            actual = levels(output)
            assert len(actual)==status["file"]["frames"]==20, (rate,codec,actual,status)
            assert all(a+4<b for a,b in zip(actual,actual[1:])), (rate,codec,actual)
        if rate in (59940, 30000):
            # Times stored by frame stepping and shared with the agent.
            result=client.request("tools/call",dict(name="preview_timeline",arguments=dict(
                project=project,times_ms=times,view="stats")))
            assert not result["isError"], result
            light = [json.loads(b["text"])["mean_luma_pct"] for b in result["content"][1:]]
            assert len(light)==20 and all(a+1<b for a,b in zip(light,light[1:])), (rate,light)
        client.call("edit_timeline",project=project,revision=3,
                    edits=[dict(op="append",media=1),dict(op="append",media=1)])
        triple=folder/f"sequence-{rate}.mp4"
        job=client.call("export_video",project=project,revision=4,output=str(triple),
                        resolution="sd",codec="h264")
        status=wait(client,job["job_id"])
        assert status["status"]=="complete",status
        values=levels(triple)
        assert len(values)==status["file"]["frames"]==60, (rate,values,status)
        # A smooth rise followed by exactly two hard cuts to the first frame.
        resets=[i+1 for i,(a,b) in enumerate(zip(values,values[1:])) if b<=a+4]
        assert resets==[20,40],(fps,resets,values)
        assert all(abs(v-values[i%20])<5 for i,v in enumerate(values)), values
        length=client.call("get_project",project=project,limit=0)["duration_ms"]//3
        edges=[0,length-1,length,2*length-1,2*length,3*length-1]
        stills=client.request("tools/call",dict(name="preview_timeline",arguments=dict(
            project=project,times_ms=edges,view="stats")))
        assert not stills["isError"],stills
        brightness=[json.loads(b["text"])["mean_luma_pct"] for b in stills["content"][1:]]
        assert len(brightness)==6
        assert all(y<15 if i%2==0 else y>80 for i,y in enumerate(brightness)),(rate,edges,brightness)
        # Isolate just frame 40. At 59.94 fps the third clip starts at
        # edit ms 668, but the matching picture starts at 667.333... ms.
        # Giving one side a distinct curve forces separate instructions.
        cut = int(41 * step + Fraction(1,2))
        frame=client.call("get_project",project=project,at_ms=cut)
        assert frame["source_ms"]==int(step+Fraction(1,2)),(fps,cut,frame)
        third=client.call("get_project",project=project,offset=2,limit=1)["clips"][0]["id"]
        edit=client.call("edit_timeline",project=project,revision=4,edits=[
            dict(op="split",at_ms=cut),dict(op="grade",id=third,master_curve=[[0,.5],[1,.8]])])
        graded=folder/f"isolated-{rate}.mp4"
        job=client.call("export_video",project=project,revision=edit["revision"],output=str(graded),
                        resolution="sd",codec="h264")
        status=wait(client,job["job_id"])
        assert status["status"]=="complete",status
        changed=levels(graded)
        assert len(changed)==status["file"]["frames"]==60,(fps,len(changed),changed[38:44])
        assert 105<changed[40]<155 and all(abs(v-values[i])<5 for i,v in enumerate(changed) if i!=40),(
            fps,values[38:44],changed[38:44])
        times=[2*length-1,2*length,cut-1,cut,int(42*step+Fraction(1,2))]
        result=client.request("tools/call",dict(name="preview_timeline",arguments=dict(
            project=project,times_ms=times,view="stats")))
        assert not result["isError"],result
        after=[json.loads(b["text"])["mean_luma_pct"] for b in result["content"][1:]]
        assert (after[0]>80 and 45<after[1]<60 and 45<after[2]<60
                and 6<after[3]<14 and after[3]+2<after[4]<21),(fps,times,after)
        # Removing that first picture and moving its neighbor must keep
        # the same source pictures even without the original adjacency.
        fourth=client.call("get_project",project=project,offset=3,limit=1)["clips"][0]["id"]
        rev=edit["revision"]
        for action,reference in [
                (dict(op="remove",id=third),changed[:40]+changed[41:]),
                (dict(op="reorder",id=fourth,index=0),changed[41:]+changed[:41])]:
            rev=client.call("edit_timeline",project=project,revision=rev,edits=[action])["revision"]
            path=folder/f"{action['op']}-{rate}.mp4"
            job=client.call("export_video",project=project,revision=rev,output=str(path),
                            resolution="sd",codec="h264")
            status=wait(client,job["job_id"])
            assert status["status"]=="complete",status
            actual=levels(path)
            assert len(actual)==len(reference)==status["file"]["frames"],(fps,action,len(actual),len(reference))
            assert all(abs(a-b)<5 for a,b in zip(actual,reference)),(fps,action,actual,reference)
            rev=client.call("undo_redo",project=project,revision=rev)["revision"]
        print(f"  Pass {fps}, one-frame grade, preview, delete, move and undo.", flush=True)


def subframe_comment(c,folder):
    # A deliberate subframe edit does not grant permission to snap the
    # following clip's source timestamps to the project frame grid.
    project=str(folder/"subframe.fjord")
    c.call("create_project",project=project,fps_milli=25000)
    c.call("import_media",project=project,revision=1,paths=["sky.mov"])
    result=c.call("edit_timeline",project=project,revision=2,edits=[
        dict(op="append",media=1,out_ms=410),dict(op="append",media=1,out_ms=800),
        dict(op="comment",at_ms=440,text="Hold")])
    _,clip,note=result["created_ids_by_edit"]
    points=[c.call("get_project",project=project,at_ms=t)["source_ms"] for t in range(430,451)]
    assert points==list(range(20,41)),points
    def check():
        row=c.call("get_feedback",project=project,id=note)["note"]
        assert (row["item_id"],row.get("at_ms"),row["source_ms"])==(clip,440,30),row
    check()
    split=c.call("edit_timeline",project=project,revision=3,edits=[dict(op="split",at_ms=441)])
    check()
    c.call("edit_timeline",project=project,revision=4,edits=[dict(op="remove",id=split["created_ids_by_edit"][0])])
    check()
    for rev in (5,6):
        c.call("undo_redo",project=project,revision=rev)
        check()
    print("  Pass subframe clip, monotonic source times and unchanged comment after split, remove and undo.",flush=True)


def camera_rates(client,root,folder):
    # Draining a scaled PCM camera track used to stall both WAV and movie
    # exports. Distinct pictures and a steady tone also catch dropped frames,
    # a varispeed pitch change and a restarted audio clock at a split.
    movie=folder/"rate-source.mov"
    subprocess.run([os.environ.get("FFMPEG","ffmpeg"),"-nostdin","-v","error",
                    "-f","lavfi","-i","nullsrc=s=192x108:r=60:d=2",
                    "-f","lavfi","-i","sine=frequency=437:sample_rate=48000:duration=2",
                    "-vf","geq=lum='20+mod(N,20)*10':cb=128:cr=128",
                    "-c:v","libx264","-g","20","-pix_fmt","yuv420p","-c:a","pcm_s16le",
                    root/movie],check=True,timeout=30)
    def tone(pcm):
        data=memoryview(pcm).cast("h")
        samples=data[len(data)//4:3*len(data)//4]
        assert max(samples)>1000
        hz=sum(a<=0<b for a,b in zip(samples,samples[1:]))*48000/len(samples)
        assert abs(hz-437)<8,(hz,len(data))
    for speed in (.25,.5,1.9,2.25,4.):
        p=str(folder/f"rate-{speed}.fjord")
        client.call("create_project",project=p,fps_milli=30000)
        client.call("import_media",project=p,revision=1,paths=[str(movie)])
        client.call("edit_timeline",project=p,revision=2,edits=[
            dict(op="append",media=1),dict(op="transform",id=2,speed=speed)])
        duration=round(2000/speed)
        def render(revision,ext="mp4"):
            out=folder/f"rate-{speed}-{revision}.{ext}"
            job=client.call("export_video",project=p,revision=revision,output=str(out),
                            resolution="sd",codec="h264" if ext=="mp4" else "wav")
            status=wait(client,job["job_id"])
            assert status["status"]=="complete",status
            pcm=decode(root/out,"-vn","-ac","1","-ar","48000","-f","s16le").stdout
            assert abs(len(pcm)//2-duration*48)<1024,(speed,len(pcm),duration)
            tone(pcm)
            if ext=="wav":
                return
            raw=decode(root/out,"-an","-vf","scale=16:8","-pix_fmt","gray",
                       "-fps_mode","passthrough","-f","rawvideo").stdout
            return raw[72::128],memoryview(pcm).cast("h")
        before,a=render(3)
        client.call("edit_timeline",project=p,revision=3,edits=[
            dict(op="split",at_ms=t) for t in (133,233,333,367,433)])
        after,b=render(4)
        assert len(before)==len(after) and max(abs(x-y) for x,y in zip(before,after))<5
        assert len(a)==len(b) and max(abs(x-y) for x,y in zip(a,b))<=2
        if speed>=1.9:
            render(4,"wav")
        # A bounded audition away from the start of a long retimed shot.
        reply=client.request("tools/call",dict(name="audition",arguments=dict(
                project=p,from_ms=duration//2-200,length_ms=400,audio=True)))
        assert not reply["isError"],reply["content"][0]
        data=b64decode(reply["content"][-1]["data"],validate=True)
        assert len(data)==44+400*48*4
        tone(memoryview(data)[44:].cast("h")[::2].tobytes())
        print(f"  Pass camera {speed}x, 437 Hz, {len(after)} frames, five splits and audition.",flush=True)


def retimed_cut(c,root,folder):
    movie=folder/"sixty.mp4"
    subprocess.run([os.environ.get("FFMPEG","ffmpeg"),"-nostdin","-v","error","-f","lavfi",
                    "-i","color=c=red:s=192x108:r=60:d=1,drawbox=c=lime:t=fill:enable='eq(n,10)'",
                    "-c:v","libx264","-pix_fmt","yuv420p",
                    root/movie],check=True,timeout=30)
    project=str(folder/"retime.fjord")
    c.call("create_project",project=project,fps_milli=30000)
    c.call("import_media",project=project,revision=1,paths=[str(movie)])
    def change(rev,*edits):
        return c.call("edit_timeline",project=project,revision=rev,edits=list(edits))
    state=change(2,dict(op="append",media=1),dict(op="transform",id=2,speed=.5),
                 dict(op="comment",at_ms=333,text="Here"))
    pin=state["created_ids_by_edit"][-1]
    def check(owner):
        row=c.call("get_feedback",project=project,id=pin)["note"]
        frame=c.call("get_project",project=project,at_ms=333)
        assert row.get("at_ms")==333 and row["item_id"]==frame["id"]==owner,(row,frame)
        assert row["source_ms"]==frame["source_ms"]==166,(row,frame)
    check(2)
    right=change(3,dict(op="split",at_ms=333))["created_ids_by_edit"][0]
    # The precise cut at 166.5 ms is stored with a rounded in mark of 167.
    # Sample the same red picture as get_project at 166, before green frame 10.
    original=c.request("tools/call",dict(name="track_subject",arguments=dict(
        project=project,revision=4,id=right,at_ms=333)))
    assert not original["isError"], original["content"][0]
    assert json.loads(original["content"][0]["text"])["source_ms"]==166
    image=root/folder/"cut.jpg"
    image.write_bytes(b64decode(original["content"][1]["data"]))
    rgb=decode(image,"-vf","scale=16:8","-pix_fmt","rgb24","-f","rawvideo").stdout
    assert rgb[216]>165 and rgb[217]<90, rgb[216:219]
    change(4,dict(op="grade",id=right,saturation=0))
    output=folder/"retimed.mp4"
    job=c.call("export_video",project=project,revision=5,output=str(output),
               resolution="sd",codec="h264")
    status=wait(c,job["job_id"])
    assert status["status"]=="complete",status
    rgb=decode(root/output,"-an","-vf","scale=16:8","-pix_fmt","rgb24","-fps_mode","passthrough","-f","rawvideo").stdout
    pts=[tuple(rgb[k:k+3]) for k in range(216,len(rgb),3*128)]
    colored=[k for k,v in enumerate(pts) if max(v)-min(v)>30]
    assert len(pts)==60 and colored==list(range(10)),(len(pts),colored)
    check(right)
    for rev in (5,6):
        c.call("undo_redo",project=project,revision=rev)
    check(2)
    for rev,start in ((7,True),(9,False)):
        change(rev,dict(op="trim_at",at_ms=333,trim_start=start))
        note=c.call("get_feedback",project=project,id=pin)["note"]
        duration=c.call("get_project",project=project,limit=0)["duration_ms"]
        assert duration==(1667 if start else 333),duration
        if start:
            assert note.get("at_ms")==0 and note["item_id"]==2 and note["source_ms"]==166,note
        else:
            assert note.get("detached") and "at_ms" not in note,note
        c.call("undo_redo",project=project,revision=rev+1)
        check(2)
    print("  Pass half-speed cut, color on frame 10, pin at 333 ms, Q/W and undo.",flush=True)


    project=str(folder/"switch-speed.fjord")
    c.call("create_project",project=project,fps_milli=30000)
    c.call("import_media",project=project,revision=1,paths=[str(movie)])
    state=change(2,dict(op="append",media=1),dict(op="comment",at_ms=333,text="Here"),
                 dict(op="transform",id=2,speed=2))
    pin=state["created_ids_by_edit"][1]
    def position():
        row=c.call("get_feedback",project=project,id=pin)["note"]
        return row["item_id"],row.get("at_ms")
    assert position()==(2,167)
    for rev,op in [(3,dict(op="split",at_ms=167)),(5,dict(op="trim_at",at_ms=167,trim_start=True)),
                   (7,dict(op="trim_at",at_ms=167,trim_start=False))]:
        result=change(rev,op)
        right=result["created_ids_by_edit"][0]
        assert position()==((right,167) if rev==3 else (2,0 if rev==5 else None)),position()
        c.call("undo_redo",project=project,revision=rev+1)
        assert position()==(2,167)
    print("  Pass speed change after pin, split at displayed label, both trims and undo.",flush=True)


def tiny_section(c,root,folder):
    movie=folder/"tiny.mp4"
    frame_pattern(root/movie,"60")
    project=str(folder/"tiny.fjord")
    c.call("create_project",project=project,fps_milli=60000)
    c.call("import_media",project=project,revision=1,paths=[str(movie)])
    def change(rev,*edits):
        return c.call("edit_timeline",project=project,revision=rev,edits=list(edits))
    result=change(2,*([dict(op="append",media=1)]*3),dict(op="comment",at_ms=700,text="Here"))
    clip,pin=result["created_ids_by_edit"][-2:]
    def check(owner,at):
        row=c.call("get_feedback",project=project,id=pin)["note"]
        frame=c.call("get_project",project=project,at_ms=at)
        assert row.get("at_ms")==at and row["item_id"]==frame["id"]==owner,(row,frame)
        assert row["source_ms"]==frame["source_ms"]==33,(row,frame)
    check(clip,700)
    middle=change(3,dict(op="split",at_ms=667))["created_ids_by_edit"][0]
    check(middle,700)
    right=change(4,dict(op="split",at_ms=700))["created_ids_by_edit"][0]
    check(right,700)
    change(5,dict(op="remove",id=middle))
    check(right,667)
    for rev,owner in [(6,right),(7,middle),(8,clip)]:
        c.call("undo_redo",project=project,revision=rev)
        check(owner,700)
    print("  Pass one-millisecond edit before a 60 fps pin, split again, delete and undo.",flush=True)


def boundary_items(exe, root, folder):
    # The third shot starts at label 668, picture time 667.333 ms. The next
    # stepped frame is 684, corresponding to source label 17, not 684-668.
    movie=folder/"boundary.mp4"
    frame_pattern(root/movie,"60000/1001")
    project=str(folder/"boundary.fjord")
    with Client(exe,root) as c:
        c.call("create_project",project=project,fps_milli=59940)
        c.call("import_media",project=project,revision=1,paths=[str(movie),"logo.png","sky.mov"])
        result=c.call("edit_timeline",project=project,revision=2,edits=[dict(op="append",media=1)]*3+
            [dict(op="comment",at_ms=t,text=str(t)) for t in (684,717)])
        clip=result["created_ids_by_edit"][2]

    # Read the saved project with a fresh process. Exercise both quick-trim
    # source marks and split/undo before drawing graphics on the same cut.
    with Client(exe,root) as c:
        def change(rev,op):
            return c.call("edit_timeline",project=project,revision=rev,edits=[op])
        def check(first,second):
            rows=c.call("get_feedback",project=project,status="answered")["notes"]
            values={row["text"]:(row.get("at_ms"),row["source_ms"]) for row in rows}
            assert values=={"684":(first,17),"717":(second,50)},values
            for at,source in values.values():
                assert c.call("get_project",project=project,at_ms=at)["source_ms"]==source
        check(684,717)
        change(3,dict(op="trim",id=clip,in_ms=17))
        check(668,701)
        c.call("undo_redo",project=project,revision=4)
        check(684,717)
        change(5,dict(op="split",at_ms=684))
        check(684,717)
        rev=c.call("undo_redo",project=project,revision=6)["revision"]
        check(684,717)

        # Dividing a continuous source between frames does not change the
        # source clock. The next cut lies exactly on the pinned picture.
        created=change(rev,dict(op="comment",at_ms=751,text="Second cut"))
        pin=created["created_ids_by_edit"][0]
        def pinned(owner,at=751):
            row=c.call("get_feedback",project=project,id=pin)["note"]
            frame=c.call("get_project",project=project,at_ms=at)
            assert row.get("at_ms")==at and row["item_id"]==frame["id"]==owner,(row,frame)
            assert row["source_ms"]==frame["source_ms"]==83,(row,frame)
        pinned(clip)
        first=change(created["revision"],dict(op="split",at_ms=680))
        middle=first["created_ids_by_edit"][0]
        pinned(middle)
        second=change(first["revision"],dict(op="split",at_ms=751))
        right=second["created_ids_by_edit"][0]
        pinned(right)
        rev=change(second["revision"],dict(op="remove",id=middle))["revision"]
        pinned(right,680)
        for owner in (right,middle,clip):
            rev=c.call("undo_redo",project=project,revision=rev)["revision"]
            pinned(owner)
        rev=c.call("undo_redo",project=project,revision=rev)["revision"]
        check(684,717)
        for item in (2,3):
            create=change(rev,dict(op="add_overlay",media=item,width=1.0,duration_ms=16,at_ms=668))
            layer=create["created_ids_by_edit"][0]
            rev=create["revision"]
            for opacity in (1.,.5):
                if opacity<1:
                    rev=change(rev,dict(op="overlay",id=layer,opacity=opacity))["revision"]
                response=c.request("tools/call",dict(name="preview_timeline",arguments=dict(
                    project=project,times_ms=[667,668,683,684],view="stats")))
                assert not response["isError"],response
                levels=[json.loads(b["text"])["mean_luma_pct"] for b in response["content"][1:]]
                expected=(67 if item==2 else 39)*opacity+6*(1-opacity)
                assert levels[0]>80 and 6<levels[3]<14 and all(abs(v-expected)<4 for v in levels[1:3]),levels
                out=folder/f"flash-{rev}.mp4"
                job=c.call("export_video",project=project,revision=rev,resolution="sd",codec="h264",output=str(out))
                status=wait(c,job["job_id"])
                assert status["status"]=="complete" and status["file"]["frames"]==60,status
                raw=decode(root/out,"-an","-vf","scale=16:8","-pix_fmt","rgb24",
                           "-fps_mode","passthrough","-f","rawvideo").stdout
                pixels=[tuple(raw[k:k+3]) for k in range(3*72,len(raw),3*128)]
                assert len(pixels)==60 and [i for i,v in enumerate(pixels) if max(v)-min(v)>30]==[40],pixels
                r,g,b=pixels[40]
                assert abs((r-b)-(250 if item==2 else -190)*opacity)<15,(item,opacity,r,g,b)
                saved=c.call("get_project",project=project,track="overlays")["overlays"][0]
                assert saved["at_ms"]==668 and saved["duration_ms"]==16
            rev=change(rev,dict(op="remove",id=layer))["revision"]
        print("  Pass saved comments through trim, split and undo, single-frame PNG and video at 59.94.",flush=True)


def grade_camera(client, folder):
    # At 30 fps edit frame 22 is 733 ms and source frame 2 is 67 ms.
    # A grade on just one side of a split should leave samples identical.
    for movie, start in [("Pocket 4K.mp4",0), ("delayed.mov",1000)]:
        project=str(folder/f"camera-{start}.fjord")
        client.call("create_project",project=project,fps_milli=30000)
        client.call("import_media",project=project,revision=1,paths=[movie])
        client.call("edit_timeline",project=project,revision=2,edits=[
            dict(op="append",media=1,in_ms=start,out_ms=start+667),
            dict(op="append",media=1,in_ms=start,out_ms=start+1000),
            dict(op="comment",at_ms=733,text="This frame")])
        def listen():
            frame=client.call("get_project",project=project,at_ms=733)
            note=client.call("get_feedback",project=project,status="answered")["notes"][0]
            assert frame["source_ms"]==note["source_ms"]==start+67,(movie,frame,note)
            response=client.request("tools/call",dict(name="audition",arguments=dict(
                project=project,from_ms=0,length_ms=1667,audio=True)))
            assert not response["isError"],response["content"][0]
            wav=b64decode(response["content"][-1]["data"],validate=True)
            assert wav[:4]==b"RIFF" and len(wav)==44+1667*48*4
            return memoryview(wav)[44:].cast("h")
        before=listen()
        # Repeated AAC decoding of an unedited file can round a sample
        # either way at the very last bit. PCM decodes exactly.
        def difference():
            return max(abs(a-b) for a,b in zip(before,listen()))
        client.call("edit_timeline",project=project,revision=3,edits=[
            dict(op="split",at_ms=733),
            dict(op="grade",id=3,master_curve=[[0,.5],[1,.8]])])
        assert difference()<=(1 if movie.endswith(".mp4") else 0),movie
        client.call("edit_timeline",project=project,revision=4,edits=[dict(op="mix",id=3,volume=0)])
        assert difference()>500,movie
    print("  Pass source marks and unchanged camera audio after a grade for AAC and delayed PCM.",flush=True)


def last_source_point(client, root, folder):
    # Trim times may equal the exclusive end. Source sample queries may not.
    project=str(folder/"slow.fjord")
    client.call("create_project",project=project)
    client.call("import_media",project=project,revision=1,paths=["sky.mov"])
    client.call("edit_timeline",project=project,revision=2,edits=[
        dict(op="append",media=1,in_ms=1000,out_ms=2000),
        dict(op="transform",id=2,speed=.25),
        dict(op="comment",at_ms=3999,text="Last frame")])
    note=client.call("get_feedback",project=project,status="answered")["notes"][0]
    for at in (0, 2, 1202, 3999):
        frame=client.call("get_project",project=project,at_ms=at)
        assert frame["source_ms"]==1000+at//4,frame
    assert note["source_ms"]==frame["source_ms"]==1999
    client.call("inspect_media",path="sky.mov",times_ms=[frame["source_ms"]])
    invalid=client.request("tools/call",dict(name="inspect_media",arguments=dict(
        path="sky.mov",times_ms=[2000])))
    assert invalid["isError"]
    print("  Pass slow motion lookup, feedback and source inspection agree at the last sample.",flush=True)


def sync_timing(client, root, folder):
    # The camera recorded a tone only between seconds 1 and 2 of a 4 s movie.
    for speed, start, expected_start, expected_end in [(1,0,1,2),(2,0,0.5,1),(1,1500,0,0.5)]:
        name=f"sync-{speed}-{start}"
        project=str(folder/(name+".fjord"))
        client.call("create_project",project=project)
        client.call("import_media",project=project,revision=1,paths=["delayed.mov"])
        rev=client.call("edit_timeline",project=project,revision=2,edits=[
            dict(op="append",media=1,in_ms=start),dict(op="transform",id=2,speed=speed)])["revision"]
        output=folder/(name+".wav")
        job=client.call("export_video",project=project,revision=rev,output=str(output),resolution="sd",codec="wav")
        status=wait(client,job["job_id"])
        assert status["status"]=="complete",status
        result=decode(root/output,"-vn","-ac","1","-ar","48000","-f","s16le")
        samples=memoryview(result.stdout).cast("h")
        duration=(4-start/1000)/speed
        assert abs(len(samples)-duration*48000)<1024, (name,len(samples),duration)
        audible=[i/48000 for i,sample in enumerate(samples) if abs(sample)>500]
        assert audible and abs(audible[0]-expected_start)<0.05 and abs(audible[-1]-expected_end)<0.05, (
            name, audible[:1], audible[-1:], expected_start, expected_end)
        print(f"  Pass {name}, camera tone {audible[0]:.3f}–{audible[-1]:.3f} s",flush=True)


def run(executable,root,project):
    failures = []
    with Client(executable,root) as c, tempfile.TemporaryDirectory(dir=root) as dest:
        output = Path(dest).relative_to(root)
        rev = c.call("get_project", project=project)["revision"]
        def submit(codec,name,quality="balanced"):
            return c.call("export_video", project=project, revision=rev, output=str(output/name),
                          codec=codec, resolution="sd", quality=quality)["job_id"]

        for i,(codec,ext,video,audio) in enumerate(FORMATS):
            name = f"{codec}.{ext}"
            try:
                quality = ["compact","balanced","high"][i%3]
                status = wait(c, submit(codec, name, quality))
                assert status["status"]=="complete",status
                assert status["file"]["frames"] == (60 if video else 0),status
                assert status["file"]["quality"]==quality
                validate(root/output/name,video,audio)
                print("  Pass",name,flush=True)
            except Exception as e:
                failures.append((name,repr(e)[:600]))
                print("  Failed",failures[-1],flush=True)

        # A conflicting extension fails synchronously and never creates a job.
        for codec,name in [("vp9","bad.mp4"),("h264","h264.mov")]:
            result = c.request("tools/call", {"name":"export_video","arguments":{
                "project":project,"revision":rev,"codec":codec,"output":str(output/name),"resolution":"sd"}})
            assert result["isError"], result
        assert not (root/output/"bad.mp4").exists()
        job = submit("vp9","continue.webm")
        invalid = c.request("tools/call",dict(name="cancel_export",arguments=dict(job_id=job,wait_ms=20001)))
        assert invalid["isError"] and "wait_ms" in invalid["content"][0]["text"]
        assert wait(c,job)["status"]=="complete" and (root/output/"continue.webm").is_file()
        job = submit("vp9","cancel.webm")
        c.call("cancel_export",job_id=job)
        assert wait(c,job)["status"]=="cancelled"
        assert not (root/output/"cancel.webm").exists()
        assert not list(Path(dest).glob(".fjordcut-*"))
        layouts(c,root,output)
        mobile(c,root,output)
        tracking(c,root,output)
        tracking_edges(c,root,output)
        camera_rates(c,root,output)
        retimed_cut(c,root,output)
        tiny_section(c,root,output)
        subframe_comment(c,output)
        boundary_items(executable,root,output)
        grade_camera(c,output)
        last_source_point(c,root,output)
        sync_timing(c,root,output)
        cadence(c,root,output)
    assert not failures,failures


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),sys.argv[3])
