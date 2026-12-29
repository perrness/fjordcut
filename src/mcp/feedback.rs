//! A single feedback inbox for each .fjord, visible through both a regular
//! tool call and a subscribable MCP resource. Messages are untrusted project
//! content. Only an explicit revisioned edit can change the conversation.
use super::{Server, footage, tools::text, wire};
use crate::{
    feedback::{Note, Status, Track, listen},
    media::{self, Scene},
    model::{Id, Project},
    store::Snapshot,
};
use anyhow::{Context, Result, ensure};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Get {
    project: PathBuf,
    id: Option<Id>,
    status: Option<Status>,
    offset: Option<usize>,
    limit: Option<usize>,
    frame: Option<bool>,
    wait_ms: Option<u32>,
    /// Only open requests whose latest message is from the editor. Applies to waiting and paging.
    editor_only: Option<bool>,
}

impl Get {
    fn matches(&self, note: &Note) -> bool {
        if self.editor_only == Some(true) {
            super::review::is_request(note)
        } else {
            note.status == self.status.unwrap_or(Status::Open)
        }
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.editor_only != Some(true)
                || (self.id.is_none() && self.status.is_none_or(|s| s == Status::Open)),
            "Use editor_only on open requests"
        );
        ensure!(
            self.wait_ms.unwrap_or(0) <= 45000,
            "wait_ms must be 0–45000"
        );
        ensure!(
            (1..=30).contains(&self.limit.unwrap_or(12)),
            "Choose 1–30 notes"
        );
        ensure!(
            !self.frame.unwrap_or(false) || self.id.is_some(),
            "frame requires one note id"
        );
        if self.id.is_some() {
            ensure!(
                self.offset.is_none() && self.limit.is_none() && self.status.is_none(),
                "Choose a thread by id or a page by status"
            );
        }
        if self.wait_ms.unwrap_or(0) > 0 {
            ensure!(
                self.id.is_none()
                    && self.offset.unwrap_or(0) == 0
                    && self.status.is_none_or(|s| s == Status::Open),
                "Wait on the first page of open requests"
            );
        }
        Ok(())
    }
}

pub(super) fn summary(p: &Project, n: &Note, full: bool) -> Result<Value> {
    let t = &n.target;
    let a = t.first;
    let mut row = json!({"id":n.id,"scope":t.scope,"track":a.track,"item_id":a.item_id});
    if full {
        row["messages"] = json!(n.messages);
        row["status"] = json!(n.status);
    } else {
        let last = n.messages.last().context("No message")?;
        row["text"] = json!(last.text);
        row["agent"] = json!(last.agent);
        if n.messages.len() > 1 {
            row["turns"] = json!(n.messages.len());
        }
    }
    if let Some(pin) = t.pin {
        row["pin"] = wire(&pin)?;
    }
    if let Some(media) = a.media {
        row["media"] = json!(media);
        row["file"] = json!(t.file(p));
    }
    if let Some(ms) = a.source_ms() {
        row["source_ms"] = json!(ms);
    }
    if let Some(b) = t.last {
        if b.item_id != a.item_id {
            row["last_item_id"] = json!(b.item_id);
            row["last_media"] = json!(b.media);
        }
        if let Some(ms) = b.source_ms() {
            row["last_source_ms"] = json!(ms);
        }
    }
    let Some(span) = t.locate(p) else {
        row["detached"] = json!(true);
        row["original_ms"] = json!(t.original_ms);
        if let Some(end) = t.original_end_ms {
            row["original_end_ms"] = json!(end);
        }
        return Ok(row);
    };
    row["at_ms"] = json!(span.at_ms);
    if let Some(end) = span.end_ms {
        row["end_ms"] = json!(end);
    }
    if t.original_ms != span.at_ms {
        row["original_ms"] = json!(t.original_ms);
    }
    if t.original_end_ms != span.end_ms {
        row["original_end_ms"] = json!(t.original_end_ms);
    }
    // Include the small subset needed for "hold a little longer" and
    // "more colour". Never send a project's LUT, curves or full timeline.
    if let Some(m) = a.media {
        let (input, out, speed) = match a.track {
            Track::Video => {
                let i = p
                    .clips
                    .iter()
                    .position(|c| c.id == a.item_id)
                    .context("Clip")?;
                let c = &p.clips[i];
                if i > 0 && p.clips[i - 1].media == m {
                    let prev = &p.clips[i - 1];
                    row["prev_in_ms"] = json!(prev.in_ms);
                    row["prev_out_ms"] = json!(prev.out_ms);
                }
                if let Some(next) = p.clips.get(i + 1).filter(|s| s.media == m) {
                    row["next_in_ms"] = json!(next.in_ms);
                    row["next_out_ms"] = json!(next.out_ms);
                }
                (c.in_ms, c.out_ms, c.speed)
            }
            Track::Sound => {
                let c = p
                    .sounds
                    .iter()
                    .find(|c| c.id == a.item_id)
                    .context("Audio")?;
                (c.in_ms, c.out_ms, 1.)
            }
            Track::Layer => {
                let c = p
                    .overlays
                    .iter()
                    .find(|c| c.id == a.item_id)
                    .context("Layer")?;
                (c.offset_ms, c.offset_ms + c.duration_ms, 1.)
            }
            _ => return Ok(row),
        };
        row["in_ms"] = json!(input);
        row["out_ms"] = json!(out);
        let source = p.media(m)?;
        row["source_end_ms"] = json!(source.duration_ms);
        if matches!(a.track, Track::Video | Track::Layer) {
            row["has_audio"] = json!(source.has_audio);
        }
        if speed != 1. {
            row["speed"] = json!(speed);
        }
    }
    if let Some(grade) = p.grade(a.item_id) {
        row["saturation"] = wire(&grade.saturation)?;
        row["exposure"] = wire(&grade.exposure)?;
    }
    Ok(row)
}

fn page(s: &Snapshot, args: &Get) -> Result<Value> {
    let p = &s.project;
    if let Some(id) = args.id {
        let n = p
            .feedback
            .iter()
            .find(|x| x.id == id)
            .context("Unknown feedback id")?;
        return Ok(
            json!({"revision":s.revision,"uri":uri(&args.project),"note":summary(p,n,true)?}),
        );
    }
    let matching = p
        .feedback
        .iter()
        .filter(|n| args.matches(n))
        .collect::<Vec<_>>();
    let start = args.offset.unwrap_or(0);
    ensure!(start <= matching.len(), "Invalid offset");
    let end = (start + args.limit.unwrap_or(12)).min(matching.len());
    let rows = matching[start..end]
        .iter()
        .map(|n| summary(p, n, false))
        .collect::<Result<Vec<_>>>()?;
    let mut result = json!({"revision":s.revision,"notes":rows});
    if end < matching.len() {
        result["next_offset"] = json!(end);
    }
    Ok(result)
}

pub(super) fn marked_frame(scene: &Scene, note: &Value, at: crate::model::Ms) -> Result<String> {
    let mut rgb = media::decode(&scene.frame(at)?)?;
    if let Some(coords) = note["pin"].as_array() {
        let x = (coords[0].as_f64().unwrap_or(0.) * f64::from(rgb.width() - 1)).round() as i32;
        let y = (coords[1].as_f64().unwrap_or(0.) * f64::from(rgb.height() - 1)).round() as i32;
        // Ring only. The referenced pixel remains visible.
        for i in -11i32..=11 {
            for j in -11i32..=11 {
                let d = i * i + j * j;
                if (36..=110).contains(&d)
                    && let Some(px) = rgb.get_pixel_mut_checked((x + i) as u32, (y + j) as u32)
                {
                    *px = image::Rgb(if (50..=88).contains(&d) {
                        [255, 189, 46]
                    } else {
                        [10, 12, 16]
                    });
                }
            }
        }
    }
    footage::jpeg(&rgb)
}

fn output(s: &Snapshot, args: &Get) -> Result<Vec<Value>> {
    let data = page(s, args)?;
    let mut parts = Vec::new();
    if args.frame.unwrap_or(false) {
        let note = &data["note"];
        if let Some(at) = note["at_ms"].as_i64() {
            let scene = Scene::new(&s.project, 360, false)?;
            parts.push(json!({"type":"image","mimeType":"image/jpeg","data":marked_frame(&scene,note,at)?}));
        }
    }
    parts.insert(0, text(data));
    Ok(parts)
}

struct Pending {
    id: Value,
    args: Get,
    inode: u64,
    until: Instant,
    _signal: Option<fs::File>,
}
#[derive(Default)]
pub(super) struct Events {
    waits: Vec<Pending>,
    subscriptions: BTreeMap<String, (PathBuf, u64)>,
}

impl Events {
    pub fn cancel(&mut self, id: &Value) {
        self.waits.retain(|w| w.id != *id);
    }
    pub fn waiting(&self) -> bool {
        !self.waits.is_empty()
    }
    pub fn interval(&self) -> Option<Duration> {
        if self.waits.is_empty() && self.subscriptions.is_empty() {
            return None;
        }
        Some(
            self.waits
                .iter()
                .map(|w| w.until.saturating_duration_since(Instant::now()))
                .min()
                .unwrap_or(Duration::MAX)
                .min(Duration::from_millis(150)),
        )
    }
}

const PREFIX: &str = "fjordcut://feedback/";
pub(super) fn uri(project: &Path) -> String {
    format!(
        "{PREFIX}{}",
        utf8_percent_encode(&project.to_string_lossy(), NON_ALPHANUMERIC)
    )
}

impl Server {
    pub(super) fn get_feedback(&mut self, id: &Value, raw: Value) -> Result<Option<Vec<Value>>> {
        let args: Get = serde_json::from_value(raw)?;
        args.validate()?;
        let s = self.read(&args.project)?;
        let delay = args.wait_ms.unwrap_or(0);
        if delay == 0 || s.project.feedback.iter().any(|n| args.matches(n)) {
            return output(&s, &args).map(Some);
        }
        ensure!(
            self.events.waits.len() < 4 && !self.events.waits.iter().any(|w| w.id == *id),
            "Too many concurrent waits"
        );
        let signal = listen(&self.path(&args.project, false)?);
        self.events.waits.push(Pending {
            id: id.clone(),
            inode: s.inode,
            args,
            until: Instant::now() + Duration::from_millis(delay.into()),
            _signal: signal,
        });
        Ok(None)
    }

    fn inode_of(&self, project: &Path) -> Result<u64> {
        Ok(crate::files::identity_at(&self.path(project, false)?)?)
    }

    pub(super) fn resource(&mut self, method: &str, params: &Value) -> Result<Value> {
        if method == "resources/list" {
            // Avoid enumerating a media tree or exposing every file on connect.
            return Ok(json!({"resources":[]}));
        }
        if method == "resources/templates/list" {
            return Ok(
                json!({"resourceTemplates":[{"name":"Fjordcut feedback","uriTemplate":format!("{PREFIX}{{project}}"),
                "description":"Open review notes for a percent-encoded relative .fjord path","mimeType":"application/json"}]}),
            );
        }
        let link = params["uri"].as_str().context("Missing URI")?;
        let path = PathBuf::from(
            percent_decode_str(link.strip_prefix(PREFIX).context("Unknown resource")?)
                .decode_utf8()?
                .as_ref(),
        );
        if method == "resources/unsubscribe" {
            self.events.subscriptions.remove(link);
            return Ok(json!({}));
        }
        let s = self.read(&path)?;
        if method == "resources/subscribe" {
            ensure!(
                self.events.subscriptions.contains_key(link)
                    || self.events.subscriptions.len() < 16,
                "Subscription limit"
            );
            self.events
                .subscriptions
                .insert(link.into(), (path, s.inode));
            return Ok(json!({}));
        }
        let info = page(
            &s,
            &Get {
                project: path,
                ..Get::default()
            },
        )?;
        Ok(
            json!({"contents":[{"uri":link,"mimeType":"application/json","text":serde_json::to_string(&info)?}]}),
        )
    }

    /// Run on the same thread as normal dispatch. Never interleave writes or
    /// hold a project lock while waiting. Other tools and ping remain available.
    // Do not queue validated replies. The user may revoke a share while
    // writing the previous reply, even when both waits saw the same note.
    pub(super) fn emit_changes(&mut self, mut emit: impl FnMut(Value) -> Result<()>) -> Result<()> {
        for mut w in std::mem::take(&mut self.events.waits) {
            let result = (|| -> Result<Option<Vec<Value>>> {
                if let Some(desktop) = &self.desktop {
                    desktop.verify(&w.args.project)?;
                }
                let expired = Instant::now() >= w.until;
                if !expired && self.inode_of(&w.args.project)? == w.inode {
                    return Ok(None);
                }
                let s = self.read(&w.args.project)?;
                w.inode = s.inode;
                if !expired && !s.project.feedback.iter().any(|n| w.args.matches(n)) {
                    return Ok(None);
                }
                output(&s, &w.args).map(Some)
            })();
            let value = match self.checked_desktop_reply(result) {
                Ok(None) => {
                    self.events.waits.push(w);
                    continue;
                }
                Ok(Some(parts)) => json!({"content":parts,"isError":false}),
                Err(err) => {
                    json!({"isError":true,"content":[{"type":"text","text":format!("{err:#}")}]})
                }
            };
            emit(json!({"jsonrpc":"2.0","id":w.id,"result":value}))?;
        }
        let mut subs = std::mem::take(&mut self.events.subscriptions);
        for (link, (path, old)) in &mut subs {
            let ino = self.inode_of(path).unwrap_or(0);
            if ino != *old {
                *old = ino;
                emit(
                    json!({"jsonrpc":"2.0","method":"notifications/resources/updated","params":{"uri":link}}),
                )?;
            }
        }
        self.events.subscriptions = subs;
        Ok(())
    }
}
