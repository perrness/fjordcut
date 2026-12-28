"""Exercise a four-hour synthetic source through the public stdio interface."""
import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from workflow import Client, decode


UHD = os.environ.get("VLOG_UHD") == "1"
FPS = 30 if UHD else 24


def footage(directory):
    directory.mkdir(exist_ok=True)
    short = directory / "minute.mov"
    movie = directory / "journey.mov"

    def make(*args):
        subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-nostdin", "-loglevel", "error",
                        *map(str, args)], timeout=90, check=True)

    if UHD and not movie.exists():
        # One GOP per second. Repeat four short 4K10 clips to exercise long
        # HEVC sample tables and off-keyframe seeks without private material.
        items = []
        for number, effect in enumerate(["null", "hue=h=100", "hflip", "drawbox=c=black:t=fill"]):
            part = directory.parent / f"part{number}.mov"
            make("-f", "lavfi", "-i", "testsrc2=s=640x360:r=1:d=1", "-vf",
                 f"{effect},fps=30,scale=3840:2160:flags=neighbor,format=yuv420p10le",
                 "-c:v", "libx265", "-x265-params", "log-level=error:pools=3:frame-threads=2",
                 "-preset", "ultrafast", "-crf", 29, "-bf", 0, "-g", 30, "-tag:v", "hvc1",
                 "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", part)
            items.extend([f"file '{part.name}'"]*15)
        playlist = directory.parent / "scenes.ffconcat"
        playlist.write_text("ffconcat version 1.0\n" + "\n".join(items) + "\n")
        make("-f", "concat", "-safe", 1, "-i", playlist, "-an", "-c:v", "copy", "-tag:v", "hvc1", short)
        make("-stream_loop", 239, "-i", short, "-t", 14400, "-c", "copy", "-tag:v", "hvc1", movie)
        print(f"UHD source {movie.stat().st_size/1e6:.1f} MB", flush=True)
    if not movie.exists():
        # Four different scenes per minute. The final 15 s are black.
        make("-f", "lavfi", "-i", "testsrc2=s=320x180:r=2:d=60", "-vf",
             "hue=h=100:enable='between(t,15,29.999)',hflip=enable='between(t,30,44.999)',"
             "drawbox=c=black:t=fill:enable='gte(t,45)'",
             "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", 2,
             "-bf", 0, short)
        make("-stream_loop", 239, "-i", short, "-t", 14400, "-c", "copy", movie)
    return movie


def reject(c, tool, **args):
    result = c.request("tools/call", dict(name=tool, arguments=args))
    assert result["isError"], (tool, result["content"][0])
    return result["content"][0]["text"]


def compare_text(label, complete, small, factor):
    def encode(obj):
        return json.dumps(obj, separators=(",", ":"), ensure_ascii=False)
    full, brief = encode(complete), encode(small)
    assert len(brief)*factor < len(full), (len(full), len(brief))
    print(f"{label} | text characters {len(full)} -> {len(brief)}", flush=True)
    if os.environ.get("TOKEN_TEST") == "1":
        import tiktoken
        tokenizer = tiktoken.get_encoding("o200k_base")
        large, compact = len(tokenizer.encode(full)), len(tokenizer.encode(brief))
        assert compact*factor < large
        print(f"{label} | o200k_base, JSON text only {large} -> {compact}", flush=True)


def long_export(c, root, folder, project, revision):
    output = str((folder / "travel.mp4").relative_to(root))
    start = time.monotonic()
    job = c.call("export_video", project=project, revision=revision, output=output,
                 codec="h264", resolution="uhd" if UHD else "hd", quality="youtube")
    while True:
        assert time.monotonic()-start < (3600 if UHD else 1200), "20 min export timeout"
        result = c.call("export_status", job_id=job["job_id"], wait_ms=20000)
        if result["status"] != "rendering":
            break
        print("Rendering", result["percent"], flush=True)
    assert result["status"] == "complete", result
    info = result["file"]
    assert info["frames"] == 1200*FPS and info["duration_ms"] == 1200000, info
    assert info["quality"] == "youtube"
    print(f"Rendered 20:00 in {time.monotonic()-start:.2f}s", flush=True)
    # Count every decoded frame independently of the Apple writer's report.
    check = subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-nostdin", "-hide_banner",
        *(["-hwaccel", "videotoolbox"] if UHD else []), "-i", root / output, "-an", "-vf", "scale=16:9", "-pix_fmt", "gray", "-fps_mode",
        "passthrough", "-f", "rawvideo", "-"], capture_output=True, check=True, timeout=1200 if UHD else 300)
    meta = check.stderr.decode().split("Stream mapping:")[0]
    for term in ["00:20:00", "3840x2160" if UHD else "1280x720", f"{FPS} fps", "h264 (High)", "bt709", "Audio: aac", "48000 Hz"]:
        assert term in meta, meta
    assert len(check.stdout) == 1200*FPS*144, len(check.stdout)
    # All-black intervals should have lost to well-exposed alternatives.
    assert min(sum(check.stdout[i:i+144]) for i in range(0, len(check.stdout), FPS*144)) > 144*40
    print(f"Pass: full {info['width']}x{info['height']} YouTube file decoded, {1200*FPS} frames, SDR, AAC stereo.", flush=True)


def run(executable, root):
    with tempfile.TemporaryDirectory(dir=root) as tmp, Client(executable, root) as c:
        folder = Path(tmp)
        movie = footage(folder/"camera")
        # Only import the long file. Keep the minute used to generate it elsewhere.
        (folder/"camera"/"minute.mov").rename(folder/"minute.mov")
        name = str((folder/"Journey.fjord").relative_to(root))
        c.call("create_project", project=name, fps_milli=FPS*1000)
        data = c.call("import_media", project=name, revision=1, folder=str(movie.parent.relative_to(root)))
        assert data["video_ms"] == 14400000 and data["total_files"] == 1 and data["media_ids"] == [1]
        if UHD:
            clip = c.call("get_project",project=name,ids=[1])["items"][0]["media"]
            assert (clip["width"], clip["height"], clip["fps"]) == (3840,2160,30),clip
            header = decode(movie,"-vframes","1","-f","null").stderr.decode().split("Stream mapping:")[0]
            assert "hevc (Main 10)" in header and "yuv420p10le" in header, header
        c.call("import_media", project=name, revision=2, paths=["music.wav"])
        p = dict(project=name, revision=3)
        reject(c, "scan_footage", **p, interval_ms=250)
        started = time.monotonic()
        scan = c.call("scan_footage", **p)
        assert scan["expected"] == 960
        sid = scan["scan_id"]
        while True:
            assert time.monotonic()-started < (1200 if UHD else 360), "Scan timed out"
            summary = c.call("scan_status", scan_id=sid, overview=True, wait_ms=20000)
            if summary["status"] == "scanning":
                print("Sampled", summary["completed"], flush=True)
            if summary["status"] != "scanning":
                break
        assert summary["status"] == "complete" and summary["samples"] == 960 and summary["skipped"] == 0, summary
        print(f"Scanned 960/960 samples in {time.monotonic()-started:.2f}s, 4h synthetic source", flush=True)
        assert len(summary["rows"]) == 12 and summary["rows"][0][0] <= 80 and summary["rows"][-1][0] > 880
        assert all(r[0] % 4 != 0 for r in summary["rows"])
        area = c.call("scan_status", scan_id=sid, overview=True, offset=560, end=655, limit=4)
        assert len(area["rows"]) == 4 and all(560 < r[0] <= 655 for r in area["rows"])
        page = c.request("tools/call", dict(name="scan_status", arguments=dict(
            scan_id=sid, offset=940, limit=20, details=True)))
        details = json.loads(page["content"][0]["text"])
        assert details["next_offset"] == 960 and details["items"][0]["id"] == 941
        assert details["items"][-1]["score"] < 10 and details["items"][-2]["score"] > 55
        sheet = folder/"check.jpg"
        sheet.write_bytes(base64.b64decode(page["content"][1]["data"], validate=True))
        assert len(decode(sheet, "-f", "rawvideo", "-pix_fmt", "rgb24").stdout) == 928*750*3
        print("Pass: one overview, one area, numbered final 20-frame sheet decoded.", flush=True)

        defaults = dict(**p, scan_id=sid, target_ms=1200000)
        automatic = c.call("assemble_vlog", **defaults, dry_run=True, details=True, rhythm=dict(varied=False))
        shots = automatic["shots"]
        assert len(shots) == 150 and all(s["out_ms"]-s["in_ms"] == 8000 for s in shots)
        assert all(a["out_ms"] <= b["in_ms"] for a, b in zip(shots, shots[1:]))
        assert all(s["sample_id"] % 4 != 0 for s in shots)
        assert shots[0]["in_ms"] < 100000 and shots[-1]["in_ms"] > 14300000
        reject(c, "assemble_vlog", **defaults, sections=[dict(first=1, duration_ms=10)])
        reject(c, "assemble_vlog", **defaults, sections=[dict(first=1, last=960, label="x"*121, duration_ms=1200000)])
        reject(c, "assemble_vlog", **defaults, storyboard=21)
        reject(c, "assemble_vlog", **defaults, palette=dict(shadows="bad-color"))
        assert c.call("get_project", project=name, limit=0)["revision"] == 3

        # Hook near the end, then two chronological chapters. Hold selected moments.
        recipe = dict(**defaults, sections=[dict(first=902, duration_ms=8000, label="Åpning"),
            dict(first=1, last=320, duration_ms=392000, label="Reisen", keep=[17, 257]),
            dict(first=321, last=960, duration_ms=800000, label="Ved havet")], skip=[5, 41, 83], look="travel",
            palette=dict(shadows="#28555F", highlights="#FFCB8C", strength=0.2))
        draft = c.call("assemble_vlog", **recipe, dry_run=True, storyboard=8)
        full = c.call("assemble_vlog", **recipe, dry_run=True, details=True)
        assert draft["duration_ms"] == full["duration_ms"] == 1200000
        assert "shots" not in draft and draft["sections"] == full["sections"]
        selected = [s["sample_id"] for s in full["shots"]]
        assert selected[0] == 902 and {17, 257}.issubset(selected)
        assert {5, 41, 83}.isdisjoint(selected) and len(set(selected)) == len(selected) == 150
        compare_text("Plan", full, draft, 10)
        reject(c, "assemble_vlog", **p, draft_id=draft["draft_id"])
        reject(c, "assemble_vlog", **p, draft_id=full["draft_id"], palette=dict(shadows="#000000"))
        apply = dict(**p, draft_id=full["draft_id"])
        saved = c.call("assemble_vlog", **apply)
        reject(c, "assemble_vlog", **apply)
        assert [s["count"] for s in saved["sections"]] == [1,49,100]
        assert "clip_ids" not in saved and saved["revision"] == 4
        first, chapter, end = saved["sections"]
        markers = c.call("get_project", project=name, track="markers")["markers"]
        assert [(m["at_ms"], m["label"]) for m in markers] == [(0, "Åpning"), (8000, "Reisen"), (400000, "Ved havet")]
        assert [s["marker_id"] for s in saved["sections"]] == [m["id"] for m in markers]
        retry = c.call("assemble_vlog", **dict(recipe, revision=4, dry_run=True))
        assert [s["preserved_marker"] for s in retry["sections"]] == [m["id"] for m in markers]
        reject(c, "assemble_vlog", **recipe)
        reject(c, "assemble_vlog", **dict(recipe, revision=4))
        doc = c.call("get_project", project=name, compact=False)
        brief = c.call("get_project", project=name, limit=0)
        compare_text("Project", doc, brief, 100)
        assert brief["revision"] == 4 and brief["clip_count"] == len(doc["project"]["clips"]) == 150
        assert brief["duration_ms"] == 1200000 and len(brief["clips"]) == 0
        assert len(c.call("get_project", project=name)["clips"]) == 12
        last = c.call("get_project", project=name, offset=149, limit=1)["clips"][0]
        assert last["id"] == end["last_id"] and last["at_ms"] + last["duration_ms"] == 1200000
        assert len({s["out_ms"]-s["in_ms"] for s in full["shots"]}) > 3
        assert all(s["in_ms"] == t["in_ms"] and s["out_ms"] == t["out_ms"]
                   for s,t in zip(full["shots"], doc["project"]["clips"]))

        # Ordered picks and fixed times. Revert, then make one targeted change.
        directed = c.call("assemble_vlog", project=name, revision=4, scan_id=sid, target_ms=18000,
            picks=[203, dict(sample_id=10, duration_ms=4000, focus_ms=135000), 15], replace_video=True, details=True)
        assert directed["shots"][1]["in_ms"] == 135000 and directed["shots"][1]["out_ms"] == 139000
        assert directed["replaced_clips"] == 150
        assert c.call("undo_redo", project=name, revision=5)["revision"] == 6
        grade = dict(op="grade", id=chapter["first_id"], through=chapter["last_id"], exposure=0.15)
        edit = c.call("edit_timeline", project=name, revision=6, edits=[grade,
            dict(op="add_sound", media=2, at_ms=0, volume=0.22, fade_out_ms=800),
            dict(op="add_overlay", text="Nordlys", style="postcard", at_ms=250, duration_ms=3000)])
        assert edit["duration_ms"] == 1200000
        items = c.call("get_project", project=name,
            ids=[first["first_id"], chapter["first_id"], chapter["last_id"], end["first_id"]])["items"]
        exposure = [round(x["clip"]["grade"]["exposure"], 2) for x in items]
        assert exposure[0] == exposure[-1] and exposure[0] != 0.15 and exposure[1:3] == [0.15]*2
        assert items[0]["clip"]["grade"]["wheels"]["gain"]["x"] > 0
        preview = c.call("preview_timeline", project=name, times_ms=[500, 601000, 1199500], scopes=True)
        assert preview["revision"] == 7
        overview = c.request("tools/call", dict(name="preview_timeline", arguments=dict(project=name)))
        assert len(overview["content"]) == 3 and overview["content"][2]["type"] == "image"
        assert len(json.loads(overview["content"][1]["text"])["rows"]) == 8
        print("Pass: 4h to 20min, 150 editable shots, chapters by range, palette, music, title, scopes, undo.", flush=True)
        start = time.monotonic()
        checked, calls, replies = 0, 0, []
        offset = 0
        while offset is not None:
            report = c.call("preview_timeline", project=name, review_from=offset)
            assert report["revision"] == 7 and 1 <= report["checked"] <= 50 and len(report["worst"]) <= 6
            assert all("dark" not in s["flags"] for s in report["worst"]), report
            checked += report["checked"]
            offset = report["next_offset"]
            assert offset == (checked if checked < 150 else None), report
            calls += 1
            replies.append(report)
        assert checked == 150 and calls >= 3
        if time.monotonic()-start < 15:
            assert calls == 3
        print(f"Pass: local review of {checked} rendered shot centers in {time.monotonic()-start:.2f}s, "
              f"{calls} text-only calls with {len(json.dumps(replies))} total characters.", flush=True)
        if os.environ.get("VLOG_EXPORT") == "1":
            long_export(c, root, folder, name, edit["revision"])
        os.utime(movie, (1, 1))
        err = reject(c, "assemble_vlog", **dict(defaults, revision=7, replace_video=True))
        assert "changed" in err and c.call("get_project",project=name,limit=0)["revision"] == 7


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
