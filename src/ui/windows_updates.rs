//! A portable Windows copy updates only its own files. The editor keeps
//! running during download and verification. The swap runs after eframe
//! returns, when the project, player and output handles have been released.
use super::{Editor, INSTALLED, Install, RELEASES, Update, Updates};
use crate::{files, language::tr};
use anyhow::{Context as _, Result, bail, ensure};
use eframe::egui::{Context, ViewportCommand};
use semver::Version;
use serde::Deserialize;
#[cfg(feature = "ui-test")]
use std::{fs, path::Path};
use std::{
    fs::File,
    io,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

#[path = "windows_package.rs"]
mod package;

const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_RECORD: u64 = 8192;
const PREPARING: u8 = 101;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
}

fn stable(tag: &str) -> Option<Version> {
    let v = Version::parse(tag.strip_prefix('v')?).ok()?;
    (v.pre.is_empty() && v.build.is_empty()).then_some(v)
}

fn offer(release: &Release, current: &Version) -> Result<Option<Update>> {
    let tag = &release.tag_name;
    let version = stable(tag).context("Invalid version")?;
    ensure!(
        !release.draft && !release.prerelease,
        "Not a stable release"
    );
    if version <= *current {
        return Ok(None);
    }
    let stem = format!("Fjordcut-{version}-Windows-x64");
    let record = format!("{stem}.json");
    let filename = format!("{stem}.zip");
    let asset = |name: &str| release.assets.iter().find(|a| a.name == name);
    let Some(signature) = asset(&record) else {
        // A Mac-only release should not hide a preceding Windows release.
        ensure!(asset(&filename).is_none(), "Missing Windows signature");
        return Ok(None);
    };
    ensure!(
        signature.state == "uploaded" && (1..=MAX_RECORD).contains(&signature.size),
        "Incomplete signature"
    );
    let zip = asset(&filename).context("Missing Windows ZIP")?;
    ensure!(
        zip.state == "uploaded" && (1..=MAX_BYTES).contains(&zip.size),
        "Incomplete Windows ZIP"
    );
    // Do not follow URLs in the release JSON.
    Ok(Some(Update {
        version: version.to_string(),
        bytes: zip.size,
        url: format!("{RELEASES}/download/{tag}/{filename}"),
        notes: format!("{RELEASES}/tag/{tag}"),
    }))
}

fn newest(data: &[u8], installed: &str) -> Result<Option<Update>> {
    let mut releases: Vec<Release> = serde_json::from_slice(data)?;
    let current = Version::parse(installed)?;
    releases.retain(|r| !r.draft && !r.prerelease && stable(&r.tag_name).is_some());
    releases.sort_by_cached_key(|r| std::cmp::Reverse(stable(&r.tag_name)));
    let mut result = Ok(None);
    for release in releases {
        match offer(&release, &current) {
            Ok(Some(update)) => return Ok(Some(update)),
            Ok(None) => (),
            Err(error) => result = Err(error),
        }
    }
    result
}

fn curl() -> Result<Command> {
    let mut cmd = files::background(&files::system_exe("curl.exe")?);
    cmd.args([
        "--disable",
        "--silent",
        "--fail",
        "--connect-timeout",
        "8",
        "--user-agent",
        "Fjordcut",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
    ]);
    cmd.stdin(Stdio::null()).stderr(Stdio::null());
    Ok(cmd)
}

pub(in crate::ui) fn check() -> Result<Option<Update>> {
    #[cfg(feature = "ui-test")]
    if let Some(dir) = std::env::var_os("FJORDCUT_SMOKE_DIR") {
        // Exercise the signed production archive from a simulated older build.
        return newest(&fs::read(Path::new(&dir).join("release.json"))?, "0.0.0");
    }
    // Releases may be Mac-only. Find the newest signed Windows package.
    let response = curl()?
        .args([
            "--max-time",
            "18",
            "--max-filesize",
            "2097152",
            "--header",
            "Accept: application/vnd.github+json",
            "https://api.github.com/repos/perrness/fjordcut/releases?per_page=20",
        ])
        .output()?;
    ensure!(response.status.success(), "Release check failed");
    newest(&response.stdout, INSTALLED)
}

#[derive(Default)]
struct Progress {
    cancel: AtomicBool,
    percent: AtomicU8,
}

impl Progress {
    fn check(&self) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::Relaxed), "Cancelled");
        Ok(())
    }

    fn fetch(&self, url: &str, destination: &File, limit: u64, report: bool) -> Result<()> {
        self.check()?;
        let mut cmd = curl()?;
        #[cfg(feature = "ui-test")]
        let url = if let Some(dir) = std::env::var_os("FJORDCUT_SMOKE_DIR") {
            let port: u16 = fs::read_to_string(Path::new(&dir).join("port"))?
                .trim()
                .parse()?;
            cmd.args(["--proto", "=http", "--noproxy", "*"]);
            format!(
                "http://127.0.0.1:{port}/{}",
                url.rsplit('/').next().unwrap()
            )
        } else {
            url.to_owned()
        };
        let mut child = cmd
            .args([
                "--location",
                "--max-redirs",
                "5",
                "--max-time",
                if report { "1800" } else { "30" },
                "--speed-limit",
                "1024",
                "--speed-time",
                "30",
                "--max-filesize",
                &limit.to_string(),
            ])
            .arg(url)
            // Pass a newly created file handle. The Windows curl command
            // line may not represent every character in the install path.
            .stdout(destination.try_clone()?)
            .spawn()?;
        drop(cmd);
        let result = (|| -> Result<()> {
            loop {
                self.check()?;
                if let Some(status) = child.try_wait()? {
                    ensure!(status.success(), "Download failed");
                    let size = destination.metadata()?.len();
                    ensure!(
                        size > 0 && size <= limit && (!report || size == limit),
                        "Incomplete download"
                    );
                    return Ok(());
                }
                if let Ok(meta) = destination.metadata() {
                    ensure!(meta.len() <= limit, "Download too large");
                    if report && meta.len() > 0 {
                        self.percent
                            .store((meta.len() * 100 / limit).max(1) as u8, Ordering::Relaxed);
                    }
                }
                thread::sleep(Duration::from_millis(60));
            }
        })();
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
}

struct Transfer {
    progress: Arc<Progress>,
    worker: thread::JoinHandle<Result<package::Prepared>>,
}

#[derive(Default)]
pub(super) struct Backend {
    transfer: Option<Transfer>,
    ready: Option<package::Prepared>,
    after_exit: Option<mpsc::Sender<Request>>,
}

impl Drop for Backend {
    fn drop(&mut self) {
        if let Some(transfer) = self.transfer.take() {
            transfer.progress.cancel.store(true, Ordering::Relaxed);
            let _ = transfer.worker.join();
        }
    }
}

impl Updates {
    pub(in crate::ui) fn download(&mut self) {
        let Some(update) = self.available.clone() else {
            return;
        };
        if self.install.active() || self.checking {
            return;
        }
        let Ok(root) = package::installation() else {
            self.install = Install::Unavailable;
            return;
        };
        let progress = Arc::new(Progress::default());
        let reporter = progress.clone();
        let worker = thread::spawn(move || package::prepare(&root, &update, &reporter));
        self.backend.transfer = Some(Transfer { progress, worker });
        self.install = Install::Connecting;
    }

    pub(in crate::ui) fn cancel(&mut self) {
        if let Some(transfer) = &self.backend.transfer {
            transfer.progress.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub(in crate::ui) fn poll(&mut self, ctx: &Context) {
        let Some(transfer) = &self.backend.transfer else {
            return;
        };
        if !transfer.worker.is_finished() {
            self.install = match transfer.progress.percent.load(Ordering::Relaxed) {
                0 => Install::Connecting,
                PREPARING => Install::Preparing,
                n => Install::Downloading(n),
            };
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        let transfer = self.backend.transfer.take().unwrap();
        let result = transfer.worker.join();
        #[cfg(feature = "ui-test")]
        if let Ok(Err(err)) = &result {
            eprintln!("Test transfer: {err:#}");
        }
        self.install = if transfer.progress.cancel.load(Ordering::Relaxed) {
            Install::Idle
        } else {
            match result {
                Ok(Ok(prepared)) => {
                    self.backend.ready = Some(prepared);
                    Install::Ready
                }
                Ok(Err(err)) if err.downcast_ref::<io::Error>().is_some_and(|e| e.kind() == io::ErrorKind::PermissionDenied) => Install::Unavailable,
                Ok(Err(err)) if err.is::<package::LocalChanges>() => Install::Unavailable,
                Ok(Err(err)) if err.is::<package::Rejected>() => Install::Rejected,
                _ => Install::Failed(tr(
                    "Kontroller nettet, ledig diskplass og at ingen andre oppdaterer denne kopien.",
                    "Check your connection, available disk space and whether this copy is already updating."
                ).to_owned()),
            }
        };
    }
}

pub(in crate::ui) struct Request {
    ready: package::Prepared,
    restart: bool,
    project: Option<PathBuf>,
}

impl Request {
    pub(in crate::ui) fn apply(self) -> Result<()> {
        let result = self.ready.install(|exe| {
            if self.restart {
                let mut cmd = Command::new(exe);
                if let Some(path) = self.project {
                    cmd.arg(path);
                }
                cmd.spawn()?;
            }
            Ok(())
        });
        if let Err(error) = &result {
            if error.is::<package::Rejected>() {
                bail!(tr(
                    "Fjordcut kunne ikke bekrefte den klargjorte oppdateringen. Last ned oppdateringen på nytt.",
                    "Fjordcut could not verify the prepared update. Download the update again.",
                ));
            }
            if error.is::<package::LocalChanges>() {
                bail!(tr(
                    "Oppdateringen ble stoppet fordi filer i appmappen er endret eller mangler. Pakk ut ZIP-filen fra GitHub i en ny mappe du kan skrive til.",
                    "Update stopped because files in the app folder changed or are missing. Extract the GitHub ZIP into a new writable folder.",
                ));
            }
        }
        result.context(tr(
            "Kunne ikke installere Fjordcut. Prøv igjen når alle kopier er lukket.",
            "Could not install Fjordcut. Try again after closing all copies.",
        ))
    }
}

impl Editor {
    pub(in crate::ui) fn with_update_exit(mut self, exit: mpsc::Sender<Request>) -> Self {
        if let Ok(root) = package::installation() {
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(2));
                package::cleanup(&root);
            });
        }
        self.updates.backend.after_exit = Some(exit);
        self
    }

    pub(super) fn close_for_update(&mut self) -> Result<()> {
        if self.updates.backend.ready.is_none() {
            bail!("No verified update");
        }
        self.updates.install = Install::Installing;
        self.ctx.send_viewport_cmd(ViewportCommand::Close);
        Ok(())
    }

    pub(in crate::ui) fn finish_update_on_exit(&mut self) {
        if self.dirty || self.work_in_progress() {
            return;
        }
        let restart = self.updates.install == Install::Installing;
        if (restart || self.updates.install == Install::Ready)
            && let Some(ready) = self.updates.backend.ready.take()
            && let Some(exit) = &self.updates.backend.after_exit
        {
            let _ = exit.send(Request {
                ready,
                restart,
                project: self.store.as_ref().map(|store| store.path.clone()),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn release() -> Value {
        json!({"tag_name":"v0.1.10","draft":false,"prerelease":false,"assets":[
            {"name":"Fjordcut-0.1.10-macOS-arm64.zip","state":"uploaded","size":500},
            {"name":"Fjordcut-0.1.10-Windows-x64.zip","state":"uploaded",
             "size":600,"browser_download_url":"https://example.org/other.zip"},
            {"name":"Fjordcut-0.1.10-Windows-x64.json","state":"uploaded","size":404}
        ]})
    }

    #[test]
    fn only_offers_a_newer_windows_zip_with_a_matching_record() -> Result<()> {
        let mut mac = release();
        mac["tag_name"] = json!("v0.1.11");
        mac["assets"] =
            json!([{"name":"Fjordcut-0.1.11-macOS-arm64.zip","state":"uploaded","size":700}]);
        let mut beta = release();
        beta["tag_name"] = json!("v1.0.0-rc.1");
        let mut draft = release();
        draft["draft"] = json!(true);
        let data = serde_json::to_vec(&[release(), mac, beta, draft])?;
        let update = newest(&data, "0.1.9")?.unwrap();
        assert_eq!(update.version, "0.1.10");
        assert_eq!(
            update.url,
            "https://github.com/perrness/fjordcut/releases/download/v0.1.10/Fjordcut-0.1.10-Windows-x64.zip"
        );
        assert_eq!(
            update.notes,
            "https://github.com/perrness/fjordcut/releases/tag/v0.1.10"
        );
        for current in ["0.1.10", "0.1.11", "0.2.0", "1.0.0"] {
            assert!(newest(&data, current)?.is_none());
        }
        Ok(())
    }

    #[test]
    fn incomplete_upload_does_not_hide_a_complete_earlier_update() -> Result<()> {
        let mut partial = release();
        partial["tag_name"] = json!("v0.1.11");
        partial["assets"] =
            json!([{"name":"Fjordcut-0.1.11-Windows-x64.zip","state":"uploaded","size":500}]);
        let data = serde_json::to_vec(&[partial, release()])?;
        assert_eq!(newest(&data, "0.1.9")?.unwrap().version, "0.1.10");
        assert!(newest(&data, "0.1.10").is_err());
        Ok(())
    }

    #[test]
    fn rejects_incomplete_unpublished_and_malformed_releases() {
        for (key, value) in [
            ("/draft", json!(true)),
            ("/prerelease", json!(true)),
            ("/tag_name", json!("v0.1.10-beta.1")),
            ("/tag_name", json!("v0.1.10/other")),
            ("/assets/1/name", json!("Fjordcut-0.1.9-Windows-x64.zip")),
            ("/assets/1/state", json!("starter")),
            ("/assets/1/size", json!(0)),
            ("/assets/1/size", json!(MAX_BYTES + 1)),
            ("/assets/2/name", json!("Fjordcut-0.1.9-Windows-x64.json")),
            ("/assets/2/state", json!("starter")),
            ("/assets/2/size", json!(0)),
            ("/assets/2/size", json!(MAX_RECORD + 1)),
        ] {
            let mut r = release();
            *r.pointer_mut(key).unwrap() = value;
            let release: Release = serde_json::from_value(r).unwrap();
            assert!(offer(&release, &Version::new(0, 1, 9)).is_err(), "{key}");
        }
        assert!(newest(b"not JSON", "0.1.9").is_err());
    }
}
