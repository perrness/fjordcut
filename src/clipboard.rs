//! Copy actual editing decisions, not rendered pixels. A bundle is kept
//! inside one editor or MCP session. Across projects remap every source
//! (including the camera LUT) by path and allocate fresh timeline IDs.
use crate::{language::tr, model::*};
use anyhow::{Context, Result, ensure};
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
pub struct Bundle {
    clips: Vec<Clip>,
    sounds: Vec<Sound>,
    overlays: Vec<Overlay>,
    hidden_layers: HashSet<Id>,
    media: Vec<Media>,
    start: Ms,
    after: Ms,
}

fn selection(ids: &[Id]) -> Result<HashSet<Id>> {
    let unique: HashSet<_> = ids.iter().copied().collect();
    ensure!(
        !unique.is_empty() && unique.len() == ids.len(),
        tr(
            "Velg ett eller flere ulike elementer",
            "Select one or more distinct items"
        )
    );
    Ok(unique)
}

fn missing() -> &'static str {
    tr(
        "Et valgt element finnes ikke på tidslinjen",
        "A selected item is missing from the timeline",
    )
}

impl Project {
    // A shared path can point to a different recording in the destination's
    // saved library. Merge credits only for a known match, keeping its local
    // ID and category even if it was originally imported by hand.
    fn pasted_source(&mut self, source: &Media) -> Result<Id> {
        // Two movies can own separate downloads of the same song. Retain
        // the destination's local file. Validation below checks that every
        // pasted trim still fits its duration, including platform rounding.
        if let Some(credit) = &source.freetouse
            && let Some(local) = crate::music::catalog::imported(self, &credit.track_id)
        {
            ensure!(
                source.sample.is_some() && local.sample == source.sample,
                tr(
                    "Filmen har en annen versjon av låten. Velg låten fra biblioteket.",
                    "This movie has another version of the song. Choose it from the library."
                )
            );
            return Ok(local.id);
        }
        let Some(old) = self.media.iter_mut().find(|m| m.path == source.path) else {
            return Ok(self.import(source.clone()));
        };
        if old.freetouse.is_some() || source.freetouse.is_some() {
            ensure!(
                old.kind == source.kind
                    && old.sample.is_some()
                    && old.sample == source.sample
                    && old
                        .freetouse
                        .as_ref()
                        .zip(source.freetouse.as_ref())
                        .is_none_or(|(a, b)| a.track_id == b.track_id),
                tr(
                    "Filmen bruker samme filsti til en annen låt. Koble til originalen før du limer inn.",
                    "This movie uses the same path for a different song. Relink the original before pasting."
                )
            );
            if old.freetouse.is_none() {
                old.freetouse.clone_from(&source.freetouse);
            }
        }
        Ok(old.id)
    }

    pub fn remove_items(&mut self, ids: &[Id]) -> Result<()> {
        let set = selection(ids)?;
        self.check_selection(&set)?;
        let count = self.clips.iter().filter(|c| set.contains(&c.id)).count()
            + self.sounds.iter().filter(|a| set.contains(&a.id)).count()
            + self.overlays.iter().filter(|o| set.contains(&o.id)).count();
        ensure!(count == set.len(), missing());
        let before = self.clips.len();
        self.clips.retain(|c| !set.contains(&c.id));
        if before != self.clips.len() {
            Self::release_spans(&mut self.clips);
        }
        self.sounds.retain(|a| !set.contains(&a.id));
        self.overlays.retain(|o| !set.contains(&o.id));
        Ok(())
    }
}

impl Bundle {
    pub fn capture(p: &Project, ids: &[Id]) -> Result<Self> {
        let set = selection(ids)?;
        let mut start = DAY;
        let mut after = 0;
        let mut sources = HashSet::new();
        let mut clips = vec![];
        for (ms, c) in p.positions().filter(|(_, c)| set.contains(&c.id)) {
            start = start.min(ms);
            after = ms + c.duration();
            sources.insert(c.media);
            sources.extend(c.grade.lut);
            clips.push(c.clone());
        }
        let mut sounds = vec![];
        for a in p.sounds.iter().filter(|a| set.contains(&a.id)) {
            start = start.min(a.at_ms);
            if clips.is_empty() {
                after = after.max(a.at_ms + a.duration());
            }
            sources.insert(a.media);
            sounds.push(a.clone());
        }
        let mut overlays = vec![];
        for o in p.overlays.iter().filter(|o| set.contains(&o.id)) {
            start = start.min(o.at_ms);
            if clips.is_empty() {
                after = after.max(o.at_ms + o.duration_ms);
            }
            sources.extend(o.media);
            sources.extend(o.grade.and_then(|g| g.lut));
            overlays.push(o.clone());
        }
        ensure!(
            clips.len() + sounds.len() + overlays.len() == set.len(),
            missing()
        );
        let media = p
            .media
            .iter()
            .filter(|m| sources.contains(&m.id))
            .cloned()
            .collect();
        Ok(Self {
            clips,
            sounds,
            overlays,
            hidden_layers: p.hidden_layers(),
            media,
            start,
            after,
        })
    }

    pub fn has_grade(&self) -> bool {
        !self.clips.is_empty() || self.overlays.iter().any(|o| o.grade.is_some())
    }

    pub fn start(&self) -> Ms {
        self.start
    }

    pub(crate) fn paste_in_editor(
        &self,
        p: &mut Project,
        at: Option<Ms>,
        target: Option<Id>,
    ) -> Result<Vec<Id>> {
        let (next, ids) = self.pasted(p, at.unwrap_or_else(|| self.duplicate_at(p)), target)?;
        // Either library can supply the credit. Check the mapped sources
        // before changing the editor state, including unsaved edits.
        next.check_placements(&p.sounds)?;
        *p = next;
        Ok(ids)
    }

    // If an item has been trimmed, faded, graded or mixed, retain those
    // choices. Video ripples, sound and graphics already in the film stay
    // at their timeline times. A failure leaves the destination untouched.
    pub fn paste(&self, p: &mut Project, at: Ms) -> Result<Vec<Id>> {
        self.paste_to(p, at, None)
    }

    /// The selected track anchors the first copied group. Hidden groups
    /// always keep their own hidden track, even with a visible target.
    pub fn paste_to(&self, p: &mut Project, at: Ms, target: Option<Id>) -> Result<Vec<Id>> {
        let (next, ids) = self.pasted(p, at, target)?;
        *p = next;
        Ok(ids)
    }

    fn pasted(&self, p: &Project, at: Ms, target: Option<Id>) -> Result<(Project, Vec<Id>)> {
        let end = p.duration();
        ensure!(
            (0..=end).contains(&at) && (!self.clips.is_empty() || at < end || end == 0),
            tr(
                "Sett spillehodet der elementene skal inn",
                "Position the playhead inside the movie"
            )
        );
        let mut next = p.clone();
        if let Some(row) = target {
            next.editable_layer(row)?;
        }
        let mut ids = Vec::new();
        let mut mapping = HashMap::new();
        for m in &self.media {
            mapping.insert(m.id, next.pasted_source(m)?);
        }
        let lookup = |id: Id| {
            mapping
                .get(&id)
                .copied()
                .context(tr("Kilden mangler", "Missing source"))
        };
        if !self.clips.is_empty() {
            let index = if at == end {
                next.clips.len()
            } else {
                let (index, (start, _)) = next
                    .positions()
                    .enumerate()
                    .find(|(_, (t, c))| at < *t + c.duration())
                    .context(missing())?;
                if start == at {
                    index
                } else {
                    next.split(at)?;
                    index + 1
                }
            };
            let mut clips = self.clips.clone();
            for c in &mut clips {
                c.id = next.id();
                ids.push(c.id);
                c.media = lookup(c.media)?;
                c.grade.lut = c.grade.lut.map(lookup).transpose()?;
            }
            next.clips.splice(index..index, clips);
            Project::release_spans(&mut next.clips);
        }
        for mut a in self.sounds.iter().cloned() {
            a.id = next.id();
            ids.push(a.id);
            a.media = lookup(a.media)?;
            a.at_ms += at - self.start;
            next.sounds.push(a);
        }
        // Items arrive in paint order, grouped by source layer. Map each
        // group once, even when adjacent clips would fit on the same row.
        for (index, group) in self
            .overlays
            .chunk_by(|a, b| a.layer_id == b.layer_id)
            .enumerate()
        {
            let mut items = group.to_vec();
            for o in &mut items {
                o.media = o.media.map(lookup).transpose()?;
                if let Some(g) = &mut o.grade {
                    g.lut = g.lut.map(lookup).transpose()?;
                }
                o.at_ms += at - self.start;
            }
            let first = &items[0];
            let text = first.text.is_some();
            // A hidden group needs its own row. Reusing a destination
            // row would also hide unrelated items already on it.
            let row = if self.hidden_layers.contains(&first.layer_id) {
                let row = next.new_layer(text);
                next.hide_layer(row, true)?;
                row
            } else if index == 0 {
                target.unwrap_or_else(|| next.insertion_layer(text, first.at_ms, first.duration_ms))
            } else {
                next.new_layer(text)
            };
            ids.extend(next.copy_overlays(items, row)?);
        }
        next.validate()?;
        #[cfg(windows)]
        if self.overlays.len() > 1 {
            // A paste into a lower track interleaves new and existing items.
            let pasted: HashSet<_> = ids.iter().copied().collect();
            crate::media::windows::place_layers(&mut next, |item, _| pasted.contains(&item));
        }
        Ok((next, ids))
    }

    fn duplicate_at(&self, p: &Project) -> Ms {
        // When a sound or title already reaches the end, place the copy
        // on another lane at its original time so it is still selectable.
        if self.clips.is_empty() && self.after >= p.duration() {
            self.start
        } else {
            self.after
        }
    }

    pub fn duplicate(&self, p: &mut Project) -> Result<Vec<Id>> {
        self.paste(p, self.duplicate_at(p))
    }

    pub fn paste_grade(&self, p: &mut Project, ids: &[Id]) -> Result<()> {
        let targets = selection(ids)?;
        p.check_selection(&targets)?;
        let mut grade = self
            .clips
            .first()
            .map(|c| c.grade)
            .or_else(|| self.overlays.iter().find_map(|o| o.grade))
            .context(tr("Kopier en video først", "Copy a video first"))?;
        let mut next = p.clone();
        if let Some(id) = grade.lut {
            let lut = self
                .media
                .iter()
                .find(|m| m.id == id)
                .context(tr("Kamera-LUT mangler", "Missing camera LUT"))?;
            grade.lut = Some(next.import(lut.clone()));
        }
        let mut count = 0;
        for c in &mut next.clips {
            if targets.contains(&c.id) {
                c.grade = grade;
                count += 1;
            }
        }
        for o in &mut next.overlays {
            if targets.contains(&o.id) && o.grade.is_some() {
                o.grade = Some(grade);
                count += 1;
            }
        }
        ensure!(
            count == targets.len(),
            tr("Velg bare videoklipp", "Select video clips only")
        );
        next.validate()?;
        *p = next;
        Ok(())
    }
}
