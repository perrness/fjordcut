//! Register only in the selected folder. Never edit global trust, launch a
//! program from a config file, or overwrite a server owned by someone else.
use super::Agent;
use crate::{files, language::tr};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Link {
    Missing,
    Ready,
    Moved,
}

// Only offer path repair for our own exact stdio shape and client marker.
// Never follow or run the command that was read from the project folder.
fn existing(command: &str, dir: &str, exe: &str, args: &[&str]) -> Result<Link> {
    ensure!(
        args.len() == 3 && args[..2] == ["mcp", "--root"],
        conflict()
    );
    // A Mac project may include both client settings. Recognize the old
    // bundle and folder together, without resolving either path on Windows.
    #[cfg(windows)]
    if exe.ends_with(".app/Contents/MacOS/fjordcut")
        && files::mac_reference(Path::new(exe))
        && files::mac_reference(Path::new(args[2]))
    {
        return Ok(Link::Moved);
    }
    ensure!(Path::new(args[2]).is_absolute(), conflict());
    if exe == command && args[2] == dir {
        return Ok(Link::Ready);
    }
    ensure!(
        exe == command
            || (Path::new(exe).is_absolute()
                && (Path::new(exe).ends_with("Contents/MacOS/fjordcut")
                    || (cfg!(windows)
                        && Path::new(exe)
                            .file_name()
                            .is_some_and(|n| n.eq_ignore_ascii_case("Fjordcut.exe"))))),
        conflict()
    );
    Ok(Link::Moved)
}

fn conflict() -> &'static str {
    tr(
        "En annen Fjordcut-tilkobling finnes allerede. Innstillingene er uendret.",
        "A different Fjordcut connection already exists. Settings were left unchanged.",
    )
}

fn invalid() -> &'static str {
    tr(
        "Kan ikke lese klientens innstillinger trygt. Sjekk filen i prosjektmappen.",
        "Cannot safely read the client settings. Check the file in the project folder.",
    )
}

type FileIdentity = (u64, u64);

fn read(path: &Path) -> Result<Option<(String, FileIdentity)>> {
    let file = match files::regular(path, OpenOptions::new().read(true)) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        r => r.context(invalid())?,
    };
    let m = file.metadata()?;
    ensure!(m.len() <= MAX_BYTES, invalid());
    #[cfg(unix)]
    let volume = {
        use std::os::unix::fs::MetadataExt;
        ensure!(m.nlink() == 1, invalid());
        m.dev()
    };
    #[cfg(windows)]
    let volume = {
        let info = files::handle_info(&file)?;
        ensure!(info.nNumberOfLinks == 1, invalid());
        u64::from(info.dwVolumeSerialNumber)
    };
    let identity = (volume, files::identity(&file)?);
    let mut original = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut original)?;
    ensure!(original.len() as u64 == m.len(), invalid());
    Ok(Some((original, identity)))
}

pub(super) fn project_folder(folder: &Path) -> Result<PathBuf> {
    let root = files::canonical(folder)?;
    let home = std::env::home_dir().and_then(|p| files::canonical(&p).ok());
    ensure!(
        root.is_dir() && root.parent().is_some() && home.is_some_and(|p| !p.starts_with(&root)),
        tr(
            "Velg en egen mappe for filmen.",
            "Choose a dedicated folder for your movie."
        )
    );
    Ok(root)
}

impl Agent {
    pub fn link(self, root: &Path) -> Result<Link> {
        self.settings(root, None)
    }

    #[cfg(any(test, all(feature = "ui-test", not(windows))))]
    pub fn configured(self, root: &Path) -> Result<bool> {
        Ok(self.link(root)? == Link::Ready)
    }

    pub fn configure(self, root: &Path, enable: bool) -> Result<()> {
        self.settings(root, Some(enable)).map(drop)
    }

    fn settings(self, folder: &Path, change: Option<bool>) -> Result<Link> {
        let root = project_folder(folder)?;
        let file = root.join(self.config());
        let parent = file.parent().context(invalid())?;
        match parent.symlink_metadata() {
            Ok(m) => ensure!(m.is_dir() && !files::is_link(&m), invalid()),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e).context(invalid()),
        }
        if self == Self::Codex
            && let Some(global) = std::env::var_os("CODEX_HOME")
        {
            ensure!(
                files::canonical(Path::new(&global))
                    .as_deref()
                    .unwrap_or(Path::new(&global))
                    != parent,
                invalid()
            );
        }
        let exe = std::env::current_exe()?;
        let command = exe.to_str().context(invalid())?;
        let dir = root.to_str().context(invalid())?;
        ensure!(
            !command.contains("/AppTranslocation/"),
            tr(
                "Flytt Fjordcut til Programmer og åpne appen der før du kobler til.",
                "Move Fjordcut to Applications and reopen it there before connecting."
            )
        );
        let original = read(&file)?;
        let raw = original.as_ref().map(|(s, _)| s.as_str());
        let (before, text) = match self {
            Agent::Codex => codex(raw.unwrap_or(""), command, dir, change)?,
            Agent::Claude => claude(raw.unwrap_or("{}"), command, dir, change)?,
        };
        if let Some(text) = text {
            ensure!(text.len() as u64 <= MAX_BYTES, invalid());
            if parent != root && !parent.exists() {
                fs::create_dir(parent)?;
            }
            ensure!(
                files::canonical(parent)? == parent && !files::is_link(&parent.symlink_metadata()?),
                invalid()
            );
            let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
            tmp.write_all(text.as_bytes())?;
            tmp.as_file().sync_all()?;
            if let Some((old, metadata)) = original {
                // Recheck for concurrent updates immediately before replacing.
                let (now, identity) = read(&file)?.context(conflict())?;
                ensure!(old == now && identity == metadata, conflict());
                tmp.persist(file)?;
            } else {
                tmp.persist_noclobber(file)?;
            }
        }
        Ok(before)
    }
}

fn codex(
    raw: &str,
    command: &str,
    dir: &str,
    change: Option<bool>,
) -> Result<(Link, Option<String>)> {
    use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, value};
    let mut doc = raw
        .parse::<DocumentMut>()
        .map_err(|_| anyhow::anyhow!(invalid()))?;
    let args = ["mcp", "--root", dir];
    let name = Agent::Codex.name();
    let servers = doc
        .entry("mcp_servers")
        .or_insert_with(|| {
            let mut t = Table::new();
            t.set_implicit(true);
            Item::Table(t)
        })
        .as_table_like_mut()
        .context(invalid())?;
    let before = if let Some(entry) = servers.get("fjordcut") {
        let t = entry.as_table_like().context(conflict())?;
        let env = t
            .get("env")
            .and_then(Item::as_table_like)
            .context(conflict())?;
        ensure!(
            t.len() == 3
                && env.len() == 1
                && env.get("FJORDCUT_CLIENT").and_then(Item::as_str) == Some(name),
            conflict()
        );
        let old = t
            .get("command")
            .and_then(Item::as_str)
            .context(conflict())?;
        let argv = t
            .get("args")
            .and_then(Item::as_array)
            .context(conflict())?
            .iter()
            .map(|v| v.as_str())
            .collect::<Option<Vec<_>>>()
            .context(conflict())?;
        existing(command, dir, old, &argv)?
    } else {
        Link::Missing
    };
    match change {
        Some(true) if before != Link::Ready => {
            let mut server = Table::new();
            server["command"] = value(command);
            server["args"] = value(Array::from_iter(args));
            let mut env = InlineTable::new();
            env.insert("FJORDCUT_CLIENT", name.into());
            server["env"] = value(env);
            servers.insert("fjordcut", Item::Table(server));
        }
        Some(false) if before == Link::Ready => {
            servers.remove("fjordcut");
        }
        _ => return Ok((before, None)),
    }
    let text = doc.to_string();
    text.parse::<DocumentMut>()
        .map_err(|_| anyhow::anyhow!(invalid()))?;
    Ok((before, Some(text)))
}

// Preserve unknown settings verbatim, including large numbers, and reject
// duplicate keys at both levels we modify. Never print client secrets.
type RawMap = std::collections::BTreeMap<String, Box<serde_json::value::RawValue>>;
fn object(raw: &str) -> Result<RawMap> {
    use serde::de::{self, Deserializer, Visitor};
    struct Unique;
    impl<'de> Visitor<'de> for Unique {
        type Value = RawMap;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("object")
        }
        fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<RawMap, A::Error> {
            let mut result = RawMap::new();
            while let Some((key, v)) = map.next_entry()? {
                if result.insert(key, v).is_some() {
                    return Err(de::Error::custom("duplicate key"));
                }
            }
            Ok(result)
        }
    }
    let mut decoder = serde_json::Deserializer::from_str(raw);
    decoder
        .deserialize_map(Unique)
        .and_then(|map| decoder.end().map(|_| map))
        .map_err(|_| anyhow::anyhow!(invalid()))
}

fn claude(
    raw: &str,
    command: &str,
    dir: &str,
    change: Option<bool>,
) -> Result<(Link, Option<String>)> {
    use serde_json::value::to_raw_value;
    ensure!(!command.contains("${") && !dir.contains("${"), invalid());
    let mut doc = object(raw)?;
    let mut servers = object(doc.get("mcpServers").map_or("{}", |s| s.get()))?;
    let entry = json!({"type":"stdio","command":command,"args":["mcp","--root",dir],
                    "env":{"FJORDCUT_CLIENT": Agent::Claude.name()}});
    let before = if let Some(data) = servers.get("fjordcut") {
        let fields = object(data.get())?;
        object(fields.get("env").context(conflict())?.get())?;
        let v: Value = serde_json::from_str(data.get()).map_err(|_| anyhow::anyhow!(conflict()))?;
        ensure!(
            fields.len() == 4 && v["type"] == "stdio" && v["env"] == entry["env"],
            conflict()
        );
        let argv = v["args"]
            .as_array()
            .context(conflict())?
            .iter()
            .map(Value::as_str)
            .collect::<Option<Vec<_>>>()
            .context(conflict())?;
        // Claude expands environment variables. Fjordcut only writes
        // literal paths, so keep a templated entry under the user's control.
        let old = v["command"].as_str().context(conflict())?;
        ensure!(
            !old.contains("${") && argv.iter().all(|arg| !arg.contains("${")),
            conflict()
        );
        existing(command, dir, old, &argv)?
    } else {
        Link::Missing
    };
    match change {
        Some(true) if before != Link::Ready => {
            servers.insert("fjordcut".into(), to_raw_value(&entry)?);
        }
        Some(false) if before == Link::Ready => {
            servers.remove("fjordcut");
        }
        _ => return Ok((before, None)),
    }
    doc.insert("mcpServers".into(), to_raw_value(&servers)?);
    Ok((
        before,
        Some(format!("{}\n", serde_json::to_string_pretty(&doc)?)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    #[test]
    fn scoped_registration_round_trips_without_duplicate_servers() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join(if cfg!(windows) {
            "Sjøen '24 natt 🏔"
        } else {
            "Sjøen '24 \"natt\" 🏔"
        });
        fs::create_dir(&root)?;
        for agent in Agent::ALL {
            let file = root.join(agent.config());
            assert!(!agent.configured(&root)?);
            agent.configure(&root, true)?;
            let once = fs::read_to_string(&file)?;
            assert!(agent.configured(&root)?);
            agent.configure(&root, true)?;
            assert_eq!(fs::read_to_string(&file)?, once);
            agent.configure(&root, false)?;
            assert!(!agent.configured(&root)?);
            agent.configure(&root, false)?;
        }
        Ok(())
    }

    #[test]
    fn moved_folder_can_be_reconnected_without_replacing_custom_servers() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let first = temp.path().join("Original");
        let moved = temp.path().join("New location");
        fs::create_dir(&first)?;
        for client in Agent::ALL {
            client.configure(&first, true)?;
        }
        fs::rename(&first, &moved)?;
        for client in Agent::ALL {
            let file = moved.join(client.config());
            let old = fs::read_to_string(&file)?;
            assert_eq!(client.link(&moved)?, Link::Moved);
            assert_eq!(fs::read_to_string(&file)?, old);
            client.configure(&moved, true)?;
            assert_eq!(client.link(&moved)?, Link::Ready);
            assert!(fs::read_to_string(&file)?.contains("New location"));
            let foreign = old.replace("FJORDCUT_CLIENT", "CUSTOM_SETTING");
            fs::write(&file, &foreign)?;
            assert!(client.configure(&moved, true).is_err());
            assert_eq!(fs::read_to_string(file)?, foreign);
        }
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn copied_mac_registration_can_be_repaired_on_windows() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir(root.join(".codex"))?;
        let app = "/Applications/Fjordcut.app/Contents/MacOS/fjordcut";
        let folder = "/Volumes/Film/Sjøen";
        for agent in Agent::ALL {
            let file = root.join(agent.config());
            let (_, config) = match agent {
                Agent::Codex => codex(
                    "[mcp_servers.other]\ncommand='stay'\n",
                    app,
                    folder,
                    Some(true),
                )?,
                Agent::Claude => claude(
                    r#"{"mcpServers":{"other":{"command":"stay"}}}"#,
                    app,
                    folder,
                    Some(true),
                )?,
            };
            let old = config.unwrap();
            fs::write(&file, &old)?;
            assert_eq!(agent.link(root)?, Link::Moved);
            assert_eq!(fs::read_to_string(&file)?, old);
            agent.configure(root, true)?;
            assert_eq!(agent.link(root)?, Link::Ready);
            let updated = fs::read_to_string(&file)?;
            assert!(updated.contains("other") && updated.contains("stay"));
            assert!(!updated.contains(app) && !updated.contains(folder));

            let mut foreign_entries = vec![
                old.replace(app, "/usr/local/bin/fjordcut"),
                old.replace(folder, "/Volumes/../Elsewhere"),
                old.replace(folder, "C:/Projects"),
                old.replace("FJORDCUT_CLIENT", "CUSTOM_SETTING"),
            ];
            if agent == Agent::Claude {
                foreign_entries.extend([
                    old.replace("/Applications/", "/Users/${USER}/Applications/"),
                    old.replace(folder, "/Users/${USER}/Film"),
                ]);
            }
            for foreign in foreign_entries {
                fs::write(&file, &foreign)?;
                assert!(agent.link(root).is_err());
                assert!(agent.configure(root, true).is_err());
                assert_eq!(fs::read_to_string(&file)?, foreign);
            }
        }
        Ok(())
    }

    #[test]
    fn preserve_other_servers_and_refuse_foreign_entries() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir(root.join(".codex"))?;
        for (agent, data, conflict) in [
            (
                Agent::Codex,
                "# Mine\n[mcp_servers.other]\ncommand = 'stay'\n",
                "[mcp_servers.fjordcut]\ncommand = 'custom'\n",
            ),
            (
                Agent::Claude,
                r#"{"x":12345678901234567890123456789,"mcpServers":{"other":{"command":"stay"}}}"#,
                r#"{"mcpServers":{"fjordcut":{"command":"custom"}}}"#,
            ),
        ] {
            let file = root.join(agent.config());
            fs::write(&file, data)?;
            agent.configure(root, true)?;
            assert!(agent.configured(root)?);
            agent.configure(root, false)?;
            let new = fs::read_to_string(&file)?;
            assert!(new.contains("other") && new.contains("stay"));
            assert!(new.contains(if agent == Agent::Codex {
                "# Mine"
            } else {
                "12345678901234567890123456789"
            }));
            for foreign in [conflict, "broken"] {
                fs::write(&file, foreign)?;
                assert!(agent.configure(root, true).is_err());
                assert!(agent.configure(root, false).is_err());
                assert_eq!(fs::read_to_string(&file)?, foreign);
            }
        }
        Ok(())
    }

    #[test]
    fn configuration_does_not_escape_folder_or_change_duplicate_keys() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("folder");
        fs::create_dir(&root)?;
        #[cfg(unix)]
        symlink(temp.path(), root.join(".codex"))?;
        #[cfg(windows)]
        assert!(
            std::process::Command::new(files::system_exe("cmd.exe")?)
                .args(["/d", "/c", "mklink", "/j", ".codex", ".."])
                .current_dir(&root)
                .status()?
                .success()
        );
        assert!(Agent::Codex.configure(&root, true).is_err());
        assert!(!temp.path().join("config.toml").exists());
        let file = root.join(".mcp.json");
        let target = temp.path().join("other");
        fs::write(&target, "{}")?;
        #[cfg(unix)]
        symlink(&target, &file)?;
        #[cfg(windows)]
        fs::hard_link(&target, &file)?;
        assert!(Agent::Claude.configure(&root, true).is_err());
        assert_eq!(fs::read_to_string(target)?, "{}");
        fs::remove_file(&file)?;
        let data = r#"{"mcpServers":{},"mcpServers":{"other":{}}}"#;
        fs::write(&file, data)?;
        assert!(Agent::Claude.configure(&root, true).is_err());
        assert_eq!(fs::read_to_string(file)?, data);
        Ok(())
    }
}
