//! Play the same piece of film against a proposed soundtrack. Only Apply
//! edits the project. A reload from another editor invalidates the proposal.
use super::{Editor, Tab, inspector::slider, library::waveform, style::*};
use crate::{
    language::{tr, translated},
    model::{Id, Kind, Ms, Project},
    music::Song,
};
use anyhow::{Context, Result, ensure};
use eframe::egui::*;
use egui_phosphor::regular as i;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Original,
    Trial,
}

pub(super) struct Panel {
    choices: Vec<Id>,
    origin: Ms,
    insert: Ms,
    end: Ms,
    media: Id,
    offset: Ms,
    volume: f64,
    replace: Option<Id>,
    side: Option<Side>,
    pub pending: bool,
    pub until: Ms,
}

impl Panel {
    fn song(&self, p: &Project) -> Result<Song> {
        let duration = if self.replace.is_none() {
            Some((self.end - self.insert).min(p.media(self.media)?.duration_ms - self.offset))
        } else {
            None
        };
        Ok(Song {
            media: self.media,
            volume: Some(self.volume),
            at_ms: self.replace.is_none().then_some(self.insert),
            in_ms: Some(self.offset),
            duration_ms: duration,
            replace_id: self.replace,
        })
    }
    fn listen_from(&self, p: &Project) -> Ms {
        self.replace
            .and_then(|id| p.position(id))
            .unwrap_or(self.insert)
    }
}

impl Editor {
    pub(super) fn open_music(&mut self, choice: Option<Id>) -> Result<()> {
        if self.music.is_some() {
            self.close_music(true);
            return Ok(());
        }
        if choice.is_none()
            && (self.p.clips.is_empty() || !self.p.media.iter().any(|m| m.kind == Kind::Audio))
        {
            return self.open_catalog();
        }
        ensure!(
            !self.p.clips.is_empty(),
            tr(
                "Legg først en video på tidslinjen",
                "First add video to the timeline"
            )
        );
        self.pause();
        self.save()?;
        let end = self.p.duration();
        let (insert, end) = match self.review.range {
            [Some(a), Some(b)] if a < b && b <= end => (a, b),
            _ => (if self.head + 5 >= end { 0 } else { self.head }, end),
        };
        let audio = |id: &Id| self.p.media(*id).is_ok_and(|m| m.kind == Kind::Audio);
        let matching = self.p.sounds.iter().filter(|a| {
            a.at_ms <= insert
                && insert < a.at_ms + a.duration()
                && self.p.media(a.media).is_ok_and(|m| m.music)
        });
        let active = matching.min_by_key(|a| Some(a.id) != self.selected);
        let media = choice
            .or(self.focused)
            .filter(audio)
            .or_else(|| {
                self.p
                    .media
                    .iter()
                    .filter(|m| m.kind == Kind::Audio)
                    .min_by_key(|m| (!m.music, Some(m.id) == active.map(|a| a.media)))
                    .map(|m| m.id)
            })
            .context(crate::language::hint!(
                "Importer musikk eller lyd med ⌘I først",
                "Import music or audio first with ⌘I",
            ))?;
        let mut choices = self
            .p
            .media
            .iter()
            .filter(|m| m.kind == Kind::Audio)
            .collect::<Vec<_>>();
        choices.sort_by_cached_key(|m| (m.id != media, !m.music, m.display_name().to_lowercase()));
        let choices = choices.into_iter().map(|m| m.id).collect();
        self.music = Some(Panel {
            choices,
            origin: self.head,
            insert,
            end,
            media,
            offset: Song::initial_offset(media, active),
            volume: active.map_or(0.25, |a| a.volume),
            replace: active.map(|a| a.id),
            side: None,
            pending: false,
            until: end,
        });
        if choice.is_some()
            && let Err(error) = self.start_music(true)
        {
            self.close_music(true);
            return Err(error);
        }
        self.set_scopes(false);
        self.focus_viewer = false;
        Ok(())
    }

    pub(super) fn close_music(&mut self, restore: bool) {
        if let Some(panel) = self.music.take() {
            self.pause();
            if restore {
                self.head = panel.origin.min(self.p.duration());
                self.rail.follow = true;
            }
            if panel.side.is_some() {
                self.refresh();
            }
        }
    }

    pub(super) fn start_music(&mut self, trial: bool) -> Result<()> {
        self.pause();
        let panel = self.music.as_mut().context("Open music first")?;
        let mut proposal = self.p.clone();
        let song = panel.song(&self.p)?;
        let id = song.apply(&mut proposal)?;
        proposal.validate()?;
        let item = proposal
            .sounds
            .iter()
            .find(|s| s.id == id)
            .expect("applied song");
        let end = item.at_ms + item.duration();
        // When replacing an existing bed, compare near the playhead whenever
        // the proposed audio reaches it. Never start in a silent tail.
        let head = if (item.at_ms..end).contains(&panel.insert) {
            panel.insert
        } else {
            item.at_ms
        };
        let until = (head + 12000).min(end).min(panel.end);
        let mix = if trial { &proposal } else { &self.p };
        mix.check_music(head..until)?;
        self.head = head;
        panel.until = until;
        panel.side = Some(if trial { Side::Trial } else { Side::Original });
        panel.pending = true;
        self.rail.follow = true;
        self.workers.refresh(mix, self.quality, self.bypass);
        self.loading = true;
        self.load_started = std::time::Instant::now();
        self.preview_error = None;
        Ok(())
    }

    pub(super) fn keep_music(&mut self) -> Result<()> {
        let panel = self.music.as_ref().context("Open music first")?;
        // Enter also works without starting a trial. The file might have
        // been replaced after an earlier, successful listen.
        if panel.volume > 0. {
            self.p.media(panel.media)?.check_music_source()?;
        }
        let song = panel.song(&self.p)?;
        let mut proposal = self.p.clone();
        let id = song.apply(&mut proposal)?;
        proposal.validate()?;
        if self.p == proposal {
            self.close_music(true);
            self.notify(tr("Musikken er uendret", "Music unchanged"));
            return Ok(());
        }
        self.pause();
        self.music = None;
        self.p = proposal;
        self.select(id, true);
        self.tab = Tab::Audio;
        self.change(true);
        self.save()?;
        self.notify(crate::language::hint!(
            "Musikk lagt på   ·   ⌘Z for å angre",
            "Music applied   ·   ⌘Z to undo",
        ));
        Ok(())
    }

    pub(super) fn music_panel(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0, PANEL);
        let w = r.width() - 28.;
        let header = inside(r, 14., 7., w, 30.);
        icon(
            ui,
            header.left_center() + vec2(10., 0.),
            i::HEADPHONES,
            19.,
            ACCENT,
        );
        text(
            ui,
            header.left_center() + vec2(28., 0.),
            Align2::LEFT_CENTER,
            tr("Prøv musikk", "Audition music"),
            bold(16.),
            MAIN,
        );
        if tool(
            ui,
            inside(header, w - 56., 2., 25., 26.),
            i::CLOUD_ARROW_DOWN,
            tr("Finn musikk på Free To Use", "Find music on Free To Use"),
            false,
            true,
        ) {
            self.perform(Self::open_catalog);
            return;
        }
        if tool(
            ui,
            inside(header, w - 25., 2., 25., 26.),
            i::X,
            tr("Avbryt  Esc", "Cancel  Esc"),
            false,
            true,
        ) {
            self.close_music(true);
            return;
        }
        let mut state = self.music.take().expect("open panel");
        let bottom = r.height() - 183.;
        let list = inside(r, 12., 43., w + 4., bottom - 47.);
        let mut pane = child(ui, "audition_list", list);
        let mut play = None;
        let mut changed = false;
        let previous_media = state.media;
        pane.spacing_mut().item_spacing.y = 4.;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(&mut pane, 40., state.choices.len(), |ui, rows| {
                for index in rows {
                    let id = &state.choices[index];
                    self.need_media(*id);
                    let Ok(m) = self.p.media(*id) else {
                        continue;
                    };
                    let (name, duration, path) = (m.display_name(), &m.duration_ms, &m.path);
                    let row = ui.allocate_space(vec2(w, 40.)).1;
                    let res = hit(ui, ("song", *id), row).on_hover_text(
                        m.freetouse
                            .as_ref()
                            .map_or_else(|| m.name().into(), |c| c.text()),
                    );
                    let active = state.media == *id;
                    let fg = if active { ACCENT } else { SOFT };
                    ui.painter().rect_filled(
                        row,
                        7,
                        if active {
                            ACTIVE
                        } else if res.hovered() {
                            HOVER
                        } else {
                            RAISED
                        },
                    );
                    icon(
                        ui,
                        row.left_center() + vec2(18., 0.),
                        if active && state.side == Some(Side::Trial) && self.playing {
                            i::SPEAKER_HIGH
                        } else {
                            i::PLAY
                        },
                        16.,
                        fg,
                    );
                    fit_text(
                        ui,
                        inside(row, 36., 3., w - 98., 18.),
                        &name,
                        body(12.5),
                        fg,
                    );
                    text(
                        ui,
                        row.right_top() + vec2(-10., 13.),
                        Align2::RIGHT_CENTER,
                        clock(*duration),
                        mono(11.),
                        SUB,
                    );
                    if let Some(data) = self.waves.get(path) {
                        waveform(ui, inside(row, 36., 23., w - 48., 11.), data, 0., 1., fg);
                    }
                    if res.clicked() {
                        state.media = *id;
                        play = Some(true);
                    }
                }
            });
        let footer = inside(r, 14., bottom, w, 183.);
        rule(ui, footer.left_top(), footer.right_top());
        let at = state.listen_from(&self.p);
        let destination =
            |id: Option<Id>| match id.and_then(|id| self.p.sounds.iter().find(|a| a.id == id)) {
                Some(a) => translated!(
                    "Bytt ut {}",
                    "Replace {}",
                    self.p.media(a.media).unwrap().display_name()
                ),
                None => translated!("Legg til ved {}", "Add at {}", precise(state.insert)),
            };
        let mut combo = child(ui, "track_select", inside(footer, 0., 7., w, 26.));
        let before = state.replace;
        ComboBox::from_id_salt("replace_music")
            .width(w)
            .truncate()
            .selected_text(destination(before))
            .show_ui(&mut combo, |ui| {
                ui.set_max_width(w.max(240.));
                ui.selectable_value(&mut state.replace, None, destination(None));
                for a in &self.p.sounds {
                    if a.at_ms <= state.insert
                        && state.insert < a.at_ms + a.duration()
                        && self.p.media(a.media).is_ok_and(|m| m.music)
                    {
                        ui.selectable_value(
                            &mut state.replace,
                            Some(a.id),
                            format!("{}  ·  {}", destination(Some(a.id)), precise(a.at_ms)),
                        );
                    }
                }
            });
        if previous_media != state.media || before != state.replace {
            let item = state
                .replace
                .and_then(|id| self.p.sounds.iter().find(|s| s.id == id));
            state.offset = Song::initial_offset(state.media, item);
            if before != state.replace {
                state.volume = item.map_or(0.25, |s| s.volume);
            }
            changed = true;
        }
        let max = self
            .p
            .media(state.media)
            .map_or(1, |m| m.duration_ms.max(1));
        let mut controls = child(ui, "song_levels", inside(footer, 0., 36., w, 57.));
        let (mut seconds, gain) = (state.offset as f64 / 1000., state.volume);
        if max > 1 {
            slider(
                &mut controls,
                tr("Låtstart (s)", "Song in (s)"),
                &mut seconds,
                0.0..=(max - 1) as f64 / 1000.,
                0.,
            );
        }
        slider(
            &mut controls,
            tr("Volum", "Volume"),
            &mut state.volume,
            0.0..=1.0,
            0.25,
        );
        let offset = ((seconds * 1000.).round() as Ms).clamp(0, max - 1);
        changed |= offset != state.offset || state.volume != gain;
        state.offset = offset;
        let btn = (w - 6.) / 2.;
        for (j, label, side) in [
            (0, tr("A  Nå", "A  Current"), Side::Original),
            (1, tr("B  Forslag", "B  Try song"), Side::Trial),
        ] {
            if action(
                ui,
                inside(footer, j as f32 * (btn + 6.), 98., btn, 29.),
                i::PLAY,
                label,
                if state.side == Some(side) {
                    Btn::Active
                } else {
                    Btn::Soft
                },
            )
            .clicked()
            {
                play = Some(side == Side::Trial);
            }
        }
        let apply = action(
            ui,
            inside(footer, 0., 134., w, 33.),
            i::CHECK,
            if state.replace.is_some() {
                tr("Bytt musikk", "Replace music")
            } else {
                tr("Bruk låten", "Use song")
            },
            Btn::Primary,
        )
        .on_hover_text(translated!(
            "Plasser ved {}  ·  Enter",
            "Place at {}  ·  Enter",
            precise(at)
        ))
        .clicked();
        let replay = changed && state.side.is_some();
        self.music = Some(state);
        if apply {
            self.perform(Self::keep_music);
        } else if let Some(trial) = play.or_else(|| replay.then_some(true)) {
            self.perform(|s| s.start_music(trial));
        }
    }
}
