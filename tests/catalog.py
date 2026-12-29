"""Offline Free To Use integration. Use the ui-test build on macOS or Windows."""
import array
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import time
from unittest.mock import patch

from workflow import Client, decode
from music import reject


def fixtures(root):
    ffmpeg = [os.environ.get("FFMPEG", "ffmpeg"), "-nostdin", "-v", "error",
              "-f", "lavfi", "-i"]
    subprocess.run([*ffmpeg, "sine=frequency=440:duration=12", "-af", "volume=0.1",
                    "-c:a", "libmp3lame", "song.mp3"], cwd=root, check=True)
    # Use the exact SD output raster. Fitting 16:9 to 854x480 otherwise
    # darkens the two outermost columns in the Windows renderer.
    subprocess.run([*ffmpeg, "color=c=blue:s=854x480:r=30:d=2",
                    "-c:v", "libx264", "scene.mp4"], cwd=root, check=True)
    songs = []
    for index in range(14):
        uid = f"12345678-beef-4000-8000-{index:012}"
        songs.append(dict(id=uid, title=f"Sjø og fjell / {index}",
                          artists=[[0, dict(name="Åse")], [1, dict(name="José")]],
                          duration=12, genre="Ambient", is_premium=index == 0,
                          waveform=[10 + (i * 7 + index) % 90 for i in range(360)],
                          files=dict(mp3=f"https://eu.data.freetouse.com/music/tracks/{uid}/file/mp3/file.mp3")))
    for start, name in [(0, "tracks.json"), (12, "more.json")]:
        page = dict(ok=True, data=songs[start:start+12], pagination=dict(count=len(songs), offset=start))
        (root/name).write_text(json.dumps(page))
    (root/"detail.json").write_text(json.dumps(dict(ok=True, data=songs[-1])))
    return songs


def paste_between_folders(c, root, source, track_id, credit):
    folder = root/"Egen film"
    folder.mkdir()
    shutil.copy(root/"scene.mp4", folder/"scene.mp4")
    name = "Egen film/Film.fjord"
    c.call("create_project", project=name)
    c.call("import_media", project=name, revision=1, paths=["Egen film/scene.mp4"])
    local = c.call("download_music", project=name, revision=2, track_id=track_id)
    original = c.call("get_project", project=source, track="sounds")
    c.call("edit_timeline", project=source, revision=original["revision"],
           edits=[dict(op="copy", ids=[original["sounds"][0]["id"]])])
    saved = c.call("edit_timeline", project=name, revision=local["revision"],
                   edits=[dict(op="append", media=1), dict(op="paste", at_ms=0)])
    film = c.call("get_project", project=name)["project"]
    assert len(film["media"]) == 2 and film["sounds"][0]["media"] == local["media"]
    (root/"Free To Use").rename(root/"Flyttet")
    try:
        job = c.call("export_video", project=name, revision=saved["revision"],
                     output="Egen film/test.mp4", resolution="sd", codec="h264")
        status = c.call("export_status", job_id=job["job_id"], wait_ms=20000)
        assert status["status"] == "complete" and status["music_credits"] == credit
    finally:
        (root/"Flyttet").rename(root/"Free To Use")


def deep_project(c, root, track_id, credit):
    # This folder plus the full MP3 name needs 257 UTF-16 code units.
    # The Windows canonical path would gain a different drive prefix.
    prefix = root/"Utsikt over Ålesund 🌊"
    directory = prefix.name + "x" * (172 - len(str(prefix).encode("utf-16-le")) // 2)
    (root/directory).mkdir()
    name = directory + "/Reise.fjord"
    c.call("create_project", project=name)
    song = c.call("download_music", project=name, revision=1, track_id=track_id)
    assert song["music_credits"] == credit
    saved = c.call("get_project", project=name)["project"]["media"][0]
    assert track_id in saved["path"] and saved["freetouse"]["title"] == "Sjø og fjell / 13"
    placed = c.call("edit_timeline", project=name, revision=song["revision"],
                    edits=[dict(op="music_sequence", media_ids=[song["media"]], duration_ms=2000)])
    timing = c.call("analyze_music", project=name, revision=placed["revision"],
                    sound_id=placed["created_ids_by_edit"][0], wait_ms=20000)
    assert timing["status"] == "complete" and timing["duration_ms"] == 2000


def run(exe, root):
    root.mkdir()
    songs = fixtures(root)
    state = root/"state"
    state.mkdir()
    (state/"preferences.json").write_text(json.dumps(dict(automatic_updates=False, english=False)))
    ui, mcp = "Øya i juni.fjord", "Kopi.fjord"
    with patch.dict(os.environ, FJORDCUT_STATE_DIR=str(state), FJORDCUT_CACHE_DIR=str(root/"cache"),
                    FJORDCUT_MUSIC_FIXTURES=str(root)):
        with Client(exe, root) as c:
            for project in [ui, mcp]:
                c.call("create_project", project=project, name="Sommer")
                c.call("import_media", project=project, revision=1, paths=["scene.mp4"])
                c.call("edit_timeline", project=project, revision=2, edits=[dict(op="append", media=1)])
        subprocess.run([exe, root/ui], check=True, timeout=90,
                       env=dict(os.environ, FJORDCUT_SMOKE_DIR=str(root), FJORDCUT_SMOKE_MODE="catalog"))
        audio = decode(root/"film.mp4", "-vn", "-ac", "1", "-f", "s16le")
        assert max(array.array("h", audio.stdout)) > 30
        # The source is solid blue. No text or logo belongs in the movie.
        frame = decode(root/"film.mp4", "-frames:v", "1", "-an", "-pix_fmt", "rgb24", "-f", "rawvideo").stdout
        assert max(frame[::3]) < 40 and max(frame[1::3]) < 60 and min(frame[2::3]) > 140
        with Client(exe, root) as c:
            page = c.call("search_music", query="ambient")
            more = c.call("search_music", query="ambient", offset=page["next_offset"])
            assert [s["track_id"] for s in page["tracks"] + more["tracks"]] == [s["id"] for s in songs[1:]]
            assert more["next_offset"] is None
            request = dict(project=mcp, revision=3, track_id=songs[-1]["id"])
            # The free flag changed since search. Never import the paid detail.
            detail = root/"detail.json"
            detail.write_text(json.dumps(dict(ok=True, data=dict(songs[-1], is_premium=True))))
            reject(c, "download_music", **request)
            assert c.call("get_project", project=mcp, limit=0)["revision"] == 3
            detail.write_text(json.dumps(dict(ok=True, data=songs[-1])))
            song = c.call("download_music", **request)
            assert song["revision"] == 4 and not song["reused"]
            deep_project(c, root, songs[-1]["id"], song["music_credits"])
            paste_between_folders(c, root, ui, songs[-1]["id"], song["music_credits"])
            detail.unlink()
            assert c.call("download_music", **dict(request, revision=4))["reused"]
            assert len(list((root/"Free To Use").glob("*.mp3"))) == 1
            edit = c.call("edit_timeline", project=mcp, revision=4,
                          edits=[dict(op="soundtrack", song=dict(media=song["media"], at_ms=0))])
            summary = c.call("get_project", project=mcp, limit=0)
            assert summary["music_credits"] == song["music_credits"]
            timing = c.call("analyze_music", project=mcp, revision=5,
                            sound_id=edit["created_ids_by_edit"][0], wait_ms=20000)
            assert timing["status"] == "complete" and timing["duration_ms"] == 2000, timing
            first, second = [c.call("get_project", project=name)["project"] for name in [ui, mcp]]
            for key in ["media", "clips", "sounds", "overlays"]:
                assert first[key] == second[key], (key, first[key], second[key])
            # Render the frozen revision while removing the song in the editor.
            job = c.call("export_video", project=mcp, revision=5, output="test.mp4", resolution="sd", codec="h264")
            undone = c.call("undo_redo", project=mcp, revision=5)
            status = c.call("export_status", job_id=job["job_id"], wait_ms=20000)
            assert status["status"] == "complete", status
            assert status["music_credits"] == job["music_credits"] == song["music_credits"]
            assert "Sjø og fjell / 13 by Åse, José" in status["music_credits"]
            assert "description" in status["credit_reminder"]
            # One song covers this whole movie, so the second is unused.
            placed = c.call("edit_timeline", project=mcp, revision=undone["revision"],
                            edits=[dict(op="music_sequence", media_ids=[song["media"]] * 2)])
            assert "groups" not in placed
            ids = [placed["created_ids_by_edit"][0]]
            current = dict(project=mcp, revision=placed["revision"])
            timing = c.call("analyze_music", **current, sound_ids=ids, wait_ms=20000)
            assert timing["status"] == "complete" and timing["sound_id"] == ids[0]

            # Same path, byte count and duration, but a different recording.
            path = next((root/"Free To Use").glob("*.mp3"))
            originals = root/"Originals"
            originals.mkdir()
            shutil.copyfile(path, originals/path.name)
            previous = c.call("get_project", project=ui, track="sounds")
            c.call("edit_timeline", project=ui, revision=previous["revision"],
                   edits=[dict(op="move", id=previous["sounds"][0]["id"], at_ms=1000)])
            player = subprocess.Popen([exe, root/ui], env=dict(
                os.environ, FJORDCUT_SMOKE_DIR=str(root), FJORDCUT_SMOKE_MODE="catalog-range"))
            try:
                for _ in range(300):
                    if (root/"ready").exists():
                        break
                    assert player.poll() is None, "Player closed before the scene was loaded"
                    time.sleep(.1)
                assert (root/"ready").exists()
                path.unlink()
                subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-nostdin", "-v", "error",
                                "-f", "lavfi", "-i", "sine=frequency=880:duration=12",
                                "-af", "volume=0.8", "-c:a", "libmp3lame", path], check=True)
                assert path.stat().st_size == (root/"song.mp3").stat().st_size
                (root/"swapped").touch()
                assert player.wait(timeout=75) == 0 and (root/"range-passed").exists()
            finally:
                if player.poll() is None:
                    player.kill()
                    player.wait()
            before = c.call("get_project", project=mcp, track="sounds")
            for add in [dict(op="music_sequence", media_ids=[song["media"]]),
                        dict(op="soundtrack", song=dict(media=song["media"])),
                        dict(op="add_sound", media=song["media"], at_ms=0)]:
                error = reject(c, "edit_timeline", **current, edits=[dict(op="remove", id=ids[0]), add])
                assert songs[-1]["title"] in error
                assert c.call("get_project", project=mcp, track="sounds") == before
            assert c.call("relink_media", project=mcp)["missing"] == 1
            for change in [dict(op="duplicate", ids=ids), dict(op="move", id=ids[0], at_ms=500),
                           dict(op="mix", id=ids[0], volume=0.4), dict(op="split", id=ids[0], at_ms=800)]:
                assert songs[-1]["title"] in reject(c, "edit_timeline", **current, edits=[change])
                assert c.call("get_project", project=mcp, track="sounds") == before
            assert songs[-1]["title"] in reject(c, "transcribe_timeline", **current, include_music=True)
            match = c.call("relink_media", **current, folder="Originals", dry_run=True)
            assert match["media_ids"] == [song["media"]] and not match["missing"]
            subprocess.run([exe, root/ui], check=True, timeout=90,
                           env=dict(os.environ, FJORDCUT_SMOKE_DIR=str(root),
                                    FJORDCUT_SMOKE_MODE="catalog-changed"))
            assert songs[-1]["title"] in reject(c, "audition", project=mcp, length_ms=100)
            render = dict(output="changed.mp4", resolution="sd", codec="h264")
            assert songs[-1]["title"] in reject(c, "export_video", **current, **render)
            assert not (root/render["output"]).exists()
            muted = c.call("edit_timeline", **current, edits=[dict(op="mix", id=ids[0], volume=0)])
            job = c.call("export_video", project=mcp, revision=muted["revision"], **render)
            status = c.call("export_status", job_id=job["job_id"], wait_ms=20000)
            assert status["status"] == "complete" and "music_credits" not in status

            # Compare every decoded picture with the export without music.
            def pictures(name):
                rows = decode(root/name, "-an", "-pix_fmt", "rgb24", "-f", "framemd5").stdout
                return [line.rsplit(b",", 1)[1] for line in rows.splitlines() if not line.startswith(b"#")]

            video = pictures("film.mp4")
            assert len(video) == 60 and video == pictures(render["output"])
            # A replaced backup song is irrelevant if the first song covers the edit.
            off = dict(project=mcp, revision=muted["revision"])
            reject(c, "edit_timeline", **off, edits=[dict(op="mix", id=ids[0], volume=0.25)])
            imported = c.call("import_media", **off, paths=["song.mp3"])
            local = c.call("get_project", project=mcp)["project"]["media"][-1]["id"]
            plan = dict(op="music_sequence", media_ids=[local, song["media"]])
            ok = c.call("edit_timeline", project=mcp, revision=imported["revision"], edits=[plan])
            assert "groups" not in ok and ok["revision"] == muted["revision"] + 2
            restored = c.call("relink_media", project=mcp, revision=ok["revision"], folder="Originals")
            assert restored["matched"] == 1 and not restored["missing"]
    print("Pass: free-only browse, preview, seek, download, GUI/MCP parity, export credits and replaced MP3.")


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()/"Musikk på tur")
