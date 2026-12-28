//! GitHub Releases for the desktop app. The CLI and MCP never check for updates.
use super::{Editor, Workers, chrome::btn, style::*};
use crate::language::{tr, translated};
use anyhow::{Result, ensure};
use eframe::egui::{OpenUrl, RichText, Ui};
use egui_phosphor::regular as i;
use semver::Version;
use serde::Deserialize;
use std::time::{Duration, Instant};

const PACKAGE: &str = "Windows-x64";
const INSTALLED: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");

#[derive(Debug)]
pub(super) struct Update {
    version: String,
    url: String,
    notes: String,
}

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

    // Match scripts/package-windows.py. Never open a URL supplied by the response.
    let filename = format!("Fjordcut-{version}-{PACKAGE}.zip");
    ensure!(
        release
            .assets
            .iter()
            .any(|a| a.name == filename && a.state == "uploaded" && a.size > 0),
        "Missing app ZIP for this platform"
    );
    Ok(Some(Update {
        version: version.to_string(),
        url: format!("{RELEASES}/download/{tag}/{filename}"),
        notes: format!("{RELEASES}/tag/{tag}"),
    }))
}

pub(super) fn check() -> Result<Option<Update>> {
    #[cfg(feature = "ui-test")]
    if let Some(dir) = std::env::var_os("FJORDCUT_SMOKE_DIR") {
        let file = std::path::PathBuf::from(dir).join("release.json");
        return newer_release(&std::fs::read(file)?, INSTALLED);
    }

    // Use the system client without user curlrc settings, credentials or redirects.
    let mut curl = crate::files::background(&crate::files::system_exe("curl.exe")?);
    let response = curl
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

#[derive(Default)]
pub(super) struct Updates {
    pub(super) available: Option<Update>,
    next_check: Option<Instant>,
    pub(super) checking: bool,
    failed: bool,
}

impl Updates {
    pub(super) fn due(&self) -> bool {
        !self.checking && self.next_check.is_none_or(|time| Instant::now() >= time)
    }

    pub(super) fn start(&mut self, workers: &Workers) {
        if !self.checking {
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
}

impl Editor {
    // Return the space taken up in the title bar, including the button gap.
    pub(super) fn update_badge(&self, ui: &Ui, right: f32, top: f32) -> f32 {
        let Some(update) = &self.updates.available else {
            return 0.;
        };
        let label = tr("Oppdatering tilgjengelig", "Update available");
        let width = ui
            .painter()
            .layout_no_wrap(label.into(), body(13.5), ACCENT)
            .size()
            .x
            .ceil()
            + 46.;
        let r = at(right - width, top, width, 33.);
        let version = &update.version;
        if action(ui, r, i::DOWNLOAD_SIMPLE, label, Btn::Active)
            .on_hover_text(translated!(
                "Last ned Fjordcut {version} fra GitHub (.zip)",
                "Download Fjordcut {version} from GitHub (.zip)"
            ))
            .clicked()
        {
            ui.ctx().open_url(OpenUrl::new_tab(&update.url));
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
        } else if let Some(update) = &self.updates.available {
            let version = &update.version;
            if btn(
                ui,
                i::DOWNLOAD_SIMPLE,
                &translated!("Last ned Fjordcut {version}", "Download Fjordcut {version}"),
                Btn::Primary,
            ) {
                ui.ctx().open_url(OpenUrl::new_tab(&update.url));
            }
            ui.hyperlink_to(
                tr("Se endringene på GitHub", "Release notes on GitHub"),
                &update.notes,
            );
            ui.label(tr(
                "Avslutt Fjordcut. Pakk ut hele ZIP-filen til en ny mappe, og start Fjordcut.exe.",
                "Quit Fjordcut. Extract the entire ZIP to a new folder and open Fjordcut.exe.",
            ));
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn release() -> Value {
        json!({
            "tag_name": "v0.1.10", "draft": false, "prerelease": false,
            "assets": [
                {"name": "Fjordcut-0.1.10-codec-sources.tar", "state": "uploaded", "size": 49_060_864},
                {"name": format!("Fjordcut-0.1.10-{PACKAGE}.zip"), "state": "uploaded", "size": 29_426_639,
                 "browser_download_url": "https://example.org/other.zip"}
            ]
        })
    }

    #[test]
    fn offers_only_the_newer_platform_zip() {
        let data = serde_json::to_vec(&release()).unwrap();
        let update = newer_release(&data, "0.1.9").unwrap().unwrap();
        assert_eq!(update.version, "0.1.10");
        assert_eq!(
            update.url,
            format!(
                "https://github.com/perrness/fjordcut/releases/download/v0.1.10/Fjordcut-0.1.10-{PACKAGE}.zip"
            )
        );
        assert_eq!(
            update.notes,
            "https://github.com/perrness/fjordcut/releases/tag/v0.1.10"
        );
        let mut other = release();
        other["assets"][1]["name"] = json!("Fjordcut-0.1.10-macOS-arm64.zip");
        assert!(newer_release(&serde_json::to_vec(&other).unwrap(), "0.1.9").is_err());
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
    fn rejects_unpublished_incomplete_or_malformed_updates() {
        for (key, value) in [
            ("/draft", json!(true)),
            ("/prerelease", json!(true)),
            ("/tag_name", json!("v0.1.10-beta.1")),
            ("/tag_name", json!("v0.1.10/other")),
            ("/assets/1/name", json!("Fjordcut-0.1.9-macOS-arm64.zip")),
            ("/assets/1/state", json!("starter")),
            ("/assets/1/size", json!(0)),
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
