"""Check the editable sample delivered in the .app through CLI and MCP."""
import array
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from workflow import Client, decode


def run(binary, root):
    def cli(*args):
        return subprocess.run([binary, *args], capture_output=True, text=True, check=True, timeout=90).stdout

    with tempfile.TemporaryDirectory(prefix="First run ", dir=root) as parent:
        a = Path(cli("example", parent).rstrip("\n"))
        original = a.read_bytes()
        b = Path(cli("example", parent).rstrip("\n"))
        assert a.parent != b.parent and a.name == b.name == "Vestlandet.fjord" and a.read_bytes() == original
        assert a.parent.parent == b.parent.parent == Path(parent)
        with Client(binary, a.parent) as c:
            summary = c.call("get_project", project=a.name, limit=0)
            assert summary["revision"] == 1 and summary["fps_milli"] == 25000
            assert summary["duration_ms"] == 12000 and summary["clip_count"] == 5
            assert summary["media_count"] == 8 and summary["sound_count"] == summary["overlay_count"] == 2
            assert summary["presets"] == ["Morgendis", "Siste sollys"]
            assert c.call("list_library", project=a.name, category="music")["total"] == 1
            assert c.call("list_library", project=a.name, category="sound")["total"] == 1
            assert c.call("list_library", project=a.name, category="graphics")["items"][0]["name"] == "Puls.gif"
            assert c.call("list_library", project=a.name, category="text")["items"][0]["name"] == "Vestlandet"
            assert c.call("preview_timeline", project=a.name)["revision"] == 1
            checks = c.call("preview_timeline", project=a.name, review_from=0)
            assert checks["checked"] == 5 and checks["flagged"] == 0, checks
        output = a.parent / "Sample.mp4"
        exported = json.loads(cli("export", a, output, "1080", "h264", "youtube"))
        assert exported["frames"] == 300 and exported["duration_ms"] == 12000
        video = decode(output, "-an", "-vf", "scale=32:18", "-pix_fmt", "gray", "-f", "rawvideo")
        header = video.stderr.decode().split("Stream mapping:")[0]
        for term in ["1920x1080", "25 fps", "h264 (High)", "bt709", "Audio: aac", "48000 Hz"]:
            assert term in header, header
        assert len(video.stdout) == 300 * 32 * 18
        sound = decode(output, "-vn", "-ac", "1", "-ar", "24000", "-f", "s16le")
        samples = array.array("h", sound.stdout)
        assert len(samples) >= 11.9 * 24000
        assert all(max(samples[i*24000:(i+1)*24000]) > 200 for i in [1, 4, 7, 10])
        assert a.read_bytes() == original
        print("Pass: two distinct examples, library and preview, 300 decoded 1080p frames and music.", flush=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
