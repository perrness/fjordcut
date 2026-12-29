//! Every decoder gets one pre-opened input file. Even a playlist disguised
//! as a regular recording has no permission to follow paths or URLs.
use super::*;
use crate::files;
use anyhow::bail;
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek},
    process::{Child, Command, Stdio},
    sync::{Mutex, atomic::AtomicBool},
    thread,
    time::SystemTime,
};

fn open_source(path: &Path) -> Result<File> {
    files::local_source(path)?;
    files::regular(path, std::fs::OpenOptions::new().read(true))
        .with_context(|| path.display().to_string())
}

fn input(cmd: &mut Command, file: File) {
    cmd.stdin(file)
        .args(["-protocol_whitelist", "fd", "-i", "fd:"]);
}

// Editing is relative to the first picture, even for camera audio and
// thumbnails. FFmpeg input seeks are relative to the container start.
// Cache only this offset, never file handles or project metadata.
#[derive(PartialEq)]
struct Source {
    path: PathBuf,
    identity: u64,
    size: u64,
    modified: SystemTime,
}

impl Source {
    fn key(path: &Path, file: &File) -> Result<Self> {
        let info = file.metadata()?;
        Ok(Self {
            path: path.to_path_buf(),
            identity: files::identity(file)?,
            size: info.len(),
            modified: info.modified()?,
        })
    }
}

static OFFSETS: Mutex<VecDeque<(Source, Ms)>> = Mutex::new(VecDeque::new());

fn source_offset(path: &Path, file: &mut File, progress: Option<&Progress>) -> Result<Ms> {
    let key = Source::key(path, file)?;
    if let Some((_, offset)) = OFFSETS
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|(s, _)| *s == key)
    {
        return Ok(*offset);
    }
    // This can be the first seek after reopening a saved project.
    let (_, offset) = probe_file(path, file.try_clone()?, false, progress)?;
    file.rewind()?;
    Ok(offset)
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|v| v.is_finite())
}

pub(in crate::media) fn probe(
    path: &Path,
    still: bool,
    progress: Option<&Progress>,
) -> Result<Value> {
    Ok(probe_file(path, open_source(path)?, still, progress)?.0)
}

fn probe_file(
    path: &Path,
    file: File,
    still: bool,
    progress: Option<&Progress>,
) -> Result<(Value, Ms)> {
    let key = Source::key(path, &file)?;
    let mut cmd = files::background(&formats::helper("ffprobe.exe")?);
    cmd.args(["-v","error","-of","json","-show_entries",
        "format=duration,start_time:stream=start_time,codec_type,codec_name,pix_fmt,width,height,duration,avg_frame_rate,nb_frames:stream_disposition=attached_pic:stream_side_data=rotation"]);
    input(&mut cmd, file);
    let metadata = if let Some(progress) = progress {
        progress.check()?;
        Reader::spawn(&mut cmd)?.consume(progress, |pipe| {
            Ok(serde_json::from_reader(std::io::BufReader::new(pipe))?)
        })?
    } else {
        let result = cmd.output()?;
        ensure!(
            result.status.success(),
            "Cannot read {}. {}",
            path.display(),
            String::from_utf8_lossy(&result.stderr)
                .chars()
                .take(500)
                .collect::<String>()
        );
        serde_json::from_slice(&result.stdout)?
    };
    let (data, offset) = parse_probe(&metadata, still)?;
    if !still {
        let mut offsets = OFFSETS.lock().unwrap();
        if offsets.len() == 256 {
            offsets.pop_front();
        }
        offsets.push_back((key, offset));
    }
    Ok((data, offset))
}

fn parse_probe(data: &Value, still: bool) -> Result<(Value, Ms)> {
    let tracks = data["streams"].as_array().context("No media streams")?;
    let video = tracks
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let audio = tracks.iter().find(|s| s["codec_type"] == "audio");
    let track = video.or(audio).context("No video or audio stream")?;
    let gif = still && track["codec_name"] == "gif";
    ensure!(!still || video.is_some(), "Missing image");
    if gif {
        ensure!(
            number(&track["nb_frames"]).is_none_or(|n| n <= 2000.),
            "GIF exceeds 2000 frames"
        );
    }
    let origin = number(&data["format"]["start_time"]).unwrap_or(0.);
    let offset = (number(&track["start_time"]).unwrap_or(origin) - origin).max(0.);
    ensure!(offset <= DAY as f64 / 1000., "Invalid track start");
    let duration = if still && !gif {
        0
    } else {
        let seconds = number(&track["duration"])
            .or_else(|| number(&data["format"]["duration"]).map(|seconds| seconds - offset))
            .or_else(|| gif.then_some(0.1))
            .context("Missing media duration")?;
        ensure!(
            seconds > 0. && seconds <= DAY as f64 / 1000.,
            "Invalid duration (maximum 24 hours)"
        );
        (seconds * 1000.).round() as Ms
    };
    let mut width = track["width"].as_u64().unwrap_or_default();
    let mut height = track["height"].as_u64().unwrap_or_default();
    if video.is_some() {
        ensure!(
            width > 0 && height > 0 && width <= 65536 && height <= 65536,
            "Invalid image size"
        );
        if track["side_data_list"].as_array().is_some_and(|values| {
            values.iter().any(|entry| {
                entry["rotation"]
                    .as_i64()
                    .is_some_and(|r| r.rem_euclid(180) == 90)
            })
        }) {
            std::mem::swap(&mut width, &mut height);
        }
    }
    let fps = track["avg_frame_rate"]
        .as_str()
        .and_then(|r| {
            let (n, d) = r.split_once('/')?;
            Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?)
        })
        .filter(|f| f.is_finite() && *f > 0. && !still)
        .unwrap_or_default();
    let kind = if gif {
        "gif"
    } else if still {
        "image"
    } else if video.is_some() {
        "video"
    } else {
        "audio"
    };
    Ok((
        json!({"kind":kind,"duration_ms":duration,"width":width,"height":height,
        "fps":fps,"pix_fmt":track["pix_fmt"],"has_audio":audio.is_some() && !still}),
        (offset * 1_000_000.).round() as Ms,
    ))
}

/// One child per active track. A seek drops its reader, which closes and
/// reaps the old process even if it was blocked writing the next frame.
pub(super) struct Reader {
    child: Child,
    log: File,
    filter_file: Option<tempfile::NamedTempFile>,
}

impl Reader {
    pub fn start(
        path: &Path,
        kind: Kind,
        seek_us: Ms,
        root: Option<&Path>,
        args: &[&str],
    ) -> Result<Self> {
        Self::start_with_progress(path, kind, seek_us, root, args, None, None)
    }

    pub(super) fn start_with_progress(
        path: &Path,
        kind: Kind,
        seek_us: Ms,
        root: Option<&Path>,
        args: &[&str],
        progress: Option<&Progress>,
        song: Option<&crate::music::MusicSource>,
    ) -> Result<Self> {
        let mut cmd = files::background(&formats::ffmpeg()?);
        cmd.args([
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-filter_threads",
            "3",
            "-threads",
            "3",
        ]);
        if let Some(folder) = root {
            cmd.current_dir(folder);
        }
        // Default untagged camera YUV to the project's Rec.709 matrix.
        // Stream metadata takes precedence over a decoder default. Still
        // images and their independent palettes keep their own defaults.
        if kind == Kind::Video {
            cmd.args(["-colorspace:v", "bt709"]);
        }
        let mut file = match song {
            Some(source) => source.open(path)?,
            None => open_source(path)?,
        };
        let offset = if matches!(kind, Kind::Video | Kind::Audio) {
            source_offset(path, &mut file, progress)?
        } else {
            0
        };
        let seek_us = seek_us + offset;
        if seek_us > 0 {
            cmd.arg("-ss").arg(format!("{seek_us}us"));
        }
        input(&mut cmd, file);
        // A long subject track can exceed the Windows command-line limit.
        // Give FFmpeg just a generated relative name in the scene directory.
        let mut filter_file = None;
        if let Some(folder) = root
            && let Some(i) = args
                .windows(2)
                .position(|a| a[0] == "-vf" && a[1].len() > 16_000)
        {
            let mut file = tempfile::NamedTempFile::new_in(folder)?;
            file.write_all(args[i + 1].as_bytes())?;
            cmd.args(&args[..i])
                .arg("-/filter:v")
                .arg(file.path().file_name().unwrap())
                .args(&args[i + 2..]);
            filter_file = Some(file);
        } else {
            cmd.args(args);
        }
        cmd.args(["-threads", "1", "pipe:1"]);
        let mut reader = Self::spawn(&mut cmd)?;
        reader.filter_file = filter_file;
        Ok(reader)
    }

    fn spawn(cmd: &mut Command) -> Result<Self> {
        let log = tempfile::tempfile()?;
        let child = cmd
            .stdout(Stdio::piped())
            .stderr(log.try_clone()?)
            .spawn()?;
        Ok(Self {
            child,
            log,
            filter_file: None,
        })
    }

    pub fn read(&mut self, buffer: &mut [u8]) -> Result<usize> {
        let n = self.child.stdout.as_mut().unwrap().read(buffer)?;
        if n == 0 {
            let status = self.child.wait()?;
            self.check_exit(status)?;
        }
        Ok(n)
    }

    // Keep checking cancellation while the analysis thread is blocked in
    // a pipe read. Stopping the helper closes the writer and wakes the reader.
    pub(super) fn consume<T>(
        mut self,
        progress: &Progress,
        consume: impl FnOnce(std::process::ChildStdout) -> Result<T>,
    ) -> Result<T> {
        let stream = self.child.stdout.take().context("Missing decoder output")?;
        let failed = AtomicBool::new(false);
        let (value, exit) = thread::scope(|scope| {
            let wait = scope.spawn(|| {
                formats::supervise(&mut self.child, || {
                    failed.load(Ordering::Relaxed) || progress.cancelled.load(Ordering::Relaxed)
                })
            });
            let value = consume(stream);
            failed.store(value.is_err(), Ordering::Relaxed);
            (value, wait.join().unwrap())
        });
        progress.check()?;
        let (status, interrupted) = exit?;
        if !interrupted {
            self.check_exit(status)?;
        }
        value
    }

    fn check_exit(&mut self, status: std::process::ExitStatus) -> Result<()> {
        if !status.success() {
            self.log.rewind()?;
            let mut bytes = vec![];
            (&mut self.log).take(1500).read_to_end(&mut bytes)?;
            bail!(
                "{} {}",
                tr("Kunne ikke dekode mediet.", "Could not decode media."),
                String::from_utf8_lossy(&bytes)
            );
        }
        Ok(())
    }

    pub fn fill(&mut self, mut buffer: &mut [u8]) -> Result<()> {
        while !buffer.is_empty() {
            let n = self.read(buffer)?;
            ensure!(n != 0, "Unexpected end of media");
            buffer = &mut buffer[n..];
        }
        Ok(())
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub(crate) struct Sampler {
    source: Media,
    width: u32,
}

// Stream one range through one decoder. Starting a new FFmpeg for each
// thumbnail would make a short handheld shot take hundreds of processes.
pub(crate) fn tracking_frames(
    m: &Media,
    start: Ms,
    step: Ms,
    count: Ms,
    size: u32,
    progress: &Progress,
    mut consume: impl FnMut(image::RgbImage) -> Result<()>,
) -> Result<()> {
    progress.check()?;
    let longest = m.width.max(m.height).max(1);
    let scale = |n: u32| ((n * size + longest / 2) / longest).max(1);
    let (w, h) = (scale(m.width), scale(m.height));
    let (seek, filter) = video::timing(m, start * 1000, 1., 1000, step);
    let filter = format!("{filter},scale={w}:{h}:flags=bilinear+accurate_rnd+full_chroma_int");
    Reader::start_with_progress(
        &m.path,
        m.kind,
        seek,
        None,
        &[
            "-map",
            "0:V:0",
            "-frames:v",
            &count.to_string(),
            "-vf",
            &filter,
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
        Some(progress),
        None,
    )?
    .consume(progress, |mut pipe| {
        for _ in 0..count {
            progress.check()?;
            let mut image = image::RgbImage::new(w, h);
            pipe.read_exact(image.as_mut())?;
            consume(image)?;
        }
        Ok(())
    })
}

impl Sampler {
    pub fn open(m: &Media) -> Result<Self> {
        Self::inspect(m, 224)
    }

    pub fn inspect(m: &Media, width: u32) -> Result<Self> {
        ensure!(
            m.kind == Kind::Video && (16..=1920).contains(&width),
            "Invalid sample settings"
        );
        Ok(Self {
            source: m.clone(),
            width,
        })
    }

    pub fn tags(&mut self, _: &str) -> Result<Vec<String>> {
        // The scanner reports unavailable classification and still computes
        // motion, sharpness, luminance and candidate rankings locally.
        bail!("Apple Vision classification is unavailable on Windows")
    }

    pub fn frame(&mut self, at: Ms) -> Result<String> {
        thumbnail(&self.source, at, self.width)
    }
}

pub fn thumbnail(m: &Media, at: Ms, width: u32) -> Result<String> {
    ensure!(
        matches!(m.kind, Kind::Video | Kind::Image | Kind::Gif),
        "Select a video, image or GIF"
    );
    ensure!((16..=1920).contains(&width), "Invalid image size");
    ensure!(
        (0..m.duration_ms).contains(&at) || (at == 0 && m.kind == Kind::Image),
        "Invalid timestamp"
    );
    let (w, h) = (m.width.max(1), m.height.max(1));
    let scaled = |size: u32| ((size * width + w.max(h) / 2) / w.max(h)).max(1);
    let (w, h) = (scaled(w), scaled(h));
    let mut pixels = vec![0; (w * h * 3) as usize];
    let (start, filter) = video::timing(m, at * 1000, 1., 25, 1);
    let mut decoder = Reader::start(
        &m.path,
        m.kind,
        start,
        None,
        &[
            "-map",
            "0:V:0",
            "-frames:v",
            "1",
            "-vf",
            &format!("{filter},scale={w}:{h}:flags=bilinear+accurate_rnd+full_chroma_int"),
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    )?;
    decoder.fill(&mut pixels)?;
    jpeg(&pixels, w, h)
}

pub(in crate::media) fn audio_profile(m: &Media, rhythm: bool) -> Result<Vec<f32>> {
    ensure!(m.has_audio && m.duration_ms > 0, "No audio");
    let duration = if rhythm {
        m.duration_ms.min(90_000)
    } else {
        m.duration_ms
    };
    let count = if rhythm { (duration + 9) / 10 } else { 256 };
    let mut reader = Reader::start(
        &m.path,
        Kind::Audio,
        0,
        None,
        &[
            "-map",
            "0:a:0",
            "-af",
            "aresample=16000:async=1:first_pts=0",
            "-t",
            &format!("{duration}ms"),
            "-ar",
            "16000",
            "-ac",
            "1",
            "-f",
            "s16le",
        ],
    )?;
    let mut peaks = vec![0f32; count as usize];
    let mut buffer = [0; 32768];
    let mut carry = 0;
    let mut frame = 0i64;
    loop {
        let n = reader.read(&mut buffer[carry..])?;
        if n == 0 {
            break;
        }
        let size = n + carry;
        for bytes in buffer[..size].chunks_exact(2) {
            let i = if rhythm {
                frame / 160
            } else {
                frame * 256 / (duration * 16)
            };
            if let Some(peak) = peaks.get_mut(i as usize) {
                let value = i16::from_le_bytes([bytes[0], bytes[1]]);
                *peak = peak.max(f32::from(value.unsigned_abs()) / 32768.);
            }
            frame += 1;
        }
        carry = size % 2;
        buffer[0] = buffer[size - 1];
    }
    Ok(peaks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_unblocks_an_idle_analysis_pipe() -> Result<()> {
        use std::{io::pipe, sync::mpsc, time::Duration};
        let (input, writer) = pipe()?;
        let mut cmd = files::background(&files::system_exe("cmd.exe")?);
        cmd.args(["/d", "/c", "set /p waiting="]).stdin(input);
        let reader = Reader::spawn(&mut cmd)?;
        let progress = Progress::default();
        // Release stdin after a timeout even if cancellation regresses.
        let (done, timeout) = mpsc::channel();
        let guard = thread::spawn(move || {
            let stopped = timeout.recv_timeout(Duration::from_secs(5)).is_ok();
            drop(writer);
            stopped
        });
        let result = reader.consume(&progress, |mut stream| {
            progress.cancelled.store(true, Ordering::Relaxed);
            stream.read_exact(&mut [0])?;
            Ok(())
        });
        let _ = done.send(());
        assert!(guard.join().unwrap());
        assert_eq!(
            result.unwrap_err().to_string(),
            progress.check().unwrap_err().to_string()
        );
        Ok(())
    }

    #[test]
    fn camera_clock_starts_on_the_first_picture() -> Result<()> {
        let mut data = json!({"format":{"duration":"1.8","start_time":"6.5"},
            "streams":[{"codec_type":"audio","start_time":"6.5"},
                       {"codec_type":"video","start_time":"7.5","width":192,"height":108}]});
        let (video, offset) = parse_probe(&data, false)?;
        assert_eq!(offset, 1_000_000);
        assert_eq!(video["duration_ms"], 800);
        data["streams"][1]["start_time"] = json!("6.5");
        data["streams"][0]["start_time"] = json!("7.5");
        let (video, offset) = parse_probe(&data, false)?;
        assert_eq!(offset, 0);
        assert_eq!(video["duration_ms"], 1800);
        Ok(())
    }

    #[test]
    fn probe_ignores_album_art_and_preserves_rotation_and_track_duration() -> Result<()> {
        let mut data = json!({"streams":[{"codec_type":"video","disposition":{"attached_pic":1}},
            {"codec_type":"audio","duration":"10.23"}]});
        assert_eq!(parse_probe(&data, false)?.0["kind"], "audio");
        data["streams"][0] = json!({"codec_type":"video","width":1920,"height":1080,"avg_frame_rate":"30000/1001",
            "duration":"10.01","side_data_list":[{"rotation":-90}]});
        let (probe, offset) = parse_probe(&data, false)?;
        assert_eq!(offset, 0);
        assert_eq!(probe["duration_ms"], 10010);
        assert_eq!(probe["width"], 1080);
        assert_eq!(probe["height"], 1920);
        assert_eq!(probe["has_audio"], true);
        assert!((probe["fps"].as_f64().unwrap() - 29.97).abs() < 0.001);
        Ok(())
    }
}
