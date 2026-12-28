//! Copy an editable request for the chosen client. Never launch a shell,
//! transfer media, register a server or run the requested edits from here.
use super::{Editor, style::*};
use crate::{
    color::Look,
    language::{tr, translated},
    model::{Kind, Ms, Project},
};
use eframe::egui::{ComboBox, Context, RichText, Ui};
use egui_phosphor::regular as i;
use std::path::Path;

pub(super) struct Brief {
    target: Ms,
    shot: Ms,
    look: Look,
    preset: Option<String>,
}

impl Default for Brief {
    fn default() -> Self {
        Self {
            target: 1_200_000,
            shot: 8000,
            look: Look::Travel,
            preset: None,
        }
    }
}

fn length(ms: Ms) -> String {
    if ms >= 60000 && ms % 60000 == 0 {
        format!("{} min", ms / 60000)
    } else {
        format!("{} s", ms as f64 / 1000.)
    }
}
impl Brief {
    fn prompt(&self, project: &Path, p: &Project) -> String {
        let goal = self.target;
        let project = serde_json::json!(project.to_string_lossy());
        let duration = length(goal);
        let shot = self.shot.min((goal / 3).max(1));
        let grade = if let Some(name) = &self.preset {
            format!("preset={}", serde_json::json!(name))
        } else {
            format!("look={}", serde_json::json!(self.look))
        };
        let palette = if self.preset.is_none() && self.look == Look::Travel {
            tr(
                "Gi skyggene et svakt blågrønt skjær og høylysene en varm glød. Bevar hudtoner.",
                "Use subtle teal shadows, warm highlights and natural skin tones.",
            )
        } else {
            ""
        };
        let mut message = translated!(
            "Bruk Fjordcut MCP på {project}. Lag en redigerbar reisevlogg til YouTube på {duration} (target_ms={goal}, shot_ms={shot}, {grade}). {palette} Velg en sterk åpning, varier tempoet og avslutt rolig. Start med get_project(limit=0), scan_footage og scan_status(overview=true, wait_ms=20000). Se nærmere på utvalgte motiver. Gi kapitlene navn med sections[].label i assemble_vlog(dry_run=true, storyboard=8). Lagre en versjon med project_versions(action=save) før du erstatter et eksisterende videospor. Bruk draft_id i originalprosjektet. Bruk bare kamera-LUT som passer kilden. Sjekk klippene med preview_timeline(review_from=0), følg next_offset og vis et bildeark før eksport. Vent på en runde med tilbakemeldinger i appen med get_feedback(wait_ms=45000). Svar og gjør justeringene samlet med edit_timeline og op=reply. Vent på godkjenning før eksport.",
            "Use Fjordcut MCP on {project}. Cut a {duration} editable travel vlog for YouTube (target_ms={goal}, shot_ms={shot}, {grade}). {palette} Open with a strong hook, vary the pace and close on a quiet moment. Start with get_project(limit=0), scan_footage and scan_status(overview=true, wait_ms=20000). Inspect selected subjects. Name chapters with sections[].label in assemble_vlog(dry_run=true, storyboard=8). Use project_versions(action=save) before replacing existing video. Apply the draft_id on the original project. Only use a camera LUT matching the source. Check shots with preview_timeline(review_from=0), follow next_offset and show a contact sheet. Wait for in-app feedback with get_feedback(wait_ms=45000). Batch adjustments and op=reply in one edit_timeline call. Wait for approval before export."
        );
        let mut songs = p
            .sounds
            .iter()
            .filter(|s| s.volume > 0. && s.at_ms < goal && p.media(s.media).is_ok_and(|m| m.music));
        if let Some(song) = songs.next() {
            if songs.next().is_some() {
                message.push_str(tr(
                    " Det er flere musikkklipp. Avklar hvilket som skal styre rytmen før du bruker analyze_music.",
                    " There are several music clips. Confirm which one should set the pace before using analyze_music.",
                ));
            } else {
                let id = song.id;
                message.push_str(&translated!(
                    " Behold musikksporet. Kjør analyze_music med sound_id={id} før grovklippen. Bruk energien og overgangene til å planlegge kapitlene og send rhythm.analysis_id til assemble_vlog for å klippe på takten.",
                    " Keep the music in place. Run analyze_music with sound_id={id} before the rough cut. Plan chapters around its energy and transitions and pass rhythm.analysis_id to assemble_vlog to cut on the beat."
                ));
            }
        }
        message
    }
}

impl Editor {
    fn brief_for_copy(&mut self, project: &Path, available: Ms) -> anyhow::Result<String> {
        self.save()?;
        // The editor defers external changes while this dialog is open.
        anyhow::ensure!(
            self.inode() == self.saved_inode && self.saved_inode != 0,
            tr(
                "Prosjektet er endret. Åpne det på nytt.",
                "Project changed. Reopen it."
            )
        );
        let mut message = self.brief.prompt(project, &self.p);
        if available == 0 {
            message.push_str(tr(
                " Biblioteket har ingen videoer ennå. Avklar hvilke opptak som skal importeres først.",
                " The library has no videos yet. Establish which footage to import first.",
            ));
        }
        Ok(message)
    }

    pub(super) fn edit_brief(&mut self, ui: &mut Ui, ctx: &Context, project: &Path) {
        let brief = &mut self.brief;
        let available = self
            .p
            .media
            .iter()
            .filter(|m| m.kind == Kind::Video)
            .map(|m| m.duration_ms)
            .sum::<Ms>();
        let options = [
            5000, 10000, 15000, 30000, 60000, 120000, 180000, 300000, 600000, 900000, 1200000,
            1800000, 3600000,
        ];
        if available > 0 && brief.target > available {
            brief.target = options
                .iter()
                .rev()
                .copied()
                .find(|&v| v <= available / 2)
                .unwrap_or(available.min(5000));
        }
        if brief
            .preset
            .as_ref()
            .is_some_and(|name| !self.p.presets.contains_key(name))
        {
            brief.preset = None;
        }
        ui.add_space(5.);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Reisevlogg", "Travel vlog")).strong());
            ui.label(RichText::new("·   YouTube").color(SUB));
        });
        ui.columns(3, |cols| {
            cols[0].label(
                RichText::new(tr("Varighet", "Duration"))
                    .size(12.)
                    .color(SUB),
            );
            ComboBox::from_id_salt("brief_target")
                .width(cols[0].available_width())
                .selected_text(length(brief.target))
                .show_ui(&mut cols[0], |ui| {
                    for ms in options
                        .into_iter()
                        .filter(|&n| available == 0 || n <= available)
                    {
                        ui.selectable_value(&mut brief.target, ms, length(ms));
                    }
                    if available > 0 && available < 5000 {
                        ui.selectable_value(&mut brief.target, available, length(available));
                    }
                });
            cols[1].label(
                RichText::new(tr("Klipperytme", "Pacing"))
                    .size(12.)
                    .color(SUB),
            );
            let pace = [
                (4000, tr("Rask", "Fast")),
                (8000, tr("Variert", "Varied")),
                (12000, tr("Rolig", "Relaxed")),
            ];
            let current = pace.iter().find(|p| p.0 == brief.shot).unwrap().1;
            ComboBox::from_id_salt("brief_speed")
                .width(cols[1].available_width())
                .selected_text(current)
                .show_ui(&mut cols[1], |ui| {
                    for (speed, label) in pace {
                        ui.selectable_value(&mut brief.shot, speed, label);
                    }
                });
            cols[2].label(
                RichText::new(tr("Fargestil", "Color style"))
                    .size(12.)
                    .color(SUB),
            );
            ComboBox::from_id_salt("brief_grade")
                .width(cols[2].available_width())
                .truncate()
                .selected_text(brief.preset.as_deref().unwrap_or(brief.look.label()))
                .show_ui(&mut cols[2], |ui| {
                    for look in Look::ALL {
                        if ui
                            .selectable_label(
                                brief.preset.is_none() && brief.look == look,
                                look.label(),
                            )
                            .clicked()
                        {
                            brief.preset = None;
                            brief.look = look;
                        }
                    }
                    if !self.p.presets.is_empty() {
                        ui.separator();
                    }
                    for name in self.p.presets.keys() {
                        if ui
                            .selectable_label(brief.preset.as_ref() == Some(name), name)
                            .clicked()
                        {
                            brief.preset = Some(name.clone());
                        }
                    }
                });
        });
        ui.add_space(5.);
        if super::chrome::btn(
            ui,
            i::CHAT_TEXT,
            tr("Kopier klippeoppdrag", "Copy edit brief"),
            Btn::Primary,
        ) {
            self.perform(|s| {
                let message = s.brief_for_copy(project, available)?;
                ctx.copy_text(message);
                s.notify(tr("Klippeoppdraget er kopiert", "Edit brief copied"));
                Ok(())
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rough_cut_uses_the_audible_timeline_song_only() -> anyhow::Result<()> {
        let mut p = Project::new("Music");
        let path = Path::new("Trip.fjord");
        let mut brief = Brief::default();
        let media = p.import(crate::model::Media {
            id: 0,
            path: "/tmp/song.wav".into(),
            kind: Kind::Audio,
            duration_ms: 12000,
            width: 0,
            height: 0,
            fps: 0.,
            has_audio: true,
            music: false,
            prepared: false,
            sample: None,
        });
        let id = p.add_sound(media, 2000, 400, None)?;
        assert!(!brief.prompt(path, &p).contains("analyze_music"));
        p.classify(media, true)?;
        p.add_sound(media, 0, 0, None)?;
        assert!(!brief.prompt(path, &p).contains("sound_id="));
        p.sounds[1].volume = 0.;
        let message = brief.prompt(path, &p);
        assert!(message.contains(&format!("sound_id={id}")));
        assert!(message.contains("analyze_music") && message.contains("rhythm.analysis_id"));
        brief.target = 2000;
        assert!(!brief.prompt(path, &p).contains("analyze_music"));
        Ok(())
    }

    #[test]
    fn compact_brief_reuses_the_saved_grade_and_project() {
        let b = Brief {
            preset: Some("Oslo".into()),
            ..Default::default()
        };
        let message = b.prompt(Path::new("Norge/My film.fjord"), &Project::new("Film"));
        for expected in [
            "Norge/My film.fjord",
            "target_ms=1200000",
            "shot_ms=8000",
            "preset=\"Oslo\"",
            "limit=0",
            "overview=true",
            "draft_id",
        ] {
            assert!(message.contains(expected));
        }
    }
}
