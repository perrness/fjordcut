//! Paged, in-memory footage analysis. Only requested pages leave the Mac
//! over stdio. Each candidate owns a disjoint range of a single source.
use super::{PathBuf, Result, Value, ensure, json, story::Shot};
use crate::{media, model::*, scopes};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime},
};

pub(super) const MAX_SAMPLES: usize = 3600;
pub(super) const PAGE: usize = 20;

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Candidate {
    pub id: usize,
    pub media: Id,
    pub in_ms: Ms,
    pub out_ms: Ms,
    pub frame_ms: Ms,
    pub luma_pct: f32,
    pub chroma_pct: f32,
    pub detail: f32,
    pub change: f32,
    pub score: f32,
    #[serde(skip)]
    pub signature: [u8; 24],
}

impl Candidate {
    pub fn duration(self) -> Ms {
        self.out_ms - self.in_ms
    }
}

pub(super) fn jpeg(image: &RgbImage) -> Result<String> {
    let mut buf = Vec::new();
    JpegEncoder::new_with_quality(&mut buf, 86).encode_image(image)?;
    Ok(STANDARD.encode(buf))
}

struct Frame {
    candidate: Candidate,
    jpg: String,
    subjects: Vec<String>,
}

impl Frame {
    fn tagged(&self, keywords: &[String]) -> bool {
        self.subjects
            .iter()
            .any(|tag| keywords.iter().any(|q| tag.eq_ignore_ascii_case(q)))
    }
}

// Identical thumbnails share results within the scan. Prefer concrete
// subjects over generic branches of the taxonomy.
#[derive(Default)]
struct Subjects {
    cache: HashMap<u64, Vec<String>>,
    failed: bool,
}
impl Subjects {
    fn classify(&mut self, sampler: &mut media::Sampler, frame: &mut Frame) {
        if self.failed || frame.candidate.score < 18. {
            return;
        }
        let mut hash = DefaultHasher::new();
        frame.jpg.hash(&mut hash);
        let key = hash.finish();
        if let Some(tags) = self.cache.get(&key) {
            frame.subjects.clone_from(tags);
            return;
        }
        let Ok(mut tags) = sampler.tags(&frame.jpg) else {
            self.failed = true;
            return;
        };
        tags.retain(|s| {
            !matches!(
                s.as_str(),
                "liquid"
                    | "land"
                    | "structure"
                    | "material"
                    | "object"
                    | "water_body"
                    | "recreation"
                    | "equipment"
                    | "machine"
            )
        });
        tags.sort_by_key(|s| matches!(s.as_str(), "sky" | "outdoor" | "indoor" | "nature"));
        tags.truncate(6);
        self.cache.insert(key, tags.clone());
        frame.subjects = tags;
    }
}

#[derive(Default)]
struct State {
    done: bool,
    finished: usize,
    frames: Vec<Arc<Frame>>,
    missing: usize,
    errors: Vec<String>,
    vision_failed: bool,
}

#[derive(PartialEq)]
struct Source {
    file: Media,
    size: u64,
    modified: SystemTime,
    inode: u64,
}
impl Source {
    fn read(m: &Media) -> Result<Self> {
        ensure!(m.kind == Kind::Video, "Select video sources");
        let stat = fs::metadata(&m.path)?;
        Ok(Self {
            file: m.clone(),
            size: stat.len(),
            modified: stat.modified()?,
            inode: crate::files::identity_at(&m.path)?,
        })
    }
}

pub(super) struct Scan {
    pub id: u64,
    pub project: PathBuf,
    sources: Arc<Vec<Source>>,
    state: Arc<Mutex<State>>,
    finished: Arc<Condvar>,
    cancelled: Arc<AtomicBool>,
    total: usize,
    source_ms: Ms,
    vision: bool,
    interval: Ms,
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub(super) fn signature(image: &RgbImage) -> [u8; 24] {
    let thumb = image::imageops::resize(image, 4, 2, image::imageops::FilterType::Triangle);
    thumb.into_raw().try_into().unwrap()
}

pub(super) fn difference(a: &[u8; 24], b: &[u8; 24]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(*b) as f32)
        .sum::<f32>()
        / (255. * 24.)
}

fn inspect(
    sampler: &mut media::Sampler,
    media: Id,
    start: Ms,
    end: Ms,
    previous: Option<&Candidate>,
) -> Result<Frame> {
    let at = start + (end - start) / 2;
    let jpeg = sampler.frame(at)?;
    let rgb = media::decode(&jpeg)?;
    let sig = signature(&rgb);
    let stats = scopes::metrics(&rgb);
    let change = previous.map_or(0., |prev| difference(&sig, &prev.signature));
    let mut contrast = 0u64;
    for row in rgb.rows() {
        let mut old = None;
        for pixel in row {
            let g = pixel[1];
            if let Some(last) = old {
                contrast += g.abs_diff(last) as u64;
            }
            old = Some(g);
        }
    }
    let detail = (contrast as f32 / (rgb.width() * rgb.height()) as f32 / 18.).min(1.);
    let exposed = 1. - (stats.near_black_pct + stats.near_white_pct) / 100.;
    let midtone = 1. - (stats.mean_luma_pct - 50.).abs() / 50.;
    // A cut to a black/white frame has high change but no usable picture.
    let score =
        0.45 * exposed + 0.20 * midtone + 0.20 * detail + 0.15 * exposed * (change * 3.).min(1.);
    let pct = |v: f32| (v * 1000.).round() / 10.;
    let candidate = Candidate {
        id: 0,
        media,
        in_ms: start,
        out_ms: end,
        frame_ms: at,
        luma_pct: stats.mean_luma_pct,
        chroma_pct: stats.mean_chroma_pct,
        detail: pct(detail),
        change: pct(change),
        score: pct(score),
        signature: sig,
    };
    Ok(Frame {
        candidate,
        jpg: jpeg,
        subjects: Vec::new(),
    })
}

impl Scan {
    pub fn start(
        id: u64,
        project: PathBuf,
        p: &Project,
        ids: Option<Vec<Id>>,
        step: Option<Ms>,
        vision: bool,
    ) -> Result<Self> {
        let ids = ids.unwrap_or_else(|| {
            p.media
                .iter()
                .filter(|m| m.kind == Kind::Video)
                .map(|m| m.id)
                .collect()
        });
        ensure!(
            !ids.is_empty() && ids.len() <= MAX_SAMPLES,
            "Choose 1–3600 video sources"
        );
        let mut seen = HashSet::new();
        let mut sources = Vec::new();
        for id in ids {
            ensure!(seen.insert(id), "Use each media ID once");
            sources.push(Source::read(p.media(id)?)?);
        }
        let source_ms = sources.iter().map(|s| s.file.duration_ms).sum::<Ms>();
        let interval = step.unwrap_or_else(|| (source_ms / 1000).clamp(15000, DAY));
        ensure!(
            (250..=DAY).contains(&interval),
            "interval_ms must be 250–86400000"
        );
        let windows = |m: &Media| (m.duration_ms + interval - 1) / interval;
        let total = sources
            .iter()
            .map(|s| windows(&s.file) as usize)
            .sum::<usize>();
        ensure!(
            total <= MAX_SAMPLES,
            "{total} samples requested. Increase interval_ms or select fewer videos (maximum {MAX_SAMPLES})."
        );
        let sources = Arc::new(sources);
        let state = Arc::new(Mutex::new(State::default()));
        let finished = Arc::new(Condvar::new());
        let cancelled = Arc::new(AtomicBool::new(false));
        let scan = Self {
            id,
            project,
            sources: sources.clone(),
            state: state.clone(),
            finished: finished.clone(),
            cancelled: cancelled.clone(),
            total,
            source_ms,
            interval,
            vision,
        };
        thread::Builder::new()
            .name("footage".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| {
                    let _activity = media::Activity::analysis();
                    let mut classifier = Subjects::default();
                    for src in sources.iter() {
                        let m = &src.file;
                        let count = (m.duration_ms + interval - 1) / interval;
                        if cancelled.load(Ordering::Relaxed) {
                            return;
                        }
                        let mut sampler = match media::Sampler::open(m) {
                            Ok(s) => s,
                            Err(error) => {
                                let mut lock = state.lock().unwrap();
                                lock.finished += count as usize;
                                lock.missing += count as usize;
                                if lock.errors.len() < 6 {
                                    lock.errors.push(format!("Media {}: {error:#}", m.id));
                                }
                                continue;
                            }
                        };
                        let mut previous = None;
                        for i in 0..count {
                            if cancelled.load(Ordering::Relaxed) {
                                return;
                            }
                            let start = i * m.duration_ms / count;
                            let end = (i + 1) * m.duration_ms / count;
                            let mut sample =
                                inspect(&mut sampler, m.id, start, end, previous.as_ref());
                            if vision && let Ok(frame) = &mut sample {
                                classifier.classify(&mut sampler, frame);
                            }
                            let mut lock = state.lock().unwrap();
                            lock.vision_failed = classifier.failed;
                            lock.finished += 1;
                            match sample {
                                Ok(mut f) => {
                                    f.candidate.id = lock.frames.len() + 1;
                                    previous = Some(f.candidate);
                                    lock.frames.push(Arc::new(f));
                                }
                                Err(error) => {
                                    lock.missing += 1;
                                    if lock.errors.len() < 6 {
                                        lock.errors.push(format!(
                                            "Media {} at {} ms: {error:#}",
                                            m.id, start
                                        ));
                                    }
                                }
                            }
                        }
                    }
                });
                let mut lock = state.lock().unwrap_or_else(|e| e.into_inner());
                if result.is_err() {
                    lock.errors.push("Footage worker failed".to_string());
                }
                lock.done = true;
                finished.notify_all();
            })?;
        Ok(scan)
    }
    pub fn running(&self) -> bool {
        !self.state.lock().unwrap().done
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
    pub fn wait(&self, ms: u32) -> Result<()> {
        ensure!(ms <= 20000, "wait_ms must be 0–20000");
        if ms > 0 {
            drop(
                self.finished
                    .wait_timeout_while(
                        self.state.lock().unwrap(),
                        Duration::from_millis(ms as u64),
                        |s| !s.done,
                    )
                    .unwrap(),
            );
        }
        Ok(())
    }

    pub fn page(&self, query: &Page) -> Result<(Value, Option<String>)> {
        let overview = query.overview.unwrap_or(false) || query.subjects.is_some();
        if let Some(terms) = &query.subjects {
            validate_subjects(terms)?;
        }
        let limit = query.limit.unwrap_or(if overview { 12 } else { PAGE });
        ensure!((1..=PAGE).contains(&limit), "limit must be 1–20");
        let lock = self.state.lock().unwrap();
        let count = lock.frames.len();
        let status = if self.cancelled.load(Ordering::Relaxed) {
            "cancelled"
        } else if !lock.done {
            "scanning"
        } else if count == 0 || lock.finished != self.total {
            "failed"
        } else {
            "complete"
        };
        let mut result = json!({"scan_id":self.id,"status":status,"completed":lock.finished,
            "expected":self.total,"samples":count,"skipped":lock.missing,"source_ms":self.source_ms,
            "interval_ms":self.interval,"errors":lock.errors});
        result["vision"] = json!(if !self.vision {
            "off"
        } else if lock.vision_failed {
            "unavailable"
        } else {
            "on"
        });
        if query.offset.is_none() && !overview || (overview && status != "complete") {
            return Ok((result, None));
        }
        let offset = query.offset.unwrap_or(0);
        let end = query.end.unwrap_or(count);
        ensure!(
            offset <= end && end <= count,
            "Range exceeds the available samples"
        );
        let frames = &lock.frames[offset..end];
        let selected = if overview {
            let mut totals = BTreeMap::<&str, usize>::new();
            for tag in frames.iter().flat_map(|f| &f.subjects) {
                *totals.entry(tag.as_str()).or_default() += 1;
            }
            let mut topics = totals.into_iter().collect::<Vec<_>>();
            topics.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            topics.truncate(18);
            if !topics.is_empty() {
                result["subject_counts"] = json!(topics);
            }
            if let Some(terms) = &query.subjects {
                let matches = frames
                    .iter()
                    .filter(|f| f.tagged(terms))
                    .cloned()
                    .collect::<Vec<_>>();
                result["matches"] = json!(matches.len());
                representative(&matches, limit)
            } else {
                representative(frames, limit)
            }
        } else {
            result["next_offset"] = json!(offset + limit.min(frames.len()));
            frames.iter().take(limit).cloned().collect()
        };
        drop(lock);
        if selected.is_empty() {
            return Ok((result, None));
        }
        if query.details.unwrap_or(false) {
            result["items"] = json!(
                selected
                    .iter()
                    .map(|f| {
                        let mut item = super::wire(&f.candidate)?;
                        if !f.subjects.is_empty() {
                            item["subjects"] = json!(f.subjects);
                        }
                        Ok(item)
                    })
                    .collect::<Result<Vec<_>>>()?
            );
        } else {
            let tagged = selected.iter().any(|f| !f.subjects.is_empty());
            let mut columns = vec!["sample", "media", "frame_ms", "score"];
            if tagged {
                columns.push("subjects");
            }
            result["columns"] = json!(columns);
            result["rows"] = json!(
                selected
                    .iter()
                    .map(|f| {
                        let c = f.candidate;
                        let mut row = vec![
                            json!(c.id),
                            json!(c.media),
                            json!(c.frame_ms),
                            json!(c.score.round() as u32),
                        ];
                        if tagged {
                            row.push(json!(f.subjects.iter().take(4).collect::<Vec<_>>()));
                        }
                        row
                    })
                    .collect::<Vec<_>>()
            );
        }
        let sheet = query
            .images
            .unwrap_or(true)
            .then(|| contact_sheet(&selected))
            .transpose()?;
        Ok((result, sheet))
    }

    pub fn storyboard(&self, plan: &[Shot], n: usize, cut: Option<&Project>) -> Result<String> {
        ensure!((1..=PAGE).contains(&n), "Use 1–20 frames");
        let n = n.min(plan.len());
        let positions = (0..n).map(|i| i * (plan.len() - 1) / (n - 1).max(1));
        if let Some(p) = cut {
            // The source thumbnail cannot show what a vertical crop removes.
            // Keep the sample IDs so a client can revise its picks before saving.
            let scene = media::Scene::new(p, 270, false)?;
            let times: Vec<_> = p.positions().map(|(at, c)| at + c.duration() / 2).collect();
            let mut frames = Vec::new();
            for i in positions {
                frames.push((plan[i].sample_id, times[i], scene.frame(times[i])?));
            }
            let refs = frames
                .iter()
                .map(|(id, at, jpg)| (*id, *at, jpg.as_str()))
                .collect::<Vec<_>>();
            return sheet(&refs);
        }
        let lock = self.state.lock().unwrap();
        let frames = positions
            .map(|pos| lock.frames[plan[pos].sample_id - 1].clone())
            .collect::<Vec<_>>();
        drop(lock);
        contact_sheet(&frames)
    }

    pub fn candidates(&self, p: &Project, preferred: Option<&[String]>) -> Result<Vec<Candidate>> {
        for s in self.sources.iter() {
            ensure!(
                Source::read(p.media(s.file.id)?)? == *s,
                "A source has changed. Scan again."
            );
        }
        let lock = self.state.lock().unwrap();
        ensure!(
            !self.cancelled.load(Ordering::Relaxed)
                && lock.done
                && lock.finished == self.total
                && !lock.frames.is_empty(),
            "Wait for a completed scan"
        );
        if let Some(terms) = preferred {
            validate_subjects(terms)?;
            ensure!(
                lock.frames.iter().any(|f| f.tagged(terms)),
                "No matching subjects. Check scan_status with overview=true."
            );
        }
        Ok(lock
            .frames
            .iter()
            .map(|f| {
                let mut candidate = f.candidate;
                if preferred.is_some_and(|q| f.tagged(q)) {
                    candidate.score += 24.;
                }
                candidate
            })
            .collect())
    }
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    pub scan_id: u64,
    pub wait_ms: Option<u32>,
    pub overview: Option<bool>,
    pub offset: Option<usize>,
    pub end: Option<usize>,
    pub limit: Option<usize>,
    pub details: Option<bool>,
    pub subjects: Option<Vec<String>>,
    pub images: Option<bool>,
}
fn validate_subjects(terms: &[String]) -> Result<()> {
    ensure!(
        (1..=24).contains(&terms.len()) && terms.iter().all(|s| !s.is_empty() && s.len() <= 100),
        "Choose 1–24 labels from the overview"
    );
    Ok(())
}

// Spread the visual budget across the entire requested range, penalizing
// repeated views even if they are technically strong.
fn representative(frames: &[Arc<Frame>], count: usize) -> Vec<Arc<Frame>> {
    let n = frames.len().min(count);
    let mut selected = Vec::with_capacity(n);
    for i in 0..n {
        let group = &frames[i * frames.len() / n..(i + 1) * frames.len() / n];
        let score = |f: &Frame| {
            let nearest = selected
                .iter()
                .map(|other: &Arc<Frame>| {
                    difference(&f.candidate.signature, &other.candidate.signature)
                })
                .fold(1., f32::min);
            f.candidate.score - (1. - nearest * 8.).max(0.) * 26.
        };
        selected.push(
            group
                .iter()
                .max_by(|a, b| score(a).total_cmp(&score(b)))
                .unwrap()
                .clone(),
        );
    }
    selected
}

// Numeric labels are drawn into contact sheets, independently of system fonts.
fn stamp(image: &mut RgbImage, x: u32, y: u32, s: &str) {
    const DIGITS: [[u8; 5]; 11] = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 2, 2, 2],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
        [0, 2, 0, 2, 0],
    ];
    for (k, b) in s.bytes().enumerate() {
        if b == b' ' {
            continue;
        }
        for (j, row) in DIGITS[(b - b'0') as usize].iter().enumerate() {
            for i in 0..3 {
                if row & (4 >> i) != 0 {
                    for dx in 0..2 {
                        for dy in 0..2 {
                            image.put_pixel(
                                x + k as u32 * 9 + i * 2 + dx,
                                y + j as u32 * 2 + dy,
                                Rgb([210, 247, 240]),
                            );
                        }
                    }
                }
            }
        }
    }
}
fn contact_sheet(selected: &[Arc<Frame>]) -> Result<String> {
    let refs = selected
        .iter()
        .map(|frame| {
            (
                frame.candidate.id,
                frame.candidate.frame_ms,
                frame.jpg.as_str(),
            )
        })
        .collect::<Vec<_>>();
    sheet(&refs)
}

pub(super) fn sheet(selected: &[(usize, Ms, &str)]) -> Result<String> {
    ensure!((1..=PAGE).contains(&selected.len()), "Choose 1–20 frames");
    let columns = (selected.len() as u32).min(4);
    let first = media::decode(selected[0].2)?;
    let (w, h) = if first.height() > first.width() {
        (162, 288)
    } else {
        (224, 126)
    };
    let images = std::iter::once(Ok(first)).chain(selected[1..].iter().map(|s| media::decode(s.2)));
    let mut result = RgbImage::from_pixel(
        (w + 8) * columns,
        (h + 24) * (selected.len() as u32).div_ceil(columns),
        Rgb([22, 24, 29]),
    );
    for (i, (&(id, at, _), image)) in selected.iter().zip(images).enumerate() {
        let tile = image::DynamicImage::ImageRgb8(image?)
            .thumbnail(w, h)
            .into_rgb8();
        let x = (i as u32 % columns) * (w + 8);
        let y = (i as u32 / columns) * (h + 24);
        image::imageops::replace(
            &mut result,
            &tile,
            (x + 4 + (w - tile.width()) / 2) as i64,
            (y + 2 + (h - tile.height()) / 2) as i64,
        );
        let t = at / 1000;
        stamp(
            &mut result,
            x + 8,
            y + h + 6,
            &format!(
                "{:04}   {:02}:{:02}:{:02}",
                id,
                t / 3600,
                (t / 60) % 60,
                t % 60
            ),
        );
    }
    jpeg(&result)
}
