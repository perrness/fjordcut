"""Full-song analysis and a music-synchronized rough cut via MCP stdio."""
import array
import itertools
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from unittest.mock import patch
import wave

from fixtures import clicks
from workflow import Client


def song(path):
    # A build-up, a loud entrance, silence and a faster beat after 90 s.
    # Opposite stereo phases would vanish in a naive mono average.
    with wave.open(str(path), "wb") as out:
        out.setparams((2, 2, 8000, 0, "NONE", "none"))
        for second in range(108):
            gain = 1800 if second < 60 else 1800 * 1.3 ** min(second - 60, 6)
            if 67 <= second < 80:
                gain = 28000
            elif 80 <= second < 96:
                gain = 0
            period = 4000 if second < 96 else 3200
            samples = array.array("h")
            for i in range(second * 8000, (second + 1) * 8000):
                t = (i - 1040) % period
                v = int(gain * (1 - t / 200) * math.sin(t * math.pi / 8)) if t < 200 else 0
                samples.extend([v, -v])
            out.writeframes(samples)


def reject(client, tool, **args):
    reply = client.request("tools/call", dict(name=tool, arguments=args))
    assert reply["isError"], (tool, args, reply)
    return reply["content"][0]["text"]


def cold_conversion(exe, root):
    # Conversion of an unsupported format must also be cancellable, both
    # before import and after the local copy of an imported file expires.
    subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-nostdin", "-loglevel", "error",
                    "-i", "long.wav", "-c:a", "wmav2", "cold.wma"],
                   cwd=root, check=True, timeout=30)
    project = "Conversion.fjord"
    for index, source in enumerate([dict(path="cold.wma"), dict(project=project, media=1)]):
        cache = root / f"cache-{index}"
        with patch.dict(os.environ, FJORDCUT_CACHE_DIR=str(cache)), Client(exe, root) as client:
            job = client.call("analyze_music", **source, wait_ms=0)
            assert job["status"] == "analyzing"
            assert client.request("ping", {}) == {}
            stopped = client.call("analyze_music", analysis_id=job["analysis_id"],
                                  cancel=True, wait_ms=20000)
            assert stopped["status"] == "cancelled", stopped
            assert not list(cache.rglob("*.mov")), "Conversion finished before cancellation"
            if index == 0:
                client.call("create_project", project=project)
                client.call("import_media", project=project, revision=1, paths=["cold.wma"])
            else:
                info = client.call("analyze_music", **source, wait_ms=20000)
                assert info["status"] == "complete" and info["duration_ms"] > 107000
    print("Pass: cancelled cold conversion of a path and an imported song, then retried.")


def run(exe):
    with tempfile.TemporaryDirectory() as folder, Client(exe, folder) as c:
        root = Path(folder)
        clicks(root)
        song(root / "long.wav")
        cold_conversion(exe, root)
        subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-nostdin", "-loglevel", "error",
                        "-f", "lavfi", "-i", "testsrc2=s=320x180:r=5:d=240",
                        "-c:v", "libx264", "-preset", "ultrafast", "scene.mp4"],
                       cwd=root, check=True, timeout=30)
        tool = "analyze_music"
        for bad in [{}, dict(path="scene.mp4", wait_ms=20000), dict(path="pulse.wav", limit=0),
                    dict(analysis_id=999), dict(path="pulse.wav", cancel=True),
                    dict(path="pulse.wav", wait_ms=20001), dict(path="pulse.wav", limit=121)]:
            reject(c, tool, **bad)
        first = c.call(tool, path="long.wav", wait_ms=0)
        aid = first["analysis_id"]
        assert first["status"] == "analyzing", first
        assert c.call(tool, analysis_id=aid, cancel=True, wait_ms=20000)["status"] == "cancelled"
        first = c.call(tool, path="long.wav", wait_ms=20000)
        aid = first["analysis_id"]
        assert first["status"] == "complete" and first["next_offset"] == 60
        assert first["beats_ms"] == list(range(130, 60000, 500)), first
        assert first["timebase"] == "source" and first["bpm"] == 120
        tail = c.call(tool, analysis_id=aid, offset=first["next_offset"])
        assert tail["from_ms"] == first["to_ms"] == 60000 and tail["to_ms"] == 108000
        assert tail["next_offset"] is None and tail["energy"][20:36] == [0] * 16, tail
        assert tail["beats_ms"] == list(range(60130, 80000, 500)) + list(range(96130, 108000, 400)), tail
        assert first["beat_count"] == len(first["beats_ms"]) + len(tail["beats_ms"])
        assert tail["energy"][0] < tail["energy"][5] < tail["energy"][7]
        assert first["highlights"] == tail["highlights"]
        assert dict(kind="build_up", at_ms=60000, end_ms=67000) in tail["events"], tail
        assert any(e["kind"] == "drop" and abs(e["at_ms"] - 67130) <= 10
                   for e in tail["events"]), tail
        assert 67130 in tail["cut_points_ms"]
        reject(c, tool, analysis_id=aid, offset=108)
        reject(c, tool, analysis_id=aid, path="pulse.wav")
        print("Pass: two tempos, 190 beats, build-up, drop, silence, paging and cancellation.")

        project = "Beat.fjord"
        c.call("create_project", project=project)
        c.call("import_media", project=project, revision=1, paths=["scene.mp4", "pulse.wav", "long.wav"])
        edit = c.call("edit_timeline", project=project, revision=2, edits=[
            dict(op="add_sound", media=2, at_ms=2000, in_ms=400, out_ms=7650)])
        sound = edit["created_ids_by_edit"][0]
        p = dict(project=project, revision=edit["revision"])
        before = (root / project).read_bytes()
        scan = c.call("scan_footage", **p, interval_ms=3000, vision=False)
        sid = scan["scan_id"]
        # Windows starts a decoder for each sample. One MCP wait can
        # expire before all 80 samples are ready.
        for _ in range(18):
            status = c.call("scan_status", scan_id=sid, wait_ms=20000, images=False)
            if status["status"] != "scanning":
                break
            print("Sampled", status["completed"], "of", status["expected"], flush=True)
        assert status["status"] == "complete" and status["samples"] == scan["expected"], status
        plan = dict(**p, scan_id=sid, target_ms=108000, shot_ms=1500, dry_run=True, details=True)
        reject(c, "assemble_vlog", **plan, rhythm=dict(analysis_id=aid))
        long = c.call(tool, **p, media=3, limit=1, wait_ms=20000)
        assert len(long["beats_ms"]) == 2 and long["beat_count"] == 190
        timing = dict(analysis_id=long["analysis_id"], varied=False)
        draft = c.call("assemble_vlog", **plan, rhythm=timing)
        ends = list(itertools.accumulate(s["out_ms"] - s["in_ms"] for s in draft["shots"]))
        assert len(ends) == 72 and ends[-1] == 108000
        # 67.5 s prefers the drop to a closer weak beat. The silent part
        # keeps regular pacing. 100.5 s follows 150 BPM instead of 120.
        assert ends[44] == 67130 and ends[59] == 90000 and ends[66] == 100530, ends
        print("Pass: a one-second response guides the full cut, including the faster ending.")
        other = "Other.fjord"
        c.call("create_project", project=other)
        c.call("import_media", project=other, revision=1, paths=["long.wav"])
        c.call("edit_timeline", project=other, revision=2, edits=[dict(op="add_sound", media=1, at_ms=0)])
        foreign = c.call(tool, project=other, revision=p["revision"], media=1, wait_ms=20000)
        reject(c, "assemble_vlog", **plan, rhythm=dict(analysis_id=foreign["analysis_id"]))
        reject(c, "assemble_vlog", **p, draft_id=draft["draft_id"])
        library = c.call(tool, **p, media=2, wait_ms=20000)
        assert library["beats_ms"] == list(range(130, 12000, 500))
        info = c.call(tool, **p, sound_id=sound, wait_ms=20000)
        assert info["timebase"] == "timeline" and info["at_ms"] == 2000
        assert info["in_ms"] == 400 and info["out_ms"] == 7650
        assert info["beats_ms"] == list(range(2230, 9250, 500)), info
        assert info["to_ms"] == 9250 and len(info["energy"]) == 8
        reject(c, tool, analysis_id=library["analysis_id"])
        reject(c, tool, **p, sound_id=sound, media=2)
        reject(c, tool, project=project, revision=2, sound_id=sound)
        reject(c, tool, **p, sound_id=2)
        plan.update(target_ms=11000, shot_ms=1375)
        timing = dict(analysis_id=info["analysis_id"], varied=False)
        reject(c, "assemble_vlog", **plan, rhythm=dict(**timing, bpm=120))
        reject(c, "assemble_vlog", **plan, rhythm=timing, picks=[1, 2])
        draft = c.call("assemble_vlog", **plan, rhythm=timing)
        ends = list(itertools.accumulate(s["out_ms"] - s["in_ms"] for s in draft["shots"]))
        assert ends == [1375, 2730, 4230, 5730, 6730, 8230, 9625, 11000], ends
        assert draft["music"]["aligned_cuts"] == 5
        assert before == (root / project).read_bytes()
        saved = c.call("assemble_vlog", **p, draft_id=draft["draft_id"])
        assert saved["music"] == draft["music"]
        timeline = c.call("get_project", project=project)["project"]
        assert [clip["at_ms"] for clip in timeline["clips"]] == [0] + ends[:-1]
        assert len(timeline["sounds"]) == 1 and timeline["sounds"][0]["id"] == sound
        assert timeline["sounds"][0]["in_ms"] == 400
        undo = c.call("undo_redo", project=project, revision=saved["revision"])
        plan["revision"] = undo["revision"]
        reject(c, "assemble_vlog", **plan, rhythm=timing)

        # Plan the soundtrack before any video is on the timeline. The second
        # recording has its own beat map and is trimmed to the target.
        seq = dict(project=project, revision=undo["revision"])
        sequence = dict(op="music_sequence", media_ids=[2, 3], duration_ms=20400)
        reject(c, "edit_timeline", **seq, edits=[sequence])  # occupied
        music = c.call("edit_timeline", **seq, edits=[dict(op="remove", id=sound), sequence])
        ids = music["groups"]["1"]
        seq["revision"] = music["revision"]
        assert len(ids) == 2
        for invalid in [[], ids[::-1], ids * 2, [ids[0], 999]]:
            reject(c, tool, **seq, sound_ids=invalid)
        both = c.call(tool, **seq, sound_ids=ids, wait_ms=20000)
        assert [t["sound_id"] for t in both["tracks"]] == ids
        assert [t["end_ms"] for t in both["tracks"]] == [12000, 20400]
        second = c.call(tool, analysis_id=both["analysis_id"], track_index=1)
        assert second["duration_ms"] == 8400 and second["beats_ms"][0] == 12130
        reject(c, tool, analysis_id=both["analysis_id"], track_index=2)
        mix = c.call("assemble_vlog", **seq, scan_id=sid, target_ms=20400, shot_ms=1700,
                     dry_run=True, details=True, rhythm=dict(analysis_id=both["analysis_id"], varied=False))
        cuts = list(itertools.accumulate(s["out_ms"] - s["in_ms"] for s in mix["shots"]))
        assert cuts[6] == 12000 and cuts[-1] == 20400, cuts
        assert all(t in both["beats_ms"] for t in cuts[:6]), cuts
        assert all(t in second["beats_ms"] for t in cuts[7:-1]), cuts
        joined = c.call("assemble_vlog", **seq, draft_id=mix["draft_id"])
        assert joined["music"]["aligned_cuts"] == 11
        tracks = c.call("get_project", project=project, track="sounds")["sounds"]
        assert [t["id"] for t in tracks] == ids and tracks[1]["out_ms"] == 8400
        back = c.call("undo_redo", project=project, revision=joined["revision"])
        undo = c.call("undo_redo", project=project, revision=back["revision"])
        plan["revision"] = undo["revision"]
        print("Pass: two songs, one cut at the join, both beat maps, trimmed ending and undo.")
        timing["analysis_id"] = c.call(tool, project=project, sound_id=sound, wait_ms=20000)["analysis_id"]
        draft = c.call("assemble_vlog", **plan, rhythm=timing)
        shutil.copyfile(root / "long.wav", root / "pulse.wav")
        error = reject(c, "assemble_vlog", project=project, revision=undo["revision"], draft_id=draft["draft_id"])
        assert "Music file changed" in error, error
        for source in [dict(media=2), dict(sound_id=sound)]:
            error = reject(c, tool, project=project, **source, wait_ms=20000)
            assert "changed since import" in error, error
        assert c.call(tool, path="pulse.wav", wait_ms=20000)["duration_ms"] == 108000
        assert c.call("get_project", project=project, limit=0)["clip_count"] == 0
        print("Pass: placed and trimmed song, dry run, five aligned cuts, commit, undo and stale inputs.")


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve())
