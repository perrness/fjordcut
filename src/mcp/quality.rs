//! Check every clip in modest pages. Keep images on the Mac unless the
//! caller asks for one sheet of exceptions. These are review cues, never
//! reasons to make an automatic correction or discard a shot.
use super::{Result, Value, ensure, footage, json};
use crate::{media, model::*, scopes, store::Snapshot};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
struct Finding {
    id: Id,
    ms: Ms,
    flags: Vec<&'static str>,
    luma_pct: f32,
    #[serde(skip)]
    jpeg: String,
    #[serde(skip)]
    priority: u32,
}

impl Finding {
    fn flag(&mut self, name: &'static str, weight: u32) {
        self.flags.push(name);
        self.priority += weight;
    }
}

pub(super) fn review(
    snap: &Snapshot,
    start: usize,
    bypass: bool,
    sheet: bool,
) -> Result<(Value, Option<String>)> {
    let p = &snap.project;
    ensure!(start < p.clips.len(), "Choose a clip index inside the film");
    let _activity = media::Activity::analysis();
    let begun = std::time::Instant::now();
    let mut end = (start + 50).min(p.clips.len());
    let scene = media::Scene::new(p, 180, bypass)?;
    let mut counts = BTreeMap::<_, usize>::new();
    let mut findings = Vec::new();
    let mut previous = None;
    // Include the preceding shot just for comparisons at page boundaries.
    for (index, (at, clip)) in p
        .positions()
        .enumerate()
        .take(end)
        .skip(start.saturating_sub(1))
    {
        // Yield a shorter page when decoding large sources on a busy Mac.
        // Always cover at least one new clip and preserve page continuity.
        if index > start && begun.elapsed() >= std::time::Duration::from_secs(15) {
            end = index;
            break;
        }
        let ms = at + clip.duration() / 2;
        let jpeg = scene.frame(ms)?;
        let frame = media::decode(&jpeg)?;
        let light = scopes::metrics(&frame);
        let y = light.mean_luma_pct;
        let signature = footage::signature(&frame);
        let prior = previous.replace((y, signature));
        if index < start {
            continue;
        }
        let mut row = Finding {
            id: clip.id,
            ms,
            flags: Vec::new(),
            luma_pct: y,
            jpeg,
            priority: 0,
        };
        if y < 8. || light.near_black_pct >= 80. {
            row.flag("dark", 100);
        }
        if y > 93. || light.near_white_pct >= 20. {
            row.flag("bright", 100);
        } else if light.clipped_high_rgb_pct.into_iter().any(|v| v >= 25.) {
            row.flag("channel_clip", 25);
        }
        if clip.duration() < 250 {
            row.flag("short", 60);
        }
        if let Some((luma, sig)) = prior {
            if (y - luma).abs() >= 32. {
                row.flag("luma_jump", 30);
            }
            if footage::difference(&signature, &sig) < 0.009 {
                row.flag("similar", 10);
            }
        }
        if !row.flags.is_empty() {
            for &name in &row.flags {
                *counts.entry(name).or_default() += 1;
            }
            findings.push(row);
        }
    }
    let total = findings.len();
    findings.sort_by_key(|f| std::cmp::Reverse(f.priority));
    findings.truncate(6);
    let jpeg = if sheet && !findings.is_empty() {
        let refs = findings
            .iter()
            .enumerate()
            .map(|(i, f)| (i + 1, f.ms, f.jpeg.as_str()))
            .collect::<Vec<_>>();
        Some(footage::sheet(&refs)?)
    } else {
        None
    };
    let info = json!({"revision":snap.revision,"checked":end-start,"flagged":total,"counts":counts,
        "worst":super::wire(&findings)?,"next_offset":(end<p.clips.len()).then_some(end)});
    Ok((info, jpeg))
}
