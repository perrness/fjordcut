//! Find original media after moving a project. Media IDs, in/out points,
//! grades and music classification survive. Nothing is written to a source.
use crate::{
    language::{tr, translated},
    media,
    model::*,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, HashSet},
    fs::{File, read_dir},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// A cheap check for common file mix-ups. This is not a full-file digest.
pub(crate) fn sample(path: &Path) -> std::io::Result<(u64, u32)> {
    let mut reader = File::open(path)?;
    let len = reader.metadata()?.len();
    let mut hash = crc32fast::Hasher::new();
    let mut buf = [0; 16 * 1024];
    let count = buf.len().min(len as usize);
    let last = len - count as u64;
    for from in [0, last / 2, last] {
        reader.seek(SeekFrom::Start(from))?;
        reader.read_exact(&mut buf[..count])?;
        hash.update(&buf[..count]);
        if last == 0 {
            break;
        }
    }
    Ok((len, hash.finalize()))
}

#[derive(Clone)]
pub(crate) struct Match {
    pub before: Media,
    pub after: Media,
}

impl Match {
    pub fn probe(old: &Media, path: &Path) -> Result<Self> {
        let mut next = media::probe(path)?;
        ensure!(
            next.kind == old.kind
                && next.duration_ms == old.duration_ms
                && (next.width, next.height) == (old.width, old.height)
                && next.has_audio == old.has_audio
                && (next.fps - old.fps).abs() < 0.01
                && (old.sample.is_none() || old.sample == next.sample),
            translated!(
                "Filen samsvarer ikke med {}",
                "File does not match {}",
                old.name()
            )
        );
        next.id = old.id;
        next.music = old.music;
        Ok(Self {
            before: old.clone(),
            after: next,
        })
    }
}

/// Inspect only direct, regular files. Match the directory entry, not a
/// path assembled from the contents of an untrusted project.
pub(crate) fn folder(
    sources: &[&Media],
    folder: &Path,
    mut verify: impl FnMut(&Path) -> Result<PathBuf>,
) -> Result<Vec<Match>> {
    let names = read_dir(folder)?
        .filter_map(|f| f.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| (e.file_name(), e.path()))
        .collect::<HashMap<_, _>>();
    let mut found = vec![];
    let mut seen = HashSet::new();
    for src in sources {
        let Some(name) = src.path.file_name() else {
            continue;
        };
        let Some(path) = names.get(name) else {
            continue;
        };
        // A metadata-only match cannot disambiguate repeated camera names.
        if src.sample.is_none()
            && sources
                .iter()
                .filter(|m| m.path.file_name() == Some(name))
                .count()
                > 1
        {
            continue;
        }
        let path = verify(path)?;
        if let Ok(item) = Match::probe(src, &path)
            && seen.insert(item.after.path.clone())
        {
            found.push(item);
        }
    }
    Ok(found)
}

pub(crate) fn apply(p: &mut Project, matches: &[Match]) -> Result<()> {
    ensure!(
        !matches.is_empty(),
        tr(
            "Fant ingen samsvarende originaler i mappen",
            "No matching originals in this folder"
        )
    );
    let mut next = p.clone();
    let mut used = HashSet::new();
    for item in matches {
        let id = item.before.id;
        ensure!(
            used.insert(id) && next.media(id)? == &item.before,
            tr(
                "Kilden er endret. Velg filen på nytt.",
                "Source changed. Please select the file again."
            )
        );
        ensure!(
            !next
                .media
                .iter()
                .any(|m| m.id != id && m.path == item.after.path),
            tr(
                "Filen er allerede i biblioteket",
                "File already in the library"
            )
        );
        let m = next
            .media
            .iter_mut()
            .find(|m| m.id == id)
            .context("Unknown media")?;
        *m = item.after.clone();
    }
    next.validate()?;
    *p = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moved_original_is_distinguished_from_another_file_of_the_same_size() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let a = temp.path().join("A.mov");
        let b = temp.path().join("B.mov");
        let mut bytes = vec![82u8; 2_000_000];
        std::fs::write(&a, &bytes)?;
        std::fs::copy(&a, &b)?;
        assert_eq!(sample(&a)?, sample(&b)?);
        for i in [3usize, 999_999, 1_999_999] {
            bytes[i] += 1;
            std::fs::write(&b, &bytes)?;
            assert_ne!(sample(&a)?, sample(&b)?);
            bytes[i] -= 1;
        }
        Ok(())
    }
}
