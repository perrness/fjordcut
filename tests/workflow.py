"""Black-box MCP client and independent decode checks. Use scripts/test-media.sh."""
import array
import base64
import cmath
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import time


class Client:
    def __init__(self, executable, root):
        self.proc = subprocess.Popen([executable, "mcp", "--root", root],
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.seq = 0

    def request(self, method, params):
        self.seq += 1
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        notice = method.startswith("notifications/")
        if not notice:
            msg["id"] = self.seq
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()
        if notice:
            return
        reply = json.loads(self.proc.stdout.readline())
        assert reply["id"] == self.seq and "result" in reply, reply
        return reply["result"]

    def call(self, tool_name, **kwargs):
        result = self.request("tools/call", {"name": tool_name, "arguments": kwargs})
        assert not result["isError"], (tool_name, result["content"][0])
        for part in result["content"]:
            if part["type"] == "image":
                assert base64.b64decode(part["data"]).startswith(b"\xff\xd8")
        return json.loads(result["content"][0]["text"])

    def __enter__(self):
        self.request("initialize", {"protocolVersion": "2025-11-25",
                     "clientInfo": {"name": "local-test", "version": "1.0"}, "capabilities": {}})
        self.request("notifications/initialized", {})
        # quality.py also opens older releases with a smaller tool list.
        self.tools = [tool["name"] for tool in self.request("tools/list", {})["tools"]]
        return self

    def __exit__(self, *exc):
        self.proc.stdin.close()
        self.proc.wait(timeout=30)
        assert self.proc.returncode == 0


def decode(path, *args):
    command = [os.environ.get("FFMPEG", "ffmpeg"), "-nostdin", "-hide_banner",
               "-i", str(path), *args, "-"]
    return subprocess.run(command, capture_output=True, check=True, timeout=90)


def verify(path, size, ten_bit):
    audio = decode(path, "-vn", "-ac", "1", "-ar", "48000", "-f", "s16le")
    info = audio.stderr.decode()
    assert "aac" in info and size in info and "30 fps" in info, info
    assert ("hevc (Main 10)" in info and "yuv420p10le" in info) if ten_bit else "h264" in info, info
    samples = array.array("h", audio.stdout)
    assert 95000 <= len(samples) <= 98000, len(samples)

    def amplitude(time_s, freq):
        start = int(time_s*48000)
        signal = samples[start:start+4800]
        return abs(sum(s*cmath.exp(-2j*math.pi*freq*i/48000) for i, s in enumerate(signal))) / len(signal)

    # Camera audio + music, a short effect, then music alone over the silent clip.
    assert amplitude(0.1, 440) > 200 and amplitude(0.1, 880) > 100
    assert amplitude(0.55, 1320) > 150 and amplitude(1.5, 1320) < 10
    assert amplitude(1.5, 880) > 100 and amplitude(1.5, 440) < 10
    video = decode(path, "-an", "-vf", "scale=320:180", "-pix_fmt", "rgb24", "-f", "rawvideo")
    frames = video.stdout
    assert len(frames) == 320*180*3*60, len(frames)

    def pixel(frame, x, y):
        offset = 3*((frame*180+y)*320+x)
        return tuple(frames[offset:offset+3])

    assert pixel(3, 160, 90)[0] > 185 and pixel(9, 160, 90)[1] > 185
    assert pixel(15, 160, 90)[0] > 185 and pixel(33, 160, 90)[1] > 185
    assert pixel(3, 256, 90)[0] > 180 and pixel(3, 256, 90)[1] > 180
    assert pixel(48, 60, 90)[0] > 180, pixel(48, 60, 90)
    print("  Independent decode passed:", re.search(r"Video: [^\n]+", info).group(0), flush=True)


def run(executable, root, output_dir):
    project = str(output_dir / "Reise.fjord")
    with Client(executable, root) as c:
        assert len(c.tools) == len(set(c.tools)) == 27, c.tools
        assert {"search_music", "download_music", "analyze_music", "transcribe_timeline", "transcription_status", "add_subtitles",
                "cancel_transcription"} <= set(c.tools), c.tools
        source = "Pocket 4K.mp4"
        assert c.call("inspect_media", path=source, times_ms=[200, 1200])["width"] == 3840
        gif = c.request("tools/call", {"name":"inspect_media","arguments":{
            "path":"sticker.gif","times_ms":[100,300]}})
        images = [part["data"] for part in gif["content"] if part["type"]=="image"]
        assert len(images)==2 and images[0]!=images[1], "GIF inspection returned a stale frame"
        assert c.call("create_project", project=project)["revision"] == 1
        paths = [source, "sky.mov", "music.wav", "bell.wav", "sticker.gif", "logo.png", "invert.cube"]
        if (root/"pocket4.cube").exists():
            paths.append("pocket4.cube")
        files = c.call("import_media", project=project, revision=1, paths=paths)
        assert files["media_ids"] == list(range(1,len(paths)+1))
        edits = [
            dict(op="append", media=1, in_ms=100, out_ms=1100),
            dict(op="append", media=2, out_ms=1000),
            dict(op="classify", media=3, music=True),
            dict(op="add_sound", media=3, at_ms=0, volume=0.35, fade_out_ms=200),
            dict(op="add_sound", media=4, at_ms=500, volume=0.65),
            dict(op="add_overlay", media=5, at_ms=0, duration_ms=1500),
            dict(op="add_overlay", media=6, at_ms=0, duration_ms=900, x=0.8),
            dict(op="add_overlay", text="Reise", style="label", at_ms=100, duration_ms=1700, y=0.8),
        ]
        done = c.call("edit_timeline", project=project, revision=2, edits=edits)
        assert done["duration_ms"] == 2000
        first, second = done["created_ids_by_edit"][:2]
        edits = [dict(op="grade", id=first, look="travel", lut=8 if len(paths)==8 else 0),
                 dict(op="grade", id=second, lut=7), dict(op="split", at_ms=500)]
        rev = c.call("edit_timeline", project=project, revision=3, edits=edits)["revision"]
        assert len(c.call("get_project", project=project)["project"]["clips"]) == 3
        for category, count in [("video",2),("music",1),("sound",1),("text",1),("graphics",2)]:
            result = c.call("list_library",project=project,category=category,sort="name")
            assert len(result["items"])==count
        c.call("preview_timeline",project=project,times_ms=[100,300,1200,1700])
        for resolution, codec, size in [("hd","h264","1280x720"),("full_hd","h264","1920x1080"),("uhd","hevc10","3840x2160")]:
            name = output_dir / (resolution + ".mp4")
            start = time.monotonic()
            job = c.call("export_video", project=project, revision=rev,
                         resolution=resolution, codec=codec, output=str(name))
            while True:
                assert time.monotonic()-start < 150, "Export timeout"
                state = c.call("export_status", job_id=job["job_id"])
                if state["status"] != "rendering":
                    break
                time.sleep(0.08)
            assert state["status"] == "complete", state
            assert state["file"]["frames"]==60 and state["file"]["path"]==str(name)
            print(f"{resolution} in {time.monotonic()-start:.2f}s",flush=True)
            verify(root/name, size, codec=="hevc10")


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(sys.argv[3]))
