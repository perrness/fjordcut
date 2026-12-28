//! Local media conversion and streaming encoders.
//! FFmpeg gets a seekable, already opened regular file as descriptor 0. A
//! playlist in a media file cannot ask it to fetch other files or URLs.
use crate::{language::tr, media};
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
};

#[cfg(not(windows))]
use crate::media::{Scene, Span};
#[cfg(not(windows))]
use std::{
    fs::{self, File},
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    process::Output,
};

#[cfg(windows)]
pub(crate) fn helper(name: &str) -> Result<PathBuf> {
    let exe = env::current_exe()?;
    let dir = exe.parent().context("No executable folder")?;
    let path = dir.join("bin").join(name);
    ensure!(
        path.is_file() && !path.is_symlink(),
        "Missing bin\\{name}. Extract the complete Fjordcut ZIP."
    );
    Ok(path)
}

pub(crate) fn ffmpeg() -> Result<PathBuf> {
    if let Some(path) = env::var_os("FJORDCUT_FFMPEG").map(PathBuf::from) {
        ensure!(
            path.is_absolute() && path.is_file(),
            "Invalid FJORDCUT_FFMPEG path"
        );
        return Ok(path);
    }
    #[cfg(windows)]
    {
        helper("ffmpeg.exe")
    }
    #[cfg(not(windows))]
    {
        if let Ok(exe) = env::current_exe()
            && let Some(folder) = exe.parent()
        {
            let bundled = folder.join("ffmpeg");
            if bundled.is_file() {
                return Ok(bundled);
            }
            if matches!(
                folder.file_name().and_then(|s| s.to_str()),
                Some("debug" | "release")
            ) && let Some(parent) = folder.parent()
            {
                let decoder = parent.join("fjord-media/ffmpeg");
                if decoder.is_file() {
                    return Ok(decoder);
                }
            }
        }
        let path = PathBuf::from("/opt/homebrew/bin/ffmpeg");
        ensure!(
            path.is_file(),
            tr(
                "Dette formatet krever FFmpeg. Bygg appen med scripts/build-app.sh.",
                "This format requires FFmpeg. Build the app with scripts/build-app.sh."
            )
        );
        Ok(path)
    }
}

#[cfg(not(windows))]
fn cache_file(src: &Path) -> Result<PathBuf> {
    let dir = env::var_os("FJORDCUT_CACHE_DIR")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Caches/Fjordcut")))
        .context(tr("Finner ikke hurtigbufferen", "Missing cache location"))?
        .join("media-v1");
    fs::create_dir_all(&dir)?;
    Ok(dir.join(format!("{:016x}.mov", source_key(src)?)))
}

/// Distinguish a recording replaced or updated in place, even when the
/// .fjord file has not changed. Use the same identity as the media cache.
pub(crate) fn source_key(src: &Path) -> Result<u64> {
    #[cfg(windows)]
    crate::files::local_source(src)?;
    let info = src.metadata()?;
    ensure!(
        info.is_file(),
        tr("Velg en vanlig fil", "Choose a regular file")
    );
    let mut h = DefaultHasher::new();
    #[cfg(windows)]
    (
        src,
        crate::files::identity_at(src)?,
        info.len(),
        info.modified()?,
    )
        .hash(&mut h);
    #[cfg(not(windows))]
    (
        src,
        info.dev(),
        info.ino(),
        info.len(),
        info.mtime(),
        info.mtime_nsec(),
    )
        .hash(&mut h);
    Ok(h.finish())
}

#[cfg(not(windows))]
fn source(program: &Path, src: &Path) -> Result<Command> {
    let file = File::open(src)?;
    ensure!(
        file.metadata()?.is_file(),
        tr("Velg en vanlig fil", "Choose a regular file")
    );
    let mut cmd = Command::new(program);
    cmd.stdin(file).stdout(Stdio::null()).args([
        "-nostdin",
        "-hide_banner",
        "-nostats",
        "-protocol_whitelist",
        "fd",
        "-fd",
        "0",
        "-i",
        "fd:",
    ]);
    Ok(cmd)
}

// Header inspection and conversion both read an already opened source from
// stdin. Keep stderr off a pipe so a long diagnostic can't block cancellation.
#[cfg(not(windows))]
fn capture(cmd: &mut Command, progress: Option<&Progress>) -> Result<Output> {
    let Some(progress) = progress else {
        return Ok(cmd.output()?);
    };
    progress.check()?;
    let mut log = tempfile::tempfile()?;
    let child = cmd.stderr(log.try_clone()?).spawn()?;
    let status = wait_for_child(child, progress)?;
    progress.check()?;
    log.rewind()?;
    let mut stderr = vec![];
    log.take(256 * 1024).read_to_end(&mut stderr)?;
    Ok(Output {
        status,
        stderr,
        stdout: vec![],
    })
}

#[cfg(not(windows))]
pub(crate) fn prepare_with_progress(src: &Path, progress: Option<&Progress>) -> Result<PathBuf> {
    let saved = cache_file(src)?;
    if saved.is_file() && !saved.is_symlink() {
        return Ok(saved);
    }
    let exe = ffmpeg()?;
    // Inspect headers before conversion. Stream copy works for common cameras
    // shooting AVC or HEVC in a container that Core Media cannot open.
    let info = capture(&mut source(&exe, src)?, progress)?;
    let log = String::from_utf8_lossy(&info.stderr);
    let streams: Vec<_> = log
        .lines()
        .map(str::trim_start)
        .filter(|s| s.starts_with("Stream #0:"))
        .collect();
    let video = streams
        .iter()
        .find(|s| s.contains("Video: ") && !s.contains("attached pic"));
    let audio = streams.iter().any(|s| s.contains("Audio: "));
    ensure!(
        video.is_some() || audio,
        tr(
            "Finner ingen lesbare video- eller lydspor",
            "No readable video or audio streams"
        )
    );
    let mut variants: Vec<&[&str]> = vec![];
    if let Some(video) = video {
        if video.contains("Video: hevc") {
            variants.push(&["-c:v", "copy", "-tag:v", "hvc1"]);
        } else if video.contains("Video: h264") || video.contains("Video: prores") {
            variants.push(&["-c:v", "copy"]);
        }
        variants.push(&[
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v",
            "hevc_videotoolbox",
            "-allow_sw",
            "1",
            "-pix_fmt",
            "p010le",
            "-profile:v",
            "main10",
            "-q:v",
            "75",
            "-tag:v",
            "hvc1",
        ]);
        variants.push(&[
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "15",
            "-pix_fmt",
            "yuv420p",
        ]);
    } else {
        variants.push(&["-vn"]);
    }
    let tmp = tempfile::Builder::new()
        .suffix(".mov")
        .tempfile_in(saved.parent().unwrap())?;
    let mut problem = String::new();
    for codec in variants {
        let mut cmd = source(&exe, src)?;
        cmd.args([
            "-v",
            "error",
            "-y",
            "-map",
            "0:V:0?",
            "-map",
            "0:a:0?",
            "-sn",
            "-dn",
            "-map_chapters",
            "-1",
        ])
        .args(codec)
        .args(["-c:a", "pcm_s16le", "-ar", "48000", "-ac", "2", "-f", "mov"])
        .arg(tmp.path());
        let converted = capture(&mut cmd, progress)?;
        if !converted.status.success() {
            problem = String::from_utf8_lossy(&converted.stderr)
                .chars()
                .take(500)
                .collect();
            continue;
        }
        if let Ok(value) = media::native_probe(tmp.path(), false)
            && (video.is_none() || value["kind"] == "video")
            && (!audio || value["has_audio"] == true)
        {
            ensure!(
                cache_file(src)? == saved,
                tr(
                    "Filen ble endret under import",
                    "The source changed during import"
                )
            );
            if let Err(err) = tmp.persist_noclobber(&saved)
                && !(err.error.kind() == std::io::ErrorKind::AlreadyExists
                    && saved.is_file()
                    && !saved.is_symlink())
            {
                return Err(err.error.into());
            }
            return Ok(saved);
        }
    }
    bail!(
        "{} {problem}",
        tr(
            "Kunne ikke klargjøre filen.",
            "Could not prepare this file."
        )
    )
}

use crate::{
    media::Progress,
    model::{Codec, Quality},
};
use std::{
    io::{Read, Seek},
    process::ChildStdin,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

pub(crate) fn encoder() -> Result<Command> {
    #[cfg(not(windows))]
    let mut cmd = Command::new(ffmpeg()?);
    #[cfg(windows)]
    let mut cmd = crate::files::background(&ffmpeg()?);
    cmd.args(["-nostdin", "-hide_banner", "-nostats", "-v", "error", "-n"])
        .stdout(Stdio::null());
    Ok(cmd)
}

pub(crate) fn wait_for_child(mut child: Child, progress: &Progress) -> std::io::Result<ExitStatus> {
    supervise(&mut child, || progress.check().is_err()).map(|(exit, _)| exit)
}

// Distinguish an encoder error (which may break the writer's pipe) from
// the reader failing first and forcing us to stop a still-running encoder.
pub(crate) fn supervise(
    child: &mut Child,
    stop: impl Fn() -> bool,
) -> std::io::Result<(ExitStatus, bool)> {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    loop {
        if let Some(code) = child.try_wait()? {
            return Ok((code, false));
        }
        if stop() {
            let killed = child.kill().is_ok();
            let exit = child.wait()?;
            #[cfg(unix)]
            let killed = killed && exit.signal() == Some(libc::SIGKILL);
            return Ok((exit, killed));
        }
        thread::sleep(Duration::from_millis(40));
    }
}

// A dedicated waiter can interrupt even if a codec blocks the frame writer.
// Diagnostics go to a temporary file, never to the MCP stdio transport.
pub(crate) fn run(
    mut cmd: Command,
    progress: &Progress,
    writer: impl FnOnce(ChildStdin) -> Result<u64>,
) -> Result<u64> {
    progress.check()?;
    let mut log = tempfile::tempfile()?;
    let mut child = cmd.stdin(Stdio::piped()).stderr(log.try_clone()?).spawn()?;
    let input = child.stdin.take().unwrap();
    // A stalled native reader may still own its copy of the pipe when
    // the caller times out. Stop FFmpeg without waiting for that EOF.
    let failed = AtomicBool::new(false);
    let (frames, exit) = thread::scope(|scope| {
        let wait = scope.spawn(|| {
            supervise(&mut child, || {
                failed.load(Ordering::Relaxed) || progress.check().is_err()
            })
        });
        let frames = writer(input);
        failed.store(frames.is_err(), Ordering::Relaxed);
        (frames, wait.join().unwrap())
    });
    progress.check()?;
    let (exit, interrupted) = exit?;
    if !exit.success() && !interrupted {
        log.rewind()?;
        let mut message = vec![];
        log.take(2000).read_to_end(&mut message)?;
        if message.is_empty() && frames.is_err() {
            return frames;
        }
        bail!(
            "{} {}",
            tr("Koderen stoppet.", "Encoding failed."),
            String::from_utf8_lossy(&message)
        );
    }
    frames
}

/// Whisper input. Keep the only named audio file in the caller's private
/// temporary directory, with no reference to the source or project name.
pub(crate) fn speech_wav(
    output: &Path,
    progress: &Progress,
    write: impl FnOnce(ChildStdin) -> Result<u64>,
) -> Result<()> {
    let mut cmd = encoder()?;
    cmd.args([
        "-f",
        "s16le",
        "-ar",
        "48000",
        "-ac",
        "2",
        "-i",
        "pipe:0",
        "-ar",
        "16000",
        "-ac",
        "1",
        "-c:a",
        "pcm_s16le",
    ])
    .arg(output);
    run(cmd, progress, write)?;
    Ok(())
}

// Feed only unscaled camera PCM to FFmpeg. Several moderate tempo
// adjustments keep pitch stable and avoid the sample skipping of a single
// atempo stage above 2. The tail lets the windowed filter drain short clips.
#[cfg(not(windows))]
pub(crate) fn tempo(
    src: &Path,
    output: &Path,
    start: i64,
    input_ms: i64,
    output_ms: i64,
    progress: &Progress,
) -> Result<()> {
    let ratio = input_ms as f64 / output_ms as f64;
    let steps = ratio.log2().abs().ceil().max(1.) as u32;
    let factor = ratio.powf(1. / f64::from(steps)).clamp(0.5, 2.);
    let samples = output_ms * 48;
    let mut filter = "apad=pad_len=8192".to_owned();
    for _ in 0..steps {
        filter.push_str(&format!(",atempo={factor:.12}"));
    }
    filter.push_str(&format!(
        ",apad=whole_len={samples},atrim=end_sample={samples}"
    ));
    let mut cmd = encoder()?;
    cmd.args([
        "-f",
        "s16le",
        "-ar",
        "48000",
        "-ac",
        "2",
        "-i",
        "pipe:0",
        "-af",
        &filter,
        "-c:a",
        "pcm_s16le",
        "-movie_timescale",
        "48000",
    ])
    .arg(output);
    run(cmd, progress, |pipe| {
        Scene::source_pcm(src, pipe.as_raw_fd(), start, input_ms, progress)
    })?;
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn remux(src: &Path, output: &Path, progress: &Progress) -> Result<()> {
    let mut cmd = encoder()?;
    cmd.arg("-i")
        .arg(src)
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-c", "copy"])
        .arg(output);
    run(cmd, progress, |_| Ok(0))?;
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn encode(
    scene: &Scene,
    size: (u32, u32),
    fps: u32,
    codec: Codec,
    quality: Quality,
    output: &Path,
    progress: &Progress,
) -> Result<u64> {
    let mut cmd = encoder()?;
    let ten_bit = codec == Codec::Av1;
    let audio_only = codec.audio_only();
    if !audio_only {
        let (num, den) = crate::model::frame_rate(fps);
        let rate = format!("{num}/{den}");
        cmd.args([
            "-f",
            "rawvideo",
            "-video_size",
            &format!("{}x{}", size.0, size.1),
            "-pix_fmt",
            if ten_bit { "p010le" } else { "nv12" },
            "-framerate",
            &rate,
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-colorspace",
            "bt709",
            "-i",
            "pipe:0",
        ]);
    }

    // A seekable stereo PCM track avoids deadlock between two pipes. It is
    // scoped to the export directory and released on completion or failure.
    let pcm = output.with_file_name("audio.pcm");
    let audio = if codec == Codec::Gif {
        false
    } else {
        let sink = File::create(&pcm)?;
        scene.stream(
            sink.as_raw_fd(),
            true,
            false,
            Span(progress, 0., if audio_only { 0.7 } else { 0.08 }),
        )? > 0
    };
    ensure!(
        !audio_only || audio,
        tr(
            "Filmen har ingen aktiv lyd",
            "The movie has no active audio"
        )
    );
    if audio {
        cmd.args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"])
            .arg(pcm);
    }
    configure_output(&mut cmd, codec, quality, audio, output)?;
    cmd.arg(output);
    run(cmd, progress, |input| {
        if audio_only {
            return Ok(0);
        }
        let base = if audio { 0.08 } else { 0. };
        scene.stream(
            input.as_raw_fd(),
            false,
            ten_bit,
            Span(progress, base, 1. - base),
        )
    })
}

pub(crate) fn configure_output(
    cmd: &mut Command,
    codec: Codec,
    quality: Quality,
    audio: bool,
    output: &Path,
) -> Result<()> {
    let audio_only = codec.audio_only();
    let (crf, q, bitrate) = match quality {
        Quality::Compact => ("37", "7", "128k"),
        Quality::Balanced => ("24", "4", "192k"),
        Quality::High => ("17", "2", "256k"),
        Quality::Youtube => ("17", "2", "320k"),
    };
    let mp4 = media::extension(output) == "mp4";
    match codec {
        #[cfg(windows)]
        Codec::H264 | Codec::Hevc10 => {
            let hevc = codec == Codec::Hevc10;
            cmd.args(if hevc {
                ["-c:v", "libx265", "-pix_fmt", "yuv420p10le"]
            } else {
                ["-c:v", "libx264", "-pix_fmt", "yuv420p"]
            });
            cmd.args(["-preset", "veryfast"]);
            if quality != Quality::Youtube {
                let value = match quality {
                    Quality::Compact => "26",
                    Quality::Balanced => "19",
                    _ => "15",
                };
                cmd.args(["-crf", value]);
            }
            if hevc && media::extension(output) != "mkv" {
                cmd.args(["-tag:v", "hvc1"]);
            }
        }
        #[cfg(windows)]
        Codec::Prores422 | Codec::ProresHq => {
            cmd.args([
                "-c:v",
                "prores_ks",
                "-pix_fmt",
                "yuv422p10le",
                "-profile:v",
                if codec == Codec::ProresHq { "3" } else { "2" },
            ]);
        }
        Codec::Vp9 => {
            cmd.args([
                "-c:v",
                "libvpx-vp9",
                "-pix_fmt",
                "yuv420p",
                "-deadline",
                "good",
                "-cpu-used",
                "5",
                "-row-mt",
                "1",
                "-tile-columns",
                "2",
                "-crf",
                crf,
                "-b:v",
                "0",
            ]);
        }
        Codec::Av1 => {
            let (preset, quality_crf) = match quality {
                Quality::Compact => ("9", crf),
                Quality::Balanced => ("7", "22"),
                Quality::High => ("6", crf),
                Quality::Youtube => unreachable!("validated above"),
            };
            cmd.args([
                "-c:v",
                "libsvtav1",
                "-pix_fmt",
                "yuv420p10le",
                "-preset",
                preset,
                "-crf",
                quality_crf,
            ]);
        }
        Codec::Mpeg4 => {
            cmd.args(["-c:v", "mpeg4", "-pix_fmt", "yuv420p", "-q:v", q]);
        }
        Codec::Gif => {
            cmd.args(["-an","-vf","split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1:dither=bayer","-loop","0"]);
        }
        _ if audio_only => {
            cmd.arg("-vn");
        }
        _ => bail!("Unsupported encoder"),
    }
    if audio {
        let encoder = match codec {
            Codec::Wav => "pcm_s16le",
            Codec::Flac => "flac",
            Codec::Aac => "aac",
            Codec::Mp3 | Codec::Mpeg4 => "libmp3lame",
            Codec::H264 | Codec::Hevc10 => "aac",
            Codec::Prores422 | Codec::ProresHq => "pcm_s16le",
            _ if mp4 => "aac",
            _ => "libopus",
        };
        cmd.args(["-c:a", encoder]);
        if !matches!(
            codec,
            Codec::Wav | Codec::Flac | Codec::Prores422 | Codec::ProresHq
        ) {
            cmd.args(["-b:a", bitrate]);
        }
    }
    if mp4 || codec == Codec::Aac {
        cmd.args(["-movflags", "+faststart"]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn report_encoder_diagnostics_when_it_exits_early() {
        #[cfg(unix)]
        let mut cmd = Command::new("/bin/sh");
        #[cfg(unix)]
        cmd.args(["-c", "echo 'Unknown encoder test-av1' >&2; exit 78"]);
        #[cfg(windows)]
        let mut cmd = Command::new(crate::files::system_exe("cmd.exe").unwrap());
        #[cfg(windows)]
        cmd.args([
            "/d",
            "/c",
            "echo Unknown encoder test-av1 1>&2 & exit /b 78",
        ]);
        let error = run(cmd, &Progress::default(), |mut pipe| {
            pipe.write_all(&vec![0; 1024 * 1024])?;
            Ok(1)
        })
        .unwrap_err();
        assert!(
            error.to_string().contains("Unknown encoder test-av1"),
            "{error}"
        );
    }

    #[test]
    fn keep_the_reader_error_when_fjordcut_stopped_the_encoder() {
        #[cfg(unix)]
        let mut cmd = Command::new("/bin/sleep");
        #[cfg(unix)]
        cmd.arg("5");
        #[cfg(windows)]
        let mut cmd = Command::new(crate::files::system_exe("cmd.exe").unwrap());
        #[cfg(windows)]
        cmd.args(["/d", "/c", "set /p waiting="]);
        let start = std::time::Instant::now();
        let error = run(cmd, &Progress::default(), |_| {
            bail!("video reader timed out")
        })
        .unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(error.to_string(), "video reader timed out");
    }
}
