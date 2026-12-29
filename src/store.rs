//! Both the UI and MCP use this store. Every saved edit, including undo, has a
//! new revision. A sibling lock file stays put across atomic project renames.
use crate::{agents::share::Grant, language::tr};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    hash::{DefaultHasher, Hasher},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

use crate::model::Project;

const FORMAT: u32 = 2;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_HISTORY: usize = 40;

// Revisions and inode numbers alone miss files rewritten in place. Compare the
// actual serialized bytes across the editor and the bundled MCP subprocess.
fn file_id(inode: u64, bytes: &[u8]) -> u64 {
    let mut hash = DefaultHasher::new();
    hash.write_u64(inode);
    hash.write(bytes);
    hash.finish()
}

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    #[serde(skip)]
    pub inode: u64,
    #[serde(skip)]
    pub file_id: u64,
    pub revision: u64,
    pub project: Project,
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Serialize, Deserialize)]
struct Document {
    #[serde(skip)]
    inode: u64,
    #[serde(skip)]
    file_id: u64,
    format: u32,
    revision: u64,
    project: Project,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
}

// Version two keeps the current edit as plain JSON. Each undo/redo step
// is an independent gzip member. Seek, load, autosave and MCP reads need
// neither to unpack nor to reserialize 40 complete project trees.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum HistoryEntry {
    Packed(String),
    V1(Box<Project>),
}

impl HistoryEntry {
    fn pack(p: &Project) -> Result<Self> {
        let bytes = serde_json::to_vec(p)?;
        ensure!(
            bytes.len() <= MAX_BYTES,
            tr("For stort prosjekt", "Project too large")
        );
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&bytes)?;
        Ok(Self::Packed(STANDARD.encode(encoder.finish()?)))
    }

    fn unpack(self) -> Result<Project> {
        let encoded = match self {
            Self::V1(project) => return Ok(*project),
            Self::Packed(s) => s,
        };
        let compressed = STANDARD.decode(encoded)?;
        let mut decoded = Vec::new();
        GzDecoder::new(compressed.as_slice())
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut decoded)?;
        ensure!(
            decoded.len() <= MAX_BYTES,
            tr("For stort steg i historikken", "Oversized history entry")
        );
        Ok(serde_json::from_slice(&decoded)?)
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    pub path: PathBuf,
    pub(crate) shared: Option<Grant>,
}

struct EditLock(File);

impl Drop for EditLock {
    fn drop(&mut self) {
        // A concurrently starting download or decoder may still hold a
        // copy of this descriptor. End the lock with the edit itself.
        let _ = self.0.unlock();
    }
}

struct Source {
    inode: u64,
    file_id: u64,
    bytes: Vec<u8>,
}

/// A cheap hint for the sharing indicator. Every shared read or write still
/// checks the file contents, even when timestamps have not changed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileStamp {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    changed: (i64, i64),
    identity: u64,
}

impl Store {
    pub(crate) fn stamp(&self) -> Option<FileStamp> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let meta = self.path.metadata().ok()?;
        Some(FileStamp {
            len: meta.len(),
            modified: meta.modified().ok()?,
            #[cfg(unix)]
            changed: (meta.ctime(), meta.ctime_nsec()),
            identity: crate::files::identity_at(&self.path).ok()?,
        })
    }

    pub fn new(path: &Path) -> Result<Self> {
        ensure!(
            path.extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("fjord")),
            tr("Bruk filtypen .fjord", "Use the .fjord extension")
        );
        let path = std::path::absolute(path)?;
        ensure!(
            !path
                .symlink_metadata()
                .is_ok_and(|m| crate::files::is_link(&m)),
            tr(
                "Prosjektfilen kan ikke være en symbolsk lenke",
                "Project files cannot be symbolic links"
            )
        );
        Ok(Self { path, shared: None })
    }

    pub(crate) fn shared(grant: &Grant) -> Result<Self> {
        let mut store = Self::new(&grant.project)?;
        store.shared = Some(grant.clone());
        Ok(store)
    }

    fn lock(&self) -> Result<EditLock> {
        let lock = self.path.with_extension("fjord.lock");
        let file = crate::files::regular(
            &lock,
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false),
        )?;
        file.try_lock().context(tr(
            "Prosjektet er i bruk akkurat nå. Prøv igjen.",
            "The project is busy. Please try again.",
        ))?;
        Ok(EditLock(file))
    }

    fn source(&self) -> Result<Source> {
        let mut bytes = vec![];
        let file = crate::files::regular(&self.path, OpenOptions::new().read(true)).with_context(
            || {
                crate::language::translated!(
                    "Kan ikke lese {}",
                    "Cannot read {}",
                    self.path.display()
                )
            },
        )?;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file(),
            tr("Ugyldig prosjektfil", "Invalid project file")
        );
        (&file).take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= MAX_BYTES,
            tr("Prosjektfilen er for stor", "Project file too large")
        );
        let inode = crate::files::identity(&file)?;
        Ok(Source {
            inode,
            file_id: file_id(inode, &bytes),
            bytes,
        })
    }

    fn checked_source(&self) -> Result<Source> {
        let Some(grant) = &self.shared else {
            return self.source();
        };
        grant.read(|| {
            ensure!(
                crate::files::canonical(&self.path)? == grant.project,
                "Sharing changed"
            );
            let source = self.source()?;
            Ok((source.file_id, source))
        })
    }

    pub(crate) fn verify_shared(&self) -> Result<()> {
        self.checked_source().map(drop)
    }

    fn read(&self) -> Result<Document> {
        let source = self.checked_source()?;
        let mut doc: Document = serde_json::from_slice(&source.bytes)
            .context(tr("Ugyldig Fjordcut-prosjekt", "Invalid Fjordcut project"))?;
        ensure!(
            matches!(doc.format, 1 | FORMAT),
            crate::language::translated!(
                "Ukjent prosjektversjon {}",
                "Unknown project version {}",
                doc.format
            )
        );
        ensure!(
            doc.undo.len() + doc.redo.len() <= MAX_HISTORY,
            tr("Ugyldig historikk", "Invalid history length")
        );
        doc.inode = source.inode;
        doc.file_id = source.file_id;
        doc.project.validate()?;
        Ok(doc)
    }

    pub fn load(&self) -> Result<Snapshot> {
        Ok(self.read()?.snapshot())
    }

    pub fn create(&self, project: Project) -> Result<Snapshot> {
        let _lock = self.lock()?;
        let doc = Document {
            inode: 0,
            file_id: 0,
            format: FORMAT,
            revision: 1,
            project,
            undo: vec![],
            redo: vec![],
        };
        self.write(doc, true, None)
    }

    fn write(
        &self,
        mut doc: Document,
        create: bool,
        publish: Option<&dyn Fn() -> Result<()>>,
    ) -> Result<Snapshot> {
        doc.project.validate()?;
        doc.format = FORMAT;
        for entry in doc.undo.iter_mut().chain(&mut doc.redo) {
            if let HistoryEntry::V1(project) = entry {
                *entry = HistoryEntry::pack(project)?;
            }
        }
        let bytes = loop {
            let bytes = serde_json::to_vec(&doc)?;
            if bytes.len() <= MAX_BYTES {
                break bytes;
            }
            ensure!(
                !doc.undo.is_empty() || !doc.redo.is_empty(),
                tr("Prosjektet er for stort", "Project is too large")
            );
            if doc.undo.len() > doc.redo.len() {
                doc.undo.remove(0);
            } else {
                doc.redo.remove(0);
            }
        };
        let mut tmp = NamedTempFile::new_in(
            self.path
                .parent()
                .context(tr("Ugyldig mappe", "Invalid folder"))?,
        )?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        let previous = doc.file_id;
        doc.inode = crate::files::identity(tmp.as_file())?;
        doc.file_id = file_id(doc.inode, &bytes);
        if create {
            ensure!(self.shared.is_none(), "Cannot create a shared project");
            tmp.persist_noclobber(&self.path).context(tr(
                "Kan ikke opprette prosjektet. Velg et nytt filnavn.",
                "Could not create the project. Choose a new file name.",
            ))?;
            return Ok(doc.snapshot());
        }
        let commit = || {
            // Recheck after preparing the edit and again after syncing a
            // song. A restore outside Fjordcut ignores our sibling lock.
            if self.shared.is_some() || publish.is_some() {
                let replaced = tr("Filmen er byttet ut.", "The movie was replaced.");
                let before = self.stamp().context(replaced)?;
                if let Some(grant) = &self.shared {
                    ensure!(
                        crate::files::canonical(&self.path)? == grant.project,
                        replaced
                    );
                }
                ensure!(
                    self.source()?.file_id == previous && self.stamp() == Some(before),
                    replaced
                );
                if let Some(publish) = publish {
                    publish()?;
                    ensure!(
                        self.source()?.file_id == previous && self.stamp() == Some(before),
                        replaced
                    );
                }
            }
            tmp.persist(&self.path)?;
            Ok(())
        };
        if let Some(grant) = &self.shared {
            grant.commit(previous, doc.file_id, commit)?;
        } else {
            commit()?;
        }
        Ok(doc.snapshot())
    }

    fn checked(&self, expected: u64, original: Option<&Project>) -> Result<Document> {
        let doc = self.read()?;
        ensure!(
            doc.revision == expected,
            crate::language::translated!(
                "Prosjektet er endret. Last inn versjon {} før neste endring (du hadde {}).",
                "Project changed. Load revision {} before editing (you had {}).",
                doc.revision,
                expected
            )
        );
        // A restore or sync can rewrite a file in place at the same
        // revision. Compare the edit itself while holding the writer lock.
        ensure!(
            original.is_none_or(|p| *p == doc.project),
            tr(
                "Prosjektet er endret. Sjekk den nye versjonen før du fortsetter.",
                "The project changed. Check the new version before continuing."
            )
        );
        Ok(doc)
    }

    pub fn save(&self, expected: u64, next: Project) -> Result<Snapshot> {
        self.save_from(expected, None, next)
    }

    pub(crate) fn save_from(
        &self,
        expected: u64,
        original: Option<&Project>,
        next: Project,
    ) -> Result<Snapshot> {
        self.save_with_media(expected, original, next, None)
    }

    // Publish a prepared local source only after revision, project contents
    // and any live desktop grant have passed their final checks.
    pub(crate) fn save_with_media(
        &self,
        expected: u64,
        original: Option<&Project>,
        next: Project,
        publish: Option<&dyn Fn() -> Result<()>>,
    ) -> Result<Snapshot> {
        let _lock = self.lock()?;
        let mut doc = self.checked(expected, original)?;
        if next == doc.project {
            return Ok(doc.snapshot());
        }
        // Compare with the locked revision for every edit, including comment
        // replies. No history or reply is committed if a song was replaced.
        next.check_placements(&doc.project.sounds)?;
        doc.undo.push(HistoryEntry::pack(&doc.project)?);
        if doc.undo.len() > MAX_HISTORY {
            doc.undo.remove(0);
        }
        doc.redo.clear();
        doc.project = next;
        doc.advance()?;
        self.write(doc, false, publish)
    }

    pub fn history(
        &self,
        expected: u64,
        redo: bool,
        check: impl FnOnce(&Project) -> Result<()>,
    ) -> Result<Snapshot> {
        self.history_from(expected, None, redo, check)
    }

    pub(crate) fn history_from(
        &self,
        expected: u64,
        original: Option<&Project>,
        redo: bool,
        check: impl FnOnce(&Project) -> Result<()>,
    ) -> Result<Snapshot> {
        let _lock = self.lock()?;
        let mut doc = self.checked(expected, original)?;
        let (from, to) = if redo {
            (&mut doc.redo, &mut doc.undo)
        } else {
            (&mut doc.undo, &mut doc.redo)
        };
        let restored = from.pop().context(tr(
            "Ingen flere endringer i denne retningen",
            "No further history in this direction",
        ))?;
        let restored = restored.unpack().context(tr(
            "Kunne ikke lese steget i historikken",
            "Could not read this history entry",
        ))?;
        restored.validate()?;
        check(&restored)?;
        to.push(HistoryEntry::pack(&doc.project)?);
        doc.project = restored;
        doc.advance()?;
        self.write(doc, false, None)
    }
}

impl Document {
    fn advance(&mut self) -> Result<()> {
        self.revision = self
            .revision
            .checked_add(1)
            .context(tr("Ugyldig versjon", "Invalid revision"))?;
        Ok(())
    }

    fn snapshot(self) -> Snapshot {
        Snapshot {
            inode: self.inode,
            file_id: self.file_id,
            revision: self.revision,
            project: self.project,
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_descriptor_held_by_a_starting_worker_does_not_extend_the_edit_lock() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::new(&dir.path().join("Film.fjord"))?;
        let edit = store.lock()?;
        // A child starting during a save can briefly hold a duplicate
        // descriptor until close-on-exec, even when it does no project I/O.
        let inherited = edit.0.try_clone()?;
        assert!(store.lock().is_err());
        drop(edit);
        let _next = store.lock()?;
        drop(inherited);
        Ok(())
    }

    #[test]
    fn a_restore_during_music_import_survives_the_shared_save() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = crate::files::canonical(dir.path())?;
        let store = Store::new(&root.join("Film.fjord"))?;
        let original = store.create(Project::new("Original"))?;
        let other = Store::new(&root.join("Copy.fjord"))?;
        other.create(Project::new("Restored"))?;
        let share = crate::agents::share::Share::start_with_music(
            &root.join("state"),
            &store.path,
            original.file_id,
            true,
        )?;
        let shared = Store::shared(&share.grant)?;
        let restore = || {
            std::fs::copy(&other.path, &store.path)?;
            Ok(())
        };
        let result = shared.save_with_media(
            1,
            Some(&original.project),
            Project::new("Song"),
            Some(&restore),
        );
        assert!(result.is_err());
        assert_eq!(store.load()?.project.name, "Restored");
        Ok(())
    }

    #[test]
    fn guarded_review_and_undo_preserve_a_same_revision_restore() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("project.fjord");
        let store = Store::new(&path)?;
        let base = store.create(Project::new("Original"))?;
        let saved =
            store.save_from(base.revision, Some(&base.project), Project::new("Reviewed"))?;
        let mut replaced: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        replaced["project"]["name"] = serde_json::json!("Restored");
        std::fs::write(&path, serde_json::to_vec(&replaced)?)?;
        let external = store.load()?;
        assert_eq!(external.inode, saved.inode);
        assert_eq!(external.revision, saved.revision);
        assert!(
            store
                .save_from(saved.revision, Some(&saved.project), Project::new("Late"))
                .is_err()
        );
        assert!(
            store
                .history_from(saved.revision, Some(&saved.project), false, |_| Ok(()))
                .is_err()
        );
        assert_eq!(store.load()?.project.name, "Restored");
        let undo =
            store.history_from(
                external.revision,
                Some(&external.project),
                false,
                |_| Ok(()),
            )?;
        assert_eq!(undo.project, base.project);
        Ok(())
    }

    #[test]
    fn legacy_history_migrates_on_edit_and_survives_reopen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("old.fjord");
        let store = Store::new(&path)?;
        let old = Project::new("Fjell");
        let current = Project::new("Fjord");
        let v1 = serde_json::to_vec(&serde_json::json!({
            "format":1, "revision":8, "project":current,
            "undo":[&old],"redo":[Project::new("City")]
        }))?;
        std::fs::write(&path, &v1)?;
        let first = store.load()?;
        assert!(first.can_undo && first.can_redo);
        assert_eq!(first.project, current);
        assert_eq!(std::fs::read(&path)?, v1);
        let next = store.save(8, Project::new("Kyst"))?;
        assert!(!next.can_redo);
        let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        assert_eq!(doc["format"], 2);
        assert_eq!(doc["project"]["name"], "Kyst");
        assert!(
            doc["undo"]
                .as_array()
                .unwrap()
                .iter()
                .all(|e| e.is_string())
        );
        assert_eq!(
            Store::new(&path)?.history(9, false, |_| Ok(()))?.project,
            current
        );
        assert_eq!(store.history(10, false, |_| Ok(()))?.project, old);
        assert_eq!(store.history(11, true, |_| Ok(()))?.project, current);
        Ok(())
    }

    #[test]
    fn forty_edits_restore_in_order_and_bad_history_leaves_active_edit_intact() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("timeline.fjord");
        let store = Store::new(&path)?;
        let mut snap = store.create(Project::new("0"))?;
        for n in 1..=42 {
            snap = store.save(snap.revision, Project::new(&n.to_string()))?;
        }
        for n in (2..=41).rev() {
            snap = store.history(snap.revision, false, |_| Ok(()))?;
            assert_eq!(snap.project.name, n.to_string());
        }
        assert!(!snap.can_undo && snap.can_redo);
        let mut raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        *raw["redo"].as_array_mut().unwrap().last_mut().unwrap() = serde_json::json!("broken");
        let bytes = serde_json::to_vec(&raw)?;
        std::fs::write(&path, &bytes)?;
        assert!(store.history(snap.revision, true, |_| Ok(())).is_err());
        assert_eq!(store.load()?.project.name, "2");
        assert_eq!(std::fs::read(&path)?, bytes);
        Ok(())
    }

    #[test]
    fn two_clients_do_not_overwrite_and_history_survives_reopen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::new(&dir.path().join("tur.fjord"))?;
        let start = store.create(Project::new("Fjord"))?;
        assert!(store.create(Project::new("By")).is_err());
        let second = Store::new(&store.path)?;
        let mut a = second.load()?;
        a.project.fps_milli = 24000;
        store.save(start.revision, a.project.clone())?;
        assert!(second.save(a.revision, Project::new("Konflikt")).is_err());
        let b = second.load()?;
        assert_eq!(b.project.fps_milli, 24000);
        let undo = second.history(b.revision, false, |_| Ok(()))?;
        assert_eq!(undo.project, start.project);
        assert!(undo.can_redo);
        let redo = store.history(undo.revision, true, |_| Ok(()))?;
        assert_eq!(redo.project, b.project);
        assert_eq!(redo.revision, 4);
        let mut invalid = redo.project;
        invalid.fps_milli = 3;
        assert!(store.save(redo.revision, invalid).is_err());
        assert_eq!(second.load()?.revision, 4);
        Ok(())
    }
}
