//! Review conversations belong to the edit. A point identifies one occurrence
//! of a source in the timeline. Repeated uses of the same file are distinct.
//! Moving that occurrence or changing its speed preserves the source image.
//! A missing endpoint stays missing until restored or explicitly retargeted.
use crate::{language::tr, model::*};
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Open,
    Answered,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub agent: bool,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Point,
    Clip,
    Range,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Track {
    Video,
    Sound,
    Layer,
    Graphic,
    Title,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub item_id: Id,
    pub track: Track,
    pub media: Option<Id>,
    // Sub-millisecond precision makes a round trip through slow motion exact.
    // Graphics and titles use signed elapsed time within this occurrence.
    // Negative positions remain detached until their content is restored.
    source_us: Ms,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub scope: Scope,
    /// Optional normalized canvas position, measured from the top-left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<[f32; 2]>,
    pub first: Anchor,
    pub last: Option<Anchor>,
    pub original_ms: Ms,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_end_ms: Option<Ms>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: Id,
    pub target: Target,
    pub status: Status,
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub at_ms: Ms,
    pub end_ms: Option<Ms>,
}

struct Occurrence {
    id: Id,
    track: Track,
    media: Option<Id>,
    start: Ms,
    duration: Ms,
    input: Ms,
    output: Ms,
    speed: f64,
}

fn missing() -> &'static str {
    tr(
        "Velg et bilde eller et klipp på tidslinjen",
        "Choose a frame or clip on the timeline",
    )
}
impl Occurrence {
    fn find(p: &Project, id: Id) -> Option<Self> {
        if let Some((start, c)) = p.positions().find(|(_, c)| c.id == id) {
            return Some(Self {
                id,
                track: Track::Video,
                media: Some(c.media),
                start,
                duration: c.duration(),
                input: c.in_ms,
                output: c.out_ms,
                speed: c.speed,
            });
        }
        if let Some(s) = p.sounds.iter().find(|s| s.id == id) {
            return Some(Self {
                id,
                track: Track::Sound,
                media: Some(s.media),
                start: s.at_ms,
                duration: s.duration(),
                input: s.in_ms,
                output: s.out_ms,
                speed: 1.,
            });
        }
        let o = p.overlays.iter().find(|o| o.id == id)?;
        let (track, input) = if o.grade.is_some() {
            (Track::Layer, o.offset_ms)
        } else if o.text.is_some() {
            (Track::Title, 0)
        } else {
            (Track::Graphic, 0)
        };
        Some(Self {
            id,
            track,
            media: o.media,
            start: o.at_ms,
            duration: o.duration_ms,
            input,
            output: input + o.duration_ms,
            speed: 1.,
        })
    }
    fn anchor(&self, p: &Project, time: Ms) -> Result<Anchor> {
        ensure!(
            (self.start..self.start + self.duration).contains(&time),
            missing()
        );
        let source_us = if self.track == Track::Video {
            let (start, clip) = p.clip_at(time).context(missing())?;
            p.video_point_us(clip, start, time)
        } else {
            source_point_us(
                self.input * 1000..self.output * 1000,
                self.speed,
                time - self.start,
            )
        };
        Ok(Anchor {
            item_id: self.id,
            track: self.track,
            media: self.media,
            source_us,
        })
    }
}

impl Anchor {
    pub fn source_ms(self) -> Option<Ms> {
        matches!(self.track, Track::Video | Track::Sound | Track::Layer)
            .then_some(self.source_us / 1000)
    }

    fn time(self, p: &Project) -> Option<Ms> {
        let item = Occurrence::find(p, self.item_id)?;
        if item.track != self.track || item.media != self.media {
            return None;
        }
        let video = if self.track == Track::Video {
            Some(p.clip_at(item.start)?.1)
        } else {
            None
        };
        let source = video.map_or_else(
            || item.input * 1000..item.output * 1000,
            Clip::source_range_us,
        );
        let clock = video.and_then(|c| p.frame_clock(c, item.start));
        self.time_on(&item, &source, clock.as_ref())
            .filter(|at| *at < p.duration())
    }

    fn time_on(
        &self,
        item: &Occurrence,
        source: &std::ops::Range<Ms>,
        clock: Option<&FrameClock>,
    ) -> Option<Ms> {
        if !source.contains(&self.source_us) {
            return None;
        }
        let at = if let Some(clock) = clock {
            clock
                .edit_ms(self.source_us)
                .clamp(item.start, item.start + item.duration - 1)
        } else {
            let local =
                ((self.source_us - source.start) as f64 / (item.speed * 1000.)).round() as Ms;
            item.start + local.min(item.duration - 1)
        };
        Some(at)
    }

    fn split(&mut self, old: Id, right: Id, source_us: Ms) {
        if self.item_id == old && self.source_us >= source_us {
            self.item_id = right;
            if self.source_ms().is_none() {
                self.source_us -= source_us;
            }
        }
    }
}

impl Target {
    /// A time alone identifies a frame on the main track. Add an item ID
    /// to address a layer, title or sound. An ID alone means the whole item.
    /// A range uses two main-track anchors and an exclusive out time.
    pub fn capture(p: &Project, id: Option<Id>, at: Option<Ms>, end: Option<Ms>) -> Result<Self> {
        let total = p.duration();
        let anchor = |item: Option<Id>, ms: Ms| -> Result<Anchor> {
            ensure!((0..total).contains(&ms), missing());
            let id = item
                .or_else(|| p.clip_at(ms).map(|(_, c)| c.id))
                .context(missing())?;
            Occurrence::find(p, id).context(missing())?.anchor(p, ms)
        };
        let (scope, from, to) = match (id, at, end) {
            (Some(id), None, None) => {
                let row = Occurrence::find(p, id).context(missing())?;
                (
                    Scope::Clip,
                    row.start,
                    Some(total.min(row.start + row.duration)),
                )
            }
            (_, Some(time), None) => (Scope::Point, time, None),
            (None, Some(start), Some(end)) if end > start && end <= total => {
                (Scope::Range, start, Some(end))
            }
            _ => anyhow::bail!(tr(
                "Velg et punkt, et klipp eller et gyldig tidsrom",
                "Choose a point, a clip or a valid time range"
            )),
        };
        Ok(Self {
            scope,
            pin: None,
            first: anchor(id, from)?,
            last: to.map(|out| anchor(id, out - 1)).transpose()?,
            original_ms: from,
            original_end_ms: to,
        })
    }

    fn validate_pin(&self) -> Result<()> {
        ensure!(
            self.pin
                .is_none_or(|[x, y]| (0.0..=1.).contains(&x) && (0.0..=1.).contains(&y)),
            tr(
                "Velg et punkt inne i bildet",
                "Choose a point inside the frame"
            )
        );
        Ok(())
    }

    pub fn locate(&self, p: &Project) -> Option<Span> {
        let at_ms = self.first.time(p)?;
        let end_ms = if let Some(last) = self.last {
            let end = last.time(p)? + 1;
            if end <= at_ms {
                return None;
            }
            Some(end)
        } else {
            None
        };
        Some(Span { at_ms, end_ms })
    }

    pub fn file<'a>(&self, p: &'a Project) -> Option<&'a str> {
        self.first
            .media
            .and_then(|id| p.media(id).ok())
            .map(Media::name)
    }
}

fn message(text: &str, agent: bool) -> Result<Message> {
    let text = text.trim();
    ensure!(
        !text.is_empty()
            && text.chars().count() <= 600
            && !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
        tr(
            "Skriv en kommentar på 1–600 tegn",
            "Enter a comment of 1–600 characters"
        )
    );
    Ok(Message {
        agent,
        text: text.into(),
    })
}

impl Note {
    pub(crate) fn validate(&self, next: Id) -> Result<()> {
        let t = &self.target;
        t.validate_pin()?;
        let invalid = tr("Ugyldig tilbakemelding", "Invalid feedback");
        ensure!(
            (0..DAY).contains(&t.original_ms)
                && t.last.is_some() == (t.scope != Scope::Point)
                && t.last.is_some() == t.original_end_ms.is_some()
                && t.original_end_ms
                    .is_none_or(|end| end > t.original_ms && end <= DAY)
                && !self.messages.is_empty(),
            invalid
        );
        for a in std::iter::once(t.first).chain(t.last) {
            ensure!(
                (1..next).contains(&a.item_id)
                    && a.media.is_none_or(|id| (1..next).contains(&id))
                    && (matches!(a.track, Track::Graphic | Track::Title)
                        || (0..DAY * 1000).contains(&a.source_us)),
                invalid
            );
        }
        for m in &self.messages {
            message(&m.text, m.agent)?;
        }
        Ok(())
    }
}

impl Project {
    pub fn comment(&mut self, target: Target, text: &str) -> Result<Id> {
        target.validate_pin()?;
        target.locate(self).context(missing())?;
        let first = message(text, false)?;
        let id = self.id();
        self.feedback.push(Note {
            id,
            target,
            status: Status::Open,
            messages: vec![first],
        });
        Ok(id)
    }

    pub fn note_mut(&mut self, id: Id) -> Result<&mut Note> {
        self.feedback
            .iter_mut()
            .find(|n| n.id == id)
            .context(tr("Ukjent tilbakemelding", "Unknown feedback"))
    }

    pub fn reply(&mut self, id: Id, text: &str, agent: bool) -> Result<()> {
        let n = self.note_mut(id)?;
        n.messages.push(message(text, agent)?);
        n.status = if agent {
            Status::Answered
        } else {
            Status::Open
        };
        Ok(())
    }

    // Use the full trim distance, including whole GIF loops. Playback
    // offsets wrap to the current GIF frame and lose this information.
    pub(crate) fn trim_graphic_notes(&mut self, id: Id, elapsed: Ms) {
        if elapsed == 0 {
            return;
        }
        for note in &mut self.feedback {
            let t = &mut note.target;
            for anchor in std::iter::once(&mut t.first).chain(t.last.iter_mut()) {
                if anchor.item_id == id && matches!(anchor.track, Track::Graphic | Track::Title) {
                    anchor.source_us = anchor.source_us.saturating_sub(elapsed * 1000);
                }
            }
        }
    }

    // A speed change can make multiple source points share one visible
    // millisecond. Assign both endpoints by their pre-cut display time.
    // Only move an anchor if the rounded source edge falls on its other side.
    pub(crate) fn align_split_notes(&mut self, index: usize, at: Ms, boundary_us: Ms) {
        if self.feedback.is_empty() {
            return;
        }
        let clip = &self.clips[index];
        let Some(item) = Occurrence::find(self, clip.id) else {
            return;
        };
        let source = clip.source_range_us();
        let clock = self.frame_clock(clip, item.start);
        for note in &mut self.feedback {
            let target = &mut note.target;
            for anchor in std::iter::once(&mut target.first).chain(target.last.iter_mut()) {
                if anchor.item_id == item.id
                    && let Some(time) = anchor.time_on(&item, &source, clock.as_ref())
                {
                    anchor.source_us = if time >= at {
                        anchor.source_us.max(boundary_us)
                    } else {
                        anchor.source_us.min(boundary_us - 1)
                    };
                }
            }
        }
    }

    pub(crate) fn split_notes(&mut self, old: Id, right: Id, source: Ms) {
        self.split_notes_us(old, right, source * 1000);
    }

    pub(crate) fn split_notes_us(&mut self, old: Id, right: Id, source_us: Ms) {
        for note in &mut self.feedback {
            note.target.first.split(old, right, source_us);
            if let Some(last) = &mut note.target.last {
                last.split(old, right, source_us);
            }
        }
    }
}

// A transient shared advisory lock lets the editor show when a tool call
// is actively waiting. There is no heartbeat, socket or stale online flag.
// Closing the MCP process releases the lock even on an unclean shutdown.
fn signal_path(project: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut key = DefaultHasher::new();
    project.canonicalize().ok()?.hash(&mut key);
    Some(
        crate::ui::state_folder()
            .join("listeners")
            .join(format!("{:016x}.lock", key.finish())),
    )
}

pub(crate) fn listen(project: &std::path::Path) -> Option<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = signal_path(project)?;
    std::fs::create_dir_all(path.parent()?).ok()?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    file.try_lock_shared().ok()?;
    Some(file)
}

pub fn listening(project: &std::path::Path) -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    let Some(path) = signal_path(project) else {
        return false;
    };
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    else {
        return false;
    };
    file.metadata().is_ok_and(|m| m.is_file())
        && matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))
}
