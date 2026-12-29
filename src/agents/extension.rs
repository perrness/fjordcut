//! Build the bundle on demand so the launcher follows this installation, even
//! outside Applications. No credentials, project paths or content are bundled.
use crate::{language::tr, ui::state_folder};
use anyhow::{Result, ensure};
use serde_json::json;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use zip::{ZipWriter, write::SimpleFileOptions};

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

/// Ask Claude Desktop to display its own install confirmation. Opening the
/// file doesn't tell us whether the user chose to install the extension.
#[cfg(target_os = "macos")]
pub(crate) fn open(path: &Path) -> bool {
    std::process::Command::new("/usr/bin/open")
        .args(["-b", "com.anthropic.claudefordesktop"])
        .arg(path)
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(windows)]
pub(crate) fn open(path: &Path) -> bool {
    use std::{os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // Open the generated .mcpb through its registered file association.
    // The UTF-16 buffer is NUL terminated and lives through ShellExecuteW.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            file.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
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
    zip.write_all(include_bytes!("../../assets/claude/index.js"))?;
    zip.start_file("server/fjordcut.json", options)?;
    serde_json::to_writer(&mut zip, exe)?;
    zip.finish()?;
    tmp.persist(&file)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use zip::ZipArchive;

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
