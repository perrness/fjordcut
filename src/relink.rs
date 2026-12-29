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
    sample_file(&mut File::open(path)?)
}

pub(crate) fn sample_file(reader: &mut File) -> std::io::Result<(u64, u32)> {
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

/// A different recording at the old path is still missing its original.
pub(crate) fn available(m: &Media) -> bool {
    m.path.is_absolute() && m.path.is_file() && m.check_music_source().is_ok()
}

#[derive(Clone)]
pub(crate) struct Match {
    pub before: Media,
    pub after: Media,
}

// A working copy made by macOS can have a padded edge, or include
// slightly different container timing. Allow these differences only
// for an identified original with matching size and sampled bytes.
// Once transferred, a previously accepted longer endpoint may still be
// needed on the next local move. Dimensions and fps must then match.
#[cfg(windows)]
pub(crate) fn compatible_recording(old: &Media, next: &Media) -> bool {
    if old.sample.is_none() || old.sample != next.sample {
        return false;
    }
    let mac = crate::files::mac_reference(&old.path);
    if !mac && old.duration_ms <= next.duration_ms {
        return false;
    }
    let delta = old.duration_ms.abs_diff(next.duration_ms);
    match old.kind {
        // Mac MP3 durations can include two extra 1152-sample frames
        // at 44.1 kHz. Preserve that endpoint only for the same source.
        Kind::Audio => {
            delta <= 32
                || (old.duration_ms > next.duration_ms
                    && delta <= 53
                    && media::extension(&old.path) == "mp3"
                    && media::extension(&next.path) == "mp3")
        }
        Kind::Video if old.fps > 0. && next.fps > 0. => {
            let same_size = (old.width, old.height) == (next.width, next.height);
            let padded = mac
                && old.prepared
                && (old.width, old.height)
                    == (
                        next.width.next_multiple_of(2),
                        next.height.next_multiple_of(2),
                    );
            let frames = |m: &Media| m.fps * m.duration_ms as f64 / 1000.;
            let same_rate = (old.fps - next.fps).abs() < 0.01;
            let converted = mac
                && old.prepared
                && (frames(old) - frames(next)).abs() <= 1.01
                && (next.fps / old.fps - 1.).abs() <= 0.025;
            (same_size || padded)
                && (same_rate || converted)
                && delta <= (1000. / next.fps).ceil().min(50.) as u64
        }
        _ => false,
    }
}

impl Match {
    pub fn probe(old: &Media, path: &Path) -> Result<Self> {
        let mut next = media::probe(path)?;
        let metadata = next.duration_ms == old.duration_ms
            && (next.width, next.height) == (old.width, old.height)
            && (next.fps - old.fps).abs() < 0.01;
        #[cfg(windows)]
        let metadata = metadata || compatible_recording(old, &next);
        ensure!(
            next.kind == old.kind
                && next.has_audio == old.has_audio
                && metadata
                && (old.sample.is_none() || old.sample == next.sample),
            translated!(
                "Filen samsvarer ikke med {}",
                "File does not match {}",
                old.name()
            )
        );
        // A full-length clip may end at the slightly longer Mac label.
        // Keep the edit intact. The Windows readers pad the final frame
        // and silence to this endpoint, including after the next move.
        #[cfg(windows)]
        {
            next.duration_ms = next.duration_ms.max(old.duration_ms);
        }
        next.id = old.id;
        next.music = old.music;
        next.freetouse.clone_from(&old.freetouse);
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
    #[cfg(windows)]
    {
        // Mac projects store millisecond offsets only. Resolve split video
        // layers together when their original recording is first linked.
        let imported: HashSet<_> = matches
            .iter()
            .filter(|m| m.before.kind == Kind::Video && crate::files::mac_reference(&m.before.path))
            .map(|m| m.before.id)
            .collect();
        if !imported.is_empty() {
            media::windows::place_layers(&mut next, |_, id| imported.contains(&id));
        }
    }
    *p = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn mac_container_rounding_requires_the_same_sampled_original() {
        let mut old = Media {
            id: 1,
            path: "/Volumes/Film/sky.mkv".into(),
            kind: Kind::Video,
            duration_ms: 2000,
            width: 322,
            height: 182,
            fps: 25.,
            has_audio: true,
            music: false,
            freetouse: None,
            prepared: true,
            sample: Some((21218, 3473051558)),
        };
        let mut next = Media {
            path: r"C:\Film\sky.mkv".into(),
            width: 321,
            height: 181,
            duration_ms: 2021,
            prepared: false,
            ..old.clone()
        };
        assert!(compatible_recording(&old, &next));
        next.duration_ms = 2100;
        assert!(!compatible_recording(&old, &next));
        next.duration_ms = 2021;
        next.sample = Some((21218, 1));
        assert!(!compatible_recording(&old, &next));
        next.sample = old.sample;
        old.prepared = false;
        assert!(!compatible_recording(&old, &next));
        old.prepared = true;
        old.path = r"C:\Other\sky.mkv".into();
        assert!(!compatible_recording(&old, &next));
        old.path = "/Volumes/Film/sky.mkv".into();
        old.sample = None;
        next.sample = None;
        assert!(!compatible_recording(&old, &next));
    }

    #[cfg(windows)]
    #[test]
    fn longer_mp3_endpoint_requires_matching_samples_and_a_bounded_gap() {
        let mut old = Media {
            id: 1,
            path: "/Volumes/Film/song.mp3".into(),
            kind: Kind::Audio,
            duration_ms: 12050,
            width: 0,
            height: 0,
            fps: 0.,
            has_audio: true,
            music: true,
            freetouse: None,
            prepared: false,
            sample: Some((21218, 3473051558)),
        };
        let mut next = Media {
            path: r"C:\Film\song.mp3".into(),
            duration_ms: 11999,
            ..old.clone()
        };
        assert!(compatible_recording(&old, &next));
        assert!(!compatible_recording(&next, &old));
        next.duration_ms = 11996;
        assert!(!compatible_recording(&old, &next));
        next.duration_ms = 11999;
        next.sample = Some((21218, 1));
        assert!(!compatible_recording(&old, &next));
        next.sample = old.sample;
        old.path.set_extension("wav");
        next.path.set_extension("wav");
        assert!(!compatible_recording(&old, &next));
    }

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
