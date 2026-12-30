"""Exercise an extracted Windows ZIP without any installed media tools."""
import argparse
import cmath
import ctypes
from ctypes import wintypes
import json
import math
import os
from pathlib import Path, PureWindowsPath
import subprocess
import tempfile
import time

import audition
import example
import feedback
import fixtures
import formats
import layers
import music
import workflow


def cli(exe, *args, success=True):
    call = subprocess.run([exe, *args], capture_output=True, text=True,
                          encoding="utf-8", timeout=180)
    assert (call.returncode == 0) == success, (args, call.returncode, call.stderr[-1000:])
    return call.stdout.strip()


def window(exe, project):
    """Wait for an actual visible editor window, then close only that instance."""
    user = ctypes.windll.user32
    seen = []
    callback = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)

    @callback
    def find(hwnd, _):
        pid = wintypes.DWORD()
        handle = wintypes.HWND(hwnd)
        user.GetWindowThreadProcessId(handle, ctypes.byref(pid))
        if pid.value != proc.pid or not user.IsWindowVisible(handle):
            return True
        title = ctypes.create_unicode_buffer(256)
        user.GetWindowTextW(handle, title, len(title))
        rect = wintypes.RECT()
        user.GetClientRect(handle, ctypes.byref(rect))
        if "Fjordcut" in title.value and rect.right >= 700 and rect.bottom >= 440:
            seen.append((handle, title.value))
        return True

    log = project.with_suffix(".log")
    with log.open("w") as output:
        proc = subprocess.Popen([exe, project], stdout=output, stderr=output)
        try:
            deadline = time.monotonic() + 45
            while not seen and proc.poll() is None and time.monotonic() < deadline:
                user.EnumWindows(find, 0)
                time.sleep(0.2)
            assert seen, ("No editor window", proc.poll(), log.read_text(errors="replace")[-1200:])
            time.sleep(4)
            assert proc.poll() is None
            assert user.PostMessageW(seen[0][0], 0x0010, 0, 0)  # WM_CLOSE
            assert proc.wait(timeout=30) == 0
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
    print("Pass: launched and closed", seen[0][1], flush=True)


def relink(exe, root):
    original = Path(cli(exe, "example", root))
    data = json.loads(original.read_bytes())
    project = "Fra Mac åøæ.fjord"
    path = root / project
    for item in data["project"]["media"]:
        item["path"] = "/Volumes/Film/" + PureWindowsPath(item["path"]).name
    path.write_text(json.dumps(data), encoding="utf-8")
    before = path.read_bytes()
    assert json.loads(cli(exe, "inspect", path))["revision"] == 1
    with workflow.Client(exe, root) as client:
        assert client.call("relink_media", project=project)["missing"] == 8
        options = dict(project=project, revision=1, folder=original.parent.name)
        proposed = client.call("relink_media", dry_run=True, **options)
        assert proposed["matched"] == 8 and path.read_bytes() == before
        applied = client.call("relink_media", dry_run=False, **options)
        assert applied["matched"] == 8 and applied["missing"] == 0
        snapshot = client.call("get_project", project=project, limit=0)
        assert snapshot["revision"] == 2 and snapshot["duration_ms"] == 12000
        for bad in ("NUL.mp4", "x.mp4:track", "COM1.txt", "..\\outside.mov"):
            rejected = client.request("tools/call", dict(name="inspect_media", arguments=dict(path=bad)))
            assert rejected["isError"], bad

    output = root / "Eksisterende.mp4"
    output.write_bytes(b"original")
    cli(exe, "export", path, output, "480", success=False)
    assert output.read_bytes() == b"original"
    print("Pass: Windows paths, relinking a Mac project and preserving existing files", flush=True)
    return path


def speech(exe, root):
    # Exercise the bundled recognizer and both models. The synthetic silent
    # recording must finish with no subtitles and no change to the edit.
    subprocess.run([os.environ["FFMPEG"], "-v", "error", "-nostdin", "-n",
                    "-f", "lavfi", "-i", "color=s=320x180:d=2",
                    "-f", "lavfi", "-i", "anullsrc=r=48000:d=2",
                    "-c:v", "libx264", "-c:a", "pcm_s16le", root / "silent.mov"],
                   check=True, timeout=60)
    with workflow.Client(exe, root) as client:
        project = "Silence.fjord"
        client.call("create_project", project=project)
        client.call("import_media", project=project, revision=1, paths=["silent.mov"])
        client.call("edit_timeline", project=project, revision=2, edits=[dict(op="append", media=1)])
        job = client.call("transcribe_timeline", project=project, revision=3, language="en")
        for _ in range(9):
            status = client.call("transcription_status", transcription_id=job["transcription_id"],
                                 wait_ms=20000)
            if status["status"] != "transcribing":
                break
        assert status["status"] == "complete" and status["count"] == 0, status
        assert client.call("get_project", project=project, limit=0)["revision"] == 3
    print("Pass: offline recognition and silent audio", flush=True)


def subtitle_frames(exe, root):
    # Use a separate copy of the black test clip. Check the rendered text
    # at a small playback size without needing a voice or external fonts.
    data = json.loads((root / "Silence.fjord").read_bytes())
    edit = data["project"]
    edit["overlays"].append(dict(id=edit["next_id"], layer_id=edit["layers"][0]["id"],
                                 media=None, subtitle=True,
                                 text="Hei, har du lyst til å bli med\npå tur til Bergen i morgen?",
                                 style="label", at_ms=500, duration_ms=1000, x=0.5, y=0.86,
                                 width=0.86, opacity=1.0, fade_in_ms=0, fade_out_ms=0))
    edit["next_id"] += 1
    project = root / "Subtitle.fjord"
    project.write_text(json.dumps(data), encoding="utf-8")
    output = root / "Subtitle.mp4"
    result = json.loads(cli(exe, "export", project, output, "480"))
    assert result["frames"] == 60
    video = workflow.decode(output, "-an", "-vf", "scale=320:180", "-pix_fmt", "rgb24",
                            "-fps_mode", "passthrough", "-f", "rawvideo")
    size = 320 * 180 * 3
    assert len(video.stdout) == size * 60
    for index in (3, 30, 54):
        frame = video.stdout[index*size:(index+1)*size]
        assert max(frame[:size//2]) < 200
        white = sum(v > 200 for v in frame[size//2::3])
        assert white > 100 if index == 30 else white == 0, (index, white)
    print("Pass: two-line subtitle at small playback size and clear frames on both sides", flush=True)


def early_audio(exe, root):
    # Picture starts a second into the container. The leading tone must
    # disappear, and the last picture must survive import, seek and export.
    formats.frame_pattern(root / "ramp.mp4", "25")
    subprocess.run([
        os.environ["FFMPEG"], "-nostdin", "-v", "error", "-itsoffset", "1", "-i", "ramp.mp4",
        "-f", "lavfi", "-i", "sine=f=440:r=48000:d=1",
        "-f", "lavfi", "-i", "sine=f=880:r=48000:d=0.8",
        "-filter_complex", "[1:a][2:a]concat=n=2:v=0:a=1[track]",
        "-map", "0:v:0", "-map", "[track]", "-c:v", "copy", "-c:a", "pcm_s16le", "early.mov"
    ], cwd=root, check=True, timeout=60)
    project = "Offset.fjord"
    with workflow.Client(exe, root) as client:
        client.call("create_project", project=project, fps_milli=25000)
        client.call("import_media", project=project, revision=1, paths=["early.mov"])
        result = client.call("edit_timeline", project=project, revision=2,
                             edits=[dict(op="append", media=1)])
        assert result["duration_ms"] == 800, result
    # Start a fresh process with no cached probe data.
    with workflow.Client(exe, root) as client:
        for name, params in [("preview_timeline", dict(project=project)),
                             ("inspect_media", dict(path="early.mov"))]:
            frames = client.request("tools/call", dict(name=name, arguments=dict(
                **params, times_ms=[0, 400, 720], view="stats")))
            assert not frames["isError"], frames
            levels = [json.loads(part["text"])["mean_luma_pct"] for part in frames["content"][1:]]
            assert len(levels) == 3 and levels[0] < 10 and 40 < levels[1] < 60 and levels[2] > 75, levels
    output = root / "Sound.mp4"
    info = json.loads(cli(exe, "export", root / project, output, "480"))
    assert info["frames"] == 20 and info["duration_ms"] == 800
    raw = workflow.decode(output, "-an", "-vf", "scale=16:8", "-pix_fmt", "rgb24",
                          "-fps_mode", "passthrough", "-f", "rawvideo").stdout
    samples = list(raw[216::384])
    assert len(samples) == 20 and all(a + 4 < b for a, b in zip(samples, samples[1:])), samples
    audio = workflow.decode(output, "-vn", "-ar", "48000", "-ac", "1", "-f", "s16le").stdout
    tone = memoryview(audio).cast("h")[4800:14400]

    def amplitude(frequency):
        return abs(sum(v * cmath.exp(-2j * math.pi * frequency * i / 48000)
                       for i, v in enumerate(tone))) / len(tone)

    assert amplitude(880) > 500 and amplitude(440) < 20
    print("Pass: 20 pictures, camera tone in sync and no audio before first picture", flush=True)


def layer_steps(exe, root):
    # Each 20-picture shot can add a fraction of a millisecond to its
    # edit label. Test both early cuts and a larger accumulated offset.
    for rate, fps, times, first in (
        (30000, "30", [4668, 4700, 4733, 4767, 4800], 140),
        (59940, "60000/1001", [2338, 2352, 2369, 2386, 2402], 140),
        (30000, "30", [4669, 4700, 4733, 4767, 4800], 140),
        (59940, "60000/1001", [668, 684, 701, 717, 734], 40),
        (30000, "30", [67, 100, 133, 167, 200], 2),
    ):
        movie = f"steps-{rate}-{times[0]}.mp4"
        formats.frame_pattern(root / movie, fps)
        project = f"layer-{rate}-{times[0]}.fjord"
        with workflow.Client(exe, root) as client:
            client.call("create_project", project=project, fps_milli=rate)
            client.call("import_media", project=project, revision=1, paths=[movie])
            edits = [dict(op="append", media=1)] * (first // 20 + 1)
            edits.append(dict(op="add_overlay", media=1, width=1.0,
                              duration_ms=400 if first == 2 else 170, at_ms=times[0]))
            added = client.call("edit_timeline", project=project, revision=2, edits=edits)
            layer = added["created_ids_by_edit"][-1]

            def inspect(revision, labels=times):
                preview = client.request("tools/call", dict(name="preview_timeline", arguments=dict(
                    project=project, times_ms=labels, view="stats")))
                assert not preview["isError"], preview
                luma = [json.loads(item["text"])["mean_luma_pct"] for item in preview["content"][1:]]
                filename = f"layer-{rate}-{times[0]}-{revision}.mp4"
                job = client.call("export_video", project=project, revision=revision, resolution="sd",
                                  codec="h264", output=filename)
                assert formats.wait(client, job["job_id"])["status"] == "complete"
                return luma, filename

            before, original = inspect(3)
            cut = 2 if first == 2 else 1
            pieces = client.call("edit_timeline", project=project, revision=3, edits=[
                dict(op="split", id=layer, at_ms=times[cut])])
            after, split = inspect(4)
            client.call("edit_timeline", project=project, revision=4,
                        edits=[dict(op="remove", id=layer)])
            isolated, right = inspect(5)
            if first == 2:
                # At 30 fps, both 67→133 and 167→233 are two frames
                # even though each pair of labels is only 66 ms apart.
                tail = pieces["created_ids_by_edit"][0]
                labels = [167, 200, 233, 267, 300]
                client.call("edit_timeline", project=project, revision=5,
                            edits=[dict(op="move", id=tail, at_ms=labels[0])])
                moved, at_new_position = inspect(6, labels)
                pieces = client.call("edit_timeline", project=project, revision=6, edits=[
                    dict(op="split", id=tail, at_ms=labels[2]), dict(op="remove", id=tail)])
                trimmed, twice = inspect(7, labels)

                # A group keeps its own clock when pasted. Deleting its
                # first piece must not retime the remaining pictures.
                fresh = client.call("edit_timeline", project=project, revision=7, edits=[
                    dict(op="remove", id=pieces["created_ids_by_edit"][0]),
                    dict(op="add_overlay", media=1, width=1.0, at_ms=100, duration_ms=400)])
                left = fresh["created_ids_by_edit"][1]
                pair = client.call("edit_timeline", project=project, revision=8, edits=[
                    dict(op="split", id=left, at_ms=167)])
                ids = [left, pair["created_ids_by_edit"][0]]
                pasted = client.call("edit_timeline", project=project, revision=9, edits=[
                    dict(op="cut", ids=ids), dict(op="paste", at_ms=67)])
                together, group_movie = inspect(10, labels[:3])

                # Mac projects only have the integer labels. Resolve their
                # adjoining pieces when linking the recording on Windows.
                copy = json.loads((root / project).read_bytes())
                copy["project"]["media"][0]["path"] = "/Volumes/Film/" + movie
                for item in copy["project"]["overlays"]:
                    item.pop("layer_start", None)
                imported = "Split from Mac.fjord"
                (root / imported).write_text(json.dumps(copy), encoding="utf-8")
                recordings = root / "Layer sources"
                recordings.mkdir()
                (recordings / movie).write_bytes((root / movie).read_bytes())
                matched = client.call("relink_media", project=imported, revision=10,
                                      folder=recordings.name, dry_run=False)
                assert matched["matched"] == 1 and matched["missing"] == 0
                client.call("edit_timeline", project=imported, revision=11, edits=[
                    dict(op="remove", id=pasted["groups"]["1"][0])])
                mac_movie = "Transferred layer.mp4"
                job = client.call("export_video", project=imported, revision=12, resolution="sd",
                                  codec="h264", output=mac_movie)
                assert formats.wait(client, job["job_id"])["status"] == "complete"
                client.call("edit_timeline", project=project, revision=10, edits=[
                    dict(op="remove", id=pasted["groups"]["1"][0])])
                alone, last_movie = inspect(11, labels[:3])

        def center(path):
            result = workflow.decode(root / path, "-an", "-vf", "scale=16:8", "-pix_fmt",
                                     "rgb24", "-fps_mode", "passthrough", "-f", "rawvideo")
            return list(result.stdout[216::384])

        source = center(movie)
        expected = source[:5]
        if first == 2:
            assert moved[:3] == before[2:], (before, moved)
            assert trimmed[2:] == moved[2:], (moved, trimmed)
            for path, start in [(at_new_position, 5), (twice, 7)]:
                frames = center(path)[start:10]
                reference = source[start - 3:7]
                assert len(frames) == len(reference)
                assert all(abs(a - b) < 6 for a, b in zip(frames, reference)), (frames, reference)
            print("Pass: source pictures survive moving and trimming the layer again", flush=True)
            assert together == alone, (together, alone)
            for path in (group_movie, last_movie, mac_movie):
                frames = center(path)[5:8]
                assert len(frames) == 3
                assert all(abs(a - b) < 6 for a, b in zip(frames, source[3:6])), frames
            print("Pass: pasted layer keeps the same pictures after removing its neighbour", flush=True)
        assert len(before) == 5 and all(a + 1 < b for a, b in zip(before, before[1:])), (fps, before)
        for filename in (original, split):
            actual = center(filename)[first:first + 5]
            assert len(actual) == len(expected) == 5
            assert all(abs(a - b) < 6 for a, b in zip(actual, expected)), (fps, filename, actual, expected)
        assert after == before, (fps, before, after)
        assert isolated[cut:] == before[cut:], (fps, before, isolated)
        actual = center(right)[first + cut:first + 5]
        assert len(actual) == 5 - cut
        assert all(abs(a - b) < 6 for a, b in zip(actual, expected[cut:])), (fps, actual, expected)
        print(f"Pass: {fps} starting at {times[0]} ms, video layer frames survive splitting and deleting the left part", flush=True)


def transferred_music(exe, root):
    # The same recording can end one millisecond later in the Mac project.
    # Analysis must keep the saved endpoint after a successful relink.
    folder = root / "song"
    folder.mkdir()
    fixtures.clicks(folder)
    path = root / "song.fjord"
    with workflow.Client(exe, root) as client:
        client.call("create_project", project=path.name)
        client.call("import_media", project=path.name, revision=1, paths=["song/pulse.wav"])
        client.call("edit_timeline", project=path.name, revision=2,
                    edits=[dict(op="add_sound", media=1, at_ms=250)])
    data = json.loads(path.read_bytes())
    track = data["project"]["sounds"][0]
    source = data["project"]["media"][0]
    source["path"] = "/Volumes/Film/pulse.wav"
    source["duration_ms"] += 1
    track["out_ms"] += 1
    path.write_text(json.dumps(data), encoding="utf-8")
    with workflow.Client(exe, root) as client:
        matched = client.call("relink_media", project=path.name, revision=3, folder=folder.name)
        assert matched["matched"] == 1 and matched["missing"] == 0, matched
        args = dict(project=path.name, revision=matched["revision"], wait_ms=20000)
        for query, offset in [(dict(media=1), 0), (dict(sound_id=track["id"]), 250)]:
            result = client.call("analyze_music", **args, **query)
            assert result["duration_ms"] == 12001 and result["to_ms"] == 12001 + offset, result
            assert result["beats_ms"] == list(range(130 + offset, 12000 + offset, 500)), result
        # Same length and duration, different sampled bytes.
        wav = folder / "pulse.wav"
        changed = bytearray(wav.read_bytes())
        changed[-1] ^= 1
        wav.write_bytes(changed)
        error = music.reject(client, "analyze_music", **args, media=1)
        assert "changed since import" in error, error
    print("Pass: music keeps the relinked Mac endpoint and rejects a changed recording", flush=True)


def full_length_transfer(exe, root):
    sources = root / "transfer"
    sources.mkdir()
    formats.frame_pattern(sources / "first.mp4", "25")
    formats.frame_pattern(sources / "second.mp4", "30")
    project = "transfer.fjord"
    with workflow.Client(exe, root) as client:
        client.call("create_project", project=project, fps_milli=25000)
        client.call("import_media", project=project, revision=1,
                    paths=["transfer/first.mp4", "transfer/second.mp4"])
        client.call("edit_timeline", project=project, revision=2,
                    edits=[dict(op="append", media=1), dict(op="append", media=2)])
    # The Mac reported the same original one millisecond longer. The full
    # out point must survive both the first transfer and a later local move.
    data = json.loads((root / project).read_bytes())
    record = data["project"]
    for m in record["media"]:
        m["path"] = "/Volumes/Film/" + PureWindowsPath(m["path"]).name
    record["media"][0]["duration_ms"] += 1
    record["clips"][0]["out_ms"] += 1
    path = root / "moved.fjord"
    path.write_text(json.dumps(data), encoding="utf-8")
    with workflow.Client(exe, root) as client:
        for revision, name in [(3, "transfer"), (4, "relocated")]:
            if revision == 4:
                sources.rename(root / name)
            result = client.call("relink_media", project=path.name, revision=revision, folder=name)
            assert result["matched"] == 2 and result["missing"] == 0, result
            assert json.loads(path.read_bytes())["project"]["clips"] == record["clips"]
    print("Pass: full-length Mac edit and both originals survive a second move", flush=True)


def half_frame(exe, root):
    movie = "half-frame.mp4"
    formats.frame_pattern(root / movie, "30000/1001")
    project = "half-frame.fjord"
    with workflow.Client(exe, root) as client:
        client.call("create_project", project=project, fps_milli=29970)
        client.call("import_media", project=project, revision=1, paths=[movie])
        client.call("edit_timeline", project=project, revision=2,
                    edits=[dict(op="append", media=1)])
        preview = client.request("tools/call", dict(name="preview_timeline", arguments=dict(
            project=project, times_ms=[467, 500, 501, 502], view="stats")))
        assert not preview["isError"], preview
        levels = [json.loads(item["text"])["mean_luma_pct"] for item in preview["content"][1:]]
        assert levels[0] == levels[1] < levels[2] == levels[3], levels
    print("Pass: picture at 500.5 ms starts at edit label 501", flush=True)


def deep_layer(exe, root):
    # A full-width ramp should keep more levels than an eight-bit intermediate
    # can represent. Compare a real ProRes export with the same picture as a layer.
    movie = "ramp.mkv"
    subprocess.run([os.environ["FFMPEG"], "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                    "nullsrc=s=854x480:r=25,format=yuv420p10le,geq=lum='64+X':cb=512:cr=512",
                    "-frames:v", "3", "-c:v", "ffv1", "-colorspace", "bt709", root / movie],
                   check=True, timeout=40)
    project = "ramp.fjord"
    with workflow.Client(exe, root) as client:
        client.call("create_project", project=project, fps_milli=25000)
        client.call("import_media", project=project, revision=1, paths=[movie])
        levels = []
        for rev, op in [(2, dict(op="append", media=1)),
                        (3, dict(op="add_overlay", media=1, at_ms=0, width=1., duration_ms=120))]:
            client.call("edit_timeline", project=project, revision=rev, edits=[op])
            name = f"ramp-{rev}.mov"
            job = client.call("export_video", project=project, revision=rev + 1, resolution="sd",
                              codec="prores_hq", output=name)
            assert formats.wait(client, job["job_id"])["status"] == "complete"
            frame = workflow.decode(root / name, "-frames:v", "1", "-pix_fmt", "yuv422p10le",
                                    "-f", "rawvideo").stdout
            levels.append(list(memoryview(frame).cast("H")[240*854:241*854]))
        main, layer = levels
        error = sum(abs(a - b) for a, b in zip(main, layer)) / 854
        print("Ramp levels on main track and layer, mean difference", len(set(main)), len(set(layer)), error, flush=True)
        assert len(main) == len(layer) == 854 and min(len(set(v)) for v in levels) > 512
        assert error < 0.5, error
    print("Pass: 10-bit ProRes layer retains fine luma detail", flush=True)


def check(app, root, full):
    exe = app / "Fjordcut.exe"
    for name in ("ffmpeg", "ffprobe", "whisper-cli", "whisper-avx2"):
        assert (app / "bin" / f"{name}.exe").is_file()
    for var in ("FJORDCUT_FFMPEG", "FJORDCUT_SMOKE_DIR"):
        os.environ.pop(var, None)
    state = root / "state"
    state.mkdir()
    (state / "preferences.json").write_text('{"automatic_updates":false,"english":true}')
    os.environ.update(FJORDCUT_STATE_DIR=str(state), FJORDCUT_CACHE_DIR=str(root / "cache"),
                      FFMPEG=str(app / "bin" / "ffmpeg.exe"))
    version = cli(exe, "--version")
    assert version.startswith("Fjordcut "), version
    print("Testing", version, flush=True)
    project = relink(exe, root)
    window(exe, project)
    example.run(exe, root)
    speech(exe, root)
    subtitle_frames(exe, root)
    if full:
        early_audio(exe, root)
        layer_steps(exe, root)
        half_frame(exe, root)
        full_length_transfer(exe, root)
        transferred_music(exe, root)
        deep_layer(exe, root)
        fixtures.generate(root)
        (root / "out").mkdir()
        workflow.run(exe, root, Path("out"))
        layers.run(exe, root)
        feedback.run(exe, root)
        audition.run(exe, root)
        music.run(exe)
        formats.run(exe, root, str(Path("out", "Reise.fjord")))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="Folder containing Fjordcut.exe")
    parser.add_argument("--full", action="store_true", help="Include HD, UHD, timing and codec tests")
    args = parser.parse_args()
    if os.name != "nt" or not __debug__:
        parser.error("Run on Windows with Python assertions enabled")
    with tempfile.TemporaryDirectory(prefix="Fjordcut æøå ") as temp:
        # TEMP may use an 8.3 alias. The editor returns canonical paths.
        check(args.app.resolve(), Path(temp).resolve(), args.full)
