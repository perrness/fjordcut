"""Offline Whisper test with two synthetic Norwegian lines separated by silence."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from unittest.mock import patch

from workflow import Client, decode


def fixture(folder):
    # Local speech synthesis only. Never record a microphone or use personal media.
    lines = ["Hei! Har du lyst til å bli med på tur til Bergen i morgen?",
             "Ja, gjerne! Vi kan ta toget fra Oslo klokka ni."]
    for index, line in enumerate(lines):
        name = folder / f"{index}.aiff"
        subprocess.run(["/usr/bin/say", "-v", "Nora", "-o", name, line], check=True, timeout=30)
        assert name.stat().st_size > 16000, "Test requires the macOS Nora voice"
    ffmpeg = [os.environ["FFMPEG"], "-nostdin", "-loglevel", "error", "-n"]
    subprocess.run([*ffmpeg, "-i", "0.aiff", "-i", "1.aiff", "-filter_complex",
                    "[0]adelay=1200:all=1,apad=pad_dur=2.4[a];[1]apad=pad_dur=1.2[b];"
                    "[a][b]concat=n=2:v=0:a=1", "-ac", "1", "-ar", "48000", "speech.wav"],
                   cwd=folder, check=True, timeout=30)
    subprocess.run([*ffmpeg, "-f", "lavfi", "-i", "color=c=0x326086:size=640x360:rate=25",
                    "-i", "speech.wav", "-shortest", "-c:v", "libx264", "-preset", "ultrafast",
                    "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le", "talk.mov"],
                   cwd=folder, check=True, timeout=30)


def cancel_conversion(exe, folder):
    # Start a new server with an empty cache. Delay only the conversion so
    # cancellation has to reach a running child, not just the job queue.
    project = "Konvertering.fjord"
    subprocess.run([os.environ["FFMPEG"], "-nostdin", "-loglevel", "error", "-n",
                    "-i", "talk.mov", "-c", "copy", "talk.mkv"], cwd=folder,
                   check=True, timeout=30)
    with Client(exe, folder) as c:
        c.call("create_project", project=project)
        c.call("import_media", project=project, revision=1, paths=["talk.mov", "talk.mkv"])
        c.call("edit_timeline", project=project, revision=2,
               edits=[dict(op="append", media=1), dict(op="append", media=2)])
        state = c.call("get_project", project=project, compact=False)
        assert state["project"]["media"][1]["prepared"]
        second = state["project"]["clips"][0]["out_ms"]
    marker = folder / "converting"
    shim = folder / "slow-ffmpeg"
    shim.write_text("""#!/usr/bin/env python3
import os, sys, time
if 'fd:' in sys.argv and '-map_chapters' in sys.argv:
    open(os.environ['TEST_CONVERTING'], 'w').close()
    time.sleep(8)
os.execv(os.environ['FFMPEG'], [os.environ['FFMPEG'], *sys.argv[1:]])
""")
    shim.chmod(0o700)
    with patch.dict(os.environ, FJORDCUT_FFMPEG=str(shim), TEST_CONVERTING=str(marker),
                    FJORDCUT_CACHE_DIR=str(folder / "empty-cache")), Client(exe, folder) as c:
        def begin(start, end):
            job = c.call("transcribe_timeline", project=project, revision=3, language="no",
                         from_ms=start, to_ms=end)
            return dict(transcription_id=job["transcription_id"])

        job = begin(second, second + 5000)
        for _ in range(200):
            if marker.exists():
                break
            time.sleep(0.05)
        assert marker.exists(), "Conversion never started"
        stopped = c.call("cancel_transcription", **job, wait_ms=2000)
        assert stopped["status"] == "cancelled", stopped
        marker.unlink()
        job = begin(0, 5000)
        for _ in range(6):
            status = c.call("transcription_status", **job, wait_ms=20000)
            if status["status"] != "transcribing":
                break
        assert status["status"] == "complete" and status["count"] > 0, status
        assert not marker.exists(), "Converted a file outside the requested range"
        assert c.call("get_project", project=project, limit=0)["revision"] == 3
        print("Pass: cancelled active conversion and skipped out-of-range sources.", flush=True)


def run(exe, folder):
    fixture(folder)
    project = "Tale.fjord"
    with Client(exe, folder) as c:
        def reject(tool, **args):
            response = c.request("tools/call", dict(name=tool, arguments=args))
            assert response["isError"], (tool, args, response)

        def start(revision, **kwargs):
            result = c.call("transcribe_timeline", project=project, revision=revision, **kwargs)
            assert result["status"] == "transcribing"
            return dict(transcription_id=result["transcription_id"])

        def wait(job):
            for _ in range(6):
                state = c.call("transcription_status", **job, wait_ms=20000)
                assert "cues" not in state  # Text is opt-in.
                if state["status"] == "complete":
                    return state
                assert state["status"] == "transcribing" and 0 <= state["percent"] < 100, state
            raise AssertionError("Transcription timed out")

        def edit(revision, *edits):
            return c.call("edit_timeline", project=project, revision=revision, edits=edits)

        def layers():
            return c.call("get_project", project=project, track="overlays")["overlays"]

        c.call("create_project", project=project)
        reject("transcribe_timeline", project=project, revision=1)
        c.call("import_media", project=project, revision=1, paths=["talk.mov", "speech.wav"])
        ids = edit(2, dict(op="append", media=1, in_ms=500),
                   dict(op="classify", media=2, music=True),
                   dict(op="add_sound", media=2, at_ms=1700),
                   dict(op="add_overlay", text="Original", at_ms=0, duration_ms=800, y=0.15)
                   )["created_ids_by_edit"]
        before = (folder / project).read_bytes()
        for bad in [dict(from_ms=-1), dict(from_ms=4, to_ms=4), dict(to_ms=99999),
                    dict(language="--help"), dict(language="zz"), dict(language="nor"),
                    dict(model="outside"), dict(program="other")]:
            reject("transcribe_timeline", project=project, revision=3, **bad)
        reject("transcribe_timeline", project=project, revision=2)
        cancelled = start(3)
        stopped = c.call("cancel_transcription", **cancelled, wait_ms=20000)
        assert stopped["status"] == "cancelled", stopped
        reject("add_subtitles", project=project, revision=3, **cancelled)
        job = start(3, language="no")
        reject("transcription_status", **cancelled)
        reject("transcription_status", **job, wait_ms=20001)
        reject("transcription_status", **job, limit=101)
        state = wait(job)
        assert state["languages"] == ["no"] and state["count"] >= 2, state
        page = c.call("transcription_status", **job, limit=1)
        assert page["next_offset"] == 1 and len(page["cues"]) == 1
        cues = page["cues"] + c.call("transcription_status", **job, limit=100, offset=1)["cues"]
        assert len(cues) == state["count"]
        words = " ".join(row["text"] for row in cues).lower()
        assert "bergen" in words and "oslo" in words, cues
        assert all(a["end_ms"] <= b["start_ms"] for a, b in zip(cues, cues[1:])), cues
        assert 100 < cues[0]["start_ms"] < 1200, cues
        assert not any(row["start_ms"] <= 5100 < row["end_ms"] for row in cues), cues
        assert (folder / project).read_bytes() == before
        c.call("create_project", project="Other.fjord")
        reject("add_subtitles", project="Other.fjord", revision=1, **job)
        added = c.call("add_subtitles", project=project, revision=3, **job)
        assert added["revision"] == 4 and added["added"] == len(cues) and added["replaced"] == 0
        title, *items = layers()
        assert title["id"] == ids[-1] and title["text"] == "Original"
        assert added["first_id"] == items[0]["id"]
        for row, overlay in zip(cues, items, strict=True):
            assert overlay["subtitle"] and overlay["style"] == "label"
            assert overlay["at_ms"] == row["start_ms"] and overlay["text"] == row["text"]
            assert overlay["duration_ms"] == row["end_ms"] - row["start_ms"]
        for revision in (3, 4):
            reject("add_subtitles", project=project, revision=revision, **job)
        output = c.call("export_video", project=project, revision=4, resolution="sd",
                        codec="h264", output="out.mp4")
        status = c.call("export_status", job_id=output["job_id"], wait_ms=20000)
        assert status["status"] == "complete", status
        # Independently decode the actual file. White subtitle pixels on each
        # speaker, none during the gap, none across the top half of the picture.
        def white(time):
            pixels = decode(folder / "out.mp4", "-ss", str(time), "-vframes", "1",
                            "-vf", "scale=320:180", "-pix_fmt", "gray", "-f", "rawvideo").stdout
            assert len(pixels) == 320 * 180 and max(pixels[:320*90]) < 200
            return sum(v > 200 for v in pixels[320*90:])
        assert white(1.8) > 100 and white(5.1) == 0 and white(8) > 100
        c.call("undo_redo", project=project, revision=4)
        assert layers() == [title]
        c.call("undo_redo", project=project, revision=5, redo=True)
        assert layers() == [title, *items]
        edit(6, dict(op="overlay", id=items[0]["id"], text="Rettet"))
        partial = start(7, language="nb", from_ms=5400)
        assert wait(partial)["count"] > 0
        reject("add_subtitles", project=project, revision=7, **partial)
        new = c.call("add_subtitles", project=project, revision=7, replace_existing=True, **partial)
        assert new["replaced"] > 0 and new["added"] > 0
        updated = layers()
        assert updated[0] == title and updated[1]["text"] == "Rettet"
        assert all(o["at_ms"] >= 5400 for o in updated if o["id"] >= new["first_id"])
        edit(8, dict(op="mix", id=ids[0], volume=0))
        reject("transcribe_timeline", project=project, revision=9, language="zz")
        quiet = start(9)
        assert wait(quiet)["count"] == 0
        empty = c.call("add_subtitles", project=project, revision=9, replace_existing=True, **quiet)
        assert empty["revision"] == 9 and empty["added"] == empty["replaced"] == 0 and layers() == updated
        music = start(9, include_music=True, language="no")
        assert wait(music)["count"] > 0
        edit(9, dict(op="marker", at_ms=500, label="Changed while reviewing"))
        reject("add_subtitles", project=project, revision=10, replace_existing=True, **music)
        assert layers() == updated
        print("Pass: Norwegian speech, silent gap, timed text in export, partial replacement, undo, "
              "music exclusion, stale results and cancellation.", flush=True)

        # Reuse one 16 kHz voice recording after a long gap. Reading through
        # empty track spans used to move the second copy by over a second.
        ffmpeg = [os.environ["FFMPEG"], "-nostdin", "-loglevel", "error", "-n"]
        subprocess.run([*ffmpeg, "-i", "speech.wav", "-ar", "16000", "mono.wav"],
                       cwd=folder, check=True, timeout=30)
        subprocess.run([*ffmpeg, "-f", "lavfi", "-i", "color=s=320x180:r=2:d=320", "-c:v",
                        "libx264", "-preset", "ultrafast", "silent.mov"],
                       cwd=folder, check=True, timeout=30)
        project = "Pauser.fjord"
        c.call("create_project", project=project)
        c.call("import_media", project=project, revision=1, paths=["silent.mov", "mono.wav"])
        interval = 297500
        edit(2, dict(op="append", media=1), dict(op="add_sound", media=2, at_ms=0),
             dict(op="add_sound", media=2, at_ms=interval))
        separated = start(3, language="no")
        count = wait(separated)["count"]
        cues = c.call("transcription_status", **separated, limit=100)["cues"]
        assert count >= 4 and count % 2 == 0, cues
        for a, b in zip(cues[:count // 2], cues[count // 2:], strict=True):
            assert abs(b["start_ms"] - a["start_ms"] - interval) < 400, cues
            assert abs(b["end_ms"] - a["end_ms"] - interval) < 400, cues
        old = folder / "mono.wav"
        fresh = folder / "new.wav"
        fresh.write_bytes(old.read_bytes())
        fresh.replace(old)
        reject("add_subtitles", project=project, revision=3, **separated)
        assert layers() == []
        print("Pass: second recording stays aligned after a long gap.", flush=True)
    cancel_conversion(exe, folder)


def desktop(exe, folder):
    fixture(folder)
    project = "Dialog.fjord"
    with Client(exe, folder) as client:
        client.call("create_project", project=project)
        client.call("import_media", project=project, revision=1, paths=["talk.mov", "speech.wav"])
        client.call("edit_timeline", project=project, revision=2, edits=[
            dict(op="append", media=1), dict(op="classify", media=2, music=True),
            dict(op="add_sound", media=2, at_ms=800)])
        env = dict(os.environ, FJORDCUT_SMOKE_MODE="subtitles", FJORDCUT_SMOKE_DIR=str(folder),
                   FJORDCUT_STATE_DIR=str(folder / "state"))
        subprocess.run([exe, folder / project], env=env, timeout=40, check=True)
        state = client.call("get_project", project=project, track="overlays")
        items = state["overlays"]
        assert state["revision"] == 4 and all(o["subtitle"] for o in items)
        assert all(o["at_ms"] + o["duration_ms"] <= 5000 for o in items)
        text = " ".join(o["text"] for o in items).lower()
        assert "bergen" in text and "oslo" not in text, items
        print("Pass: Timeline menu, marked range, preview and insertion in the app.", flush=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=sys.argv[2]) as tmp:
        check = desktop if "--ui" in sys.argv else run
        check(Path(sys.argv[1]).resolve(), Path(tmp).resolve())
