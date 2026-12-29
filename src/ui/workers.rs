use crate::{
    color::{self, Look},
    media::{self, Scene},
    model::*,
    scopes::{self, View},
};
use anyhow::Result;
use eframe::egui::{self, ColorImage};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct LookKey {
    pub source: PathBuf,
    pub lut: Option<PathBuf>,
    pub mix: u32,
}

impl LookKey {
    // Previews are approximate, sampled from a small RGB thumbnail. The
    // full-resolution graded frame comes from the actual video compositor.
    fn previews(&self, src: &ColorImage) -> Vec<ColorImage> {
        let camera = self
            .lut
            .as_deref()
            .and_then(|path| color::cached_cube(path).ok());
        let step = (src.width().max(src.height()) / 128).max(1);
        let width = src.width().div_ceil(step);
        let height = src.height().div_ceil(step);
        let x0 = width as f32 * 0.5;
        let y0 = height as f32 * 0.5;
        let start = width.min(height) as f32 * 0.18;
        let span = x0.hypot(y0) - start;
        Look::ALL
            .into_iter()
            .map(|look| {
                let mut grade = look.grade();
                grade.lut_mix = f32::from_bits(self.mix);
                let transfer = grade.transfers();
                let mut pixels = Vec::with_capacity(width * height);
                for y in 0..height {
                    for x in 0..width {
                        let [r, g, b, _] = src[(x * step, y * step)].to_array();
                        let radius = (x as f32 + 0.5 - x0).hypot(y as f32 + 0.5 - y0);
                        let falloff = ((radius - start) / span).clamp(0., 1.);
                        let [r, g, b] =
                            grade.swatch([r, g, b], camera.as_deref(), falloff, &transfer);
                        pixels.push(egui::Color32::from_rgb(r, g, b));
                    }
                }
                ColorImage::new([width, height], pixels)
            })
            .collect()
    }
}

#[cfg(not(windows))]
unsafe extern "C" {
    fn fc_scopes_read(pixels: *mut u8, len: usize, ms: *mut i64) -> bool;
}
pub struct Measurement {
    pub mode: View,
    pub at: Ms,
    pub metrics: scopes::Metrics,
    pub chart: ColorImage,
    pub vector: ColorImage,
}

fn measure(view: View) -> Option<Measurement> {
    #[cfg(windows)]
    let (at, rgb) = super::platform::sample()?;
    #[cfg(not(windows))]
    let (at, rgb) = {
        let mut rgba = vec![0u8; 256 * 144 * 4];
        let mut at = 0;
        if !unsafe { fc_scopes_read(rgba.as_mut_ptr(), rgba.len(), &mut at) } {
            return None;
        }
        let rgb = image::RgbImage::from_fn(256, 144, |x, y| {
            let i = (y * 256 + x) as usize * 4;
            image::Rgb([rgba[i], rgba[i + 1], rgba[i + 2]])
        });
        (at, rgb)
    };
    let graphic = |mode| {
        let image = scopes::chart(&rgb, mode);
        ColorImage::from_rgb(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        )
    };
    Some(Measurement {
        mode: view,
        at,
        metrics: scopes::metrics(&rgb),
        chart: graphic(view),
        vector: graphic(View::Vector),
    })
}

pub enum Response {
    Update(Result<Option<super::updates::Update>>),
    Scopes(Box<Measurement>),
    Looks(LookKey, Vec<ColorImage>),
    Ready(u64, Result<Scene>),
    Frame(u64, Option<ColorImage>),
    Thumbnail(PathBuf, Ms, ColorImage),
    Skim(PathBuf, ColorImage),
    Waveform(PathBuf, Vec<f32>),
    Reading(String, usize, usize),
    Imported(Vec<Media>, Vec<String>),
    Example(Result<PathBuf>),
    Connections(Result<super::reconnect::Links>),
}

struct Request {
    revision: u64,
    project: Project,
    height: u32,
    bypass: bool,
}

pub(super) enum FrameSource {
    Timeline(Arc<Project>, Ms),
    Original(Box<crate::tracking::Target>),
}

type FrameRequest = (u64, FrameSource);

/// One frame in the decoder and at most one waiting in the editor. An
/// intermediate scrub position is obsolete as soon as the slider moves.
pub(super) struct FrameQueue {
    sender: mpsc::SyncSender<FrameRequest>,
    busy: bool,
    waiting: Option<FrameRequest>,
    id: u64,
}

impl FrameQueue {
    pub(super) fn new() -> (Self, Receiver<FrameRequest>) {
        let (sender, receiver) = mpsc::sync_channel(1);
        let queue = Self {
            sender,
            busy: false,
            waiting: None,
            id: 0,
        };
        (queue, receiver)
    }

    pub fn request(&mut self, project: Arc<Project>, time: Ms) -> u64 {
        self.queue(FrameSource::Timeline(project, time))
    }

    pub fn original(&mut self, target: &crate::tracking::Target) -> u64 {
        self.queue(FrameSource::Original(Box::new(target.clone())))
    }

    fn queue(&mut self, source: FrameSource) -> u64 {
        self.id += 1;
        self.waiting = Some((self.id, source));
        if !self.busy {
            self.ready();
        }
        self.id
    }

    pub fn ready(&mut self) {
        self.busy = self
            .waiting
            .take()
            .is_some_and(|frame| self.sender.send(frame).is_ok());
    }
}

pub struct Workers {
    pub output: Receiver<Response>,
    sender: Sender<Response>,
    prepare: Sender<Request>,
    pub(super) frames: FrameQueue,
    thumbs: Sender<(Media, Ms)>,
    skim: Sender<(Media, Ms)>,
    waves: Sender<Media>,
    styles: Sender<(LookKey, ColorImage)>,
    pub scopes: mpsc::SyncSender<View>,
    revision: Arc<AtomicU64>,
    ctx: egui::Context,
}

impl Workers {
    pub fn new(ctx: egui::Context) -> Self {
        let (sender, output) = mpsc::channel();
        let (prepare, requests) = mpsc::channel::<Request>();
        let (frames, requests_for_frames) = FrameQueue::new();
        let send = sender.clone();
        let repaint = ctx.clone();
        thread::spawn(move || {
            for (id, source) in requests_for_frames {
                let image = match source {
                    FrameSource::Timeline(p, time) => {
                        Scene::new(&p, 360, false).and_then(|s| s.frame(time))
                    }
                    FrameSource::Original(target) => target.frame(),
                }
                .and_then(|jpeg| media::decode(&jpeg))
                .map(|im| {
                    ColorImage::from_rgb([im.width() as usize, im.height() as usize], im.as_raw())
                })
                .ok();
                if send.send(Response::Frame(id, image)).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        let (thumbs, images) = mpsc::channel::<(Media, Ms)>();
        let (skim, skims) = mpsc::channel::<(Media, Ms)>();
        let (waves, audio) = mpsc::channel::<Media>();
        let (styles, requests_for_looks) = mpsc::channel::<(LookKey, ColorImage)>();
        let revision = Arc::new(AtomicU64::new(0));
        let current = revision.clone();
        let send = sender.clone();
        let repaint = ctx.clone();
        // Coalesce superseded slider and trim updates instead of queuing
        // expensive AVFoundation graphs behind a fast mouse drag.
        thread::spawn(move || {
            #[cfg(not(windows))]
            let mut previous: Option<(Request, Scene)> = None;
            while let Ok(mut req) = requests.recv() {
                while let Ok(latest) = requests.try_recv() {
                    req = latest;
                }
                let revision = req.revision;
                let scene = (|| {
                    #[cfg(not(windows))]
                    if let Some((prior, base)) = previous.as_ref()
                        && prior.height == req.height
                        && prior.bypass == req.bypass
                        && let Some(scene) =
                            base.restyle(&prior.project, &req.project, req.bypass)?
                    {
                        return Ok(scene);
                    }
                    // Preparing a scene opens sound sources even when paused.
                    // A refresh can also replace the scene during playback.
                    req.project.check_music(0..req.project.duration())?;
                    Scene::new(&req.project, req.height, req.bypass)
                })();
                #[cfg(not(windows))]
                {
                    previous = scene.as_ref().ok().map(|scene| (req, scene.retain()));
                }
                if revision == current.load(Ordering::Acquire) {
                    if send.send(Response::Ready(revision, scene)).is_err() {
                        break;
                    }
                    repaint.request_repaint();
                }
            }
        });
        // A dedicated skimmer stays responsive even while populating a
        // large library. Only the last hover position matters.
        for (images, skimming) in [(images, false), (skims, true)] {
            let send = sender.clone();
            let repaint = ctx.clone();
            thread::spawn(move || {
                while let Ok(mut request) = images.recv() {
                    if skimming {
                        while let Ok(newer) = images.try_recv() {
                            request = newer;
                        }
                    }
                    let (m, at) = request;
                    if let Ok(im) =
                        media::thumbnail(&m, at, 320).and_then(|jpeg| media::decode(&jpeg))
                    {
                        let image = ColorImage::from_rgb(
                            [im.width() as usize, im.height() as usize],
                            im.as_raw(),
                        );
                        let msg = if skimming {
                            Response::Skim(m.path, image)
                        } else {
                            Response::Thumbnail(m.path, at, image)
                        };
                        if send.send(msg).is_err() {
                            break;
                        }
                        repaint.request_repaint();
                    }
                }
            });
        }
        let send = sender.clone();
        let repaint = ctx.clone();
        thread::spawn(move || {
            while let Ok(m) = audio.recv() {
                if let Ok(bins) = media::waveform(&m) {
                    if send.send(Response::Waveform(m.path, bins)).is_err() {
                        break;
                    }
                    repaint.request_repaint();
                }
            }
        });
        let send = sender.clone();
        let repaint = ctx.clone();
        thread::spawn(move || {
            while let Ok(mut request) = requests_for_looks.recv() {
                while let Ok(latest) = requests_for_looks.try_recv() {
                    request = latest;
                }
                let (key, source) = request;
                let previews = key.previews(&source);
                if send.send(Response::Looks(key, previews)).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        let send = sender.clone();
        let repaint = ctx.clone();
        let (scopes, requested) = mpsc::sync_channel::<View>(1);
        thread::spawn(move || {
            while let Ok(view) = requested.recv() {
                if let Some(m) = measure(view) {
                    if send.send(Response::Scopes(Box::new(m))).is_err() {
                        break;
                    }
                    repaint.request_repaint();
                }
            }
        });
        Self {
            scopes,
            styles,
            output,
            sender,
            prepare,
            frames,
            thumbs,
            skim,
            waves,
            revision,
            ctx,
        }
    }

    pub fn find_links(&self, sources: Vec<Media>, id: Option<Id>, path: PathBuf) {
        let send = self.sender.clone();
        let repaint = self.ctx.clone();
        thread::spawn(move || {
            let result = super::reconnect::Links::find(&sources, id, path);
            let _ = send.send(Response::Connections(result));
            repaint.request_repaint();
        });
    }

    pub fn check_updates(&self) {
        let send = self.sender.clone();
        let repaint = self.ctx.clone();
        thread::spawn(move || {
            let _ = send.send(Response::Update(super::updates::check()));
            repaint.request_repaint();
        });
    }

    pub fn example(&self, parent: PathBuf) {
        let send = self.sender.clone();
        let repaint = self.ctx.clone();
        thread::spawn(move || {
            let _ = send.send(Response::Example(crate::example::create(&parent)));
            repaint.request_repaint();
        });
    }

    #[cfg(all(feature = "ui-test", not(windows)))]
    pub(super) fn finish_test_import(&self, item: Media) {
        self.sender
            .send(Response::Imported(vec![item], Vec::new()))
            .unwrap();
    }

    pub fn import(&self, paths: Vec<PathBuf>) {
        let send = self.sender.clone();
        let repaint = self.ctx.clone();
        thread::spawn(move || {
            let mut media = vec![];
            let mut errors = vec![];
            let total = paths.len();
            for (index, path) in paths.into_iter().enumerate() {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                if send
                    .send(Response::Reading(name, index + 1, total))
                    .is_err()
                {
                    return;
                }
                repaint.request_repaint();
                match media::probe(&path) {
                    Ok(m) => media.push(m),
                    Err(e) => errors.push(format!("{} – {e:#}", path.display())),
                }
            }
            let _ = send.send(Response::Imported(media, errors));
            repaint.request_repaint();
        });
    }

    pub fn refresh(&self, p: &Project, height: u32, bypass: bool) {
        let revision = self.revision.fetch_add(1, Ordering::AcqRel) + 1;
        if !p.clips.is_empty() {
            let _ = self.prepare.send(Request {
                revision,
                project: p.clone(),
                height,
                bypass,
            });
        }
    }
    pub fn current(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }
    pub fn thumbnail(&self, m: &Media, at: Ms) {
        let _ = self.thumbs.send((m.clone(), at));
    }
    pub fn skim(&self, m: &Media, at: Ms) {
        let _ = self.skim.send((m.clone(), at));
    }
    pub fn looks(&self, key: LookKey, source: &ColorImage) {
        let _ = self.styles.send((key, source.clone()));
    }
    pub fn waveform(&self, m: &Media) {
        let _ = self.waves.send(m.clone());
    }
}
