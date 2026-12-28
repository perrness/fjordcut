//! GitHub Releases for the desktop app. The CLI and MCP never check for updates.
#[cfg(not(windows))]
use super::state_folder;
use super::{Dialog, Editor, Workers, chrome::btn, style::*};
#[cfg(windows)]
#[path = "windows_updates.rs"]
mod windows;
use crate::language::{tr, translated};
use anyhow::{Result, ensure};
#[cfg(not(windows))]
use eframe::egui::Context;
use eframe::egui::{ProgressBar, RichText, Ui};
use egui_phosphor::regular as i;
#[cfg(not(windows))]
use semver::Version;
use serde::Deserialize;
use std::time::{Duration, Instant};
#[cfg(not(windows))]
use std::{
    ffi::{CString, c_char},
    fs,
    path::{Path, PathBuf},
    process::Command,
};
#[cfg(windows)]
pub(super) use windows::check;

const INSTALLED: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
#[cfg(not(windows))]
const RESTART: &str = "update-restart.json";

// Only an explicit restart should reopen a project. A normal quit after
// downloading an update must still lead back to the welcome screen.
#[cfg(not(windows))]
fn remember_project(dir: &Path, version: &str, path: &Path) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut file, &(version, path))?;
    file.persist(dir.join(RESTART))?;
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn take_restart_project(dir: &Path, recent: &[PathBuf]) -> Option<PathBuf> {
    let file = dir.join(RESTART);
    let modified = fs::metadata(&file).ok()?.modified().ok()?;
    let data = fs::read(&file).ok()?;
    fs::remove_file(file).ok()?;
    let (version, path): (String, PathBuf) = serde_json::from_slice(&data).ok()?;
    (version == INSTALLED
        && modified.elapsed().ok()? < Duration::from_secs(300)
        && recent.contains(&path)
        && path.is_file())
    .then_some(path)
}

#[cfg(not(windows))]
unsafe extern "C" {
    fn fc_update_begin(version: *const c_char, url: *const c_char) -> bool;
    fn fc_update_event() -> *mut c_char;
    fn fc_update_cancel() -> bool;
    fn fc_update_install() -> bool;
}

#[derive(Clone, Debug)]
pub(super) struct Update {
    version: String,
    pub(super) url: String,
    notes: String,
    bytes: u64,
}

#[cfg(not(windows))]
fn newer_release(data: &[u8], installed: &str) -> Result<Option<Update>> {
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

    let release: Release = serde_json::from_slice(data)?;
    let tag = release.tag_name;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(&tag))?;
    ensure!(
        !release.draft && !release.prerelease && version.pre.is_empty() && version.build.is_empty(),
        "Expected a stable Fjordcut release"
    );
    if !version.cmp_precedence(&Version::parse(installed)?).is_gt() {
        return Ok(None);
    }

    // Match scripts/package.sh. Never open a URL supplied by the response.
    let filename = format!("Fjordcut-{version}-macOS-arm64.zip");
    let uploaded = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == name && a.state == "uploaded" && a.size > 0)
    };
    let Some(zip) = uploaded(&filename) else {
        anyhow::bail!("Missing Mac app ZIP");
    };
    ensure!(uploaded("appcast.xml").is_some(), "Missing update feed");
    Ok(Some(Update {
        version: version.to_string(),
        url: format!("{RELEASES}/download/{tag}/{filename}"),
        notes: format!("{RELEASES}/tag/{tag}"),
        bytes: zip.size,
    }))
}

#[cfg(not(windows))]
pub(super) fn check() -> Result<Option<Update>> {
    #[cfg(feature = "ui-test")]
    if let Some(dir) = std::env::var_os("FJORDCUT_SMOKE_DIR") {
        let file = std::path::PathBuf::from(dir).join("release.json");
        return newer_release(&std::fs::read(file)?, INSTALLED);
    }

    // Use the system client without user curlrc settings, credentials or redirects.
    let response = Command::new("/usr/bin/curl")
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--connect-timeout",
            "4",
            "--max-time",
            "10",
            "--max-filesize",
            "1048576",
            "--user-agent",
            "Fjordcut",
            "--header",
            "Accept: application/vnd.github+json",
            "https://api.github.com/repos/perrness/fjordcut/releases/latest",
        ])
        .output()?;
    ensure!(response.status.success(), "Release check failed");
    newer_release(&response.stdout, INSTALLED)
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Install {
    #[default]
    Idle,
    Connecting,
    Downloading(u8),
    Preparing,
    Ready,
    Installing,
    Failed(String),
    Rejected,
    Unavailable,
}

impl Install {
    fn active(&self) -> bool {
        matches!(
            self,
            Self::Connecting
                | Self::Downloading(_)
                | Self::Preparing
                | Self::Ready
                | Self::Installing
        )
    }
}

#[derive(Default)]
pub(super) struct Updates {
    pub(super) available: Option<Update>,
    next_check: Option<Instant>,
    pub(super) checking: bool,
    failed: bool,
    pub(super) install: Install,
    #[cfg(windows)]
    backend: windows::Backend,
}

impl Updates {
    pub(super) fn due(&self) -> bool {
        !self.checking
            && !self.install.active()
            && self.next_check.is_none_or(|time| Instant::now() >= time)
    }

    pub(super) fn start(&mut self, workers: &Workers) {
        if !self.checking && !self.install.active() {
            self.install = Install::Idle;
            self.checking = true;
            workers.check_updates();
        }
    }

    pub(super) fn finish(&mut self, result: Result<Option<Update>>) {
        self.checking = false;
        self.failed = result.is_err();
        let hours = if self.failed { 1 } else { 12 };
        self.next_check = Some(Instant::now() + Duration::from_secs(hours * 3600));
        self.available = result.ok().flatten();
    }

    #[cfg(not(windows))]
    fn download(&mut self) {
        let Some(update) = &self.available else {
            return;
        };
        if self.install.active() || self.checking {
            return;
        }
        // Both strings are built locally from a parsed stable version.
        let version = CString::new(update.version.as_str()).unwrap();
        let url = CString::new(update.url.as_str()).unwrap();
        self.install = if unsafe { fc_update_begin(version.as_ptr(), url.as_ptr()) } {
            Install::Connecting
        } else {
            Install::Unavailable
        };
    }

    #[cfg(not(windows))]
    pub(super) fn cancel(&mut self) {
        if unsafe { fc_update_cancel() } {
            self.install = Install::Idle;
        }
    }

    #[cfg(not(windows))]
    pub(super) fn poll(&mut self, ctx: &Context) {
        if !self.install.active() {
            return;
        }
        let event = unsafe { fc_update_event() };
        if !event.is_null() {
            self.install = unsafe { crate::media::answer(event) }.unwrap_or(Install::Rejected);
        }
        if !matches!(self.install, Install::Ready) {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
}

impl Editor {
    // Return the space taken up in the title bar, including the button gap.
    pub(super) fn update_badge(&mut self, ui: &Ui, right: f32, top: f32) -> f32 {
        let Some(update) = &self.updates.available else {
            return 0.;
        };
        let label = match self.updates.install {
            Install::Connecting => tr("Kobler til …", "Connecting…").into(),
            Install::Downloading(p) => translated!("Laster ned {p} %", "Downloading {p}%"),
            Install::Preparing => tr("Klargjør …", "Preparing…").into(),
            Install::Ready => tr("Klar til omstart", "Ready to restart").into(),
            Install::Installing => tr("Installerer …", "Installing…").into(),
            _ => tr("Oppdatering tilgjengelig", "Update available").to_owned(),
        };
        // Keep the target stable while the percentage changes between mouse down and up.
        let measure = if matches!(self.updates.install, Install::Downloading(_)) {
            tr("Laster ned 100 %", "Downloading 100%").to_owned()
        } else {
            label.clone()
        };
        let width = ui
            .painter()
            .layout_no_wrap(measure, body(13.5), ACCENT)
            .size()
            .x
            .ceil()
            + 46.;
        let r = at(right - width, top, width, 33.);
        let version = &update.version;
        let start = self.updates.install == Install::Idle && !self.updates.checking;
        let mb = update.bytes.div_ceil(1_000_000);
        let tip = if start {
            translated!(
                "Last ned Fjordcut {version} ({mb} MB)",
                "Download Fjordcut {version} ({mb} MB)"
            )
        } else {
            translated!(
                "Vis oppdatering til Fjordcut {version}",
                "Show update to Fjordcut {version}"
            )
        };
        if action_with_id(
            ui,
            "update-badge",
            r,
            i::DOWNLOAD_SIMPLE,
            &label,
            Btn::Active,
        )
        .on_hover_text(tip)
        .clicked()
        {
            self.show_dialog(Dialog::Updates);
            if start {
                self.updates.download();
            }
        }
        width + 11.
    }

    pub(super) fn updates_modal(&mut self, ui: &mut Ui) {
        ui.label(RichText::new(format!("Fjordcut {INSTALLED}")).color(SUB));
        ui.add_space(3.);
        if self.updates.checking {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Ser etter oppdateringer …", "Checking for updates…"));
            });
        } else if self.updates.failed {
            ui.label(tr(
                "Kunne ikke se etter oppdateringer på GitHub.",
                "Could not check for updates on GitHub.",
            ));
            if btn(
                ui,
                i::ARROWS_CLOCKWISE,
                tr("Prøv igjen", "Try again"),
                Btn::Soft,
            ) {
                self.updates.start(&self.workers);
            }
        } else if self.updates.available.is_some() {
            self.install_controls(ui);
        } else {
            ui.colored_label(
                ACCENT,
                tr("Fjordcut er oppdatert.", "Fjordcut is up to date."),
            );
        }
        ui.add_space(5.);
        ui.separator();
        if ui
            .checkbox(
                &mut self.prefs.automatic_updates,
                tr(
                    "Se etter oppdateringer automatisk",
                    "Automatically check for updates",
                ),
            )
            .changed()
        {
            self.perform(|s| s.prefs.save());
        }
    }

    fn install_controls(&mut self, ui: &mut Ui) {
        let update = self.updates.available.as_ref().unwrap();
        let version = &update.version;
        let mb = update.bytes.div_ceil(1_000_000);
        ui.strong(format!("Fjordcut {version}  ·  {mb} MB"));
        ui.add_space(4.);
        match &self.updates.install {
            Install::Idle => {
                if btn(
                    ui,
                    i::DOWNLOAD_SIMPLE,
                    tr("Last ned oppdatering", "Download update"),
                    Btn::Primary,
                ) {
                    self.updates.download();
                }
            }
            Install::Connecting | Install::Downloading(_) => {
                if let Install::Downloading(p) = self.updates.install {
                    ui.add(
                        ProgressBar::new(p as f32 / 100.)
                            .show_percentage()
                            .fill(ACCENT),
                    );
                } else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Henter oppdateringen …", "Getting the update…"));
                    });
                }
                ui.label(tr(
                    "Du kan lukke dette vinduet og redigere videre. Når oppdateringen er klar, installeres den neste gang du avslutter.",
                    "You can close this window and keep editing. Once ready, the update will install when you quit.",
                ));
                if btn(
                    ui,
                    i::X,
                    tr("Avbryt nedlasting", "Cancel download"),
                    Btn::Soft,
                ) {
                    self.updates.cancel();
                }
            }
            Install::Preparing | Install::Installing => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(if self.updates.install == Install::Preparing {
                        tr("Kontrollerer og pakker ut …", "Verifying and unpacking…")
                    } else {
                        tr("Installerer oppdateringen …", "Installing the update…")
                    });
                });
            }
            Install::Ready => {
                let busy = self.work_in_progress();
                ui.label(if busy {
                    tr("Vent til jobben er ferdig før du starter på nytt.", "Wait for the current job to finish before restarting.")
                } else {
                    tr("Fjordcut lagrer prosjektet og åpner det igjen etter omstart. Du kan også fortsette å redigere og oppdatere når du avslutter.", "Fjordcut saves and reopens your project on restart. You can also keep editing and update when you quit.")
                });
                if btn(
                    ui,
                    i::ARROWS_CLOCKWISE,
                    tr("Installer og start på nytt", "Install and restart"),
                    if busy { Btn::Disabled } else { Btn::Primary },
                ) && !busy
                {
                    self.perform(Self::restart_for_update);
                }
            }
            Install::Unavailable => {
                #[cfg(windows)]
                ui.label(tr(
                    "Appmappen er skrivebeskyttet, ufullstendig eller endret. Kopier lenken til nettleseren og pakk ut ZIP-filen i en ny mappe du kan skrive til.",
                    "The app folder is read-only, incomplete or modified. Copy the link into your browser and extract the ZIP to a new writable folder.",
                ));
                #[cfg(not(windows))]
                ui.label(tr(
                    "Kan ikke oppdatere denne kopien direkte. Kopier lenken og lim den inn i nettleseren.",
                    "This copy cannot update itself. Copy the link and paste it into your browser.",
                ));
                if btn(
                    ui,
                    i::COPY,
                    tr("Kopier nedlastingslenke", "Copy download link"),
                    Btn::Soft,
                ) {
                    ui.ctx().copy_text(update.url.clone());
                    self.notify(tr("Lenken er kopiert", "Link copied"));
                }
            }
            Install::Failed(_) | Install::Rejected => {
                ui.colored_label(
                    ALERT,
                    tr("Oppdateringen ble stoppet.", "The update was stopped."),
                );
                if let Install::Failed(error) = &self.updates.install {
                    ui.label(error);
                } else {
                    ui.label(tr(
                        "Kunne ikke bekrefte oppdateringen. Se etter nye versjoner igjen.",
                        "Could not verify the update. Check for updates again.",
                    ));
                }
                if btn(
                    ui,
                    i::ARROWS_CLOCKWISE,
                    tr("Sjekk på nytt", "Check again"),
                    Btn::Soft,
                ) {
                    self.updates.start(&self.workers);
                }
            }
        }
        if let Some(update) = &self.updates.available {
            ui.hyperlink_to(
                tr("Se endringene på GitHub", "Release notes on GitHub"),
                &update.notes,
            );
        }
    }

    pub(super) fn restart_for_update(&mut self) -> Result<()> {
        ensure!(
            self.updates.install == Install::Ready,
            "Update is not ready"
        );
        ensure!(
            !self.work_in_progress(),
            tr("Vent med omstart", "Wait before restarting")
        );
        self.save()?;
        ensure!(
            !self.dirty,
            tr("Prosjektet er ikke lagret", "Project not saved")
        );
        self.remember_position(true);
        #[cfg(windows)]
        self.close_for_update()?;
        #[cfg(not(windows))]
        {
            if let (Some(store), Some(update)) = (&self.store, &self.updates.available) {
                remember_project(&state_folder(), &update.version, &store.path)?;
            }
            if unsafe { fc_update_install() } {
                self.updates.install = Install::Installing;
            } else {
                let _ = fs::remove_file(state_folder().join(RESTART));
                self.updates.install = Install::Rejected;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(windows))]
    use serde_json::{Value, json};

    #[test]
    #[cfg(not(windows))]
    fn resumes_a_recent_project_once_on_the_requested_version_only() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dir = dir.path();
        let project = dir.join("På fjellet.fjord");
        fs::write(&project, "")?;
        let recent = std::slice::from_ref(&project);
        remember_project(dir, "another-version", &project)?;
        assert_eq!(take_restart_project(dir, recent), None);
        remember_project(dir, INSTALLED, &project)?;
        assert_eq!(take_restart_project(dir, &[]), None);
        remember_project(dir, INSTALLED, &project)?;
        assert_eq!(take_restart_project(dir, recent), Some(project.clone()));
        assert_eq!(take_restart_project(dir, recent), None);
        Ok(())
    }

    #[test]
    fn checks_cannot_replace_a_download_or_pending_install() {
        let mut updates = Updates::default();
        for stage in [
            Install::Connecting,
            Install::Downloading(35),
            Install::Preparing,
            Install::Ready,
            Install::Installing,
        ] {
            updates.install = stage;
            assert!(!updates.due());
        }
        updates.install = Install::Failed("offline".into());
        assert!(updates.due());
    }

    #[cfg(not(windows))]
    fn release() -> Value {
        json!({
            "tag_name": "v0.1.10", "draft": false, "prerelease": false,
            "assets": [
                {"name": "Fjordcut-0.1.10-codec-sources.tar", "state": "uploaded", "size": 49_060_864},
                {"name": "Fjordcut-0.1.10-macOS-arm64.zip", "state": "uploaded", "size": 29_426_639,
                 "browser_download_url": "https://example.org/other.zip"},
                {"name": "appcast.xml", "state": "uploaded", "size": 1024}
            ]
        })
    }

    #[test]
    #[cfg(not(windows))]
    fn offers_only_the_newer_mac_zip() {
        let data = serde_json::to_vec(&release()).unwrap();
        let update = newer_release(&data, "0.1.9").unwrap().unwrap();
        assert_eq!(update.version, "0.1.10");
        assert_eq!(
            update.url,
            "https://github.com/perrness/fjordcut/releases/download/v0.1.10/Fjordcut-0.1.10-macOS-arm64.zip"
        );
        assert_eq!(
            update.notes,
            "https://github.com/perrness/fjordcut/releases/tag/v0.1.10"
        );
        for current in ["0.1.10", "0.1.11", "0.2.0", "1.0.0"] {
            assert!(newer_release(&data, current).unwrap().is_none());
        }
    }

    #[test]
    fn retries_after_an_hour_then_resumes_regular_checks() {
        let mut updates = Updates::default();
        assert!(updates.due());
        for (result, hours) in [(Err(anyhow::anyhow!("offline")), 1), (Ok(None), 12)] {
            let delay = Duration::from_secs(hours * 3600);
            let earliest = Instant::now() + delay;
            updates.finish(result);
            let latest = Instant::now() + delay;
            assert!((earliest..=latest).contains(&updates.next_check.unwrap()));
            assert!(!updates.due());
            assert!(updates.available.is_none());
        }
    }

    #[test]
    #[cfg(not(windows))]
    fn rejects_unpublished_incomplete_or_malformed_updates() {
        for (key, value) in [
            ("/draft", json!(true)),
            ("/prerelease", json!(true)),
            ("/tag_name", json!("v0.1.10-beta.1")),
            ("/tag_name", json!("v0.1.10/other")),
            ("/assets/1/name", json!("Fjordcut-0.1.9-macOS-arm64.zip")),
            ("/assets/1/state", json!("starter")),
            ("/assets/1/size", json!(0)),
            ("/assets/2/name", json!("other.xml")),
            ("/assets/2/state", json!("starter")),
            ("/assets/2/size", json!(0)),
            ("/assets", json!([])),
        ] {
            let mut data = release();
            *data.pointer_mut(key).unwrap() = value;
            assert!(
                newer_release(&serde_json::to_vec(&data).unwrap(), "0.1.9").is_err(),
                "{key}"
            );
        }
        assert!(newer_release(b"not JSON", "0.1.9").is_err());
    }
}
