//! Non-destructive, local subject tracking shared by the editor and MCP.
//! A worker produces a draft. Only its caller may apply it to the still
//! current recording and project, in one undo step.
mod matcher;

use crate::{
    formats::source_key,
    language::tr,
    media::{self, Progress},
    model::{Clip, Id, MAX_TRACK_POINTS, Media, Ms, Project, TrackPoint},
    store::Snapshot,
};
use anyhow::{Context, Result, ensure};
use matcher::Matcher;
use std::{
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const STEP: Ms = 80;
const SIZE: u32 = 352;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Input {
    pub revision: u64,
    file_id: u64,
    key: u64,
}

#[derive(Clone)]
pub(crate) struct Target {
    pub input: Input,
    pub at_ms: Ms,
    pub source_ms: Ms,
    pub clip: Clip,
    start: Ms,
    media: Media,
}

impl Target {
    pub fn new(snap: &Snapshot, id: Id, at_ms: Option<Ms>) -> Result<Self> {
        let p = &snap.project;
        let (start, c) = p.positions().find(|(_, c)| c.id == id).context(tr(
            "Velg et klipp på hovedsporet",
            "Choose a main video clip",
        ))?;
        let at_ms = at_ms.unwrap_or(start);
        ensure!(
            (start..start + c.duration()).contains(&at_ms),
            tr(
                "Velg et tidspunkt i klippet",
                "Choose a time within this clip"
            )
        );
        let m = p.media(c.media)?;
        ensure!(
            m.width > 0 && m.height > 0,
            tr("Ukjent bildestørrelse", "Missing picture size")
        );
        Ok(Self {
            start,
            input: Input {
                revision: snap.revision,
                file_id: snap.file_id,
                key: source_key(&m.path)?,
            },
            at_ms,
            source_ms: p.source_sample(c, start, at_ms).min(m.duration_ms - 1),
            clip: c.clone(),
            media: m.clone(),
        })
    }

    pub fn frame(&self) -> Result<String> {
        let image = media::Sampler::inspect(&self.media, 800)?.frame(self.source_ms)?;
        self.check_source()?;
        Ok(image)
    }

    pub fn check_source(&self) -> Result<()> {
        ensure!(
            source_key(&self.media.path)? == self.input.key,
            tr(
                "Opptaket er endret. Spor motivet på nytt.",
                "Recording changed. Track the subject again."
            )
        );
        Ok(())
    }

    fn timeline_at(&self, source_ms: Ms) -> Ms {
        let elapsed = source_ms * 1000 - self.clip.source_range_us().start;
        let local = (elapsed as f64 / (1000. * self.clip.speed)).round() as Ms;
        self.start + local.clamp(0, self.clip.duration() - 1)
    }

    fn apply(&self, snap: &Snapshot, track: &Track) -> Result<Project> {
        ensure!(
            self.input.revision == snap.revision && self.input.file_id == snap.file_id,
            tr(
                "Prosjektet er endret. Spor motivet på nytt.",
                "Project changed. Track the subject again."
            )
        );
        self.check_source()?;
        let mut p = snap.project.clone();
        let clip = p
            .clips
            .iter_mut()
            .find(|c| c.id == self.clip.id)
            .context(tr("Ukjent klipp", "Unknown clip"))?;
        clip.fill = true;
        clip.pan_x = 0.;
        clip.pan_y = 0.;
        clip.tracking.clone_from(&track.points);
        p.validate()?;
        Ok(p)
    }
}

pub(crate) struct Track {
    pub points: Vec<TrackPoint>,
    pub samples: usize,
    pub missed: usize,
    pub first_miss_ms: Option<Ms>,
    pub first_missed_at_ms: Option<Ms>,
}

pub(crate) enum State {
    Running,
    Complete(Track),
    Cancelled,
    Failed(String),
}

pub(crate) struct Job {
    pub target: Target,
    progress: Arc<Progress>,
    state: State,
    receive: Receiver<Result<Track>>,
    worker: Option<JoinHandle<()>>,
}

impl Job {
    pub fn start(target: Target, subject: [f64; 2]) -> Result<Self> {
        ensure!(
            subject.iter().all(|x| (0.0..=1.).contains(x)),
            tr(
                "Velg et punkt i kildebildet",
                "Choose a point inside the source frame"
            )
        );
        let progress = Arc::new(Progress::default());
        let (send, receive) = mpsc::channel();
        let work = progress.clone();
        let source = target.clone();
        let worker = thread::Builder::new()
            .name("subject-tracking".into())
            .spawn(move || {
                let _ = send.send(analyze(&source, subject, &work));
            })?;
        Ok(Self {
            target,
            progress,
            state: State::Running,
            receive,
            worker: Some(worker),
        })
    }

    pub fn cancel(&self) {
        self.progress.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn percent(&self) -> u32 {
        self.progress.permille.load(Ordering::Relaxed) / 10
    }

    pub fn poll(&mut self, wait_ms: u32) -> &State {
        if matches!(self.state, State::Running) {
            self.state = match self
                .receive
                .recv_timeout(Duration::from_millis(wait_ms.into()))
            {
                Err(RecvTimeoutError::Timeout) => State::Running,
                _ if self.progress.check().is_err() => State::Cancelled,
                Ok(Ok(track)) => State::Complete(track),
                Ok(Err(e)) => State::Failed(format!("{e:#}")),
                Err(_) => State::Failed(tr("Sporingen stoppet.", "Tracking stopped.").into()),
            };
        }
        &self.state
    }

    pub fn apply(&mut self, snap: &Snapshot) -> Result<Project> {
        self.poll(0);
        let State::Complete(track) = &self.state else {
            anyhow::bail!(tr("Sporingen er ikke ferdig", "Tracking is not complete"));
        };
        self.target.apply(snap, track)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn analyze(target: &Target, subject: [f64; 2], progress: &Progress) -> Result<Track> {
    let _activity = media::Activity::analysis();
    progress.check()?;
    target.check_source()?;
    let seed = target.source_ms;
    // Preserve fractional source edges after a retimed cut. Sample the
    // picture at both ends even when the seed is off the 80 ms grid.
    let range = target.clip.source_range_us();
    let first = range.start / 1000;
    let last = ((range.end - 1) / 1000).min(target.media.duration_ms - 1);
    let before = (seed - first) / STEP;
    let after = (last - seed) / STEP;
    let pivot = before + Ms::from(seed - before * STEP > first);
    let count = (pivot + 1 + after + Ms::from(seed + after * STEP < last)) as usize;
    ensure!(
        count > 1,
        tr(
            "Klippet er for kort til sporing.",
            "This clip is too short for tracking."
        )
    );
    let mut points = vec![TrackPoint(0, 0., 0.); count];
    let mut missing = vec![false; count];
    let mut done = 0;
    let mut forward = None;
    let mut backward = None;
    let mut follow = |matcher: &mut Matcher, at, frame| -> Result<()> {
        progress.check()?;
        let ([x, y], found) = matcher.advance(&frame)?;
        let index = if at == first {
            0
        } else if at == last {
            count - 1
        } else {
            (pivot + (at - seed) / STEP) as usize
        };
        points[index] = TrackPoint(at, x, y);
        missing[index] = !found;
        done += 1;
        progress
            .permille
            .store((done * 1000 / count) as u32, Ordering::Relaxed);
        Ok(())
    };
    let mut at = seed;
    media::tracking_frames(
        &target.media,
        seed,
        STEP,
        after + 1,
        SIZE,
        progress,
        |frame| {
            if at == seed {
                ensure!(
                    frame.width().min(frame.height()) >= 16,
                    tr(
                        "Bildet er for lite til sporing.",
                        "Picture too small for tracking."
                    )
                );
                let matcher = Matcher::start(&frame, subject)?;
                backward = Some(matcher.clone());
                forward = Some(matcher);
            }
            follow(forward.as_mut().unwrap(), at, frame)?;
            at += STEP;
            Ok(())
        },
    )?;
    if at - STEP < last {
        media::tracking_frames(&target.media, last, STEP, 1, SIZE, progress, |frame| {
            follow(forward.as_mut().unwrap(), last, frame)
        })?;
    }
    // Decode small chronological windows for the reverse pass. No unbounded
    // frame cache or intermediate video, even with the seed at the very end.
    let mut at = seed;
    let mut remaining = before;
    while remaining > 0 {
        let n = remaining.min(48);
        let mut frames = Vec::with_capacity(n as usize);
        media::tracking_frames(
            &target.media,
            at - n * STEP,
            STEP,
            n,
            SIZE,
            progress,
            |frame| {
                frames.push(frame);
                Ok(())
            },
        )?;
        for frame in frames.into_iter().rev() {
            at -= STEP;
            follow(backward.as_mut().unwrap(), at, frame)?;
        }
        remaining -= n;
    }
    if at > first {
        media::tracking_frames(&target.media, first, STEP, 1, SIZE, progress, |frame| {
            follow(backward.as_mut().unwrap(), first, frame)
        })?;
    }
    progress.check()?;
    target.check_source()?;
    let missed = missing.iter().filter(|lost| **lost).count();
    let first_miss_ms = missing.iter().position(|lost| *lost).map(|i| points[i].0);
    ensure!(
        missed + 1 < count,
        tr(
            "Mistet motivet. Velg en tydeligere detalj.",
            "Lost the subject. Pick a more distinctive detail."
        )
    );
    bridge(&mut points, &missing);
    Ok(Track {
        points: smooth(&points),
        samples: count,
        missed,
        first_miss_ms,
        first_missed_at_ms: first_miss_ms.map(|ms| target.timeline_at(ms)),
    })
}

// If the subject briefly passes behind e.g. a sign, ease across the gap
// instead of holding and then jumping. Never extrapolate an unseen end.
fn bridge(points: &mut [TrackPoint], missing: &[bool]) {
    let mut last: Option<usize> = None;
    for (i, &lost) in missing.iter().enumerate() {
        if lost {
            continue;
        }
        if let Some(j) = last
            && i > j + 1
            && (i - j - 1) as Ms * STEP <= 1200
        {
            let TrackPoint(start, x, y) = points[j];
            let TrackPoint(end, u, v) = points[i];
            for p in &mut points[j + 1..i] {
                let f = (p.0 - start) as f64 / (end - start) as f64;
                p.1 = x + (u - x) * f;
                p.2 = y + (v - y) * f;
            }
        }
        last = Some(i);
    }
}

// Symmetric smoothing suppresses camera jitter without lagging a walking
// subject. Keep the actual end positions, even in a very short shot.
fn smooth(raw: &[TrackPoint]) -> Vec<TrackPoint> {
    let mut points = Vec::with_capacity(raw.len());
    for (i, p) in raw.iter().enumerate() {
        let n = i.min(raw.len() - i - 1).min(2);
        let mut total = (n + 1) as f64;
        let mut x = p.1 * total;
        let mut y = p.2 * total;
        // Edge samples need not be a full step away. Interpolate each
        // pair at the actual time to preserve constant camera velocity.
        for j in 1..=n {
            let (a, b) = (raw[i - j], raw[i + j]);
            let f = (p.0 - a.0) as f64 / (b.0 - a.0) as f64;
            let weight = 2. * (n + 1 - j) as f64;
            x += (a.1 + f * (b.1 - a.1)) * weight;
            y += (a.2 + f * (b.2 - a.2)) * weight;
            total += weight;
        }
        let quantize = |v: f64| (v * 10000. / total).round() / 10000.;
        points.push(TrackPoint(p.0, quantize(x), quantize(y)));
    }
    let mut tolerance = 0.0015;
    loop {
        let keys = simplify(&points, tolerance);
        if keys.len() <= MAX_TRACK_POINTS {
            return keys;
        }
        tolerance *= 2.;
    }
}

// Extend a line only while it passes within tolerance of every intermediate
// sample. Intersect the allowable slopes in one pass, independently per axis.
fn simplify(points: &[TrackPoint], tolerance: f64) -> Vec<TrackPoint> {
    let mut keys = vec![points[0]];
    let mut low = [f64::NEG_INFINITY; 2];
    let mut high = [f64::INFINITY; 2];
    for i in 1..points.len() {
        let TrackPoint(t, x, y) = points[i];
        let slopes = |p: TrackPoint| {
            let dt = (t - p.0) as f64;
            ([(x - p.1) / dt, (y - p.2) / dt], tolerance / dt)
        };
        let (mut rate, mut margin) = slopes(*keys.last().unwrap());
        if (0..2).any(|j| !(low[j]..=high[j]).contains(&rate[j])) {
            keys.push(points[i - 1]);
            (rate, margin) = slopes(points[i - 1]);
            low = [f64::NEG_INFINITY; 2];
            high = [f64::INFINITY; 2];
        }
        for j in 0..2 {
            low[j] = low[j].max(rate[j] - margin);
            high[j] = high[j].min(rate[j] + margin);
        }
    }
    keys.push(*points.last().unwrap());
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooths_short_occlusions_and_preserves_unknown_ends() {
        let mut points: Vec<_> = (0..30).map(|n| TrackPoint(n * STEP, 0.2, 0.8)).collect();
        let mut lost = vec![true; points.len()];
        lost[1] = false;
        lost[6] = false;
        lost[28] = false;
        for p in &mut points[6..28] {
            p.1 = 0.7;
            p.2 = 0.3;
        }
        bridge(&mut points, &lost);
        assert_eq!(points[0], TrackPoint(0, 0.2, 0.8));
        assert!((points[3].1 - 0.4).abs() < 1e-6 && (points[3].2 - 0.6).abs() < 1e-6);
        assert_eq!(points[17], TrackPoint(17 * STEP, 0.7, 0.3));
        assert_eq!(points[29], TrackPoint(29 * STEP, 0.2, 0.8));
    }

    #[test]
    fn straight_movement_stays_linear_and_turns_survive_compression() {
        let edges = [0, 1, 81, 161, 241, 242].map(|ms| TrackPoint(ms, ms as f64 / 250., 0.5));
        assert_eq!(smooth(&edges), [edges[0], edges[5]]);
        let raw: Vec<_> = (0..=100)
            .map(|i| TrackPoint(i * STEP, i as f64 / 100., 0.2))
            .collect();
        assert_eq!(smooth(&raw), [raw[0], raw[100]]);
        let mut turn = raw;
        for p in &mut turn[50..] {
            p.1 = 1. - p.1;
        }
        let keys = smooth(&turn);
        assert!(keys.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(keys.iter().any(|p| p.1 > 0.48));
        assert_eq!(keys.last().unwrap().1, 0.);
    }
}
