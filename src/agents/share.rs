//! Only the editor can publish a movie. A separate lock per share makes stale
//! files inert after a crash, even if a new editor shares the very same path.
use crate::{language::tr, ui::state_folder};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
};
use tempfile::TempDir;

pub(crate) struct Share {
    live: File,
    gate: File,
    _dir: TempDir,
    pub grant: Grant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Grant {
    pub id: String,
    pub project: PathBuf,
    pub music: bool,
    dir: PathBuf,
}

pub(crate) fn folder() -> PathBuf {
    state_folder().join("desktop")
}

impl Share {
    pub fn start(project: &Path, file_id: u64, music: bool) -> Result<Self> {
        Self::start_with_music(&folder(), project, file_id, music)
    }

    #[cfg(test)]
    pub(crate) fn start_in(base: &Path, project: &Path, file_id: u64) -> Result<Self> {
        Self::start_with_music(base, project, file_id, false)
    }

    pub(crate) fn start_with_music(
        base: &Path,
        project: &Path,
        file_id: u64,
        music: bool,
    ) -> Result<Self> {
        ensure!(
            base.is_absolute() && !base.is_symlink(),
            "Invalid app folder"
        );
        ensure!(project.is_file() && !project.is_symlink(), "Invalid movie");
        let project = crate::files::canonical(project)?;
        fs::create_dir_all(base)?;
        ensure!(
            current(base)?.is_none(),
            tr(
                "Stopp delingen i det andre Fjordcut-vinduet først.",
                "Stop sharing in the other Fjordcut window first."
            )
        );
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.prefix("movie-").tempdir_in(base)?;
        let live = File::create_new(dir.path().join("live"))?;
        live.try_lock()?;
        let mut gate = File::create_new(dir.path().join("identity"))?;
        gate.write_all(&file_id.to_le_bytes())?;
        // Scope permission to this one live share. Older grants have no marker.
        if music {
            File::create_new(dir.path().join("allow-music"))?;
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dir.path())?;
        serde_json::to_writer(&mut tmp, &project)?;
        tmp.persist_noclobber(dir.path().join("project.json"))?;
        // Fail closed if two editor windows raced to publish.
        let grant = current(base)?.context("Cannot share the movie")?;
        ensure!(grant.dir == dir.path(), "Sharing changed");
        Ok(Self {
            live,
            gate,
            _dir: dir,
            grant,
        })
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        // A commit already inside its final rename finishes before Stop
        // returns. Writers still preparing an edit will find no live owner.
        let _ = self.gate.lock();
        let _ = self.live.unlock();
    }
}

fn is_live(dir: &Path) -> Result<bool> {
    let live = File::open(dir.join("live"))?;
    // Shared probes never conflict with each other, only with the editor.
    Ok(matches!(
        live.try_lock_shared(),
        Err(fs::TryLockError::WouldBlock)
    ))
}

fn music_enabled(dir: &Path) -> bool {
    dir.join("allow-music")
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && !crate::files::is_link(&m))
}

impl Grant {
    // Poll the original share's live lock without holding its commit gate
    // while waiting for a network response.
    pub(crate) fn music_active(&self) -> bool {
        self.music && music_enabled(&self.dir) && is_live(&self.dir).unwrap_or(false)
    }

    fn check(&self, gate: &mut File, file_id: u64) -> Result<()> {
        let mut authorized = [0; 8];
        gate.read_exact(&mut authorized)?;
        ensure!(
            u64::from_le_bytes(authorized) == file_id && is_live(&self.dir)?,
            tr(
                "Filmen er byttet ut eller delingen er avsluttet. Del filmen på nytt i Fjordcut.",
                "The movie was replaced or sharing stopped. Share the movie again in Fjordcut."
            )
        );
        Ok(())
    }

    pub fn read<T>(&self, read: impl FnOnce() -> Result<(u64, T)>) -> Result<T> {
        let mut gate = File::open(self.dir.join("identity"))?;
        gate.lock_shared()?;
        let (file_id, data) = read()?;
        self.check(&mut gate, file_id)?;
        Ok(data)
    }

    pub fn commit(
        &self,
        previous: u64,
        next: u64,
        write: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let mut gate = OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.dir.join("identity"))?;
        gate.lock()?;
        self.check(&mut gate, previous)?;
        write()?;
        gate.rewind()?;
        gate.write_all(&next.to_le_bytes())?;
        Ok(())
    }
}

pub(crate) fn current(base: &Path) -> Result<Option<Grant>> {
    if !base.try_exists()? {
        return Ok(None);
    }
    ensure!(
        base.is_absolute() && !base.is_symlink(),
        "Invalid app folder"
    );
    let mut grant = None;
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        let id = entry.file_name();
        let Some(id) = id.to_str().filter(|s| s.starts_with("movie-")) else {
            continue;
        };
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let dir = entry.path();
        let target = dir.join("project.json");
        let signal = dir.join("live");
        if !fs::symlink_metadata(&target).is_ok_and(|m| m.is_file() && m.len() <= 32768)
            || !fs::symlink_metadata(&signal).is_ok_and(|m| m.is_file())
        {
            continue;
        }
        if !is_live(&dir)? {
            continue;
        }
        ensure!(grant.is_none(), "Share only one movie at a time");
        let project: PathBuf = serde_json::from_slice(&fs::read(target)?)?;
        ensure!(
            project.is_absolute()
                && crate::files::canonical(&project).ok().as_ref() == Some(&project),
            "Reopen the movie and share it again in Fjordcut"
        );
        project.file_name().context("Missing movie name")?;
        grant = Some(Grant {
            id: id.to_owned(),
            project,
            music: music_enabled(&dir),
            dir,
        });
    }
    Ok(grant)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_waits_for_an_already_committing_write() -> Result<()> {
        use std::{sync::mpsc, thread, time::Duration};
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("Film.fjord");
        fs::write(&path, "")?;
        let owner = Share::start_in(temp.path(), &path, 1)?;
        let grant = current(temp.path())?.unwrap();
        grant.commit(1, 2, || Ok(()))?;
        assert!(grant.read(|| Ok((1, ()))).is_err());
        grant.read(|| Ok((2, ())))?;
        let (started, ready) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        let (stopped, finish) = mpsc::channel();
        let save = thread::spawn(move || {
            grant.commit(2, 3, || {
                started.send(())?;
                wait.recv_timeout(Duration::from_secs(5))?;
                Ok(())
            })
        });
        ready.recv_timeout(Duration::from_secs(5))?;
        let stop = thread::spawn(move || {
            drop(owner);
            stopped.send(()).unwrap();
        });
        assert_eq!(
            finish.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        resume.send(())?;
        save.join().unwrap()?;
        stop.join().unwrap();
        finish.recv()?;
        assert!(current(temp.path())?.is_none());
        Ok(())
    }

    #[test]
    fn a_crashed_editor_cannot_leave_a_movie_shared() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("Film.fjord");
        fs::write(&path, "")?;
        let share = Share::start_in(temp.path(), &path, 1)?;
        let first = current(temp.path())?.unwrap();
        share.live.unlock()?;
        assert!(current(temp.path())?.is_none());
        let _next = Share::start_in(temp.path(), &path, 1)?;
        assert_ne!(current(temp.path())?.unwrap().id, first.id);
        Ok(())
    }
}
