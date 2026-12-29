//! Build the bundle on demand so the launcher follows this installation, even
//! outside Applications. No credentials, project paths or content are bundled.
use crate::{files, language::tr, ui::state_folder};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zip::{ZipWriter, write::SimpleFileOptions};

#[cfg(any(windows, test))]
mod windows;

const ID: &str = "local.mcpb.fjordcut.fjordcut";
const LAUNCHER: &[u8] = include_bytes!("../../assets/claude/index.js");
const SETTINGS: &str = "claude://claude.ai/settings/desktop/extensions";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Installation {
    #[default]
    Missing,
    Installed,
    Disabled,
    Update,
}

// Read only Fjordcut's own files in Claude's profile. Never execute a path
// from the installed copy or change Claude's settings.
fn read(path: &Path) -> Option<Vec<u8>> {
    const LIMIT: u64 = 64 * 1024;
    let file = files::regular(path, fs::OpenOptions::new().read(true)).ok()?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= LIMIT as usize).then_some(bytes)
}

fn installation_in(profile: &Path, exe: &Path) -> Installation {
    let dir = profile.join("Claude Extensions").join(ID);
    let json = |path: PathBuf| serde_json::from_slice::<Value>(&read(&path)?).ok();
    let Some(manifest) = json(dir.join("manifest.json")) else {
        return Installation::Missing;
    };
    if manifest["name"] != "fjordcut"
        || manifest["author"]["name"] != "Fjordcut"
        || manifest["server"]["entry_point"] != "server/index.js"
    {
        return Installation::Missing;
    }
    let Some(Value::String(path)) = json(dir.join("server/fjordcut.json")) else {
        return Installation::Missing;
    };
    let Some(launcher) = read(&dir.join("server/index.js")) else {
        return Installation::Missing;
    };
    // The app can move without changing version, and an app update at the
    // same path needs no reinstall unless the launcher itself changed.
    let same = if cfg!(windows) {
        exe.as_os_str().eq_ignore_ascii_case(OsStr::new(&path))
    } else {
        exe == Path::new(&path)
    };
    if !same || launcher != LAUNCHER {
        return Installation::Update;
    }
    let settings = profile
        .join("Claude Extensions Settings")
        .join(format!("{ID}.json"));
    if json(settings).is_some_and(|s| s["isEnabled"] == false) {
        return Installation::Disabled;
    }
    Installation::Installed
}

pub(crate) fn installation() -> Installation {
    let Ok(exe) = std::env::current_exe() else {
        return Installation::Missing;
    };
    #[cfg(feature = "ui-test")]
    if std::env::var_os("FJORDCUT_SMOKE_DIR").is_some() {
        return installation_in(&state_folder().join("Claude"), &exe);
    }
    #[cfg(target_os = "macos")]
    let profile = std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Application Support/Claude"));
    #[cfg(windows)]
    let profile = windows::profile(
        std::env::var_os("LOCALAPPDATA").as_deref(),
        std::env::var_os("APPDATA").as_deref(),
    );
    profile
        .filter(|p| p.is_absolute())
        .map(|p| installation_in(&p, &exe))
        .unwrap_or_default()
}

pub(crate) fn create() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    ensure!(
        !exe.to_string_lossy().contains("/AppTranslocation/"),
        tr(
            "Flytt Fjordcut til Programmer og åpne appen der før du installerer utvidelsen.",
            "Move Fjordcut to Applications and reopen it there before installing the extension."
        )
    );
    bundle(&state_folder().join("extensions"), &exe)
}

/// A successful launch does not imply the user approved the extension.
pub(crate) fn open(path: &Path) -> bool {
    launch(path.as_os_str())
}

pub(crate) fn manage() -> bool {
    launch(OsStr::new(SETTINGS))
}

fn launch(target: &OsStr) -> bool {
    #[cfg(feature = "ui-test")]
    if std::env::var_os("FJORDCUT_SMOKE_DIR").is_some() {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open")
            .args(["-b", "com.anthropic.claudefordesktop"])
            .arg(target)
            .status()
            .is_ok_and(|status| status.success())
    }
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .and_then(|local| windows::command(Path::new(&local), target))
            .is_some_and(|mut cmd| cmd.spawn().is_ok())
    }
}

fn bundle(dir: &Path, exe: &Path) -> Result<PathBuf> {
    ensure!(
        dir.is_absolute() && !dir.is_symlink() && exe.is_absolute(),
        "Invalid app path"
    );
    fs::create_dir_all(dir)?;
    let file = dir.join("Fjordcut.mcpb");
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    let mut zip = ZipWriter::new(&mut tmp);
    let options = SimpleFileOptions::default();
    zip.start_file("manifest.json", options)?;
    serde_json::to_writer_pretty(
        &mut zip,
        &json!({
            "manifest_version":"0.3",
            "name":"fjordcut",
            "display_name":"Fjordcut",
            "version":env!("CARGO_PKG_VERSION"),
            "description":tr(
                "Les og rediger filmen du deler fra KI-assistent i Fjordcut. Velg Stopp deling for å avslutte.",
                "Read and edit the movie you share from AI assistant in Fjordcut. Choose Stop sharing to end access."
            ),
            "author":{"name":"Fjordcut"},
            "homepage":env!("CARGO_PKG_REPOSITORY"),
            "icon":"icon.png",
            "compatibility":{"platforms":[if cfg!(windows) {"win32"} else {"darwin"}],"runtimes":{"node":">=18.0.0"}},
            "tools_generated":true,
            "server":{
                "type":"node","entry_point":"server/index.js",
                "mcp_config":{"command":"node","args":["${__dirname}/server/index.js"]}
            }
        }),
    )?;
    zip.start_file("icon.png", options)?;
    zip.write_all(include_bytes!("../../assets/claude/icon.png"))?;
    zip.start_file("server/index.js", options)?;
    zip.write_all(LAUNCHER)?;
    zip.start_file("server/fjordcut.json", options)?;
    serde_json::to_writer(&mut zip, exe)?;
    zip.finish()?;
    tmp.persist(&file)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::ZipArchive;

    #[test]
    fn only_claudes_installed_copy_counts_and_changes_are_visible() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let profile = temp.path().join("Claude");
        let exe = temp.path().join("Sjøen & film 🌊/Fjordcut");
        let file = bundle(&temp.path().join("extensions"), &exe)?;
        let check = || installation_in(&profile, &exe);
        assert_eq!(check(), Installation::Missing);

        let dir = profile.join("Claude Extensions/local.mcpb.fjordcut.fjordcut");
        ZipArchive::new(fs::File::open(file)?)?.extract(&dir)?;
        assert_eq!(check(), Installation::Installed);
        assert_eq!(
            installation_in(&profile, &temp.path().join("Flyttet/Fjordcut")),
            Installation::Update
        );
        let settings = profile.join("Claude Extensions Settings");
        fs::create_dir(&settings)?;
        let pref = settings.join("local.mcpb.fjordcut.fjordcut.json");
        fs::write(&pref, r#"{"isEnabled":false}"#)?;
        assert_eq!(check(), Installation::Disabled);
        fs::write(&pref, r#"{"isEnabled":true}"#)?;
        assert_eq!(check(), Installation::Installed);

        fs::write(dir.join("server/index.js"), "// previous launcher")?;
        assert_eq!(check(), Installation::Update);
        fs::write(dir.join("manifest.json"), r#"{"name":"another"}"#)?;
        assert_eq!(check(), Installation::Missing);
        fs::remove_dir_all(&dir)?;
        assert_eq!(check(), Installation::Missing);
        Ok(())
    }

    #[test]
    fn installation_path_is_data_and_reinstall_updates_it() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for folder in ["Fjordcut", "Flyttet 🌊 /Sjøen '${HOME}' & Film"] {
            let exe = temp.path().join(folder).join("fjordcut");
            let file = bundle(temp.path(), &exe)?;
            let mut zip = ZipArchive::new(fs::File::open(file)?)?;
            let manifest: Value = serde_json::from_reader(zip.by_name("manifest.json")?)?;
            assert_eq!(manifest["name"], "fjordcut");
            assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
            let entry = manifest["server"]["entry_point"].as_str().unwrap();
            assert_eq!(
                manifest["server"]["mcp_config"]["args"],
                json!([format!("${{__dirname}}/{entry}")])
            );
            assert!(zip.by_name(entry)?.size() > 0);
            assert!(zip.by_name(manifest["icon"].as_str().unwrap())?.size() > 0);
            let installed: PathBuf = serde_json::from_reader(zip.by_name("server/fjordcut.json")?)?;
            assert_eq!(installed, exe);
            assert_eq!(zip.len(), 4);
        }
        Ok(())
    }
}
