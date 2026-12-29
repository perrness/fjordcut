//! An explicit, online library action. Previews live only in this dialog.
//! A worker can return a decoded song, but only the editor can import it.
use super::{Dialog, Editor, library::waveform, platform, style::*};
use crate::{
    language::{tr, translated},
    library::Category,
    media::Progress,
    model::{Id, Media, Ms, Project},
    music::{
        Credit,
        catalog::{self, Download, Page, Search, Track},
    },
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::*;
use egui_phosphor::regular as i;
use std::{
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::Duration,
};

// A superseded request has its own reply channel. Closing the dialog or
// switching songs cancels playback and discards any late network reply.
struct Task<T> {
    progress: Arc<Progress>,
    rx: Receiver<Result<T>>,
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.progress.cancelled.store(true, Ordering::Relaxed);
    }
}

impl<T: Send + 'static> Task<T> {
    fn start(ctx: &Context, work: impl FnOnce(&Progress) -> Result<T> + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let input = progress.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(work(&input));
            ctx.request_repaint();
        });
        Self { progress, rx }
    }

    fn poll(&self) -> Option<Result<T>> {
        match self.rx.try_recv() {
            Ok(value) => Some(value),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(anyhow::anyhow!(tr("Avbrutt", "Cancelled"))))
            }
        }
    }
}

struct Preview {
    media: Media,
    download: Option<Arc<Download>>,
    at: Ms,
    playing: Option<Task<()>>,
}

impl Preview {
    fn credit(&self) -> &Credit {
        self.media.freetouse.as_ref().unwrap()
    }

    fn play(&mut self, ctx: &Context, from: Ms) {
        self.playing = None;
        let audio = self.media.clone();
        let file = self.download.clone();
        let from = from.clamp(0, audio.duration_ms - 1);
        self.at = from;
        self.playing = Some(Task::start(ctx, move |progress| {
            // Keep the temporary MP3 until the platform player is released.
            let _file = file;
            audio.check_music_source()?;
            platform::play_song(&audio, from, progress)
        }));
    }

    fn toggle(&mut self, ctx: &Context, at: Option<Ms>) {
        if at.is_none() && self.playing.take().is_some() {
            return;
        }
        self.play(ctx, at.unwrap_or(self.at));
    }

    fn poll(&mut self, ctx: &Context) -> Result<()> {
        if let Some(task) = &self.playing {
            if let Some(result) = task.poll() {
                self.playing = None;
                self.at = 0;
                return result;
            }
            let fraction = task.progress.permille.load(Ordering::Relaxed);
            if fraction > 0 {
                self.at = self.media.duration_ms * Ms::from(fraction.min(1000)) / 1000;
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        Ok(())
    }
}

struct Pending {
    id: String,
    preview_at: Option<Ms>,
    task: Task<Download>,
}

#[derive(Default)]
pub(super) struct Browser {
    query: String,
    search: Search,
    related: Option<Credit>,
    page: Option<Task<Page>>,
    rows: Vec<Track>,
    next: Option<usize>,
    serial: usize,
    search_error: Option<String>,
    pending: Option<Pending>,
    preview: Option<Preview>,
    error: Option<String>,
    saved: Option<String>,
}

#[derive(Clone)]
enum Action {
    Play(String, Option<Ms>),
    Download(String),
    Audition(Id),
    Similar(Credit),
    Cancel,
}

impl Browser {
    fn search(&mut self, ctx: &Context, related: Option<Credit>) {
        self.rows.clear();
        self.serial += 1;
        self.related = related;
        self.search = Search {
            query: self.related.is_none().then(|| self.query.clone()),
            related_to: self.related.as_ref().map(|c| c.track_id.clone()),
            limit: Some(24),
            offset: None,
        };
        self.fetch(ctx, 0);
    }

    fn fetch(&mut self, ctx: &Context, offset: usize) {
        self.search_error = None;
        self.search.offset = Some(offset);
        self.next = None;
        let request = self.search.clone();
        self.page = Some(Task::start(ctx, move |progress| {
            request.run(progress, None)
        }));
    }

    fn poll(&mut self, editor: &mut Editor) -> Result<()> {
        if let Some(result) = self.page.as_ref().and_then(Task::poll) {
            self.page = None;
            match result {
                Ok(page) => {
                    for row in page.tracks {
                        if !self
                            .rows
                            .iter()
                            .any(|r| r.credit.track_id == row.credit.track_id)
                        {
                            self.rows.push(row);
                        }
                    }
                    self.next = page.next_offset;
                }
                Err(e) => self.search_error = Some(e.to_string()),
            }
        }
        if let Some(result) = self.pending.as_ref().and_then(|p| p.task.poll()) {
            let pending = self.pending.take().unwrap();
            let download = Arc::new(result?);
            if let Some(at) = pending.preview_at {
                let mut preview = Preview {
                    media: download.media.clone(),
                    download: Some(download),
                    at,
                    playing: None,
                };
                preview.play(&editor.ctx, at);
                self.preview = Some(preview);
            } else {
                self.save(editor, &download)?;
            }
        }
        if let Some(preview) = &mut self.preview {
            preview.poll(&editor.ctx)?;
        }
        Ok(())
    }

    fn save(&mut self, editor: &mut Editor, song: &Download) -> Result<()> {
        editor.update_saved(false, |store, rev, p| song.save(store, rev, p))?;
        let credit = song.credit();
        let m = catalog::imported(&editor.p, &credit.track_id).context("Missing song")?;
        editor.focused = Some(m.id);
        editor.category = Category::Music;
        editor.query.clear();
        self.saved = Some(translated!(
            "«{}» er lagt til i Musikk",
            "“{}” added to Music",
            credit.title
        ));
        Ok(())
    }

    fn act(&mut self, editor: &mut Editor, action: Action) -> Result<()> {
        self.error = None;
        self.saved = None;
        let ctx = &editor.ctx;
        let (id, preview_at) = match action {
            Action::Similar(credit) => {
                self.search(ctx, Some(credit));
                return Ok(());
            }
            Action::Cancel => {
                self.pending = None;
                return Ok(());
            }
            Action::Audition(media) => {
                // Keep the dialog (and its error message) until the editor
                // has accepted the proposed track.
                editor.open_music(Some(media))?;
                self.preview = None;
                editor.dialog = None;
                return Ok(());
            }
            Action::Play(id, at) => {
                // Pausing or seeking the loaded song needs no new request.
                // A different song can still be downloading to the project.
                if let Some(preview) = &mut self.preview
                    && preview.credit().track_id == id
                {
                    preview.toggle(ctx, at);
                    return Ok(());
                }
                self.pending = None;
                self.preview = None;
                if let Some(m) = catalog::imported(&editor.p, &id) {
                    let mut preview = Preview {
                        media: m.clone(),
                        download: None,
                        at: 0,
                        playing: None,
                    };
                    preview.play(ctx, at.unwrap_or(0));
                    self.preview = Some(preview);
                    return Ok(());
                }
                (id, Some(at.unwrap_or(0)))
            }
            Action::Download(id) => {
                if let Some(download) = self
                    .preview
                    .as_ref()
                    .filter(|p| p.credit().track_id == id)
                    .and_then(|p| p.download.clone())
                {
                    return self.save(editor, &download);
                }
                (id, None)
            }
        };
        let track = id.clone();
        self.pending = Some(Pending {
            id,
            preview_at,
            task: Task::start(ctx, move |progress| Download::get(&track, progress, None)),
        });
        Ok(())
    }
}

impl Editor {
    pub(super) fn open_catalog(&mut self) -> Result<()> {
        ensure!(
            !self.importing,
            tr("Vent til importen er ferdig", "Wait for import to finish")
        );
        self.close_music(true);
        self.save()?;
        self.show_dialog(Dialog::Catalog);
        let mut browser = Browser::default();
        browser.search(&self.ctx, None);
        self.catalog = Some(browser);
        Ok(())
    }

    pub(super) fn catalog_modal(&mut self, ui: &mut Ui) {
        if self.dialog != Some(Dialog::Catalog) || ui.input(|i| i.key_pressed(Key::Escape)) {
            return;
        }
        let Some(mut browser) = self.catalog.take() else {
            return;
        };
        if let Err(error) = browser.poll(self) {
            browser.error = Some(error.to_string());
        }
        browser.controls(ui);
        let mut clicked = browser.results(ui, &self.p);
        browser.footer(ui, &self.p, &mut clicked);
        if let Some(action) = clicked
            && let Err(error) = browser.act(self, action)
        {
            browser.error = Some(error.to_string());
        }
        self.catalog = Some(browser);
    }
}

impl Browser {
    #[cfg(feature = "ui-test")]
    pub(super) fn test_error(&self) -> &str {
        self.error.as_deref().expect("Missing catalogue error")
    }

    #[cfg(feature = "ui-test")]
    pub(super) fn test_position(&self) -> Ms {
        assert!(self.search_error.is_none(), "{:?}", self.search_error);
        assert!(self.error.is_none(), "{:?}", self.error);
        self.preview.as_ref().map_or(0, |preview| preview.at)
    }

    #[cfg(feature = "ui-test")]
    pub(super) fn test_delay_download(&mut self) -> mpsc::Sender<Result<Download>> {
        // Hold a second track's response across actual pause and resume clicks.
        let (tx, rx) = mpsc::channel();
        let id = self.rows[self.rows.len() - 2].credit.track_id.clone();
        assert_ne!(id, self.preview.as_ref().unwrap().credit().track_id);
        self.pending = Some(Pending {
            id,
            preview_at: None,
            task: Task {
                progress: Arc::default(),
                rx,
            },
        });
        tx
    }

    #[cfg(feature = "ui-test")]
    pub(super) fn test_playback(&self, playing: bool) {
        assert!(
            self.pending.is_some(),
            "Preview control cancelled the download"
        );
        assert_eq!(self.preview.as_ref().unwrap().playing.is_some(), playing);
    }

    #[cfg(feature = "ui-test")]
    pub(super) fn test_end_delay(&mut self) {
        self.test_playback(true);
        self.pending = None;
    }

    fn controls(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        let row = ui.allocate_space(vec2(w, 36.)).1;
        let field = inside(row, 0., 0., w - 106., 36.);
        ui.painter().rect_filled(field, 8, BG);
        icon(
            ui,
            field.left_center() + vec2(19., 0.),
            i::MAGNIFYING_GLASS,
            18.,
            SUB,
        );
        let res = ui.put(
            inside(field, 36., 5., field.width() - 48., 26.),
            text_field(ui, "online_music_search", &mut self.query, false)
                .char_limit(100)
                .frame(false)
                .margin(Margin::symmetric(0, 4))
                .text_color(MAIN)
                .hint_text(tr(
                    "Søk på engelsk etter stemning, sjanger, artist eller låt",
                    "Search by mood, genre, artist or song",
                )),
        );
        let search = action(
            ui,
            inside(row, w - 98., 0., 98., 36.),
            "",
            tr("Søk", "Search"),
            Btn::Primary,
        );
        if search.clicked() || res.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.search(ui.ctx(), None);
        }
        ui.horizontal(|ui| {
            if let Some(credit) = &self.related {
                if ui
                    .button(format!("{}  {}", i::CARET_LEFT, tr("Tilbake", "Back")))
                    .clicked()
                {
                    self.search(ui.ctx(), None);
                } else {
                    ui.add(
                        Label::new(
                            RichText::new(translated!(
                                "Ligner på «{}» av {}",
                                "Similar to “{}” by {}",
                                credit.title,
                                credit.artists
                            ))
                            .color(ACCENT),
                        )
                        .truncate(),
                    );
                }
            } else {
                for (term, label) in [
                    ("", tr("Nyeste", "Newest")),
                    ("cinematic", tr("Filmatisk", "Cinematic")),
                    ("ambient", tr("Atmosfærisk", "Ambient")),
                    ("travel", tr("Reise", "Travel")),
                    ("chill", tr("Rolig", "Chill")),
                    ("energetic", tr("Energisk", "Energetic")),
                    ("acoustic", tr("Akustisk", "Acoustic")),
                ] {
                    if ui
                        .selectable_label(self.search.query.as_deref() == Some(term), label)
                        .clicked()
                    {
                        self.query = term.to_owned();
                        self.search(ui.ctx(), None);
                    }
                }
            }
        });
        let line_rect = ui.allocate_space(vec2(w, 1.)).1;
        line(ui, line_rect);
    }

    fn results(&mut self, ui: &mut Ui, p: &Project) -> Option<Action> {
        let mut clicked = None;
        let mut more = None;
        let height = (ui.ctx().content_rect().height() - 345.).clamp(196., 454.);
        let count = self.rows.len();
        let tail =
            self.page.is_some() || self.search_error.is_some() || self.next.is_some() || count == 0;
        let mut scroll = ScrollArea::vertical()
            .id_salt(("free_music", self.serial))
            .max_height(height)
            .auto_shrink([false, false]);
        if self.serial == 1 && self.page.is_some() && count == 0 {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, 58., count + usize::from(tail), |ui, range| {
            for index in range {
                let row = ui.allocate_space(vec2(ui.available_width() - 9., 58.)).1;
                if index < count {
                    #[cfg(feature = "ui-test")]
                    if index + 1 == count && !tail && ui.clip_rect().contains(row.center()) {
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(eframe::egui::Id::new("catalog_row"), row));
                    }
                    if let Some(a) = self.row(ui, row, &self.rows[index], p) {
                        clicked = Some(a);
                    }
                } else if let Some(error) = &self.search_error {
                    fit_text(
                        ui,
                        inside(row, 9., 0., row.width() - 148., 58.),
                        error,
                        body(13.),
                        ALERT,
                    );
                    if action(
                        ui,
                        inside(row, row.width() - 128., 12., 126., 34.),
                        i::ARROWS_CLOCKWISE,
                        tr("Prøv igjen", "Retry"),
                        Btn::Soft,
                    )
                    .clicked()
                    {
                        more = self.search.offset;
                    }
                } else if let Some(next) = self.next {
                    more = Some(next);
                } else if self.page.is_some() {
                    ui.put(
                        Rect::from_center_size(row.center(), vec2(23., 23.)),
                        Spinner::new().color(ACCENT),
                    );
                } else {
                    text(
                        ui,
                        row.center(),
                        Align2::CENTER_CENTER,
                        tr(
                            "Ingen treff. Prøv et annet søkeord.",
                            "No matches. Try another search.",
                        ),
                        body(14.),
                        SUB,
                    );
                }
            }
        });
        if let Some(offset) = more {
            self.fetch(ui.ctx(), offset);
        }
        clicked
    }

    fn row(&self, ui: &mut Ui, row: Rect, track: &Track, p: &Project) -> Option<Action> {
        let mut clicked = None;
        let id = &track.credit.track_id;
        let active = self
            .preview
            .as_ref()
            .filter(|preview| preview.credit().track_id == *id);
        let playing = active.is_some_and(|a| a.playing.is_some());
        let waiting = self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.id == *id);
        let busy = self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.preview_at.is_none());
        let can_listen = !busy || active.is_some();
        let w = row.width();
        let play = inside(row, 4., 5., 248., 48.);
        let wave = inside(row, 263., 12., w - 532., 34.);
        let res = hit(ui, ("preview", id), play);
        let fg = if active.is_some() { ACCENT } else { MAIN };
        ui.painter().rect_filled(
            row,
            9,
            if active.is_some() {
                ACTIVE
            } else if res.hovered() {
                HOVER
            } else {
                RAISED
            },
        );
        let center = play.left_center() + vec2(22., 0.);
        ui.painter()
            .circle_filled(center, 17., if active.is_some() { ACCENT } else { BG });
        if waiting {
            ui.put(
                Rect::from_center_size(center, vec2(20., 20.)),
                Spinner::new().color(SOFT),
            );
        } else {
            icon(
                ui,
                center,
                if playing { i::PAUSE } else { i::PLAY },
                17.,
                if active.is_some() { ON_ACCENT } else { SOFT },
            );
        }
        fit_text(
            ui,
            inside(play, 50., 3., 194., 21.),
            &track.credit.title,
            bold(14.),
            fg,
        );
        fit_text(
            ui,
            inside(play, 50., 24., 194., 20.),
            &track.credit.artists,
            body(12.5),
            SOFT,
        );
        if res
            .on_hover_text(format!(
                "{} · {}\n{}  {}",
                track.credit.title,
                track.credit.artists,
                track.genre,
                track.tags.join(" · ")
            ))
            .clicked()
            && can_listen
        {
            clicked = Some(if waiting {
                Action::Cancel
            } else {
                Action::Play(id.clone(), None)
            });
        }
        let wave_res = hit(ui, ("seek", id), wave);
        waveform(
            ui,
            wave,
            &track.waveform,
            0.,
            1.,
            if wave_res.hovered() { SOFT } else { SUB },
        );
        if let Some(a) = active {
            let x = wave.left() + wave.width() * a.at as f32 / a.media.duration_ms as f32;
            let clip = ui.clip_rect();
            ui.set_clip_rect(clip.intersect(Rect::from_min_max(wave.min, pos2(x, wave.bottom()))));
            waveform(ui, wave, &track.waveform, 0., 1., ACCENT);
            ui.set_clip_rect(clip);
        }
        if let Some(point) = wave_res.hover_pos() {
            let at = (track.duration_ms as f32 * (point.x - wave.left()) / wave.width()) as Ms;
            ui.painter().vline(point.x, wave.y_range(), (1., MAIN));
            if wave_res.on_hover_text(clock(at)).clicked() && can_listen {
                clicked = Some(Action::Play(id.clone(), Some(at)));
            }
        }
        text(
            ui,
            row.right_center() - vec2(234., 0.),
            Align2::CENTER_CENTER,
            clock(track.duration_ms),
            mono(12.5),
            SOFT,
        );
        let similar = inside(row, w - 200., 12., 74., 34.);
        if action_with_id(
            ui,
            ("related", id),
            similar,
            "",
            tr("Lignende", "Similar"),
            Btn::Quiet,
        )
        .clicked()
        {
            clicked = Some(Action::Similar(track.credit.clone()));
        }
        let button = inside(row, w - 120., 12., 110., 34.);
        if let Some(m) = catalog::imported(p, id) {
            let available = !p.clips.is_empty();
            if action_with_id(
                ui,
                ("in_movie", id),
                button,
                if available { i::HEADPHONES } else { i::CHECK },
                if available {
                    tr("Prøv i film", "Try in film")
                } else {
                    tr("Lagt til", "Added")
                },
                if busy { Btn::Disabled } else { Btn::Active },
            )
            .clicked()
                && available
            {
                clicked = Some(Action::Audition(m.id));
            }
        } else if waiting {
            if action_with_id(
                ui,
                ("cancel", id),
                button,
                i::X,
                tr("Avbryt", "Cancel"),
                Btn::Quiet,
            )
            .clicked()
            {
                clicked = Some(Action::Cancel);
            }
        } else if action_with_id(
            ui,
            ("save", id),
            button,
            i::DOWNLOAD_SIMPLE,
            tr("Last ned", "Download"),
            if busy {
                Btn::Disabled
            } else if active.is_some() {
                Btn::Primary
            } else {
                Btn::Soft
            },
        )
        .on_hover_text(tr(
            "Lagre MP3 ved prosjektet og legg til i Musikk",
            "Save MP3 beside the project and add to Music",
        ))
        .clicked()
        {
            clicked = Some(Action::Download(id.clone()));
        }
        clicked
    }

    fn footer(&self, ui: &mut Ui, p: &Project, clicked: &mut Option<Action>) {
        let w = ui.available_width();
        let footer = ui.allocate_space(vec2(w, 48.)).1;
        rule(ui, footer.left_top(), footer.right_top());
        if let Some(a) = &self.preview {
            let credit = a.credit();
            #[cfg(feature = "ui-test")]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    eframe::egui::Id::new("catalog_toggle"),
                    inside(footer, 1., 9., 32., 32.).center(),
                )
            });
            if tool(
                ui,
                inside(footer, 1., 9., 32., 32.),
                if a.playing.is_some() {
                    i::PAUSE
                } else {
                    i::PLAY
                },
                tr("Spill av eller sett på pause", "Play or pause"),
                true,
                true,
            ) {
                *clicked = Some(Action::Play(credit.track_id.clone(), None));
            }
            fit_text(
                ui,
                inside(footer, 44., 4., w - 352., 42.),
                &format!("{}   ·   {}", credit.title, credit.artists),
                bold(14.),
                MAIN,
            );
            text(
                ui,
                footer.right_center() - vec2(177., 0.),
                Align2::RIGHT_CENTER,
                format!("{} / {}", clock(a.at), clock(a.media.duration_ms)),
                mono(12.),
                SOFT,
            );
            if action(
                ui,
                inside(footer, w - 163., 9., 163., 32.),
                i::COPY_SIMPLE,
                tr("Kopier kreditering", "Copy credit"),
                Btn::Soft,
            )
            .clicked()
            {
                ui.ctx().copy_text(credit.text());
            }
        } else {
            let msg = tr(
                "Trykk på en låt for å lytte. Velg et sted i lydbølgen for å hoppe dit.",
                "Click a song to listen. Click the waveform to jump to a different part.",
            );
            fit_text(
                ui,
                inside(footer, 0., 0., w - 140., 48.),
                msg,
                body(13.),
                SOFT,
            );
            if !p.clips.is_empty() {
                text(
                    ui,
                    footer.right_center(),
                    Align2::RIGHT_CENTER,
                    translated!("Film  {}", "Movie  {}", clock(p.duration())),
                    mono(12.),
                    SUB,
                );
            }
        }
        let status = ui.allocate_space(vec2(w, 19.)).1;
        let (value, color) = if let Some(error) = &self.error {
            (error.as_str(), ALERT)
        } else if let Some(task) = &self.pending {
            (
                if task.preview_at.is_some() {
                    tr("Åpner låten …", "Opening song …")
                } else {
                    tr("Laster ned til prosjektet …", "Downloading to project …")
                },
                SOFT,
            )
        } else if let Some(message) = &self.saved {
            (message.as_str(), ACCENT)
        } else {
            (
                tr(
                    "Søk og låt-ID sendes til Free To Use. Opptakene dine blir på maskinen.",
                    "Only search terms and track IDs go to Free To Use. Your footage stays local.",
                ),
                SUB,
            )
        };
        fit_text(ui, status, value, body(12.5), color);
        ui.horizontal(|ui| {
            ui.hyperlink_to("Free To Use", catalog::SOURCE);
            ui.label(RichText::new(tr(
                "Gratis for egne, ikke-kommersielle innlegg med kreditering i beskrivelsen.",
                "Free for personal, non-commercial social posts with credit in the description.")).size(12.5).color(SOFT));
            ui.hyperlink_to(tr("Vilkår", "Terms"),catalog::LICENSE);
        });
    }
}
