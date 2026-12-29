//! Music placements, source attribution and the optional online catalogue.
pub(crate) mod catalog;
use crate::{language::tr, model::*};
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Seek,
    path::Path,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Credit {
    pub track_id: String,
    pub title: String,
    pub artists: String,
}

impl Credit {
    pub(crate) fn valid(&self) -> bool {
        catalog::valid_id(&self.track_id)
            && [&self.title, &self.artists].iter().all(|value| {
                !value.trim().is_empty()
                    && value.len() <= 512
                    && !value.chars().any(char::is_control)
            })
    }

    pub(crate) fn text(&self) -> String {
        format!(
            "Music from Free To Use\n{}\n{} by {}",
            catalog::SOURCE,
            self.title,
            self.artists
        )
    }
}

/// A decoder may start long after the scene was prepared. Carry the
/// expected original with the track and check the handle actually decoded.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct MusicSource {
    title: String,
    sample: Option<(u64, u32)>,
}

impl MusicSource {
    pub(crate) fn open(&self, path: &Path) -> Result<File> {
        let changed = || {
            crate::language::translated!(
                "Filen for «{}» er endret eller mangler. Koble til den opprinnelige låten igjen.",
                "The file for ‘{}’ changed or is missing. Relink the original song.",
                self.title
            )
        };
        #[cfg(windows)]
        crate::files::local_source(path).with_context(changed)?;
        let mut file =
            crate::files::regular(path, File::options().read(true)).with_context(changed)?;
        let sample = crate::relink::sample_file(&mut file).with_context(changed)?;
        ensure!(Some(sample) == self.sample, changed());
        file.rewind()?;
        Ok(file)
    }
}

impl Media {
    pub(crate) fn music_source(&self) -> Option<MusicSource> {
        self.freetouse.as_ref().map(|c| MusicSource {
            title: c.title.clone(),
            sample: self.sample,
        })
    }

    pub(crate) fn check_music_source(&self) -> Result<()> {
        if let Some(song) = self.music_source() {
            song.open(&self.path)?;
        }
        Ok(())
    }
}

impl Project {
    /// Check only changed audible placements, even before a rough cut has
    /// pictures. Unused alternatives and unrelated media must not block edits.
    pub(crate) fn check_placements(&self, before: &[Sound]) -> Result<()> {
        if self.sounds == before || !self.media.iter().any(|m| m.freetouse.is_some()) {
            return Ok(());
        }
        let original: HashMap<_, _> = before.iter().map(|s| (s.id, s)).collect();
        let chosen: HashSet<_> = self
            .sounds
            .iter()
            .filter(|s| s.volume > 0. && original.get(&s.id) != Some(s))
            .map(|s| s.media)
            .collect();
        for m in self.media.iter().filter(|m| chosen.contains(&m.id)) {
            m.check_music_source()?;
        }
        Ok(())
    }

    /// Moves, trims and splits keep the original volume. Muted items can
    /// still be edited while the original is offline.
    pub(crate) fn check_item_music(&self, id: Id) -> Result<()> {
        if let Some(sound) = self.sounds.iter().find(|s| s.id == id && s.volume > 0.) {
            self.media(sound.media)?.check_music_source()?;
        }
        Ok(())
    }

    fn credited_sounds(
        &self,
        window: std::ops::Range<Ms>,
    ) -> impl Iterator<Item = (Ms, &Media, &Credit)> {
        self.sounds
            .iter()
            .filter(move |s| {
                s.volume > 0. && s.at_ms < window.end && s.at_ms + s.duration() > window.start
            })
            .filter_map(|s| {
                let media = self.media(s.media).ok()?;
                Some((s.at_ms, media, media.freetouse.as_ref()?))
            })
    }

    pub(crate) fn check_music(&self, window: std::ops::Range<Ms>) -> Result<()> {
        if window.is_empty() || !self.media.iter().any(|m| m.freetouse.is_some()) {
            return Ok(());
        }
        let mut seen = HashSet::new();
        for (_, media, _) in self.credited_sounds(window) {
            if seen.insert(media.id) {
                media.check_music_source()?;
            }
        }
        Ok(())
    }

    pub fn check_export_music(&self, codec: Codec) -> Result<()> {
        if codec != Codec::Gif {
            self.check_music(0..self.duration())?;
        }
        Ok(())
    }

    /// Match the sound inclusion rules in the render plan. List each recording
    /// once in playback order, including one reclassified as a sound effect.
    pub fn music_credits(&self, codec: Codec) -> Option<String> {
        if codec == Codec::Gif || !self.media.iter().any(|m| m.freetouse.is_some()) {
            return None;
        }
        let mut songs = self.credited_sounds(0..self.duration()).collect::<Vec<_>>();
        songs.sort_by_key(|s| s.0);
        let mut seen = HashSet::new();
        let mut credits = None;
        for (_, _, song) in songs {
            if seen.insert(&song.track_id) {
                match &mut credits {
                    None => credits = Some(song.text()),
                    Some(text) => text.push_str(&format!("\n{} by {}", song.title, song.artists)),
                }
            }
        }
        credits
    }

    /// Fit a chosen sequence to a movie or to a planned rough cut. Do not
    /// repeat the last song or silently leave a gap if the choices run out.
    pub fn music_sequence(
        &mut self,
        media_ids: &[Id],
        at: Ms,
        duration: Option<Ms>,
        volume: f64,
        fade: Ms,
    ) -> Result<Vec<Id>> {
        ensure!(
            (1..=64).contains(&media_ids.len()) && (0..DAY).contains(&at),
            tr(
                "Velg 1–64 låter og et gyldig startpunkt",
                "Choose 1–64 songs and a valid start"
            )
        );
        let duration = duration.unwrap_or_else(|| self.duration() - at);
        ensure!(
            (1..=DAY - at).contains(&duration)
                && (0.0..=1.).contains(&volume)
                && (0..=DAY).contains(&fade),
            tr(
                "Ugyldig lengde, volum eller toning",
                "Invalid duration, volume or fade"
            )
        );
        let end = at + duration;
        let mut plan = vec![];
        let mut cursor = at;
        for &media in media_ids {
            if cursor == end {
                break;
            }
            let m = self.media(media)?;
            ensure!(
                m.has_audio && m.kind == Kind::Audio,
                tr("Velg en lydfil", "Select an audio file")
            );
            let length = m.duration_ms.min(end - cursor);
            plan.push((media, cursor, length));
            cursor += length;
        }
        ensure!(
            !self.sounds.iter().any(|s| s.at_ms < end
                && s.at_ms + s.duration() > at
                && s.volume > 0.
                && self
                    .media(s.media)
                    .is_ok_and(|m| m.music || plan.iter().any(|&(id, _, _)| id == m.id))),
            tr(
                "Det er allerede musikk her",
                "This range already contains music"
            )
        );

        ensure!(
            cursor == end,
            crate::language::translated!(
                "Mangler {} ms musikk. Velg flere låter.",
                "Need {} ms more music. Choose more songs.",
                end - cursor
            )
        );
        let mut ids = vec![];
        for (media, start, length) in plan {
            self.classify(media, true)?;
            ids.push(self.add_sound(media, start, 0, Some(length))?);
            let item = self.sounds.last_mut().unwrap();
            item.volume = volume;
            item.fade_in_ms = fade.min(length / 2);
            item.fade_out_ms = item.fade_in_ms;
        }
        Ok(ids)
    }
}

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
