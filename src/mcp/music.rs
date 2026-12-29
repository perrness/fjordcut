//! One read-only music analysis per MCP session. Keep the dense beat list
//! local and bind timeline timing to the project revision that supplied it.
mod analysis;

use super::{Result, Server, Value, json};
use crate::{
    formats::source_key,
    media::{self, Progress},
    model::{Id, Media, Ms, Sound},
};
use analysis::Analysis;
use anyhow::{Context, bail, ensure};
use schemars::JsonSchema;
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    project: Option<PathBuf>,
    revision: Option<u64>,
    /// Timeline sound ID. Uses its exact source trim and timeline position.
    sound_id: Option<Id>,
    /// Up to 64 timeline sound IDs in playback order, without overlaps.
    sound_ids: Option<Vec<Id>>,
    /// Zero-based song to page in a multi-song analysis, default 0.
    track_index: Option<usize>,
    /// Library media ID. Assumes the whole recording starts at zero.
    media: Option<Id>,
    /// Standalone relative path for inspection without a project.
    path: Option<PathBuf>,
    /// Supply alone with paging or wait options to reuse the latest analysis.
    analysis_id: Option<u64>,
    /// Page offset in whole seconds from the start of the analyzed range.
    offset: Option<usize>,
    /// Page length in seconds, 1–120, default 60.
    limit: Option<usize>,
    /// Wait up to 20000 ms, default 2000.
    wait_ms: Option<u32>,
    cancel: Option<bool>,
}

struct Binding {
    project: PathBuf,
    revision: u64,
    inode: u64,
    media: Media,
}

struct Source {
    binding: Option<Binding>,
    path: PathBuf,
    key: u64,
    sound: Option<Sound>,
}

impl Source {
    fn open(server: &Server, args: &Args) -> Result<Vec<Self>> {
        if let Some(path) = &args.path {
            ensure!(
                args.project.is_none()
                    && args.revision.is_none()
                    && args.media.is_none()
                    && args.sound_id.is_none()
                    && args.sound_ids.is_none(),
                "Supply a standalone path without a project or IDs"
            );
            let path = server.path(path, false)?;
            return Ok(vec![Self {
                key: source_key(&path)?,
                path,
                binding: None,
                sound: None,
            }]);
        }
        let project = args
            .project
            .as_deref()
            .context("Choose a project or standalone path")?;
        let snap = server.read(project)?;
        ensure!(
            args.revision.is_none_or(|r| r == snap.revision),
            "Project changed. Call get_project."
        );
        let project = server.path(project, false)?;
        let source = |id: Id, sound: Option<Sound>| -> Result<Self> {
            let media = snap.project.media(id)?;
            ensure!(media.has_audio, "No audio in this file");
            let binding = Binding {
                project: project.clone(),
                revision: snap.revision,
                inode: snap.inode,
                media: media.clone(),
            };
            Ok(Self {
                binding: Some(binding),
                path: media.path.clone(),
                key: source_key(&media.path)?,
                sound,
            })
        };
        let ids = match (&args.media, &args.sound_id, &args.sound_ids) {
            (Some(id), None, None) => return Ok(vec![source(*id, None)?]),
            (None, Some(id), None) => std::slice::from_ref(id),
            (None, None, Some(ids)) if (1..=64).contains(&ids.len()) => ids.as_slice(),
            _ => bail!("Choose media, sound_id or 1–64 sound_ids"),
        };
        let mut end = 0;
        ids.iter()
            .map(|id| {
                let sound = snap
                    .project
                    .sounds
                    .iter()
                    .find(|s| s.id == *id)
                    .context("Unknown sound_id")?;
                ensure!(
                    sound.at_ms >= end,
                    "Use non-overlapping sound_ids in timeline order"
                );
                end = sound.at_ms + sound.duration();
                source(sound.media, Some(sound.clone()))
            })
            .collect()
    }

    // Probing can require a full conversion. Do it on the cancellable
    // worker, including when the project already has import metadata.
    fn analyze(&self, progress: &Progress) -> Result<Analysis> {
        progress.check()?;
        self.check()?;
        let media = media::probe_with_progress(&self.path, Some(progress))?;
        progress.check()?;
        // A verified Mac recording can keep a slightly longer endpoint
        // after relinking. Analyze the same padded range as playback.
        #[cfg(windows)]
        let media = match &self.binding {
            Some(b) if crate::relink::compatible_recording(&b.media, &media) => Media {
                duration_ms: b.media.duration_ms,
                ..media
            },
            _ => media,
        };
        let mut media = media;
        if let Some(b) = &self.binding {
            let original = &b.media;
            ensure!(
                original.kind == media.kind
                    && original.duration_ms == media.duration_ms
                    && (original.sample.is_none() || original.sample == media.sample),
                "Music file changed since import. Restore the original or import the replacement under a new name."
            );
            media.freetouse.clone_from(&original.freetouse);
        }
        ensure!(media.has_audio, "No audio in this file");
        let (range, at) = self
            .sound
            .as_ref()
            .map_or((0..media.duration_ms, 0), |s| (s.in_ms..s.out_ms, s.at_ms));
        Analysis::run(&media, range, at, progress)
    }

    fn check(&self) -> Result<()> {
        ensure!(
            source_key(&self.path)? == self.key
                && crate::files::canonical(&self.path)? == self.path,
            "Music file changed. Run analyze_music again."
        );
        if let Some(b) = &self.binding {
            ensure!(
                crate::files::identity_at(&b.project)? == b.inode,
                "Project changed. Run analyze_music again."
            );
        }
        Ok(())
    }
}

/// Each song keeps its own beat and energy reference. Never extend a tempo
/// across a gap, and favor the actual join between adjacent songs.
pub(super) struct Timing(Vec<Analysis>);

impl Timing {
    pub fn snap(&self, boundary: Ms, preferred: Ms, low: Ms, high: Ms) -> Option<Ms> {
        let track = self.0.iter().find(|data| data.span.contains(&boundary))?;
        let join = self
            .0
            .windows(2)
            .filter(|pair| pair[0].span.end == pair[1].span.start)
            .map(|pair| pair[1].span.start)
            .filter(|&at| {
                (low..=high).contains(&at)
                    && (at.abs_diff(preferred) <= 650 || at.abs_diff(boundary) <= 650)
                    && (at == track.span.start || at == track.span.end)
            })
            .min_by_key(|at| at.abs_diff(boundary));
        join.or_else(|| track.snap(boundary, preferred, low, high))
    }
}

enum State {
    Running(Receiver<Result<Timing>>),
    Complete(Arc<Timing>),
    Failed(String),
    Cancelled,
}

#[cfg(test)]
#[test]
fn a_song_change_survives_varied_pacing_but_never_bridges_a_gap() {
    let song = |span, beats| Analysis {
        span,
        beats,
        cuts: vec![],
        events: vec![],
        highlights: vec![],
        energy: vec![],
        bpm: None,
    };
    let timing = Timing(vec![
        song(0..12000, vec![11800]),
        song(12000..24000, vec![13000, 23400]),
        song(25000..35000, vec![25100]),
    ]);
    assert_eq!(timing.snap(12000, 13000, 10500, 13500), Some(12000));
    assert_eq!(timing.snap(12000, 13000, 12200, 13500), Some(13000));
    assert_eq!(timing.snap(24600, 25100, 23000, 26000), None);
}

pub(super) struct Session {
    id: u64,
    sources: Arc<Vec<Source>>,
    index: Arc<AtomicUsize>,
    progress: Arc<Progress>,
    state: State,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.progress.cancelled.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Session {
    fn start(id: u64, sources: Vec<Source>) -> Result<Self> {
        let progress = Arc::new(Progress::default());
        let work = progress.clone();
        let (tx, rx) = mpsc::channel();
        let sources = Arc::new(sources);
        let input = sources.clone();
        let index = Arc::new(AtomicUsize::new(0));
        let current = index.clone();
        let worker = thread::Builder::new().name("music".into()).spawn(move || {
            let results = input
                .iter()
                .enumerate()
                .map(|(i, source)| {
                    work.permille.store(0, Ordering::Relaxed);
                    current.store(i, Ordering::Relaxed);
                    source.analyze(&work)
                })
                .collect::<Result<Vec<_>>>();
            let _ = tx.send(results.map(Timing));
        })?;
        Ok(Self {
            id,
            sources,
            index,
            progress,
            state: State::Running(rx),
            worker: Some(worker),
        })
    }

    fn poll(&mut self, wait: u32, cancel: bool) {
        if let State::Running(rx) = &self.state {
            if cancel {
                self.progress.cancelled.store(true, Ordering::Relaxed);
            }
            self.state = match rx.recv_timeout(Duration::from_millis(wait.into())) {
                Err(RecvTimeoutError::Timeout) => return,
                _ if self.progress.cancelled.load(Ordering::Relaxed) => State::Cancelled,
                Ok(Ok(data)) => State::Complete(Arc::new(data)),
                Ok(Err(e)) => State::Failed(format!("{e:#}")),
                Err(_) => State::Failed("Music analysis stopped".into()),
            };
        }
    }

    fn check(&self) -> Result<()> {
        self.sources.iter().try_for_each(Source::check)
    }

    fn page(&self, track: usize, offset: usize, limit: usize) -> Result<Value> {
        let src = self.sources.get(track).context("Unknown track_index")?;
        let mut info = json!({"analysis_id":self.id});
        if let Some(binding) = &src.binding {
            info["revision"] = json!(binding.revision);
            info["media"] = json!(binding.media.id);
        }
        match &self.state {
            State::Running(_) => {
                info["status"] = json!("analyzing");
                let done = self.index.load(Ordering::Relaxed) * 1000
                    + self.progress.permille.load(Ordering::Relaxed) as usize;
                info["percent"] = json!(done / (10 * self.sources.len()));
            }
            State::Cancelled => info["status"] = json!("cancelled"),
            State::Failed(error) => bail!("{error}"),
            State::Complete(timing) => {
                self.check()?;
                if timing.0.len() > 1 {
                    info["track_index"] = json!(track);
                    info["tracks"] = json!(
                        timing
                            .0
                            .iter()
                            .zip(self.sources.iter())
                            .map(|(data, source)| {
                                json!({"sound_id":source.sound.as_ref().map(|s|s.id),
                            "at_ms":data.span.start, "end_ms":data.span.end,
                            "beat_count":data.beats.len(), "bpm":data.bpm})
                            })
                            .collect::<Vec<_>>()
                    );
                }
                let data = &timing.0[track];
                ensure!(offset < data.energy.len(), "Offset outside analyzed range");
                let end = (offset + limit).min(data.energy.len());
                let duration = data.span.end - data.span.start;
                let input = src.sound.as_ref().map_or(0, |s| s.in_ms);
                let from = data.span.start + offset as Ms * 1000;
                let to = data.span.start + duration.min(end as Ms * 1000);
                let page = |times: &[Ms]| {
                    let a = times.partition_point(|&t| t < from);
                    let b = times.partition_point(|&t| t < to);
                    json!(&times[a..b])
                };
                info["status"] = json!("complete");
                info["timebase"] = json!(if src.sound.is_some() {
                    "timeline"
                } else {
                    "source"
                });
                info["sound_id"] = json!(src.sound.as_ref().map(|s| s.id));
                info["at_ms"] = json!(data.span.start);
                info["in_ms"] = json!(input);
                info["out_ms"] = json!(input + duration);
                info["duration_ms"] = json!(duration);
                info["bpm"] = json!(data.bpm);
                info["beat_count"] = json!(data.beats.len());
                info["highlights"] = json!(data.highlights);
                info["from_ms"] = json!(from);
                info["to_ms"] = json!(to);
                info["energy_step_ms"] = json!(1000);
                info["energy"] = json!(&data.energy[offset..end]);
                info["beats_ms"] = page(&data.beats);
                info["cut_points_ms"] = page(&data.cuts);
                info["events"] = json!(
                    data.events
                        .iter()
                        .filter(|e| (from..to).contains(&e.at_ms))
                        .collect::<Vec<_>>()
                );
                info["next_offset"] = json!((end < data.energy.len()).then_some(end));
            }
        }
        Ok(info)
    }
}

impl Server {
    pub(super) fn analyze_music(&mut self, args: Args) -> Result<Value> {
        let wait = args.wait_ms.unwrap_or(2000);
        let limit = args.limit.unwrap_or(60);
        let offset = args.offset.unwrap_or(0);
        let track = args.track_index.unwrap_or(0);
        let cancel = args.cancel.unwrap_or(false);
        ensure!(
            wait <= 20000 && (1..=120).contains(&limit),
            "Use wait_ms 0–20000 and limit 1–120"
        );
        if let Some(id) = args.analysis_id {
            ensure!(
                args.project.is_none()
                    && args.revision.is_none()
                    && args.media.is_none()
                    && args.path.is_none()
                    && args.sound_id.is_none()
                    && args.sound_ids.is_none(),
                "Do not combine analysis_id with a new source"
            );
            ensure!(
                self.music.as_ref().is_some_and(|m| m.id == id),
                "Unknown or superseded music analysis"
            );
        } else {
            ensure!(!cancel, "Supply analysis_id to cancel");
            if let Some(previous) = &mut self.music {
                previous.poll(0, false);
                ensure!(
                    !matches!(previous.state, State::Running(_)),
                    "Wait for or cancel the current music analysis"
                );
            }
            let sources = Source::open(self, &args)?;
            let source = sources.get(track).context("Unknown track_index")?;
            if let Some(binding) = &source.binding {
                let length = source
                    .sound
                    .as_ref()
                    .map_or(binding.media.duration_ms, Sound::duration);
                ensure!(
                    offset < (length as usize).div_ceil(1000),
                    "Offset outside analyzed range"
                );
            }
            self.music = Some(Session::start(self.next_job, sources)?);
            self.next_job += 1;
        }
        let session = self.music.as_mut().unwrap();
        session.poll(wait, cancel);
        session.page(track, offset, limit)
    }

    pub(super) fn music_timing(
        &self,
        id: u64,
        project: &Path,
        revision: u64,
    ) -> Result<Arc<Timing>> {
        let session = self
            .music
            .as_ref()
            .filter(|m| m.id == id)
            .context("Unknown or superseded music analysis")?;
        let binding = session.sources[0]
            .binding
            .as_ref()
            .context("Run analyze_music with project and sound_id, sound_ids or media first")?;
        ensure!(
            binding.project == project && binding.revision == revision,
            "Music analysis requires the original project and revision"
        );
        session.check()?;
        let State::Complete(data) = &session.state else {
            bail!("Wait for analyze_music to complete");
        };
        Ok(data.clone())
    }
}
