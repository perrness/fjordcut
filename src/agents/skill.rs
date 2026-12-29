//! The optional editing guide belongs to a client in one movie folder.
use super::{Agent, connect::project_folder};
use crate::{files, language::tr};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

// Ship the same sources in both binaries, including the relative music guide.
const FILES: &[(&str, &[u8])] = &[
    ("SKILL.md", include_bytes!("../../skills/fjordcut/SKILL.md")),
    (
        "agents/openai.yaml",
        include_bytes!("../../skills/fjordcut/agents/openai.yaml"),
    ),
    (
        "references/music.md",
        include_bytes!("../../skills/fjordcut/references/music.md"),
    ),
];

fn conflict() -> &'static str {
    tr(
        "Stien er i bruk av andre filer eller lenker. Kontroller mappen før du prøver igjen. Ingen filer er overskrevet.",
        "The path contains different files or links. Check the folder before trying again. No files were overwritten.",
    )
}

fn directory(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(m) => {
            ensure!(m.is_dir() && !files::is_link(&m), conflict());
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

impl Agent {
    pub fn skill_path(self, root: &Path) -> PathBuf {
        root.join(match self {
            Self::Codex => ".agents",
            Self::Claude => ".claude",
        })
        .join("skills")
        .join("fjordcut")
    }

    pub fn skill_installed(self, root: &Path) -> Result<bool> {
        self.skill(root, false)
    }

    pub fn install_skill(self, root: &Path) -> Result<()> {
        self.skill(root, true).map(drop)
    }

    fn skill(self, folder: &Path, install: bool) -> Result<bool> {
        ensure!(directory(folder)?, conflict());
        let root = project_folder(folder)?;
        // A short project path can grow past MAX_PATH when we append the
        // skill files. Keep Windows' verbatim prefix throughout installation.
        #[cfg(windows)]
        let root = root.canonicalize()?;
        let target = self.skill_path(&root);
        let skills = target.parent().unwrap();
        let client = skills.parent().unwrap();
        let profile = match self {
            Self::Codex => "CODEX_HOME",
            Self::Claude => "CLAUDE_CONFIG_DIR",
        };
        if let Some(global) = std::env::var_os(profile).map(PathBuf::from) {
            let global = global.canonicalize().unwrap_or(global);
            let personal = global == client;
            // The profile may not exist yet and still have its short spelling.
            #[cfg(windows)]
            let personal = personal || global == dunce::simplified(client);
            ensure!(
                !personal,
                tr(
                    "Denne mappen brukes som personlig klientprofil. Velg en egen prosjektmappe.",
                    "This folder is used for a personal client profile. Choose a dedicated project folder."
                )
            );
        }
        for dir in [client, skills] {
            if !directory(dir)? {
                if !install {
                    return Ok(false);
                }
                fs::create_dir(dir)?;
            }
            ensure!(dir.canonicalize()? == dir, conflict());
        }
        if directory(&target)? {
            // An existing copy is read-only to the installer, even on retry.
            for (relative, bytes) in FILES {
                let path = target.join(relative);
                ensure!(directory(path.parent().unwrap())?, conflict());
                let file =
                    files::regular(&path, OpenOptions::new().read(true)).context(conflict())?;
                let mut actual = Vec::new();
                file.take(bytes.len() as u64 + 1).read_to_end(&mut actual)?;
                ensure!(actual == *bytes, conflict());
            }
            return Ok(true);
        }
        if !install {
            return Ok(false);
        }

        // Build outside the discovery directory. Publish the complete folder
        // without replacing a skill another app created in the meantime.
        let staging = tempfile::tempdir_in(client)?;
        for (relative, bytes) in FILES {
            let path = staging.path().join(relative);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::File::create_new(path)?.write_all(bytes)?;
        }
        ensure!(
            skills.canonicalize()? == skills && directory(skills)?,
            conflict()
        );
        tempfile::TempPath::try_from_path(staging.path())?.persist_noclobber(target)?;
        let _ = staging.keep();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_is_local_to_the_chosen_client_and_moves_with_the_project() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let original = temp.path().join("Sjøen og fjellet");
        fs::create_dir(&original)?;
        for agent in Agent::ALL {
            assert!(!agent.skill_installed(&original)?);
        }
        assert_eq!(original.read_dir()?.count(), 0);

        for (agent, client) in [(Agent::Codex, ".agents"), (Agent::Claude, ".claude")] {
            let target = original.join(client).join("skills").join("fjordcut");
            assert_eq!(agent.skill_path(&original), target);
            assert!(!original.join(client).exists());
            agent.install_skill(&original)?;
            assert!(!original.join(agent.config()).exists());
            let guide = fs::read_to_string(target.join("SKILL.md"))?;
            assert!(guide.contains("name: fjordcut") && guide.contains("references/music.md"));
            let music = fs::read_to_string(target.join("references/music.md"))?;
            assert!(music.contains("search_music") && music.contains("download_music"));
            assert!(fs::read_to_string(target.join("agents/openai.yaml"))?.contains("$fjordcut"));
            agent.configure(&original, true)?;
            let config = fs::read(original.join(agent.config()))?;
            agent.install_skill(&original)?;
            assert_eq!(fs::read(original.join(agent.config()))?, config);
            agent.configure(&original, false)?;
            assert!(agent.skill_installed(&original)?);
        }
        let moved = temp.path().join("Ny mappe");
        fs::rename(original, &moved)?;
        for agent in Agent::ALL {
            assert!(agent.skill_installed(&moved)?);
        }
        Ok(())
    }

    #[test]
    fn skill_preserves_existing_and_edited_guides() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let agent = Agent::Codex;
        let dir = agent.skill_path(root);
        agent.install_skill(root)?;
        let edited = dir.join("references/music.md");
        fs::write(&edited, "My music")?;
        assert!(agent.skill_installed(root).is_err());
        assert!(agent.install_skill(root).is_err());
        assert_eq!(fs::read_to_string(edited)?, "My music");

        let agent = Agent::Claude;
        let dir = agent.skill_path(root);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("SKILL.md"), "My skill")?;
        assert!(agent.install_skill(root).is_err());
        assert_eq!(fs::read_to_string(dir.join("SKILL.md"))?, "My skill");
        assert_eq!(dir.read_dir()?.count(), 1);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn skill_paths_can_cross_the_windows_verbatim_prefix_boundary() -> Result<()> {
        use std::os::windows::ffi::OsStrExt;
        let temp = tempfile::tempdir()?;
        let base = files::canonical(temp.path())?.join("Film fra Sjøen");
        // The root fits a regular drive path, while both skills folders
        // reach 257 UTF-16 units and keep the verbatim prefix in dunce.
        let root = base.join("x".repeat(241 - base.as_os_str().encode_wide().count()));
        fs::create_dir_all(&root).context("create deep fixture")?;
        assert_eq!(files::canonical(&root)?, root);
        for agent in Agent::ALL {
            assert!(
                !agent
                    .skill_installed(&root)
                    .context("check empty project")?
            );
            agent.install_skill(&root).context(agent.name())?;
            assert!(
                agent
                    .skill_installed(&root)
                    .context("check installed skill")?
            );
            assert!(agent.skill_path(&root).join("SKILL.md").is_file());
        }
        Ok(())
    }

    #[test]
    fn skill_rejects_redirected_folders() -> Result<()> {
        let outside = tempfile::tempdir()?;
        for part in [".agents", ".agents/skills", ".agents/skills/fjordcut"] {
            let temp = tempfile::tempdir()?;
            let link = temp.path().join(part);
            fs::create_dir_all(link.parent().unwrap())?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(outside.path(), &link)?;
            #[cfg(windows)]
            assert!(
                std::process::Command::new(files::system_exe("cmd.exe")?)
                    .args(["/d", "/c", "mklink", "/j"])
                    .arg(link.file_name().unwrap())
                    .arg(outside.path())
                    .current_dir(link.parent().unwrap())
                    .status()?
                    .success()
            );
            assert!(Agent::Codex.skill_installed(temp.path()).is_err());
            assert!(Agent::Codex.install_skill(temp.path()).is_err());
            assert_eq!(outside.path().read_dir()?.count(), 0);
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn skill_rejects_redirected_guide() -> Result<()> {
        use std::os::unix::fs::symlink;
        let outside = tempfile::tempdir()?;
        let temp = tempfile::tempdir()?;
        Agent::Claude.install_skill(temp.path())?;
        let guide = Agent::Claude.skill_path(temp.path()).join("SKILL.md");
        let relocated = outside.path().join("other.md");
        fs::rename(&guide, &relocated)?;
        symlink(&relocated, &guide)?;
        assert!(Agent::Claude.skill_installed(temp.path()).is_err());
        assert!(Agent::Claude.install_skill(temp.path()).is_err());
        assert!(guide.is_symlink());
        Ok(())
    }
}
