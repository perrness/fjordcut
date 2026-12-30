//! Timeline operations shared by the editor and the MCP server.
use crate::{language::tr, model::*};
use anyhow::{Context, Result, ensure};

fn marker_time(time: Ms, end: Ms) -> Result<()> {
    ensure!(
        (0..=end).contains(&time),
        tr(
            "Velg et punkt på tidslinjen",
            "Choose a point on the timeline"
        )
    );
    Ok(())
}

impl Marker {
    pub(crate) fn validate(&self) -> Result<()> {
        marker_time(self.at_ms, DAY)?;
        ensure!(
            self.label.chars().count() <= 120 && !self.label.chars().any(char::is_control),
            tr(
                "Bruk én linje på opptil 120 tegn",
                "Use one line of up to 120 characters"
            )
        );
        Ok(())
    }
}

impl Project {
    /// There is at most one note at a particular time. Shortening the film
    /// keeps later notes so the list can recover them even after a recut.
    pub fn set_marker(&mut self, at_ms: Ms, label: &str) -> Result<Id> {
        marker_time(at_ms, self.duration())?;
        let mut marker = Marker {
            id: 0,
            at_ms,
            label: label.trim().into(),
        };
        marker.validate()?;
        match self.markers.binary_search_by_key(&at_ms, |m| m.at_ms) {
            Ok(i) => {
                self.markers[i].label = marker.label;
                Ok(self.markers[i].id)
            }
            Err(i) => {
                let id = self.id();
                marker.id = id;
                self.markers.insert(i, marker);
                Ok(id)
            }
        }
    }

    pub fn move_marker(&mut self, id: Id, at_ms: Ms) -> Result<()> {
        marker_time(at_ms, self.duration())?;
        ensure!(
            !self.markers.iter().any(|m| m.at_ms == at_ms && m.id != id),
            tr(
                "Det finnes allerede et merke her",
                "There is already a marker here"
            )
        );
        let m = self
            .markers
            .iter_mut()
            .find(|m| m.id == id)
            .context(tr("Ukjent merke", "Unknown marker"))?;
        m.at_ms = at_ms;
        self.markers.sort_unstable_by_key(|m| m.at_ms);
        Ok(())
    }

    /// Split a single item. Preserve the outer fades, layer order and the
    /// phase of a looping graphic. All checks happen before allocating an ID.
    pub fn split_item(&mut self, id: Id, at: Ms) -> Result<Id> {
        let inside = tr(
            "Plasser spillehodet inne i valgt klipp",
            "Position the playhead inside the selected clip",
        );
        ensure!((0..DAY).contains(&at), inside);
        if let Some(i) = self.sounds.iter().position(|a| a.id == id) {
            let mut right = self.sounds[i].clone();
            ensure!(
                at > right.at_ms && at < right.at_ms + right.duration(),
                inside
            );
            right.in_ms += at - right.at_ms;
            right.at_ms = at;
            right.id = self.id();
            right.fade_in_ms = 0;
            right.fade_out_ms = right.fade_out_ms.min(right.duration());
            let left = &mut self.sounds[i];
            left.out_ms = right.in_ms;
            left.fade_out_ms = 0;
            left.fade_in_ms = left.fade_in_ms.min(left.duration());
            let created = right.id;
            self.split_notes(id, created, right.in_ms);
            self.sounds.insert(i + 1, right);
            return Ok(created);
        }
        if let Some(i) = self.overlays.iter().position(|o| o.id == id) {
            self.check_unlocked(id)?;
            let mut right = self.overlays[i].clone();
            let elapsed = at - right.at_ms;
            ensure!(elapsed > 0 && elapsed < right.duration_ms, inside);
            if let Some(src) = right.media
                && let media = self.media(src)?
                && media.kind == Kind::Gif
            {
                right.offset_ms = (right.offset_ms + elapsed) % media.duration_ms;
            }
            if right.grade.is_some() {
                #[cfg(windows)]
                {
                    right.layer_start = crate::media::windows::LayerTrim::capture(self, id)
                        .and_then(|trim| trim.input_at(at));
                }
                right.offset_ms += elapsed;
            }
            right.duration_ms -= elapsed;
            right.at_ms = at;
            right.id = self.id();
            right.fade_in_ms = 0;
            right.fade_out_ms = right.fade_out_ms.min(right.duration_ms);
            let left = &mut self.overlays[i];
            left.duration_ms = elapsed;
            left.fade_out_ms = 0;
            left.fade_in_ms = left.fade_in_ms.min(left.duration_ms);
            let created = right.id;
            self.split_notes(
                id,
                created,
                if right.grade.is_some() {
                    right.offset_ms
                } else {
                    elapsed
                },
            );
            self.overlays.insert(i + 1, right);
            return Ok(created);
        }
        ensure!(self.clip_at(at).is_some_and(|(_, c)| c.id == id), inside);
        self.split(at)
    }
}
