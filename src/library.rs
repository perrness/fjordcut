//! Views of the project library. Sorting never changes the edit.
use crate::language::tr;
use crate::model::*;
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    #[default]
    All,
    Video,
    Sound,
    Music,
    Text,
    Graphics,
    Lut,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Added,
    Name,
    Duration,
    Timeline,
}

impl Category {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Video,
        Self::Sound,
        Self::Music,
        Self::Text,
        Self::Graphics,
        Self::Lut,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => tr("Alt", "All"),
            Self::Video => "Video",
            Self::Music => tr("Musikk", "Music"),
            Self::Sound => tr("Lyd", "Audio"),
            Self::Text => tr("Tekst", "Text"),
            Self::Graphics => tr("Grafikk", "Graphics"),
            Self::Lut => "LUT",
        }
    }
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Self::Added => tr("Lagt til", "Added"),
            Self::Name => tr("Navn", "Name"),
            Self::Duration => tr("Varighet", "Duration"),
            Self::Timeline => tr("På tidslinjen", "On timeline"),
        }
    }
}

impl Media {
    pub(crate) fn display_name(&self) -> String {
        self.freetouse.as_ref().map_or_else(
            || self.name().into(),
            |c| format!("{} – {}", c.title, c.artists),
        )
    }

    pub fn category(&self) -> Category {
        match self.kind {
            Kind::Audio if self.music => Category::Music,
            Kind::Audio => Category::Sound,
            Kind::Gif | Kind::Image => Category::Graphics,
            Kind::Lut => Category::Lut,
            Kind::Video => Category::Video,
        }
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub id: Id,
    pub category: Category,
    pub name: String,
    pub duration_ms: Ms,
    pub first_use_ms: Option<Ms>,
    /// The item at first_use_ms, even for out-of-order or repeated inserts.
    pub first_item_id: Option<Id>,
}

impl Project {
    pub fn classify(&mut self, id: Id, music: bool) -> Result<()> {
        let m = self
            .media
            .iter_mut()
            .find(|x| x.id == id)
            .context(tr("Ukjent lydfil", "Unknown audio file"))?;
        ensure!(
            m.kind == Kind::Audio,
            tr("Velg en lydfil", "Choose an audio file")
        );
        m.music = music;
        Ok(())
    }

    pub fn library(
        &self,
        category: Category,
        sort: Sort,
        reverse: bool,
        search: &str,
    ) -> Vec<Entry> {
        let mut used = std::collections::HashMap::<Id, (Ms, Id)>::new();
        let mut mark = |id: Id, at: Ms, item: Id| {
            let first = used.entry(id).or_insert((at, item));
            if at < first.0 {
                *first = (at, item);
            }
        };
        for (at, c) in self.positions() {
            mark(c.media, at, c.id);
            if let Some(lut) = c.grade.lut {
                mark(lut, at, c.id);
            }
        }
        for a in &self.sounds {
            mark(a.media, a.at_ms, a.id);
        }
        for o in &self.overlays {
            if let Some(m) = o.media {
                mark(m, o.at_ms, o.id);
            }
            if let Some(lut) = o.grade.and_then(|g| g.lut) {
                mark(lut, o.at_ms, o.id);
            }
        }
        let files = self.media.iter().map(|m| Entry {
            id: m.id,
            category: m.category(),
            name: m.display_name(),
            duration_ms: m.duration_ms,
            first_use_ms: used.get(&m.id).map(|x| x.0),
            first_item_id: used.get(&m.id).map(|x| x.1),
        });
        let texts = self.overlays.iter().filter_map(|o| {
            Some(Entry {
                id: o.id,
                name: o.text.clone()?,
                category: Category::Text,
                duration_ms: o.duration_ms,
                first_use_ms: Some(o.at_ms),
                first_item_id: Some(o.id),
            })
        });
        let query = search.trim().to_lowercase();
        let mut list: Vec<_> = files
            .chain(texts)
            .filter(|e| {
                (category == Category::All || e.category == category)
                    && (query.is_empty() || e.name.to_lowercase().contains(&query))
            })
            .collect();
        match sort {
            Sort::Added => list.sort_by_key(|e| e.id),
            Sort::Name => list.sort_by_cached_key(|e| e.name.to_lowercase()),
            Sort::Duration => list.sort_by_key(|e| e.duration_ms),
            Sort::Timeline => list.sort_by_key(|e| e.first_use_ms.unwrap_or(Ms::MAX)),
        }
        if reverse {
            list.reverse();
        }
        list
    }
}
