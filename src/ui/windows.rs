//! Windows viewer. The event loop only uploads the newest completed frame.
//! Seeking replaces the request, including its playback clock and audio queue.
use super::egui::{self, ColorImage, Rect, TextureHandle, TextureOptions};
use crate::{
    media::{
        self, Scene,
        windows::{Mixer, Pictures},
    },
    model::{Ms, step_frame},
};
use anyhow::{Context, Result};
use cpal::{
    FromSample, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

type Sample = (Ms, image::RgbImage);
static SCOPE: Mutex<Option<Sample>> = Mutex::new(None);

pub(super) fn sample() -> Option<Sample> {
    SCOPE.lock().unwrap().take()
}

pub fn panel(mode: &str, base: Option<&Path>, name: &str) -> Result<Vec<PathBuf>> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(dir) = base.filter(|p| p.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    let files = match mode {
        "folder" => dialog.pick_folder().into_iter().collect(),
        "import" => dialog
            .add_filter("Media", media::SUPPORTED)
            .pick_files()
            .unwrap_or_default(),
        "relink" => dialog
            .add_filter("Media", media::SUPPORTED)
            .pick_file()
            .into_iter()
            .collect(),
        "lut" => dialog
            .add_filter("LUT", &["cube"])
            .pick_file()
            .into_iter()
            .collect(),
        "save" | "export" => {
            let ext = media::extension(Path::new(name));
            dialog
                .set_file_name(name)
                .add_filter(ext.to_uppercase(), &[&ext])
                .save_file()
                .into_iter()
                .map(|mut file| {
                    if file.extension().is_none() {
                        file.set_extension(&ext);
                    }
                    file
                })
                .collect()
        }
        _ => dialog
            .add_filter("Fjordcut", &["fjord"])
            .pick_file()
            .into_iter()
            .collect(),
    };
    Ok(files)
}

pub fn reveal(path: &Path) {
    if !path.is_absolute() {
        return;
    }
    if let Ok(explorer) = crate::files::system_root().map(|dir| dir.join("explorer.exe")) {
        let _ = std::process::Command::new(explorer)
            .arg("/select,")
            .arg(path)
            .spawn();
    }
}

#[derive(Default)]
struct Display {
    start: Option<Instant>,
    picture: Option<(Ms, ColorImage, Option<image::RgbImage>)>,
    error: Option<String>,
}

struct Request {
    scene: Scene,
    scopes: bool,
    start: Ms,
    end: Ms,
    rate: i8,
    active: Arc<AtomicBool>,
    display: Arc<Mutex<Display>>,
}

impl Request {
    fn run(&self, ctx: &egui::Context) -> Result<()> {
        if !self.active.load(Ordering::Acquire) {
            return Ok(());
        }
        let scene = &self.scene;
        let mut index = scene.index(self.start);
        let mut video = Pictures::new(scene, index, false);
        let mut sound = None;
        let mut origin = None;
        let mut last_display = None;
        while index < scene.count() && self.active.load(Ordering::Acquire) {
            let still = (self.rate == 0).then_some(self.start);
            let at = still.unwrap_or_else(|| scene.time(index));
            if origin.is_some() && at >= self.end {
                break;
            }
            let (pixels, measurement) = video.display(still, self.scopes)?;
            if !self.active.load(Ordering::Acquire) {
                break;
            }
            if origin.is_none() && self.rate > 0 {
                if scene.has_audio() {
                    // A missing or unavailable sound device must still allow
                    // the editor to play and inspect video.
                    sound = output(
                        Mixer::new(scene, self.start),
                        self.end - self.start,
                        self.rate,
                        self.active.clone(),
                        self.display.clone(),
                    )?;
                }
                if !self.active.load(Ordering::Acquire) {
                    break;
                }
                let clock = Instant::now();
                origin = Some(clock);
                self.display.lock().unwrap().start = Some(clock);
            }
            let mut next_index = index + 1;
            if let Some(clock) = origin {
                let delay = (at - self.start).max(0) as u64 * 1000 / self.rate as u64;
                let deadline = clock + Duration::from_micros(delay);
                while self.active.load(Ordering::Acquire) && Instant::now() < deadline {
                    thread::sleep(
                        deadline
                            .saturating_duration_since(Instant::now())
                            .min(Duration::from_millis(5)),
                    );
                }
                let now = self.start + clock.elapsed().as_millis() as Ms * Ms::from(self.rate);
                if now >= self.end {
                    break;
                }
                // Fast shuttle and slow sources can outrun the decoder.
                // Skip intermediate work when more than half a second behind.
                if now - at > 500 {
                    next_index = scene.index(now).max(index + 1);
                } else if now >= scene.time(index + 1)
                    && index + 1 < scene.count()
                    && last_display
                        .is_some_and(|t: Instant| t.elapsed() < Duration::from_millis(100))
                {
                    index += 1;
                    continue;
                }
            }
            let image = ColorImage::from_rgb(scene.size(), pixels);
            last_display = Some(Instant::now());
            self.display.lock().unwrap().picture = Some((at, image, measurement));
            ctx.request_repaint();
            if self.rate == 0 {
                break;
            }
            if next_index > index + 1 {
                video = Pictures::new(scene, next_index, false);
            }
            index = next_index;
        }
        if let Some(clock) = origin {
            let duration =
                Duration::from_millis(((self.end - self.start) / Ms::from(self.rate)) as u64);
            while self.active.load(Ordering::Acquire) && clock.elapsed() < duration {
                thread::sleep(Duration::from_millis(4));
            }
        }
        drop(sound);
        Ok(())
    }
}

pub struct Player {
    pub(super) scopes: bool,
    requests: mpsc::Sender<Request>,
    active: Arc<AtomicBool>,
    display: Arc<Mutex<Display>>,
    scene: Option<Scene>,
    texture: Option<TextureHandle>,
    pending_seek: Option<Ms>,
    #[cfg(feature = "ui-test")]
    pub(super) presented: Option<Ms>,
    start: Ms,
    rate: i8,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}

impl Player {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self> {
        let ctx = cc.egui_ctx.clone();
        let (requests, receive) = mpsc::channel::<Request>();
        thread::Builder::new()
            .name("viewer".into())
            .spawn(move || {
                while let Ok(mut request) = receive.recv() {
                    while let Ok(next) = receive.try_recv() {
                        request = next;
                    }
                    if let Err(error) = request.run(&ctx) {
                        request.display.lock().unwrap().error = Some(format!("{error:#}"));
                        ctx.request_repaint();
                    }
                    request.active.store(false, Ordering::Release);
                }
            })?;
        Ok(Self {
            scopes: false,
            requests,
            active: Default::default(),
            display: Default::default(),
            scene: None,
            texture: None,
            pending_seek: None,
            #[cfg(feature = "ui-test")]
            presented: None,
            start: 0,
            rate: 0,
        })
    }

    fn request(&mut self, at: Ms, rate: i8, until: Option<Ms>) {
        self.active.store(false, Ordering::Release);
        self.active = Arc::new(AtomicBool::new(true));
        self.display = Arc::default();
        self.pending_seek = None;
        self.start = at;
        self.rate = rate;
        if let Some(scene) = &self.scene {
            self.start = at.clamp(0, scene.duration() - 1);
            // Bound the audio queue too. Prefetching past the selection
            // could open a replaced song that the user never asked to play.
            let end = until
                .unwrap_or(scene.duration())
                .clamp(self.start + 1, scene.duration());
            let _ = self.requests.send(Request {
                scene: scene.clone(),
                scopes: self.scopes,
                start: self.start,
                end,
                rate,
                active: self.active.clone(),
                display: self.display.clone(),
            });
        }
    }

    pub fn draw(&mut self, ui: &egui::Ui, surface: Rect, scopes: bool) {
        let picture = self.display.lock().unwrap().picture.take();
        if let Some((at, image, measurement)) = picture {
            #[cfg(feature = "ui-test")]
            {
                self.presented = Some(at);
            }
            if scopes && let Some(rgb) = measurement {
                *SCOPE.lock().unwrap() = Some((at, rgb));
            }
            if let Some(texture) = &mut self.texture {
                texture.set(image, TextureOptions::LINEAR)
            } else {
                self.texture = Some(
                    ui.ctx()
                        .load_texture("viewer", image, TextureOptions::LINEAR),
                );
            }
        }
        if let Some(at) = self.pending_seek.take() {
            if self.active.load(Ordering::Acquire) {
                self.pending_seek = Some(at);
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            } else {
                self.request(at, 0, None);
            }
        }
        if let Some(texture) = &self.texture {
            ui.painter().image(
                texture.id(),
                surface,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                egui::Color32::WHITE,
            );
        }
    }

    #[cfg(feature = "ui-test")]
    pub fn has_scene(&self) -> bool {
        self.scene.is_some() || self.texture.is_some()
    }

    pub fn load(&mut self, scene: Option<&Scene>, at: Ms, play_until: Option<Ms>) {
        if scene.is_none() {
            self.texture = None;
        }
        *SCOPE.lock().unwrap() = None;
        self.scene = scene.cloned();
        self.request(at, i8::from(play_until.is_some()), play_until);
    }
    pub fn step_time(&self, fps: u32, duration: Ms, head: Ms, frames: i32) -> Ms {
        if let Some(scene) = self.scene.as_ref().filter(|s| s.duration() == duration) {
            scene.step_time(fps, head, frames)
        } else {
            step_frame(fps, duration, head, frames)
        }
    }
    pub fn seek(&mut self, at: Ms, exact: bool) {
        // Let the current scrub frame reach the screen while replacing
        // intervening mouse moves with the most recent position.
        if !exact && self.rate == 0 && self.active.load(Ordering::Acquire) {
            self.pending_seek = Some(at);
        } else {
            self.request(at, 0, None);
        }
    }
    pub fn play_until(&mut self, end: Ms) {
        self.request(
            self.pending_seek.unwrap_or_else(|| self.position()),
            1,
            Some(end),
        );
    }
    pub fn pause(&mut self) {
        self.rate(0);
    }
    pub fn rate(&mut self, speed: i8) {
        if speed != self.rate {
            self.request(
                self.pending_seek.unwrap_or_else(|| self.position()),
                speed,
                None,
            );
        }
    }
    pub fn rewind(&mut self, at: Ms) {
        // Let one in-flight frame land before coalescing reverse seeks.
        if self.display.lock().unwrap().picture.is_none() && !self.active.load(Ordering::Acquire) {
            self.seek(at, false);
        }
    }
    pub fn position(&self) -> Ms {
        self.display
            .lock()
            .unwrap()
            .start
            .map_or(self.start, |clock| {
                self.start + clock.elapsed().as_millis() as Ms * Ms::from(self.rate)
            })
    }
    pub fn error(&self) -> Option<String> {
        self.display.lock().unwrap().error.take()
    }
}

pub(super) fn play_song(
    m: &crate::model::Media,
    from: Ms,
    progress: &media::Progress,
) -> Result<()> {
    let active = Arc::new(AtomicBool::new(true));
    let display: Arc<Mutex<Display>> = Arc::default();
    let _stream = output(
        Mixer::song(m, from),
        m.duration_ms - from,
        1,
        active.clone(),
        display.clone(),
    )?
    .context(crate::language::tr(
        "Ingen lydutgang",
        "No audio output available",
    ))?;
    let start = Instant::now();
    while !progress.cancelled.load(Ordering::Relaxed) {
        if let Some(error) = display.lock().unwrap().error.take() {
            anyhow::bail!("{error}");
        }
        let at = from + start.elapsed().as_millis() as Ms;
        if at >= m.duration_ms {
            break;
        }
        progress
            .permille
            .store((1000 * at / m.duration_ms) as u32, Ordering::Relaxed);
        thread::sleep(Duration::from_millis(25));
    }
    active.store(false, Ordering::Release);
    Ok(())
}

/// WASAPI's callback consumes only ready PCM. Decoding never runs on the
/// device thread. The bounded queue also limits work ahead of a seek.
fn output(
    mut mixer: Mixer,
    mut left: Ms,
    speed: i8,
    active: Arc<AtomicBool>,
    display: Arc<Mutex<Display>>,
) -> Result<Option<cpal::Stream>> {
    let Some(device) = cpal::default_host().default_output_device() else {
        return Ok(None);
    };
    let Ok(config) = device.default_output_config() else {
        return Ok(None);
    };
    let (send, receive) = mpsc::sync_channel(5);
    let initial = left.min(120);
    let first = mixer.chunk(initial)?;
    left -= initial;
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => stream::<f32>(
            &device,
            config.into(),
            first,
            receive,
            speed,
            active.clone(),
        ),
        cpal::SampleFormat::I16 => stream::<i16>(
            &device,
            config.into(),
            first,
            receive,
            speed,
            active.clone(),
        ),
        cpal::SampleFormat::U16 => stream::<u16>(
            &device,
            config.into(),
            first,
            receive,
            speed,
            active.clone(),
        ),
        _ => return Ok(None),
    };
    let Ok(stream) = stream else { return Ok(None) };
    thread::Builder::new().name("audio".into()).spawn(move || {
        while left > 0 && active.load(Ordering::Acquire) {
            let length = left.min(100);
            let chunk = match mixer.chunk(length) {
                Ok(block) => block,
                Err(err) => {
                    display.lock().unwrap().error = Some(err.to_string());
                    break;
                }
            };
            if send.send(chunk).is_err() {
                break;
            }
            left -= length;
        }
    })?;
    stream.play().context("Could not start audio output")?;
    Ok(Some(stream))
}

struct PlaybackBuffer {
    block: Vec<f32>,
    queue: mpsc::Receiver<Vec<f32>>,
    step: f64,
    point: f64,
}

impl PlaybackBuffer {
    fn write<T: SizedSample + FromSample<f32>>(&mut self, channels: usize, out: &mut [T]) {
        out.fill(T::EQUILIBRIUM);
        let frames = out.len() / channels;
        for (n, frame) in out.chunks_exact_mut(channels).enumerate() {
            while self.point as usize >= self.block.len() / 2 {
                let Ok(next) = self.queue.try_recv() else {
                    // The device will output silence for the rest of this
                    // callback. Discard the same span of late audio when
                    // decoding resumes, even if it crosses several blocks.
                    self.point += (frames - n) as f64 * self.step;
                    return;
                };
                self.point -= (self.block.len() / 2) as f64;
                self.block = next;
            }
            let i = 2 * self.point as usize;
            let (l, r) = (
                self.block[i].clamp(-1., 1.),
                self.block[i + 1].clamp(-1., 1.),
            );
            if channels == 1 {
                frame[0] = T::from_sample((l + r) / 2.);
            } else {
                frame[0] = T::from_sample(l);
                frame[1] = T::from_sample(r);
            }
            self.point += self.step;
        }
    }
}

fn stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    block: Vec<f32>,
    queue: mpsc::Receiver<Vec<f32>>,
    rate: i8,
    active: Arc<AtomicBool>,
) -> Result<cpal::Stream> {
    let mut audio = PlaybackBuffer {
        block,
        queue,
        point: 0.,
        step: 48000. * f64::from(rate) / f64::from(config.sample_rate.0),
    };
    let channels = usize::from(config.channels);
    Ok(device.build_output_stream(
        &config,
        move |out: &mut [T], _| {
            if active.load(Ordering::Acquire) {
                audio.write(channels, out);
            } else {
                out.fill(T::EQUILIBRIUM);
            }
        },
        |_| {},
        None,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_skips_late_audio_after_an_underrun() {
        let (tx, queue) = mpsc::sync_channel(4);
        let mut audio = PlaybackBuffer {
            block: vec![0.25; 120 * 96],
            queue,
            point: 0.,
            step: 1.,
        };
        let mut start = vec![-1f32; 150 * 96];
        audio.write(2, &mut start);
        assert!(start[..120 * 96].iter().all(|&v| v == 0.25));
        assert!(start[120 * 96..].iter().all(|&v| v == 0.));
        let mut silence = vec![-1f32; 70 * 96];
        audio.write(2, &mut silence);
        assert!(silence.iter().all(|&v| v == 0.));
        tx.send(vec![0.5; 100 * 96]).unwrap();
        tx.send(vec![0.75; 100 * 96]).unwrap();
        let mut next = [0f32; 8];
        audio.write(2, &mut next);
        assert_eq!(next, [0.75; 8]);
    }
}
