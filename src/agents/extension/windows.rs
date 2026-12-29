//! Claude Desktop is distinct from the Claude Code command-line client.
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
};

// Anthropic's MSIX and the Microsoft Store package, respectively.
const PACKAGES: [&str; 2] = ["Claude_pzs8sxrjxfjjc", "AnthropicPBC.Claude_fnn82j28hfe8t"];

enum Desktop {
    Package(&'static str),
    Alias,
    Classic,
}

// Use the same desktop selection for status, installation and settings.
// Execution aliases can be reparse points. Never search PATH or ask Windows
// to pick an application for an unassociated .mcpb file.
fn desktop(local: &Path) -> Option<(Desktop, PathBuf)> {
    let apps = local.join("Microsoft/WindowsApps");
    PACKAGES
        .map(|id| {
            (
                Desktop::Package(id),
                apps.join(id).join("claude-desktop.exe"),
            )
        })
        .into_iter()
        .chain([
            (Desktop::Alias, apps.join("claude-desktop.exe")),
            (Desktop::Classic, local.join("AnthropicClaude/Claude.exe")),
        ])
        .find(|(_, path)| path.is_absolute() && path.symlink_metadata().is_ok_and(|m| !m.is_dir()))
}

pub(super) fn command(local: &Path, target: &OsStr) -> Option<Command> {
    let (_, path) = desktop(local)?;
    let mut cmd = Command::new(&path);
    cmd.current_dir(path.parent()?).arg("--").arg(target);
    Some(cmd)
}

pub(super) fn profile(local: Option<&OsStr>, roaming: Option<&OsStr>) -> Option<PathBuf> {
    let classic = roaming.map(|path| Path::new(path).join("Claude"));
    let Some(local) = local.map(Path::new).filter(|p| p.is_absolute()) else {
        return classic;
    };
    let data = local.join("Claude-Data");
    let packages = local.join("Packages");
    let app = desktop(local);
    let family = match app {
        Some((Desktop::Classic, _)) => return classic,
        Some((Desktop::Package(id), _)) => Some(id),
        // A generic or disabled alias doesn't identify a package. Never
        // hide Install on the strength of files in an ambiguous profile.
        _ => {
            let mut families = PACKAGES.into_iter().filter(|id| {
                packages.join(id).is_dir() || data.join(id.to_ascii_lowercase()).is_dir()
            });
            let first = families.next();
            if families.next().is_some() {
                return None;
            }
            first
        }
    };
    let direct = data.join("Claude Extensions").is_dir();
    if let Some(id) = family {
        let current = data.join(id.to_ascii_lowercase());
        let previous = packages.join(id).join("LocalCache/Roaming/Claude");
        if let Some(scoped) = [current, previous].into_iter().find(|path| path.is_dir()) {
            if direct && !matches!(app, Some((Desktop::Package(_), _))) {
                return None;
            }
            return Some(scoped);
        }
        return Some(data);
    }
    if matches!(app, Some((Desktop::Alias, _))) || direct {
        return Some(data);
    }
    classic
}

#[cfg(test)]
mod tests {
    use super::super::{Installation, SETTINGS, bundle, installation_in};
    use super::*;
    use std::fs;

    fn launcher(local: &Path, name: &str) -> PathBuf {
        let program = local.join(name);
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, "").unwrap();
        program
    }

    #[test]
    fn store_install_ignores_the_extension_in_a_previous_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path();
        let exe = local.join("Sjøen/Fjordcut.exe");
        let program = launcher(
            local,
            "Microsoft/WindowsApps/AnthropicPBC.Claude_fnn82j28hfe8t/claude-desktop.exe",
        );
        let old = local.join("Claude-Data/claude_pzs8sxrjxfjjc");
        let current = local.join("Claude-Data/anthropicpbc.claude_fnn82j28hfe8t");
        let file = bundle(&local.join("extensions"), &exe).unwrap();
        let install = |root: &Path| {
            zip::ZipArchive::new(fs::File::open(&file).unwrap())
                .unwrap()
                .extract(root.join("Claude Extensions/local.mcpb.fjordcut.fjordcut"))
                .unwrap();
        };
        let status = || {
            profile(Some(local.as_os_str()), None)
                .map(|p| installation_in(&p, &exe))
                .unwrap_or_default()
        };
        install(&old);
        assert_eq!(status(), Installation::Missing);
        fs::create_dir_all(&current).unwrap();
        assert_eq!(status(), Installation::Missing);
        install(&current);
        assert_eq!(status(), Installation::Installed);
        assert_eq!(
            command(local, OsStr::new(SETTINGS)).unwrap().get_program(),
            program
        );
        fs::remove_file(program).unwrap();
        launcher(local, "Microsoft/WindowsApps/claude-desktop.exe");
        assert_eq!(status(), Installation::Missing);
    }

    #[test]
    fn only_desktop_launchers_receive_the_bundle_or_settings_as_one_argument() {
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("Sjøen & film 🌊");
        let file = local.join("Fjordcut/extensions/Fjordcut.mcpb");
        launcher(&local, "Programs/claude/claude.exe");
        assert!(command(&local, file.as_os_str()).is_none());
        for name in [
            "AnthropicClaude/Claude.exe",
            "Microsoft/WindowsApps/claude-desktop.exe",
            "Microsoft/WindowsApps/Claude_pzs8sxrjxfjjc/claude-desktop.exe",
        ] {
            let program = launcher(&local, name);
            for target in [file.as_os_str(), OsStr::new(SETTINGS)] {
                let cmd = command(&local, target).unwrap();
                assert_eq!(Path::new(cmd.get_program()), program);
                assert_eq!(
                    cmd.get_args().collect::<Vec<_>>(),
                    [OsStr::new("--"), target]
                );
                assert!(command(Path::new("."), target).is_none());
            }
        }
    }

    #[test]
    fn desktop_profile_follows_the_launcher_and_data_migration() {
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path();
        let roaming = local.join("Roaming");
        let selected = || profile(Some(local.as_os_str()), Some(roaming.as_os_str()));
        let classic = roaming.join("Claude");
        launcher(local, "AnthropicClaude/Claude.exe");
        assert_eq!(selected(), Some(classic));
        launcher(local, "Microsoft/WindowsApps/claude-desktop.exe");
        assert_eq!(selected(), Some(local.join("Claude-Data")));
        let previous = local.join("Packages/Claude_pzs8sxrjxfjjc/LocalCache/Roaming/Claude");
        fs::create_dir_all(&previous).unwrap();
        assert_eq!(selected(), Some(previous));
        let data = local.join("Claude-Data/claude_pzs8sxrjxfjjc");
        fs::create_dir_all(&data).unwrap();
        assert_eq!(selected(), Some(data));
        // The generic alias can also open a profile directly under Claude-Data.
        fs::create_dir_all(local.join("Claude-Data/Claude Extensions")).unwrap();
        assert_eq!(selected(), None);
    }
}
