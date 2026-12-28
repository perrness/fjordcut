//! Audition on a disposable copy of the project. Accepting applies exactly
//! the same placement in one undo step.
use crate::{language::tr, model::*};
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Song {
    pub media: Id,
    /// Start on the timeline. Omit when replacing an existing music item.
    pub at_ms: Option<Ms>,
    /// Defaults to the existing in point for the same source, otherwise zero.
    pub in_ms: Option<Ms>,
    pub duration_ms: Option<Ms>,
    pub volume: Option<f64>,
    /// Explicitly replace only this music item. Preserves its position and fades.
    pub replace_id: Option<Id>,
}

impl Song {
    pub(crate) fn initial_offset(media: Id, existing: Option<&Sound>) -> Ms {
        existing.filter(|s| s.media == media).map_or(0, |s| s.in_ms)
    }

    pub fn apply(&self, p: &mut Project) -> Result<Id> {
        let m = p.media(self.media)?;
        ensure!(
            m.kind == Kind::Audio && m.has_audio,
            tr("Velg en lydfil", "Select an audio file")
        );
        let len = m.duration_ms;
        let existing = if let Some(id) = self.replace_id {
            ensure!(
                self.at_ms.is_none(),
                tr(
                    "Velg enten tidspunkt eller låt som skal byttes",
                    "Supply at_ms or replace_id"
                )
            );
            let item = p
                .sounds
                .iter()
                .find(|a| a.id == id)
                .context(tr("Ukjent lydklipp", "Unknown audio item"))?;
            ensure!(
                p.media(item.media)?.music,
                tr(
                    "Velg et musikkspor å bytte",
                    "Choose a music item to replace"
                )
            );
            Some(item.clone())
        } else {
            None
        };
        let input = self
            .in_ms
            .unwrap_or_else(|| Self::initial_offset(self.media, existing.as_ref()));
        ensure!(
            (0..len).contains(&input),
            tr(
                "Startpunktet må være i låten",
                "Source in must be inside the song"
            )
        );
        let start = existing
            .as_ref()
            .map_or(self.at_ms.unwrap_or(0), |s| s.at_ms);
        let end = p.duration();
        ensure!(
            (0..end).contains(&start),
            tr(
                "Velg et punkt inne i filmen",
                "Choose a point within the movie"
            )
        );
        // A sound already on the timeline may extend past the final video
        // frame. Preserve its original tail on a level-only adjustment.
        let available = if self.duration_ms.is_none()
            && existing
                .as_ref()
                .is_some_and(|s| s.media == self.media && s.in_ms == input)
        {
            len - input
        } else {
            (len - input).min(end - start)
        };
        let span = self.duration_ms.unwrap_or_else(|| {
            existing
                .as_ref()
                .map_or(available, |x| available.min(x.duration()))
        });
        ensure!(
            (1..=available).contains(&span),
            tr(
                "Låten eller filmen er for kort",
                "The song or movie is too short"
            )
        );
        let level = self
            .volume
            .unwrap_or_else(|| existing.as_ref().map_or(0.25, |x| x.volume));
        ensure!(
            (0.0..=1.).contains(&level),
            tr("Volum må være 0–1", "Volume must be 0–1")
        );
        let fade_in_ms = existing.as_ref().map_or(0, |a| a.fade_in_ms.min(span));
        let fade_out_ms = existing
            .as_ref()
            .map_or(0, |a| a.fade_out_ms.min(span - fade_in_ms));
        p.classify(self.media, true)?;
        let id = existing.as_ref().map_or_else(|| p.id(), |a| a.id);
        let item = Sound {
            id,
            media: self.media,
            at_ms: start,
            in_ms: input,
            out_ms: input + span,
            volume: level,
            fade_in_ms,
            fade_out_ms,
        };
        if let Some(i) = p.sounds.iter().position(|x| x.id == id) {
            p.sounds[i] = item;
        } else {
            p.sounds.push(item);
        }
        Ok(id)
    }
}
