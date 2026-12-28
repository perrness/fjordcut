"""Optional local regression comparison against an earlier FFmpeg build.
Use the same timeline, Apple renderer, decoding program and reference for both.
"""
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile
from formats import wait, validate
from workflow import Client


CASES = [("h264", "mp4", "h264", "aac"),
         ("hevc10", "mp4", "hevc (Main 10)", "aac"),
         ("vp9", "webm", "vp9", "opus"),
         ("av1", "mp4", "av1", "aac")]


def similarity(ref, movie):
    cmd = [os.environ["FFMPEG"], "-nostdin", "-hide_banner",
           "-i", str(ref), "-i", str(movie), "-filter_complex_threads", "2",
           "-filter_complex",
           # WebM has a millisecond time base. Match each of the 60 frames by
           # index, or framesync can compare two neighboring frames instead.
           "[0:v]settb=AVTB,setpts=N/(30*TB),format=yuv420p10le[a];"
           "[1:v]settb=AVTB,setpts=N/(30*TB),format=yuv420p10le[b];[a][b]ssim",
           "-an", "-f", "null", "-"]
    result = subprocess.run(cmd, capture_output=True, check=True, timeout=120)
    return float(re.search(rb"All:([0-9.]+)", result.stderr).group(1))


def run(exe, root, project, previous, current, baseline):
    # 0.005 is the maximum accepted drop on this fixed fixture. This test
    # checks a regression in matching picture content, not all image quality.
    results = {}
    reps = 2
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        folder = Path(tmp)
        ref = folder / "reference.mov"
        for j, binary in enumerate((previous, current)):
            os.environ["FJORDCUT_FFMPEG"] = str(binary)
            with Client(baseline if j == 0 else exe, root) as c:
                rev = c.call("get_project", project=project, limit=0)["revision"]

                def render(name, codec):
                    job = c.call("export_video", project=project, revision=rev, codec=codec,
                                 resolution="sd", output=str(name.relative_to(root)))
                    done = wait(c, job["job_id"])
                    assert done["status"] == "complete" and done["file"]["frames"] == 60, done

                if j == 0:
                    render(ref, "prores_hq")
                for codec, ext, video, audio in CASES:
                    scores = []
                    for iteration in range(reps):
                        path = folder / f"{codec}-{j}-{iteration}.{ext}"
                        render(path, codec)
                        validate(path, video, audio)
                        scores.append(similarity(ref, path))
                    print(binary.name, j, codec, scores, flush=True)
                    assert min(scores) >= 0.96, scores
                    results[codec, j] = statistics.median(scores)
        for codec, *_ in CASES:
            delta = results[codec, 1] - results[codec, 0]
            assert delta >= -0.005, (codec,delta)
            print(f"Pass: {codec} SSIM delta {delta:+.6f}", flush=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(),
        sys.argv[3], Path(sys.argv[4]).resolve(), Path(sys.argv[5]).resolve(),
        Path(sys.argv[6] if len(sys.argv) > 6 else sys.argv[1]).resolve())
