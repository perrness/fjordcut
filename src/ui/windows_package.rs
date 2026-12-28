//! Validate the release before extracting it. Keep all file changes on
//! the installation volume and never replace the user's project folder.
use super::{MAX_BYTES, MAX_RECORD, PREPARING, Progress, Update};
use crate::files;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
use tempfile::TempPath;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_READ, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

const APP: &str = "Fjordcut.exe";
const INVENTORY: &str = "Fjordcut.files.json";
const PRODUCT: &str = "no.fjordcut.editor/windows-x64/v1";
const MAX_EXPANDED: u64 = 4 * 1024 * 1024 * 1024;
type Inventory = BTreeMap<String, String>;

#[derive(Debug)]
pub(super) struct Rejected;
impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Windows package verification failed")
    }
}
impl std::error::Error for Rejected {}

#[derive(Debug)]
pub(super) struct LocalChanges;
impl fmt::Display for LocalChanges {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Locally modified installation")
    }
}
impl std::error::Error for LocalChanges {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    signed: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseFile {
    product: String,
    version: String,
    bytes: u64,
    sha256: String,
}

// The signed UTF-8 payload binds the ZIP to this platform and version.
// Its encoding is independent of whitespace in the outer GitHub asset.
fn verify_record(data: &[u8], update: &Update, key: &VerifyingKey) -> Result<String> {
    let envelope: Envelope = serde_json::from_slice(data)?;
    let signature = Signature::from_slice(&STANDARD.decode(envelope.signature)?)?;
    key.verify_strict(envelope.signed.as_bytes(), &signature)?;
    let file: ReleaseFile = serde_json::from_str(&envelope.signed)?;
    ensure!(
        file.product == PRODUCT
            && file.version == update.version
            && file.bytes == update.bytes
            && valid_digest(&file.sha256),
        Rejected
    );
    Ok(file.sha256)
}

fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn read_file(path: &Path) -> io::Result<File> {
    files::regular(
        path,
        OpenOptions::new().read(true).share_mode(FILE_SHARE_READ),
    )
}

fn bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    read_file(path)?.take(limit + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= limit, Rejected);
    Ok(data)
}

fn digest(src: impl Read, dst: impl Write, limit: u64, progress: &Progress) -> Result<String> {
    let mut hash = Sha256::new();
    let mut reader = src.take(limit + 1);
    let mut writer = dst;
    let mut buf = vec![0; 256 * 1024];
    let mut count = 0;
    loop {
        progress.check()?;
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        ensure!(count <= limit, Rejected);
        hash.update(&buf[..n]);
        writer.write_all(&buf[..n])?;
    }
    ensure!(count == limit, Rejected);
    Ok(format!("{:x}", hash.finalize()))
}

fn file_digest(path: &Path, progress: &Progress) -> Result<String> {
    hash_file(&read_file(path)?, progress)
}

fn hash_file(file: &File, progress: &Progress) -> Result<String> {
    let length = file.metadata()?.len();
    ensure!(length <= MAX_EXPANDED, Rejected);
    digest(file, io::sink(), length, progress)
}

// read_file denies writes and deletes for the lifetime of this handle.
fn checked_file(path: &Path, expected: &str) -> Result<File> {
    let file = read_file(path)?;
    ensure!(
        hash_file(&file, &Progress::default())? == expected,
        "Unexpected file contents"
    );
    Ok(file)
}

// Only ASCII package components. In particular, never accept Windows
// device aliases, alternate streams, drive prefixes or trailing dots.
fn relative_name(name: &str) -> Result<&str> {
    let rel = name.strip_prefix("Fjordcut/").context(Rejected)?;
    ensure!(
        rel.len() <= 180
            && (matches!(
                rel,
                APP | INVENTORY | "LICENSE" | "README.txt" | "THIRD_PARTY.md"
            ) || ["bin/", "Resources/", "Licenses/"]
                .iter()
                .any(|dir| rel.starts_with(dir))),
        Rejected
    );
    for part in rel.split('/') {
        ensure!(
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with('.')
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)),
            Rejected
        );
        let stem = part.split('.').next().unwrap().to_ascii_uppercase();
        ensure!(
            !matches!(stem.as_str(), "NUL" | "CON" | "PRN" | "AUX")
                && !matches!(
                    stem.as_bytes(),
                    [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
                ),
            Rejected
        );
    }
    Ok(rel)
}

// Never descend into a junction or other reparse point in the portable folder.
fn check_parent(root: &Path, name: &str) -> Result<()> {
    let meta = fs::symlink_metadata(root)?;
    ensure!(meta.is_dir() && !files::is_link(&meta), "Unsafe folder");
    let mut path = root.to_owned();
    for part in name.split('/').take(name.matches('/').count()) {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(m) => ensure!(m.is_dir() && !files::is_link(&m), "Unsafe directory"),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

struct Staged {
    hash: String,
    path: TempPath,
}

// No staging directory. A file dialog could otherwise let the user save
// a project in a folder scheduled for recursive removal on exit.
fn scratch(root: &Path) -> io::Result<tempfile::NamedTempFile> {
    tempfile::Builder::new()
        .prefix(".fjordcut-update-")
        .suffix(".tmp")
        .make_in(root, |path| File::create_new(path))
}

fn unpack(
    mut zip: File,
    root: &Path,
    update: &Update,
    expected: &str,
    progress: &Progress,
) -> Result<BTreeMap<String, Staged>> {
    ensure!(
        update.bytes <= MAX_BYTES
            && digest(&mut zip, io::sink(), update.bytes, progress)? == expected,
        Rejected
    );
    zip.rewind()?;
    let mut archive = zip::ZipArchive::new(zip)?;
    ensure!((1..=512).contains(&archive.len()), Rejected);
    let mut total = 0;
    let mut names = HashSet::new();
    let mut contents = BTreeMap::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        ensure!(
            entry.is_file() && !entry.is_symlink() && !entry.encrypted(),
            Rejected
        );
        let name = relative_name(&entry.name()?)?.to_owned();
        ensure!(names.insert(name.to_ascii_lowercase()), Rejected);
        let size = entry.size();
        ensure!(size > 0 && size <= MAX_EXPANDED - total, Rejected);
        total += size;
        let mut out = scratch(root)?;
        let hash = digest(&mut entry, &mut out, size, progress)?;
        out.as_file().sync_all()?;
        contents.insert(
            name,
            Staged {
                hash,
                path: out.into_temp_path(),
            },
        );
    }
    let inventory = contents.get(INVENTORY).context(Rejected)?;
    let list: Inventory = serde_json::from_slice(&bounded(&inventory.path, 256 * 1024)?)?;
    ensure!(
        list.len() + 1 == contents.len()
            && !list.contains_key(INVENTORY)
            && list
                .iter()
                .all(|(name, hash)| contents.get(name).is_some_and(|entry| entry.hash == *hash)),
        Rejected
    );
    for file in [
        APP,
        "bin/ffmpeg.exe",
        "bin/ffprobe.exe",
        "bin/whisper-cli.exe",
        "bin/whisper-avx2.exe",
        "Resources/Fonts/NotoSansCJKsc-Regular.otf",
        "Resources/Speech/ggml-large-v3-turbo-q5_0.bin",
        "Resources/Speech/ggml-silero-v6.2.0.bin",
    ] {
        ensure!(contents.contains_key(file), Rejected);
    }
    Ok(contents)
}

pub(super) fn installation() -> Result<PathBuf> {
    let exe = files::canonical(&std::env::current_exe()?)?;
    ensure!(
        exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case(APP)),
        "Unpackaged binary"
    );
    let root = exe.parent().context("Missing install folder")?;
    read_file(&root.join(INVENTORY))?;
    Ok(root.to_owned())
}

struct Change {
    name: String,
    before: Option<String>,
    after: String,
    replacement: Option<TempPath>,
}

pub(super) struct Prepared {
    root: PathBuf,
    _lock: File,
    changes: Vec<Change>,
}

fn plan(root: &Path, next: BTreeMap<String, Staged>, progress: &Progress) -> Result<Vec<Change>> {
    let old = bounded(&root.join(INVENTORY), 256 * 1024).context(LocalChanges)?;
    let mut owned: Inventory = serde_json::from_slice(&old).context(LocalChanges)?;
    owned.insert(INVENTORY.into(), format!("{:x}", Sha256::digest(&old)));
    let mut changes = Vec::new();
    for (name, staged) in next {
        check_parent(root, &name).context(LocalChanges)?;
        let path = root.join(&name);
        let before = match fs::symlink_metadata(&path) {
            Ok(m) => {
                ensure!(m.is_file() && !files::is_link(&m), LocalChanges);
                let hash = file_digest(&path, progress)?;
                ensure!(owned.get(&name) == Some(&hash), LocalChanges);
                Some(hash)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let replacement = (before.as_ref() != Some(&staged.hash)).then_some(staged.path);
        changes.push(Change {
            name,
            before,
            after: staged.hash,
            replacement,
        });
    }
    // The visible entry point is the last file to change.
    changes.sort_by_key(|c| match c.name.as_str() {
        APP => 2,
        INVENTORY => 1,
        _ => 0,
    });
    ensure!(
        changes
            .last()
            .is_some_and(|c| c.name == APP && c.before.is_some() && c.replacement.is_some()),
        Rejected
    );
    Ok(changes)
}

pub(super) fn prepare(root: &Path, update: &Update, progress: &Progress) -> Result<Prepared> {
    let lock = installation_lock(root)?;
    let mut record = tempfile::tempfile_in(root)?;
    let url = update.url.strip_suffix(".zip").context(Rejected)?;
    progress.fetch(&format!("{url}.json"), &record, MAX_RECORD, false)?;
    let bytes: [u8; 32] = STANDARD
        .decode(env!("FJORDCUT_UPDATE_KEY"))?
        .try_into()
        .ok()
        .context(Rejected)?;
    let key = VerifyingKey::from_bytes(&bytes)?;
    record.rewind()?;
    let mut data = Vec::new();
    record.take(MAX_RECORD + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= MAX_RECORD, Rejected);
    let expected = verify_record(&data, update, &key).context(Rejected)?;
    let mut archive = tempfile::tempfile_in(root)?;
    progress.fetch(&update.url, &archive, update.bytes, true)?;
    progress.percent.store(PREPARING, Ordering::Relaxed);
    archive.rewind()?;
    let files = unpack(archive, root, update, &expected, progress)?;
    let changes = plan(root, files, progress)?;
    Ok(Prepared {
        root: root.to_owned(),
        changes,
        _lock: lock,
    })
}

// Unlike std::fs::rename, fail if another file appeared at the destination.
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<u16>>()
    };
    // Canonicalize the existing parents to get extended-length Win32 paths.
    let absolute = |path: &Path| -> io::Result<PathBuf> {
        Ok(path
            .parent()
            .unwrap()
            .canonicalize()?
            .join(path.file_name().unwrap()))
    };
    let old = wide(&absolute(from)?);
    let new = wide(&absolute(to)?);
    // Both paths are local filesystem names. The buffers outlive the call.
    if unsafe { MoveFileExW(old.as_ptr(), new.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn backup_path(root: &Path, hash: &str) -> PathBuf {
    root.join(format!(".fjordcut-previous-{hash}.bak"))
}

fn installation_lock(root: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(root.join(".fjordcut-update.lock"))
}

// Windows permits renaming a running executable, but may prevent deleting
// it until the old process exits. Only reclaim a matching, hashed backup.
pub(super) fn cleanup(root: &Path) {
    let Ok(_lock) = installation_lock(root) else {
        return;
    };
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(hash) = name
            .to_str()
            .and_then(|n| n.strip_prefix(".fjordcut-previous-"))
            .and_then(|n| n.strip_suffix(".bak"))
            .filter(|s| valid_digest(s))
        else {
            continue;
        };
        if file_digest(&entry.path(), &Progress::default()).is_ok_and(|s| s == hash) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

impl Prepared {
    pub(super) fn install(self, relaunch: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let _reused_files = self.preflight()?;
        self.swap(relaunch)
    }

    // A prepared update may sit while the editor is used. Keep unchanged
    // codecs and models open after verification until the swap is complete.
    fn preflight(&self) -> Result<Vec<File>> {
        let mut reused = Vec::new();
        for change in &self.changes {
            check_parent(&self.root, &change.name).context(LocalChanges)?;
            let current = self.root.join(&change.name);
            if let Some(staged) = &change.replacement {
                checked_file(staged, &change.after).context(Rejected)?;
                if let Some(expected) = &change.before {
                    checked_file(&current, expected).context(LocalChanges)?;
                }
            } else {
                reused.push(checked_file(&current, &change.after).context(LocalChanges)?);
            }
        }
        Ok(reused)
    }

    fn swap(mut self, relaunch: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let root = &self.root;
        let mut moved = Vec::new();
        let result = (|| -> Result<()> {
            let mut guards = Vec::new();
            for change in &mut self.changes {
                let Some(staged) = &mut change.replacement else {
                    continue;
                };
                let to = root.join(&change.name);
                check_parent(root, &change.name).context(LocalChanges)?;
                fs::create_dir_all(to.parent().unwrap())?;
                let old = if let Some(hash) = &change.before {
                    let backup = if change.name == APP {
                        backup_path(root, hash)
                    } else {
                        let filename = to.file_name().unwrap().to_string_lossy();
                        staged.with_extension(format!("{filename}.bak"))
                    };
                    move_file(&to, &backup)?;
                    Some(backup)
                } else {
                    None
                };
                moved.push((to, old, staged, false));
                let (target, backup, source, replaced) = moved.last_mut().unwrap();
                // Another editor may have saved after preflight. Check the
                // actual file we moved, and keep it locked through relaunch.
                if let (Some(path), Some(hash)) = (backup, &change.before) {
                    guards.push(checked_file(path, hash).context(LocalChanges)?);
                }
                move_file(source, target)?;
                source.disable_cleanup(true);
                *replaced = true;
                guards.push(checked_file(target, &change.after).context(Rejected)?);
            }
            relaunch(&root.join(APP))
        })();
        if let Err(error) = result {
            let mut restored = true;
            for (path, old, staged, replaced) in moved.into_iter().rev() {
                if replaced {
                    if move_file(&path, staged).is_ok() {
                        staged.disable_cleanup(false);
                    } else {
                        restored = false;
                    }
                }
                if let Some(old) = old
                    && move_file(&old, &path).is_err()
                {
                    restored = false;
                }
            }
            if !restored {
                bail!("Recovery backups retained in {}: {error:#}", root.display());
            }
            return Err(error);
        }
        for (path, old, _, _) in moved {
            if let Some(old) = old
                && path != root.join(APP)
            {
                let _ = fs::remove_file(old);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::json;
    use tempfile::TempDir;

    fn hash(value: &[u8]) -> String {
        format!("{:x}", Sha256::digest(value))
    }

    #[test]
    fn signed_record_binds_exact_product_version_size_and_sha256() -> Result<()> {
        let key = SigningKey::from_bytes(&[42; 32]);
        let public = key.verifying_key();
        let update = Update {
            version: "1.2.3".into(),
            bytes: 9,
            url: String::new(),
            notes: String::new(),
        };
        let record = |product: &str, version: &str, size: u64, digest: &str| {
            let data = json!({"product":product,"version":version,"bytes":size,"sha256":digest});
            let signed = data.to_string();
            let signature = STANDARD.encode(key.sign(signed.as_bytes()).to_bytes());
            json!({"signed":signed,"signature":signature}).to_string()
        };
        let sha = hash(b"valid zip");
        let good = record(PRODUCT, "1.2.3", 9, &sha);
        assert_eq!(verify_record(good.as_bytes(), &update, &public)?, sha);
        for bad in [
            record("other", "1.2.3", 9, &sha),
            record(PRODUCT, "1.2.2", 9, &sha),
            record(PRODUCT, "1.2.3", 0, &sha),
            record(PRODUCT, "1.2.3", 9, "abc"),
            good.replace(&sha, &hash(b"other zip")),
        ] {
            assert!(verify_record(bad.as_bytes(), &update, &public).is_err());
        }
        Ok(())
    }

    #[test]
    fn rejects_ambiguous_and_escaping_windows_paths() {
        assert_eq!(
            relative_name("Fjordcut/bin/ffprobe.exe").unwrap(),
            "bin/ffprobe.exe"
        );
        for invalid in [
            "Fjordcut.exe",
            "C:/Fjordcut.exe",
            "Fjordcut/Movie.fjord",
            "Fjordcut/../Fjordcut.exe",
            "Fjordcut/bin/../a",
            "Fjordcut/bin//a",
            "Fjordcut/bin/./a",
            "Fjordcut/bin/nul.txt",
            "Fjordcut/bin/COM1",
            "Fjordcut/bin/lpt2.dll",
            "Fjordcut/bin/a:stream",
            "Fjordcut/bin/name.",
            "Fjordcut/bin/name ",
            "Fjordcut/bin/..\\a",
        ] {
            assert!(relative_name(invalid).is_err(), "{invalid}");
        }
    }

    fn write_install(root: &Path, version: &[u8]) -> Result<Inventory> {
        fs::create_dir_all(root)?;
        let mut inv = Inventory::new();
        for file in [APP, "LICENSE", "README.txt"] {
            fs::write(root.join(file), version)?;
            inv.insert(file.into(), hash(version));
        }
        fs::write(root.join("THIRD_PARTY.md"), b"stable")?;
        inv.insert("THIRD_PARTY.md".into(), hash(b"stable"));
        let bytes = serde_json::to_vec(&inv)?;
        fs::write(root.join(INVENTORY), &bytes)?;
        inv.insert(INVENTORY.into(), hash(&bytes));
        Ok(inv)
    }

    fn stage(root: &Path) -> Result<BTreeMap<String, Staged>> {
        let dir = tempfile::tempdir()?;
        let mut staged = BTreeMap::new();
        for (name, hash) in write_install(dir.path(), b"new")? {
            let mut file = scratch(root)?;
            file.write_all(&fs::read(dir.path().join(&name))?)?;
            staged.insert(
                name,
                Staged {
                    hash,
                    path: file.into_temp_path(),
                },
            );
        }
        Ok(staged)
    }

    fn setup() -> Result<(TempDir, Prepared)> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().to_owned();
        write_install(&root, b"old")?;
        fs::write(root.join("Min film.fjord"), b"project")?;
        let changes = plan(&root, stage(&root)?, &Progress::default())?;
        let lock = installation_lock(&root)?;
        Ok((
            dir,
            Prepared {
                root,
                _lock: lock,
                changes,
            },
        ))
    }

    fn check(dir: &TempDir, version: &[u8]) -> Result<()> {
        for name in [APP, "LICENSE", "README.txt"] {
            assert_eq!(fs::read(dir.path().join(name))?, version);
        }
        let list: Inventory = serde_json::from_slice(&fs::read(dir.path().join(INVENTORY))?)?;
        assert_eq!(list[APP], hash(version));
        assert_eq!(fs::read(dir.path().join("Min film.fjord"))?, b"project");
        assert!(!fs::read_dir(dir.path())?.flatten().any(|entry| {
            entry.file_type().is_ok_and(|t| t.is_file())
                && entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".fjordcut-update")
        }));
        Ok(())
    }

    #[test]
    fn successful_swap_preserves_other_files_and_recovers_space() -> Result<()> {
        let (dir, ready) = setup()?;
        assert!(installation_lock(dir.path()).is_err());
        let other = backup_path(dir.path(), &hash(b"not this"));
        fs::write(&other, b"leave alone")?;
        ready.install(|app| {
            assert_eq!(fs::read(app)?, b"new");
            Ok(())
        })?;
        check(&dir, b"new")?;
        let old = backup_path(dir.path(), &hash(b"old"));
        assert_eq!(fs::read(&old)?, b"old");
        cleanup(dir.path());
        assert!(!old.exists());
        assert_eq!(fs::read(other)?, b"leave alone");
        Ok(())
    }

    #[test]
    fn preserves_user_files_saved_after_preparation() -> Result<()> {
        for install in [false, true] {
            let (dir, ready) = setup()?;
            let folder = dir.path().join(".fjordcut-update-video");
            fs::create_dir(&folder)?;
            fs::write(folder.join("movie.fjord"), b"user project")?;
            if install {
                ready.install(|_| Ok(()))?;
            } else {
                drop(ready);
            }
            cleanup(dir.path());
            assert_eq!(fs::read(folder.join("movie.fjord"))?, b"user project");
            check(&dir, if install { b"new" } else { b"old" })?;
        }
        Ok(())
    }

    #[test]
    fn rechecks_even_files_initially_identical_to_the_update() -> Result<()> {
        for remove in [false, true] {
            let (dir, ready) = setup()?;
            let path = dir.path().join("THIRD_PARTY.md");
            if remove {
                fs::remove_file(&path)?;
            } else {
                fs::write(&path, b"new user data")?;
            }
            let err = ready.install(|_| panic!("should not restart")).unwrap_err();
            assert!(err.is::<LocalChanges>());
            check(&dir, b"old")?;
            if !remove {
                assert_eq!(fs::read(path)?, b"new user data");
            }
        }
        Ok(())
    }

    #[test]
    fn restores_edits_saved_between_preflight_and_rename() -> Result<()> {
        let (dir, ready) = setup()?;
        let _reused = ready.preflight()?;
        let path = dir.path().join("README.txt");
        fs::write(&path, b"new local text")?;
        let err = ready.swap(|_| panic!("should not restart")).unwrap_err();
        assert!(err.is::<LocalChanges>());
        assert_eq!(fs::read(path)?, b"new local text");
        assert_eq!(fs::read(dir.path().join(APP))?, b"old");
        assert_eq!(fs::read(dir.path().join("LICENSE"))?, b"old");
        Ok(())
    }

    #[test]
    fn rolls_back_on_a_locked_file_or_failed_restart() -> Result<()> {
        let (dir, ready) = setup()?;
        let _locked = read_file(&dir.path().join("README.txt"))?;
        // LICENSE has already been replaced by the time the second move fails.
        assert!(
            ready
                .install(|_| panic!("should not reach restart"))
                .is_err()
        );
        check(&dir, b"old")?;
        let (dir, ready) = setup()?;
        assert!(
            ready
                .install(|app| {
                    assert_eq!(fs::read(app)?, b"new");
                    bail!("launch failed")
                })
                .is_err()
        );
        check(&dir, b"old")
    }

    #[test]
    fn never_overwrites_local_edits_or_installs_changed_downloads() -> Result<()> {
        let (dir, ready) = setup()?;
        let staged = ready.changes.iter().find(|c| c.name == APP).unwrap();
        fs::write(staged.replacement.as_deref().unwrap(), b"changed")?;
        let request = super::super::Request {
            ready,
            restart: false,
            project: None,
        };
        let error = request.apply().unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.ends_with("Last ned oppdateringen på nytt.")
                || message.ends_with("Download the update again."),
            "{message}"
        );
        check(&dir, b"old")?;
        let (dir, ready) = setup()?;
        fs::write(dir.path().join("LICENSE"), b"personal changes")?;
        assert!(ready.install(|_| panic!()).is_err());
        assert_eq!(fs::read(dir.path().join("LICENSE"))?, b"personal changes");
        let result = plan(dir.path(), stage(dir.path())?, &Progress::default());
        assert!(result.err().unwrap().is::<LocalChanges>());
        let (dir, ready) = setup()?;
        drop(ready);
        let mut next = stage(dir.path())?;
        let extra = next.remove("LICENSE").unwrap();
        next.insert("Min film.fjord".into(), extra);
        let result = plan(dir.path(), next, &Progress::default());
        assert!(result.err().unwrap().is::<LocalChanges>());
        Ok(())
    }
}
