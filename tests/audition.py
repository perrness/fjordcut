"""Compare an uncommitted music change against exported-timeline audio."""
import base64
import cmath
import io
import json
import math
from pathlib import Path
import sys
import tempfile
import wave

from workflow import Client


def run(exe, root):
    with tempfile.TemporaryDirectory(dir=root) as tmp, Client(exe, root) as client:
        project = str((Path(tmp) / "Mix.fjord").relative_to(root))
        client.call("create_project", project=project)
        client.call("import_media", project=project, revision=1,
                    paths=["sky.mov", "music.wav", "bell.wav"])
        client.call("edit_timeline", project=project, revision=2,
                    edits=[dict(op="append", media=1)])

        def check(start, length, song=None, listen=True):
            args = dict(project=project, from_ms=start, length_ms=length, audio=listen)
            if song:
                args["song"] = song
            result = client.request("tools/call", dict(name="audition", arguments=args))
            assert not result["isError"], result["content"][0]
            data = result["content"]
            assert len(data) == 1 + int(listen)
            info = json.loads(data[0]["text"])
            assert info["length_ms"] == min(length, 2000 - start)
            if not listen:
                return info, None
            assert data[1]["type"] == "audio" and data[1]["mimeType"] == "audio/wav"
            with wave.open(io.BytesIO(base64.b64decode(data[1]["data"], validate=True))) as stream:
                assert stream.getparams()[:3] == (2, 2, 48000)
                assert stream.getnframes() == info["length_ms"] * 48
                samples = memoryview(stream.readframes(stream.getnframes())).cast("h")[::2]
                return info, list(samples)

        def tone(signal, hz):
            return abs(sum(v * cmath.exp(-2j*math.pi*hz*i/48000)
                           for i,v in enumerate(signal))) / len(signal)

        before = (root / project).read_bytes()
        silent, zeros = check(0, 100)
        assert not any(zeros) and silent["peak_dbfs"] is None
        trial = dict(media=2, at_ms=600, in_ms=1500, volume=0.6, duration_ms=1100)
        info, pcm = check(500, 300, trial)
        assert info["trial"] == dict(at_ms=600, volume=0.6, duration_ms=1100)
        assert info["revision"] == 3 and info["full_scale_samples"] == 0
        assert not any(pcm[:4700]) and tone(pcm[5000:], 880) > 400
        for bad in [dict(length_ms=5001), dict(from_ms=-1), dict(from_ms=2000),
                    dict(song=dict(media=1)), dict(song=dict(media=2, replace_id=9999))]:
            result = client.request("tools/call", dict(name="audition", arguments=dict(project=project, **bad)))
            assert result["isError"], bad
        assert (root / project).read_bytes() == before
        change = client.call("edit_timeline", project=project, revision=3,
                             edits=[dict(op="soundtrack", song=trial)])
        item = change["created_ids_by_edit"][0]
        assert check(500, 300)[1] == pcm
        assert check(600, 100, listen=False)[0]["rms_dbfs"] < -10
        assert check(1795, 500)[0]["peak_dbfs"] is None
        before = (root / project).read_bytes()
        # Keeping the same song with no new in point must be a no-op.
        unchanged = dict(media=2, replace_id=item)
        client.call("edit_timeline", project=project, revision=4,
                    edits=[dict(op="soundtrack", song=unchanged)])
        assert (root / project).read_bytes() == before
        replacement = dict(media=3, replace_id=item, in_ms=100)
        info, sound = check(650, 150, replacement)
        assert info["trial"] == dict(at_ms=600, volume=0.6, duration_ms=300)
        assert tone(sound, 1320) > 400 and tone(sound, 880) < 10
        assert (root / project).read_bytes() == before
        client.call("edit_timeline", project=project, revision=4,
                    edits=[dict(op="soundtrack", song=replacement)])
        assert check(650, 150)[1] == sound
        client.call("undo_redo", project=project, revision=5)
        assert check(500, 300)[1] == pcm
        print("Pass: silent gaps, audition, 880 to 1320 Hz replacement, identical committed PCM and undo.")


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
