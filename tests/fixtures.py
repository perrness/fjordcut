"""Synthetic local media. No network, camera footage or system-wide setup."""
import os
import pathlib
import subprocess
import sys


def generate(folder):
    folder.mkdir(parents=True, exist_ok=True)

    def run(*args):
        subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-hide_banner", "-loglevel", "error",
                        "-nostdin", "-y", *args], cwd=folder, check=True, timeout=150)

    run("-f", "lavfi", "-i", "testsrc2=s=3840x2160:rate=30:d=2",
        "-f", "lavfi", "-i", "sine=f=440:r=48000:d=2",
        "-c:v", "libx265", "-x265-params", "log-level=error:pools=3:frame-threads=2",
        "-preset", "ultrafast", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1",
        "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709",
        "-c:a", "aac", "-b:a", "192k", "Pocket 4K.mp4")
    run("-f", "lavfi", "-i", "color=#056cb3:s=960x540:rate=25:d=2",
        "-vf", "drawbox=x=0:y=0:w=160:h=140:c=red:t=fill",
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "sky.mov")
    run("-display_rotation", "90", "-i", "sky.mov", "-c", "copy", "vertical.mov")
    run("-f", "lavfi", "-i", "sine=f=880:r=44100:d=5", "music.wav")
    run("-f", "lavfi", "-i", "sine=f=1320:r=48000:d=0.4", "bell.wav")
    run("-f", "lavfi", "-i", "color=red:s=120x100:rate=5:d=0.2",
        "-f", "lavfi", "-i", "color=lime:s=120x100:rate=5:d=0.2",
        "-filter_complex", "concat=n=2:v=1:a=0", "-loop", "0", "sticker.gif")
    run("-f", "lavfi", "-i", "color=yellow:s=160x64", "-frames:v", "1", "logo.png")
    run("-f", "lavfi", "-i", "color=blue:s=320x180:r=30:d=4",
        "-itsoffset", "1", "-f", "lavfi", "-i", "sine=f=440:r=48000:d=1",
        "-c:v", "libx264", "-c:a", "pcm_s16le", "delayed.mov")
    # Original illustration packaged with the app for the optional local
    # subject-labeling check. Three samples share the same view.
    run("-loop", "1", "-framerate", "5", "-i", str(pathlib.Path(__file__).resolve().parents[1]/"assets"/"fjord.png"),
        "-t","3","-vf","scale=960:540","-c:v","libx264","-pix_fmt","yuv420p","fjord-view.mp4")
    clicks(folder)
    extra(folder)
    (folder / "invert.cube").write_text(
        'TITLE "Invert"\nLUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n'
    )


def moving(folder):
    """Distinctive red subject travelling across a wide shot and back."""
    name = "Rød jakke.mp4"
    subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-hide_banner", "-loglevel", "error",
        "-nostdin", "-y", "-f", "lavfi", "-i", "color=#154686:s=640x360:r=25:d=4",
        "-f", "lavfi", "-i", "color=red:s=48x60:r=25:d=4,drawbox=x=0:y=0:w=8:h=60:c=white:t=fill,"
        "drawbox=x=0:y=0:w=48:h=10:c=yellow:t=fill",
        "-f", "lavfi", "-i", "sine=f=520:r=48000:d=4",
        "-filter_complex", "[0:v][1:v]overlay=x=296-150*cos(PI*t/2):y=150+50*sin(PI*t/2)",
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", name],
        cwd=folder, check=True, timeout=60)
    return name


def clicks(folder):
    import array
    import math
    import wave
    # 120 BPM, first pulse 130 ms after the beginning of the track.
    sound = array.array("h")
    for i in range(16000*12):
        tick=(i-2080)%8000
        amplitude=0 if tick>=400 else 24000*(1-tick/400)
        sound.append(int(amplitude*math.sin(tick*math.pi/16)))
    with wave.open(str(folder / "pulse.wav"), "wb") as out:
        out.setparams((1,2,16000,len(sound),"NONE","not compressed"))
        out.writeframes(sound.tobytes())


def extra(folder):
    for name, codec, acodec in (("sky.mkv","copy","aac"),("sky.webm","libvpx-vp9","libopus"),
                               ("sky.avi","mpeg4","libmp3lame"),("sky.mxf","mpeg2video","pcm_s16le")):
        if name.endswith(".mxf"):
            # MXF requires specific broadcast video modes.
            codec_args=["-s","1920x1080","-b:v","15M","-pix_fmt","yuv422p"]
        else:
            codec_args=[]
        subprocess.run([os.environ.get("FFMPEG", "ffmpeg"), "-hide_banner", "-loglevel", "error",
                        "-nostdin","-y","-i","sky.mov","-i","music.wav","-t","2","-c:v",codec,
                        *codec_args,"-c:a",acodec,"-ar","48000",name], cwd=folder,check=True,timeout=90)
    subprocess.run([os.environ.get("FFMPEG", "ffmpeg"),"-loglevel","error","-nostdin","-y",
                    "-i","bell.wav","-c:a","libopus","bell.ogg"],cwd=folder,check=True,timeout=30)


if __name__ == "__main__":
    generate(pathlib.Path(sys.argv[1]))
