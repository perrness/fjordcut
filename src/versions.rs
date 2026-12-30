//! Named cuts are standalone .fjord files next to the working project.
//! Trimming undo history never deletes them. A version opens directly in
//! Finder and references the same original media as the working edit.
use crate::{language::tr, model::Project, store::Store};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    fs,
    io::ErrorKind,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Serialize)]
pub struct Version {
    pub file: String,
    pub name: String,
    pub saved: String,
    pub revision: u64,
}

impl Version {
    fn parse(file: &str) -> Option<Self> {
        if file.contains(['/', '\\', ':']) || file.chars().any(char::is_control) {
            return None;
        }
        let mut parts = file.strip_suffix(".fjord")?.splitn(3, " – ");
        let date = parts.next()?;
        if date.len() != 23 || !date.is_ascii() || !date.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let revision = parts.next()?.strip_prefix('r')?.parse().ok()?;
        let name = parts.next()?.to_owned();
        Some(Self {
            file: file.to_owned(),
            name,
            saved: date[..16].replace('.', ":"),
            revision,
        })
    }
}

fn timestamp() -> Result<String> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let seconds = time.as_secs() as libc::time_t;
    let mut out = std::mem::MaybeUninit::<libc::tm>::uninit();
    // localtime_r initializes the caller's buffer when it returns non-null.
    let tm = unsafe {
        #[cfg(windows)]
        let ok = libc::localtime_s(out.as_mut_ptr(), &seconds) == 0;
        #[cfg(not(windows))]
        let ok = !libc::localtime_r(&seconds, out.as_mut_ptr()).is_null();
        ensure!(ok, tr("Ugyldig tid", "Invalid time"));
        out.assume_init()
    };
    Ok(format!(
        "{:04}-{:02}-{:02} {:02}.{:02}.{:02}.{:03}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        time.subsec_millis()
    ))
}

impl Store {
    pub fn versions_dir(&self) -> Result<PathBuf> {
        let path = self.path.with_extension("fjord.history");
        match fs::symlink_metadata(&path) {
            Ok(meta) => ensure!(
                meta.is_dir() && !crate::files::is_link(&meta),
                tr("Ugyldig versjonsmappe", "Invalid version folder")
            ),
            Err(err) if err.kind() == ErrorKind::NotFound => (),
            Err(err) => return Err(err.into()),
        }
        Ok(path)
    }

    pub fn versions(&self) -> Result<Vec<Version>> {
        let folder = self.versions_dir()?;
        if !folder.try_exists()? {
            return Ok(vec![]);
        }
        let mut list = vec![];
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            if entry.file_type()?.is_file()
                && let Some(v) = Version::parse(&entry.file_name().to_string_lossy())
            {
                list.push(v);
            }
        }
        list.sort_by(|a, b| b.file.cmp(&a.file));
        Ok(list)
    }

    pub fn save_version(
        &self,
        expected: u64,
        name: &str,
        check: impl FnOnce(&Project) -> Result<()>,
    ) -> Result<Version> {
        let name = name.trim();
        ensure!(
            !name.is_empty()
                && name.chars().count() <= 48
                && !name.chars().any(char::is_control)
                && !name.contains(['/', '\\', ':']),
            tr(
                "Gi versjonen et navn på 1–48 tegn uten skråstrek eller kolon",
                "Name the version with 1–48 characters without slashes or colons"
            )
        );
        let snapshot = self.load()?;
        ensure!(
            snapshot.revision == expected,
            tr("Prosjektet har endret seg", "Project has changed")
        );
        check(&snapshot.project)?;
        let path = self.versions_dir()?;
        if let Err(error) = fs::create_dir(&path)
            && error.kind() != ErrorKind::AlreadyExists
        {
            return Err(error.into());
        }
        let file = format!("{} – r{} – {name}.fjord", timestamp()?, expected);
        let info =
            Version::parse(&file).context(tr("Ugyldig versjonsnavn", "Invalid version name"))?;
        let dest = Self::new(&self.versions_dir()?.join(file))?;
        dest.create_version(snapshot)?;
        Ok(info)
    }

    pub fn version(&self, file: &str) -> Result<Store> {
        Version::parse(file).context(tr("Ukjent versjon", "Unknown version"))?;
        let path = self.versions_dir()?.join(file);
        ensure!(
            fs::symlink_metadata(&path)?.is_file(),
            tr("Ugyldig versjonsfil", "Invalid version file")
        );
        Self::new(&path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_open_independently_and_restore_is_undoable() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let s = Store::new(&folder.path().join("Work in progress.fjord"))?;
        s.create(Project::new("A"))?;
        assert!(s.versions()?.is_empty());
        let v = s.save_version(1, "Fergetur – første kladd", |_| Ok(()))?;
        assert_eq!(s.versions()?[0].name, v.name);
        assert_eq!(s.load()?.revision, 1);
        s.save(1, Project::new("B"))?;
        assert!(s.save_version(1, "Stale", |_| Ok(())).is_err());
        let copy = s.version(&v.file)?.load()?;
        assert_eq!(copy.project.name, "A");
        let restore = s.save_restored(2, None, copy)?;
        assert_eq!(restore.project.name, "A");
        assert_eq!(s.history(3, false, |_| Ok(()))?.project.name, "B");
        assert_eq!(s.versions()?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_named_version_keeps_only_shared_item_identities_across_a_fork() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let store = Store::new(&folder.path().join("To titler.fjord"))?;
        let mut p = Project::new("Lørdag");
        let row = p.layers[0].id;
        let logo = p.add_overlay_to(row, None, Some("Logo".into()), 0, 500)?;
        store.create(p.clone())?;
        let added_row = p.add_layer();
        let title = p.add_overlay_to(row, None, Some("2026".into()), 500, 500)?;
        store.save(1, p)?;
        let version = store.save_version(2, "Med årstall", |_| Ok(()))?;
        let copy = store.version(&version.file)?.load()?;
        assert!(!copy.can_undo && !copy.can_redo);
        let mut other = store.history(2, false, |_| Ok(()))?.project;
        other.name = "Søndag".into();
        assert_eq!(other.add_layer(), added_row);
        assert_eq!(
            other.add_overlay_to(row, None, Some("2026".into()), 500, 500)?,
            title
        );
        let sibling = store.save(3, other)?;
        store.save_restored(4, None, copy)?;
        let restored = store.load()?;
        let shared = restored.shared_items(&sibling.history_keys());
        assert!(shared.keeps(logo));
        assert!(!shared.keeps(title));
        assert!(shared.keeps_layer(row));
        assert!(!shared.keeps_layer(added_row));
        let undo = store.history(5, false, |_| Ok(()))?;
        assert_eq!(undo.shared_items(&restored.history_keys()), shared);
        let redo = store.history(6, true, |_| Ok(()))?;
        assert_eq!(redo.shared_items(&undo.history_keys()), shared);
        Ok(())
    }

    #[test]
    fn reject_traversal_and_linked_version_folders() -> Result<()> {
        let root = tempfile::tempdir()?;
        let s = Store::new(&root.path().join("Film.fjord"))?;
        s.create(Project::new("First"))?;
        assert!(s.version("../Film.fjord").is_err());
        assert!(s.save_version(1, "../Outside", |_| Ok(())).is_err());
        assert!(
            s.save_version(1, "bad", |_| anyhow::bail!("Denied"))
                .is_err()
        );
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.path(), s.versions_dir()?)?;
        #[cfg(windows)]
        std::fs::write(s.versions_dir()?, "not a directory")?;
        assert!(s.save_version(1, "Linked", |_| Ok(())).is_err());
        assert!(s.versions().is_err());
        Ok(())
    }
}
