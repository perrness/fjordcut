mod agents;
mod brief;
mod catalog;
#[cfg(feature = "ui-test")]
mod catalog_test;
mod chrome;
mod edit;
mod framing;
#[cfg(feature = "ui-test")]
mod framing_test;
mod grading;
mod guide;
mod inspector;
#[cfg(feature = "ui-test")]
mod layer_smoke;
mod layers;
mod library;
mod markers;
mod menus;
mod music;
#[cfg_attr(windows, path = "windows.rs")]
mod platform;
mod reconnect;
mod review;
mod scopes;
#[cfg(feature = "ui-test")]
#[cfg_attr(windows, path = "windows_smoke.rs")]
mod smoke;
mod style;
mod subtitles;
mod timeline;
mod tracking;
mod transport;
mod updates;
mod workers;
mod workspace;

use crate::language::tr;
use crate::{
    jobs::{Job, Status},
    library::{Category, Sort},
    media,
    model::*,
    store::{SharedItems, Snapshot, Store},
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::{self, Context, Key, Rect, TextureHandle, TextureOptions, ViewportCommand};
use platform::{Player, panel};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use workers::{Response, Workers};

pub fn run(path: Option<PathBuf>) -> Result<()> {
    #[cfg(not(windows))]
    platform::watch_files();
    let viewport = egui::ViewportBuilder::default()
        .with_title("Fjordcut")
        .with_app_id("Fjordcut")
        .with_inner_size([1360., 860.])
        .with_min_inner_size([1050., 680.]);
    #[cfg(windows)]
    let viewport = viewport.with_icon(eframe::icon_data::from_png_bytes(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/icon.png"
    )))?);
    #[cfg(not(windows))]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        centered: true,
        ..Default::default()
    };
    #[cfg(windows)]
    let (exit, install) = std::sync::mpsc::channel();
    eframe::run_native(
        "Fjordcut",
        options,
        Box::new(move |cc| {
            let editor = Editor::new(cc, path)?;
            #[cfg(windows)]
            let editor = editor.with_update_exit(exit);
            Ok(Box::new(editor))
        }),
    )
    .map_err(|e| {
        anyhow::anyhow!(crate::language::translated!(
            "Kunne ikke åpne Fjordcut: {e}",
            "Could not open Fjordcut: {e}"
        ))
    })?;
    // Release the viewer, project and worker handles before replacing files.
    #[cfg(windows)]
    if let Ok(request) = install.try_recv() {
        request.apply()?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    Catalog,
    RenameLayer(Id),
    DeleteLayer(Id),
    Export,
    Subtitles,
    Tracking,
    Help,
    Updates,
    Connect,
    Project,
    Versions,
    Markers,
    Feedback,
    Links,
    Conflict,
    Close,
}
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Grade,
    Picture,
    Audio,
}

// A split leaves the original ID on the left piece, even when the right
// piece has been moved to a hidden layer in the same edit.
#[derive(PartialEq)]
struct OverlaySpan {
    media: Option<Id>,
    at_ms: Ms,
    duration_ms: Ms,
    offset_ms: Ms,
}

impl From<&Overlay> for OverlaySpan {
    fn from(o: &Overlay) -> Self {
        Self {
            media: o.media,
            at_ms: o.at_ms,
            duration_ms: o.duration_ms,
            offset_ms: o.offset_ms,
        }
    }
}

struct Editor {
    #[cfg(feature = "ui-test")]
    test: smoke::Test,
    #[cfg(feature = "ui-test")]
    catalog_test: Option<catalog_test::Test>,
    #[cfg(feature = "ui-test")]
    layer_test: Option<layer_smoke::Case>,
    #[cfg(feature = "ui-test")]
    framing_test: Option<framing_test::Test>,
    ctx: Context,
    #[cfg(not(windows))]
    menu_state: Option<(bool, u64)>,
    player: Player,
    workers: Workers,
    updates: updates::Updates,
    p: Project,
    store: Option<Store>,
    revision: u64,
    can_undo: bool,
    can_redo: bool,
    history_keys: Vec<u64>,
    saved_inode: u64,
    saved_file_id: u64,
    saved_project: Option<Project>,
    watch_at: Instant,
    dirty: bool,
    changed_at: Instant,
    recent: Vec<PathBuf>,
    welcome: TextureHandle,
    message: Option<(Instant, String, bool)>,
    dialog: Option<Dialog>,
    root: PathBuf,
    agents: agents::Panel,
    head: Ms,
    trim_source: Option<Ms>,
    playing: bool,
    transport: transport::Transport,
    search_requested: bool,
    shown: bool,
    shown_overlays: HashMap<Id, OverlaySpan>,
    loading: bool,
    load_started: Instant,
    preview_error: Option<String>,
    preview_rect: Rect,
    quality: u32,
    bypass: bool,
    focus_viewer: bool,
    caption: Option<(Id, String)>,
    originals: HashMap<PathBuf, egui::ColorImage>,
    selected: Option<Id>,
    extra: std::collections::BTreeSet<Id>,
    clipboard: edit::Clipboard,
    workspace: workspace::Workspace,
    notes: markers::Notes,
    review: review::Review,
    music: Option<music::Panel>,
    catalog: Option<catalog::Browser>,
    guide: guide::Guide,
    links: reconnect::Links,
    show_links: bool,
    tab: Tab,
    color_panel: grading::ColorPanel,
    scopes: scopes::Panel,
    focused: Option<Id>,
    library_click: Option<library::LibraryInsert>,
    query: String,
    category: Category,
    sort: Sort,
    reverse: bool,
    importing: bool,
    import_file: Option<(String, usize, usize)>,
    apply_lut_to: Option<Id>,
    thumbs: HashMap<(PathBuf, Ms), TextureHandle>,
    waves: HashMap<PathBuf, Vec<f32>>,
    asked: HashSet<(PathBuf, Ms)>,
    thumb_order: std::collections::VecDeque<(PathBuf, Ms)>,
    skim_request: Option<(Id, Ms)>,
    skim_frame: Option<(PathBuf, TextureHandle)>,
    looks: HashMap<workers::LookKey, Vec<TextureHandle>>,
    pending_looks: Option<workers::LookKey>,
    rail: timeline::Rail,
    prefs: Preferences,
    render: Option<Job>,
    mobile: framing::Mobile,
    remind_credits: bool,
    resolution: Resolution,
    codec: Codec,
    container: &'static str,
    export_quality: Quality,
    brief: brief::Brief,
    subtitles: subtitles::Panel,
    tracking: Option<tracking::Panel>,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Preferences {
    english: bool,
    automatic_updates: bool,
    grid: bool,
    panes: [f32; 3],
    agent: Option<crate::agents::Agent>,
    agent_folder: Option<PathBuf>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            english: false,
            automatic_updates: true,
            grid: true,
            panes: [0.; 3],
            agent: None,
            agent_folder: None,
        }
    }
}
impl Preferences {
    fn load() -> Self {
        fs::read(state_folder().join("preferences.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save(&self) -> Result<()> {
        let dir = state_folder();
        fs::create_dir_all(&dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.persist(dir.join("preferences.json"))?;
        Ok(())
    }
}

pub(crate) fn state_folder() -> PathBuf {
    std::env::var_os("FJORDCUT_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            #[cfg(windows)]
            {
                std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home().join("AppData/Local"))
                    .join("Fjordcut")
            }
            #[cfg(not(windows))]
            {
                home().join("Library/Application Support/Fjordcut")
            }
        })
}
fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_default()
}

// Imported media and the desktop server use canonical paths. Resolve a
// folder alias once, keeping the filename for Store's own symlink check.
fn editor_store(path: &Path) -> Result<Store> {
    let path = std::path::absolute(path)?;
    match (path.parent(), path.file_name()) {
        (Some(dir), Some(file)) => Store::new(&crate::files::canonical(dir)?.join(file)),
        _ => Store::new(&path),
    }
}

impl Editor {
    fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> Result<Self> {
        let prefs = Preferences::load();
        crate::language::set_english(prefs.english);
        let ctx = cc.egui_ctx.clone();
        style::theme(&ctx);
        let bg = image::load_from_memory(include_bytes!("../../assets/fjord.png"))?.into_rgb8();
        let texture = ctx.load_texture(
            "welcome",
            egui::ColorImage::from_rgb([bg.width() as usize, bg.height() as usize], bg.as_raw()),
            TextureOptions::LINEAR,
        );
        let recent = fs::read(state_folder().join("recent.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut s = Self {
            #[cfg(feature = "ui-test")]
            test: smoke::Test::new(),
            #[cfg(feature = "ui-test")]
            catalog_test: catalog_test::Test::new(),
            #[cfg(feature = "ui-test")]
            layer_test: layer_smoke::Case::new(),
            #[cfg(feature = "ui-test")]
            framing_test: framing_test::Test::new(),
            ctx: ctx.clone(),
            #[cfg(not(windows))]
            menu_state: None,
            player: Player::new(cc)?,
            workers: Workers::new(ctx),
            updates: Default::default(),
            p: Project::new(tr("Uten navn", "Untitled")),
            store: None,
            revision: 0,
            can_undo: false,
            can_redo: false,
            history_keys: vec![],
            saved_inode: 0,
            saved_file_id: 0,
            saved_project: None,
            watch_at: Instant::now(),
            dirty: false,
            changed_at: Instant::now(),
            recent,
            welcome: texture,
            message: None,
            dialog: None,
            agents: Default::default(),
            root: home().join(if cfg!(windows) { "Videos" } else { "Movies" }),
            head: 0,
            trim_source: None,
            playing: false,
            transport: Default::default(),
            search_requested: false,
            shown: false,
            shown_overlays: HashMap::new(),
            loading: false,
            load_started: Instant::now(),
            preview_error: None,
            preview_rect: Rect::ZERO,
            quality: 540,
            bypass: false,
            focus_viewer: false,
            caption: None,
            originals: HashMap::new(),
            selected: None,
            extra: Default::default(),
            clipboard: Default::default(),
            workspace: Default::default(),
            notes: Default::default(),
            review: Default::default(),
            music: None,
            catalog: None,
            guide: Default::default(),
            links: Default::default(),
            show_links: false,
            tab: Tab::Grade,
            color_panel: Default::default(),
            scopes: Default::default(),
            focused: None,
            library_click: None,
            query: String::new(),
            category: Category::All,
            sort: Sort::Added,
            reverse: false,
            importing: false,
            import_file: None,
            apply_lut_to: None,
            thumbs: HashMap::new(),
            waves: HashMap::new(),
            asked: HashSet::new(),
            thumb_order: Default::default(),
            skim_request: None,
            skim_frame: None,
            looks: HashMap::new(),
            pending_looks: None,
            rail: Default::default(),
            prefs,
            render: None,
            mobile: Default::default(),
            remind_credits: false,
            resolution: Resolution::FullHd,
            codec: Codec::H264,
            container: "mp4",
            export_quality: Quality::Balanced,
            brief: Default::default(),
            subtitles: Default::default(),
            tracking: None,
        };
        #[cfg(not(windows))]
        let path = path.or(updates::take_restart_project(&state_folder(), &s.recent));
        if let Some(path) = path
            && let Err(e) = s.open(&path)
        {
            s.error(e);
        }
        Ok(s)
    }

    #[cfg(feature = "ui-test")]
    fn save_shot(ctx: &Context, path: &Path) -> bool {
        if let Some(image) = ctx.input(|i| {
            i.events.iter().find_map(|event| match event {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        }) {
            let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
            image::save_buffer(
                path,
                &pixels,
                image.width() as u32,
                image.height() as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
            return true;
        }
        false
    }

    fn switch_language(&mut self) {
        self.prefs.english = !self.prefs.english;
        crate::language::set_english(self.prefs.english);
        self.perform(|s| s.prefs.save());
        self.ctx.request_repaint();
    }

    fn notify(&mut self, text: impl Into<String>) {
        self.message = Some((Instant::now(), text.into(), false));
    }
    fn error(&mut self, error: impl std::fmt::Display) {
        self.message = Some((Instant::now(), format!("{error:#}"), true));
    }
    fn perform(&mut self, task: impl FnOnce(&mut Self) -> Result<()>) {
        if let Err(e) = task(self) {
            self.error(e);
        }
    }

    fn folder(&self) -> Option<&Path> {
        self.store.as_ref()?.path.parent()
    }
    fn remember(&mut self) {
        let Some(store) = &self.store else {
            return;
        };
        self.recent.retain(|p| *p != store.path);
        self.recent.insert(0, store.path.clone());
        self.recent.truncate(8);
        let dir = state_folder();
        if fs::create_dir_all(&dir).is_ok() {
            let _ = fs::write(
                dir.join("recent.json"),
                serde_json::to_vec(&self.recent).unwrap_or_default(),
            );
        }
    }

    fn use_project(&mut self, store: Store, snap: Snapshot) {
        self.remember_position(true);
        self.music = None;
        self.catalog = None;
        self.discard_preview();
        self.search_requested = false;
        self.trim_source = None;
        self.thumbs.clear();
        self.waves.clear();
        self.asked.clear();
        self.thumb_order.clear();
        self.skim_request = None;
        self.skim_frame = None;
        self.looks.clear();
        self.pending_looks = None;
        self.originals.clear();
        self.category = Category::All;
        self.query.clear();
        self.focused = None;
        self.bypass = false;
        self.tab = Tab::Grade;
        self.color_panel = Default::default();
        self.set_scopes(false);
        self.dialog = None;
        self.mobile = Default::default();
        self.brief = Default::default();
        self.subtitles.update(false);
        self.tracking = None;
        self.links = Default::default();
        self.review = Default::default();
        // A connection made from Home has no project position to restore.
        let connected = self.connected_folder(&store.path);
        self.agents = Default::default();
        self.show_links = false;
        self.root = store.path.parent().unwrap().into();
        self.store = Some(store);
        self.history_keys.clear();
        self.open_timeline(snap);
        self.restore_position();
        if let Some(folder) = connected {
            self.root = folder;
        }
        self.remember();
    }

    // Initialise the selection before restoring any saved playhead position.
    fn open_timeline(&mut self, snap: Snapshot) {
        self.head = 0;
        self.rail = Default::default();
        self.selected = None;
        self.accept(snap, true);
        self.select_at(0);
    }

    fn accept(&mut self, snap: Snapshot, refresh: bool) {
        if self.agents.run.is_none() {
            self.agents.clear_outcome();
        }
        let previous_layer = refresh.then(|| self.selected_layer()).flatten();
        let follow_main = refresh
            && previous_layer.is_none()
            && self
                .selected
                .is_some_and(|id| self.same_main_frame(&snap.project, id));
        let shared = if refresh && (self.revision < snap.revision || self.p == snap.project) {
            snap.shared_items(&self.history_keys)
        } else {
            SharedItems::Unknown
        };
        self.history_keys = snap.history_keys();
        self.saved_project = Some(snap.project.clone());
        let previous = std::mem::replace(&mut self.p, snap.project);
        self.revision = snap.revision;
        self.can_undo = snap.can_undo;
        self.can_redo = snap.can_redo;
        self.saved_inode = snap.inode;
        self.saved_file_id = snap.file_id;
        self.dirty = false;
        if refresh {
            // A restored project can have the same revision and frame time.
            // Request a fresh picture while keeping the draft and the pin.
            self.review.pending = None;
            self.library_click = None;
            self.rail.reveal_layer = None;
            self.caption = None;
            self.head = self.head.min(self.p.duration());
            // Undo and external edits must respect an empty selection.
            let had_target = self.selected.is_some() || previous_layer.is_some();
            self.reconcile_items(Some(&previous), shared);
            if had_target && self.selected.is_none() {
                // A new branch may reuse even an empty layer's ID and name.
                self.rail.layer_focus =
                    previous_layer.filter(|&id| shared.keeps_layer(id) && self.p.layer(id).is_ok());
                self.rail.lost_selection =
                    self.rail.layer_focus.is_none() && !self.p.clips.is_empty();
            }
            // Follow the same source frame, or select the first clip on a
            // previously empty timeline. A surviving layer takes priority.
            if self.selected.is_none()
                && self.rail.layer_focus.is_none()
                && (follow_main || previous.clips.is_empty())
            {
                self.select_at(self.head);
            }
            self.cache_media();
            self.refresh();
        }
        self.ctx.send_viewport_cmd(ViewportCommand::Title(format!(
            "{} — Fjordcut",
            self.p.name
        )));
    }

    fn cache_media(&mut self) {
        if let Some((_, clip)) = self.p.clip_at(self.head) {
            self.need_media(clip.media);
        }
    }

    // Only schedule decoding when a source enters the viewport.
    fn need_media(&mut self, id: Id) {
        if let Ok(m) = self.p.media(id) {
            if matches!(m.kind, Kind::Video | Kind::Image | Kind::Gif)
                && self.asked.insert((m.path.clone(), 0))
            {
                self.workers.thumbnail(m, 0);
            }
            if m.has_audio && self.asked.insert((m.path.clone(), -1)) {
                self.workers.waveform(m);
            }
        }
    }

    fn inode(&self) -> u64 {
        self.store
            .as_ref()
            .and_then(|s| crate::files::identity_at(&s.path).ok())
            .unwrap_or(0)
    }
    // The release event belongs to the version visible at mouse-down.
    // Let it finish and use the regular revision check when saving the edit.
    fn pointer_busy(&self) -> bool {
        self.rail.engaged()
            || self
                .ctx
                .input(|i| i.pointer.any_down() || i.pointer.any_released())
    }

    fn read_external(&mut self) -> Result<(Snapshot, bool)> {
        let store = self
            .store
            .as_ref()
            .context(tr("Åpne et prosjekt først", "Open a project first"))?;
        match store.load() {
            Ok(snap) => Ok((snap, false)),
            Err(_) if self.agents.sharing() => {
                // A folder client may have saved since check_sharing.
                // Revoke access before loading its edit in the editor.
                self.stop_sharing();
                Ok((self.store.as_ref().unwrap().load()?, true))
            }
            Err(e) => Err(e),
        }
    }

    fn watch(&mut self) {
        if self.watch_at.elapsed() < Duration::from_millis(600)
            || self.pointer_busy()
            || egui::Popup::is_any_open(&self.ctx)
            || self.ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key { pressed: true, .. }
                            | egui::Event::Paste(_)
                            | egui::Event::Copy
                            | egui::Event::Cut
                            | egui::Event::Text(_)
                    )
                })
            })
            || self.dirty
            || self.importing
            || self.dialog.is_some_and(|d| d != Dialog::Feedback)
        {
            return;
        }
        self.watch_at = Instant::now();
        let inode = self.inode();
        if self.store.is_none() || inode == self.saved_inode {
            return;
        }
        match self.read_external() {
            Ok((snapshot, stopped)) => {
                let answered = snapshot.project.feedback.iter().any(|n| {
                    n.status == crate::feedback::Status::Answered && !self.p.feedback.contains(n)
                });
                self.accept(snapshot, true);
                self.notify(if stopped {
                    tr(
                        "Endringer lastet inn fra en annen klient. Delingen er avsluttet.",
                        "Loaded changes from another client. Sharing stopped.",
                    )
                } else if answered {
                    crate::language::hint!(
                        "Nytt svar fra agenten   ·   ⇧R",
                        "New reply from your agent   ·   ⇧R",
                    )
                } else {
                    tr(
                        "Endringene fra den andre klienten er lastet inn",
                        "Loaded changes from the other client",
                    )
                });
            }
            Err(e) => {
                self.saved_inode = inode;
                self.error(e);
            }
        }
    }

    fn save(&mut self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        self.p.validate()?;
        if self.inode() != self.saved_inode {
            self.show_dialog(Dialog::Conflict);
            anyhow::bail!(tr(
                "Prosjektet er endret utenfra",
                "Another client changed this project"
            ));
        }
        if let Some(store) = &self.store {
            let snap =
                store.save_from(self.revision, self.saved_project.as_ref(), self.p.clone())?;
            self.accept(snap, false);
        }
        Ok(())
    }

    fn check_project_switch(&self) -> Result<()> {
        ensure!(
            self.agents.run.is_none(),
            tr(
                "Vent på gjennomgangen eller avbryt den i samtalelisten med ⇧R.",
                "Wait for the review or cancel it in the thread list with ⇧R."
            )
        );
        Ok(())
    }

    fn open(&mut self, path: &Path) -> Result<()> {
        self.check_project_switch()?;
        ensure!(
            !self.importing,
            tr("Vent til importen er ferdig", "Wait for import to finish")
        );
        self.save()?;
        let store = editor_store(path)?;
        let snap = store.load()?;
        self.use_project(store, snap);
        Ok(())
    }

    fn open_dialog(&mut self) -> Result<()> {
        self.check_project_switch()?;
        self.pause();
        if let Some(path) = panel("open", self.folder(), "")?.first() {
            self.open(path)?;
        }
        Ok(())
    }

    fn create(&mut self, copy: bool, folder: Option<&Path>) -> Result<bool> {
        self.check_project_switch()?;
        self.pause();
        ensure!(
            !self.importing,
            tr("Vent til importen er ferdig", "Wait for import to finish")
        );
        if !copy {
            self.save()?;
        }
        let name = if copy {
            crate::language::translated!("{} kopi.fjord", "{} copy.fjord", self.p.name)
        } else {
            tr("Min film.fjord", "My movie.fjord").into()
        };
        let Some(path) = panel("save", folder.or(self.folder()), &name)?
            .into_iter()
            .next()
        else {
            return Ok(false);
        };
        self.create_at(&path, copy.then(|| self.p.clone()))?;
        Ok(true)
    }

    fn create_at(&mut self, path: &Path, copy: Option<Project>) -> Result<()> {
        let store = editor_store(path)?;
        let recover =
            copy.is_some() && self.dialog == Some(Dialog::Conflict) && self.review.interrupted;
        let mut p = copy.unwrap_or_else(|| Project::new(tr("Min film", "My movie")));
        p.name = path
            .file_stem()
            .and_then(|v| v.to_str())
            .unwrap_or(tr("Min film", "My movie"))
            .to_owned();
        let snap = store.create(p)?;
        let draft = recover.then(|| std::mem::take(&mut self.review));
        self.use_project(store, snap);
        if let Some(review) = draft {
            self.review = review;
            self.resume_feedback();
        }
        Ok(())
    }

    fn reload_conflict(&mut self) -> Result<()> {
        if let Some(store) = &self.store {
            let disk = store.load()?;
            self.discard_preview();
            self.accept(disk, true);
            // Both writers can allocate the same IDs after the last save.
            // Even a first clip on disk must not inherit the discarded edit.
            self.choose(vec![], false);
            self.apply_lut_to = None;
            self.rail.lost_selection = !self.p.clips.is_empty();
        }
        self.dialog = None;
        self.resume_feedback();
        Ok(())
    }

    // A clean editor can propose changes without replacing a same-revision
    // restore. On conflict, keep the rest of the UI in sync with disk.
    fn update_saved(
        &mut self,
        refresh: bool,
        change: impl FnOnce(&Store, u64, &Project) -> Result<Snapshot>,
    ) -> Result<()> {
        // Conflict recovery below may replace the editor state with disk.
        ensure!(
            !self.dirty,
            tr("Lagre endringene først", "Save your changes first")
        );
        let store = self
            .store
            .as_ref()
            .context(tr("Åpne et prosjekt først", "Open a project first"))?;
        ensure!(
            self.inode() == self.saved_inode,
            tr(
                "Prosjektet er endret. Åpne det på nytt.",
                "Project changed. Reopen it."
            )
        );
        match change(store, self.revision, &self.p) {
            Ok(snap) => self.accept(snap, refresh),
            Err(error) => {
                // An in-place edit would be invisible to the inode watcher.
                if let Ok(disk) = store.load()
                    && (disk.revision != self.revision || disk.project != self.p)
                {
                    self.accept(disk, true);
                }
                return Err(error);
            }
        }
        Ok(())
    }

    fn analysis_snapshot(&mut self) -> Result<Snapshot> {
        let changed = tr(
            "Prosjektet er endret. Start analysen på nytt.",
            "Project changed. Start the analysis again.",
        );
        ensure!(!self.dirty && !self.importing, changed);
        let (snap, stopped) = self.read_external()?;
        if stopped || snap.revision != self.revision || snap.file_id != self.saved_file_id {
            // An in-place write can leave both inode and revision intact.
            // Reload now so a retry uses the new edit even if watch skips it.
            self.accept(snap, true);
            ensure!(
                !stopped,
                tr(
                    "Prosjektet er endret. Delingen er avsluttet. Start analysen på nytt.",
                    "Project changed. Sharing stopped. Start the analysis again.",
                )
            );
            anyhow::bail!(changed);
        }
        Ok(snap)
    }

    fn history(&mut self, redo: bool) -> Result<()> {
        self.pause();
        self.save()?;
        self.update_saved(true, |store, rev, original| {
            store.history_from(rev, Some(original), redo, |_| Ok(()))
        })
    }

    fn import_panel(&mut self, lut: bool) -> Result<()> {
        self.pause();
        let files = panel(if lut { "lut" } else { "import" }, self.folder(), "")?;
        if files.is_empty() {
            return Ok(());
        }
        self.import(files, lut)
    }

    fn import(&mut self, files: Vec<PathBuf>, lut: bool) -> Result<()> {
        if files.is_empty() {
            return Ok(());
        }
        ensure!(!self.importing, tr("En import pågår", "Import in progress"));
        if files.len() == 1 && media::extension(&files[0]) == "fjord" {
            return self.open(&files[0]);
        }
        if self.store.is_none() && !self.create(false, files[0].parent())? {
            return Ok(());
        }
        self.apply_lut_to = if lut {
            Some(self.grade_target(self.displayed_at())?)
        } else {
            None
        };
        self.importing = true;
        self.load_started = Instant::now();
        self.workers.import(files);
        Ok(())
    }

    fn handle_workers(&mut self) {
        while let Ok(msg) = self.workers.output.try_recv() {
            match msg {
                Response::Update(result) => self.updates.finish(result),
                Response::Ready(id, scene) if id == self.workers.current() => {
                    self.loading = false;
                    match scene {
                        Ok(scene) => {
                            if self
                                .music
                                .as_mut()
                                .is_some_and(|m| std::mem::take(&mut m.pending))
                            {
                                self.playing = true;
                            }
                            self.player.load(
                                Some(&scene),
                                self.trim_source.unwrap_or_else(|| {
                                    self.head.min((self.p.duration() - 1).max(0))
                                }),
                                (self.playing && self.transport.rate >= 0)
                                    .then(|| self.playback_end()),
                            );
                            if self.playing && self.transport.rate > 1 {
                                self.player.rate(self.transport.rate);
                            }
                            self.shown = true;
                            self.shown_overlays = self
                                .p
                                .visible_overlays()
                                .map(|o| (o.id, OverlaySpan::from(o)))
                                .collect();
                            self.preview_error = None;
                        }
                        Err(e) => {
                            self.discard_preview();
                            self.preview_error = Some(format!("{e:#}"));
                        }
                    }
                }
                Response::Ready(..) => (),
                Response::Frame(request, image) => {
                    self.workers.frames.ready();
                    if request == self.review.request {
                        self.review.loading = false;
                        self.review.poster = image.map(|img| {
                            self.ctx.load_texture("Review", img, TextureOptions::LINEAR)
                        });
                    } else if let Some(panel) = &mut self.tracking
                        && panel.request == Some(request)
                    {
                        panel.request = None;
                        panel.poster = image.map(|img| {
                            self.ctx
                                .load_texture("Tracking", img, TextureOptions::LINEAR)
                        });
                    } else {
                        self.mobile.receive(&self.ctx, request, image);
                    }
                }
                Response::Scopes(m) => self.scopes.received(&self.ctx, *m),
                Response::Looks(key, images) => {
                    if self.pending_looks.as_ref() == Some(&key) {
                        self.pending_looks = None;
                        let textures = images
                            .into_iter()
                            .map(|img| self.ctx.load_texture("look", img, TextureOptions::LINEAR))
                            .collect();
                        if self.looks.len() >= 6 {
                            self.looks.clear();
                        }
                        self.looks.insert(key, textures);
                    }
                }
                Response::Thumbnail(path, at, img) => {
                    if self.p.media.iter().any(|m| m.path == path) {
                        if at == 0 {
                            self.originals.insert(path.clone(), img.clone());
                        }
                        let texture = self.ctx.load_texture("media", img, TextureOptions::LINEAR);
                        let key = (path, at);
                        if !self.thumbs.contains_key(&key) {
                            self.thumb_order.push_back(key.clone());
                        }
                        self.thumbs.insert(key, texture);
                        while self.thumb_order.len() > 384 {
                            if let Some(old) = self.thumb_order.pop_front() {
                                self.asked.remove(&old);
                                self.thumbs.remove(&old);
                                if old.1 == 0 {
                                    self.originals.remove(&old.0);
                                }
                            }
                        }
                    }
                }
                Response::Skim(path, img) => {
                    self.skim_frame = Some((
                        path,
                        self.ctx.load_texture("skim", img, TextureOptions::LINEAR),
                    ));
                }
                Response::Waveform(path, samples) => {
                    self.waves.insert(path, samples);
                }
                Response::Reading(name, index, total) => {
                    self.import_file = Some((name, index, total))
                }
                Response::Example(result) => {
                    self.importing = false;
                    self.perform(|s| s.open(&result?));
                }
                Response::Connections(result) => {
                    self.importing = false;
                    self.perform(|s| {
                        s.links = result?;
                        s.show_links = true;
                        Ok(())
                    });
                }
                Response::Imported(items, mut errors) => {
                    self.import_file = None;
                    self.importing = false;
                    let mut jump = None;
                    let mut append = self.p.clips.is_empty();
                    let count = items.len();
                    for m in items {
                        let kind = m.kind;
                        if kind == Kind::Lut {
                            self.looks.clear();
                            self.pending_looks = None;
                        }
                        let fps = m.fps;
                        let portrait = m.height > m.width;
                        let id = self.p.import(m);
                        self.focused = Some(id);
                        if append && kind == Kind::Video {
                            if self.p.clips.is_empty() {
                                if portrait {
                                    self.p.aspect = Aspect::Portrait;
                                }
                                if let Some(best) = FPS
                                    .iter()
                                    .min_by_key(|rate| ((**rate as f64 - fps * 1000.).abs()) as i64)
                                    && (fps - *best as f64 / 1000.).abs() < 0.1
                                {
                                    self.p.fps_milli = *best;
                                }
                            }
                            match self.p.append(id, 0, None) {
                                Ok(new) => {
                                    jump.get_or_insert(new);
                                }
                                Err(err) => {
                                    append = false;
                                    errors.push(format!(
                                        "{err}. {}",
                                        tr(
                                            "De resterende klippene er lagt i biblioteket.",
                                            "The remaining clips are in the library."
                                        )
                                    ));
                                }
                            }
                        } else if kind == Kind::Lut
                            && let Some(grade) =
                                self.apply_lut_to.and_then(|id| self.p.grade_mut(id))
                        {
                            grade.lut = Some(id);
                        }
                    }
                    self.apply_lut_to = None;
                    if let Some(id) = jump {
                        self.select(id, true);
                    }
                    if count > 0 {
                        self.cache_media();
                        self.change(true);
                        self.category = Category::All;
                        self.query.clear();
                        self.notify(crate::language::translated!(
                            "{count} filer importert",
                            "Imported {count} files"
                        ));
                    }
                    if !errors.is_empty() {
                        self.error(errors.join("\n"));
                    }
                }
            }
        }
    }

    fn change(&mut self, preview: bool) {
        self.retain_layer_focus();
        self.dirty = true;
        self.changed_at = Instant::now();
        if preview {
            self.refresh();
        }
    }

    fn discard_preview(&mut self) {
        self.shown = false;
        self.shown_overlays.clear();
        self.pause();
        self.player.load(None, 0, None);
    }

    fn preview_lost_content(&self) -> bool {
        if self.shown_overlays.is_empty() {
            return false;
        }
        // A local timing drag can keep the current frame on screen while
        // scrubbing. A hidden or removed item must always drop the scene.
        let retained = self.p.visible_overlays().filter(|o| {
            self.shown_overlays
                .get(&o.id)
                .is_some_and(|shown| self.rail.engaged() || *shown == OverlaySpan::from(*o))
        });
        retained.count() < self.shown_overlays.len()
    }

    fn refresh(&mut self) {
        self.brief.follow_aspect(self.p.aspect);
        if self.music.take().is_some() {
            self.pause();
        }
        self.head = self.head.min(self.p.duration());
        self.workers.refresh(&self.p, self.quality, self.bypass);
        if !self.loading {
            self.load_started = Instant::now();
        }
        self.loading = !self.p.clips.is_empty();
        // Keep live grading smooth, but never let playback, seeking or
        // shortcuts reuse a scene with newly hidden or deleted material.
        if !self.loading || self.preview_lost_content() {
            self.discard_preview();
        }
        self.preview_error = None;
    }

    fn pause(&mut self) {
        if self.transport.rate < 0 && self.shown {
            self.player
                .seek(self.head.min((self.p.duration() - 1).max(0)), true);
        }
        self.transport = Default::default();
        if let Some(panel) = &mut self.music {
            panel.pending = false;
        }
        if self.playing {
            self.player.pause();
            self.playing = false;
        }
    }

    fn toggle(&mut self) {
        if self.p.clips.is_empty() {
            return;
        }
        if self.playing {
            self.pause();
            return;
        }
        if self.music.is_some() {
            self.perform(|s| s.start_music(true));
            return;
        }
        if self.head >= self.p.duration() - 5 {
            self.seek(0, true);
        }
        if !self.can_play_audio(self.p.duration()) {
            return;
        }
        self.playing = true;
        if self.shown {
            self.player.play_until(self.p.duration());
        }
    }

    fn seek(&mut self, at: Ms, exact: bool) {
        if self.music.is_some() {
            self.close_music(false);
        }
        self.pause();
        self.head = at.clamp(0, self.p.duration());
        if self.shown {
            self.player
                .seek(self.head.min((self.p.duration() - 1).max(0)), exact);
        }
    }

    fn select_at(&mut self, at: Ms) {
        let last = (self.p.duration() - 1).max(0);
        if let Some((_, clip)) = self.p.clip_at(at.min(last)) {
            self.select(clip.id, false);
        }
    }

    fn displayed_at(&self) -> Ms {
        self.head.min((self.p.duration() - 1).max(0))
    }

    // The inspector can follow an item without dropping the rest of a row.
    fn make_primary(&mut self, id: Id) {
        if self.extra.remove(&id) {
            if let Some(previous) = self.selected.replace(id) {
                self.extra.insert(previous);
            }
        } else if self.selected != Some(id) {
            self.select(id, false);
        }
    }

    fn select(&mut self, id: Id, jump: bool) {
        self.rail.lost_selection = false;
        self.rail.layer_focus = None;
        self.extra.clear();
        self.selected = Some(id);
        self.focused = None;
        if let Some(start) = self.p.position(id)
            && jump
        {
            self.seek(start, true);
            self.rail.follow = true;
        }
    }

    // At a cut the incoming item owns the frame. At an overlap the row
    // selection alone cannot identify a single item to edit or annotate.
    fn selected_layer_item_at(&self, row: Id, at: Ms) -> Result<Option<&Overlay>> {
        let mut active = self.p.overlays.iter().filter(|o| {
            o.layer_id == row
                && (o.at_ms..o.at_ms + o.duration_ms).contains(&at)
                && self.is_selected(o.id)
        });
        let item = active.next();
        ensure!(
            active.next().is_none(),
            tr(
                "Velg ett av elementene som overlapper",
                "Select one of the overlapping items"
            )
        );
        Ok(item)
    }

    // Commands on a whole layer need an unambiguous row. A selection
    // without overlays keeps the normal main-track and audio behaviour.
    fn common_layer(&self) -> Result<Option<Id>> {
        let mut selected = self.p.overlays.iter().filter(|o| self.is_selected(o.id));
        let Some(first) = selected.next() else {
            return Ok(None);
        };
        let row = first.layer_id;
        ensure!(
            selected.filter(|o| o.layer_id == row).count() == self.extra.len(),
            tr("Velg elementer på ett lag", "Select items on one layer")
        );
        Ok(Some(row))
    }

    fn inspector_target(&self, at: Ms) -> Result<Option<Id>> {
        if !self.extra.is_empty()
            && let Some(row) = self.common_layer()?
        {
            return Ok(self.selected_layer_item_at(row, at)?.map(|o| o.id));
        }
        Ok(self.selected)
    }

    // The color shortcuts, camera LUT import and library must all address
    // the same video. A layer without a unique video must never grade main.
    fn grade_target(&self, at: Ms) -> Result<Id> {
        let pick = tr("Velg et videoklipp", "Select a video clip");
        let selected = self.inspector_target(at)?;
        let target = if self.selected_layer().is_some() || self.rail.lost_selection {
            selected
        } else {
            selected
                .filter(|&id| self.p.grade(id).is_some())
                .or_else(|| self.p.clip_at(at).map(|(_, c)| c.id))
        }
        .context(pick)?;
        self.p.check_unlocked(target)?;
        ensure!(self.p.grade(target).is_some(), pick);
        Ok(target)
    }

    fn split_target(&self) -> Option<Id> {
        if self.p.clips.is_empty()
            || self.rail.layer_focus.is_some()
            || (self.rail.lost_selection && self.selected.is_none())
        {
            return None;
        }
        let main = || self.p.clip_at(self.head).map(|(_, clip)| clip.id);
        if self.selected.is_none() || self.p.clips.iter().any(|c| self.is_selected(c.id)) {
            return main();
        }
        // Clicking a layer name selects its contents. Never fall back to
        // splitting the main video when this selection has no unique cut.
        let Some(row) = self.common_layer().ok()? else {
            // Only sound is selected. Keep the single-clip audio shortcut.
            return if self.extra.is_empty() {
                self.selected
            } else {
                main()
            };
        };
        if self.p.layer(row).ok()?.locked {
            return None;
        }
        let item = self.selected_layer_item_at(row, self.head).ok()??;
        (item.at_ms < self.head).then_some(item.id)
    }

    fn can_split(&self) -> bool {
        self.split_target().is_some()
    }

    fn split(&mut self) {
        let Some(target) = self.split_target() else {
            return;
        };
        self.pause();
        match self
            .p
            .check_item_music(target)
            .and_then(|()| self.p.split_item(target, self.head))
        {
            Ok(id) => {
                self.select(id, false);
                self.change(true);
            }
            Err(e) => self.error(e),
        }
    }

    fn delete(&mut self) {
        if self.selected.is_some() {
            self.pause();
            let ids = self.selection();
            let layer = self.selected_layer();
            if self.p.remove_items(&ids).is_ok() {
                self.head = self.head.min((self.p.duration() - 1).max(0));
                if let Some(row) = layer {
                    // Deleting a layer's contents leaves the empty row as
                    // the target. A repeated Delete must not hit main video.
                    self.focus_layer(row);
                } else {
                    self.extra.clear();
                    self.selected = self.p.clip_at(self.head).map(|(_, c)| c.id);
                }
                self.change(true);
            }
        }
    }

    fn add_text(&mut self) {
        self.perform(|s| s.insert_text(tr("Ny tittel", "New title")));
    }

    fn insert_text(&mut self, text: &str) -> Result<()> {
        self.pause();
        let at = self.insert_at();
        let len = (self.p.duration() - at).clamp(1, 3000);
        let id = if let Some(layer) = self.layer_for_insert() {
            self.p
                .add_overlay_to(layer, None, Some(text.into()), at, len)?
        } else {
            self.p.add_overlay(None, Some(text.into()), at, len)
        };
        self.select(id, true);
        self.change(true);
        Ok(())
    }

    fn insert_at(&self) -> Ms {
        if self.head >= self.p.duration() {
            0
        } else {
            self.head
        }
    }

    fn step(&mut self, frames: i32) {
        let time = self
            .player
            .step_time(self.p.fps_milli, self.p.duration(), self.head, frames);
        self.seek(time, true);
        self.rail.follow = true;
    }

    fn keys(&mut self, ctx: &Context) {
        if self.rail.engaged()
            || egui::DragAndDrop::has_any_payload(ctx)
            || self.trim_source.is_some()
            || ctx.wants_keyboard_input()
            || self.dialog.is_some()
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        let pressed = |k| ctx.input(|i| i.key_pressed(k));
        let mods = ctx.input(|i| i.modifiers);
        #[cfg(windows)]
        if mods.command && pressed(Key::W) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        #[cfg(windows)]
        if mods.command && pressed(Key::Y) {
            self.perform(|s| s.history(true));
            return;
        }
        if pressed(Key::F1) || pressed(Key::Questionmark) || mods.command && pressed(Key::Slash) {
            self.open_guide(!pressed(Key::F1));
            return;
        }
        if mods.command {
            if pressed(Key::O) {
                self.perform(Self::open_dialog);
            }
            if pressed(Key::I) {
                self.perform(|s| s.import_panel(false));
            }
            if pressed(Key::N) {
                self.perform(|s| s.create(false, None).map(drop));
            }
        }
        if self.store.is_none() {
            return;
        }
        if !mods.command && !mods.ctrl && !mods.alt {
            if pressed(Key::U) {
                self.perform(|s| s.open_music(None));
                return;
            }
            if self.music.is_some() {
                if pressed(Key::Escape) {
                    self.close_music(true);
                    return;
                }
                if pressed(Key::Enter) {
                    self.perform(Self::keep_music);
                    return;
                }
                if pressed(Key::A) || pressed(Key::B) {
                    self.perform(|s| s.start_music(pressed(Key::B)));
                    return;
                }
            }
        }
        if mods.command && pressed(Key::F) {
            self.close_music(false);
            self.set_scopes(false);
            self.focus_viewer = false;
            self.search_requested = true;
            return;
        }
        if mods.command && mods.shift && pressed(Key::C) {
            self.perform(Self::quick_reference);
            return;
        }
        self.edit_keys(ctx);
        if mods.command {
            if pressed(Key::Z) {
                self.perform(|s| s.history(mods.shift));
            }
            if pressed(Key::S) {
                self.perform(|s| {
                    if mods.alt {
                        s.show_versions()
                    } else if mods.shift {
                        s.create(true, None).map(drop)
                    } else {
                        s.save()?;
                        s.remember_position(true);
                        s.notify(tr("Prosjektet er lagret", "Project saved"));
                        Ok(())
                    }
                });
            }
            if pressed(Key::E) {
                self.show_dialog(Dialog::Export);
            }
            if pressed(Key::T) && !self.p.clips.is_empty() {
                self.add_text();
            }
        }
        if pressed(Key::B) && !mods.alt && (cfg!(windows) || !mods.ctrl) {
            self.split();
        }
        if pressed(Key::Space) {
            self.toggle();
        }
        if pressed(Key::Home) {
            self.jump_to(0);
        }
        if pressed(Key::End) {
            self.jump_to(self.p.duration());
        }
        if pressed(Key::ArrowUp) || pressed(Key::ArrowDown) {
            self.adjacent(pressed(Key::ArrowDown), mods.shift);
        }
        if !mods.command && !mods.ctrl && !mods.alt {
            if pressed(Key::K) {
                self.pause();
            }
            if pressed(Key::J) || pressed(Key::L) {
                self.shuttle(pressed(Key::L));
            }
            if pressed(Key::P) {
                self.play_range(mods.shift);
            }
            if pressed(Key::S) {
                self.rail.snap = !self.rail.snap;
            }
            if pressed(Key::V) {
                self.bypass = !self.bypass;
                self.refresh();
            }
            if let Some(n) = [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
                .iter()
                .position(|k| pressed(*k))
            {
                self.focus_viewer = false;
                self.tab = match (mods.shift, n) {
                    (false, 1) => Tab::Picture,
                    (false, 2) => Tab::Audio,
                    _ => {
                        let target = match self.grade_target(self.displayed_at()) {
                            Ok(id) => id,
                            Err(e) => return self.error(e),
                        };
                        self.make_primary(target);
                        if mods.shift || n == 3 {
                            self.color_panel.page = [
                                grading::Page::Basic,
                                grading::Page::Wheels,
                                grading::Page::Curves,
                                grading::Page::Presets,
                            ][n];
                        }
                        Tab::Grade
                    }
                };
            }
            if pressed(Key::R) {
                self.perform(|s| s.show_feedback(None, mods.shift));
                return;
            }
            if pressed(Key::I) || pressed(Key::O) {
                self.bound_review(pressed(Key::O));
            }
            if pressed(Key::M) {
                self.show_markers();
            }
            if pressed(Key::Q) || pressed(Key::W) {
                self.perform(|s| s.trim_to_playhead(pressed(Key::Q)));
            }
        }
        if mods.alt && pressed(Key::X) {
            self.review.range = [None, None];
        }
        if pressed(Key::Plus) || pressed(Key::Equals) {
            self.rail.zoom_delta += 0.5;
        } else if pressed(Key::Minus) {
            self.rail.zoom_delta -= 0.5;
        } else if mods.command && pressed(Key::Num0) {
            self.rail.zoom_delta = -32.;
        }
        if pressed(Key::ArrowLeft) || (!mods.command && pressed(Key::Comma)) {
            if mods.command {
                self.jump_to(0);
            } else {
                self.step(if mods.shift { -10 } else { -1 });
            }
        }
        if pressed(Key::ArrowRight) || (!mods.command && pressed(Key::Period)) {
            if mods.command {
                self.jump_to(self.p.duration());
            } else {
                self.step(if mods.shift { 10 } else { 1 });
            }
        }
        if pressed(Key::Delete) || pressed(Key::Backspace) {
            self.edit_action(edit::Action::Delete);
        }
        if pressed(Key::Escape) {
            self.extra.clear();
            self.focus_viewer = false;
            self.bypass = false;
            self.refresh();
        }
        if pressed(Key::G) && !mods.command && !self.focus_viewer {
            self.set_scopes(!self.scopes.active);
        }
        if pressed(Key::F) && !mods.command {
            self.focus_viewer = !self.focus_viewer;
        }
    }

    fn show_dialog(&mut self, dialog: Dialog) {
        if self.music.is_some() {
            self.close_music(false);
        }
        self.pause();
        if dialog == Dialog::Conflict && self.dialog == Some(Dialog::Feedback) {
            self.interrupt_feedback();
        }
        if dialog == Dialog::Export {
            self.mobile.at = self.head;
            self.mobile.preview = None;
        }
        if dialog == Dialog::Project {
            self.workspace.project_name = None;
        }
        if dialog == Dialog::Connect {
            self.agents.reset_skill();
        }
        self.dialog = Some(dialog);
    }

    fn work_in_progress(&self) -> bool {
        self.render.as_ref().is_some_and(Job::running)
            || self.importing
            || self.agents.run.is_some()
    }

    fn update_project(&mut self, ctx: &Context) {
        #[cfg(not(windows))]
        if !self.importing
            && self.dialog.is_none()
            && !self.pointer_busy()
            && let Some(path) = platform::pending_file()
        {
            self.perform(|s| s.open(&path));
        }
        self.check_sharing();
        self.watch();
        self.handle_workers();
        self.updates.poll(ctx);
        if self.prefs.automatic_updates && self.updates.due() {
            self.updates.start(&self.workers);
        }
        self.poll_review(ctx);
        if self.remind_credits
            && let Some(job) = &self.render
            && !job.running()
        {
            self.remind_credits = false;
            if self.dialog != Some(Dialog::Export)
                && matches!(job.status(), Status::Complete { .. })
            {
                self.notify(tr(
                    "Filmen er klar. Velg Ferdig for å kopiere krediteringen til beskrivelsen.",
                    "Movie ready. Choose Done to copy the music credits for your description.",
                ));
            }
        }
        if self.show_links && self.dialog.is_none() && !self.pointer_busy() {
            self.show_links = false;
            self.show_dialog(Dialog::Links);
        }
        self.rail.start_drag(ctx, self.revision);
        self.keys(ctx);
        let files = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|d| d.path.clone())
                .collect::<Vec<_>>()
        });
        if !files.is_empty() && self.dialog.is_none() {
            self.perform(|s| s.import(files, false));
        }
        if self.shown
            && let Some(err) = self.player.error()
        {
            self.discard_preview();
            self.preview_error = Some(err);
        }
        if self.playing {
            if self.shown {
                self.advance();
            }
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if self.loading || self.importing || self.render.as_ref().is_some_and(Job::running) {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else {
            ctx.request_repaint_after(Duration::from_millis(650));
        }
    }
}

impl eframe::App for Editor {
    #[cfg(windows)]
    fn on_exit(&mut self) {
        self.finish_update_on_exit();
    }

    fn raw_input_hook(&mut self, _ctx: &Context, input: &mut egui::RawInput) {
        self.menu_input(input);
        #[cfg(feature = "ui-test")]
        if self.layer_test.is_some() {
            self.layer_input(_ctx, input);
        } else if let Some(test) = &mut self.framing_test {
            test.input(_ctx, input, self.preview_rect);
        } else if let Some(test) = &mut self.catalog_test {
            test.input(_ctx, input);
        } else {
            #[cfg(not(windows))]
            self.test_input(_ctx, input);
        }
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        if self.updates.install == updates::Install::Installing {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        self.update_project(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(style::BG))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                if self.store.is_none() {
                    self.home_screen(ui, rect);
                } else {
                    self.workspace(ui, rect);
                }
                #[cfg(windows)]
                self.windows_menu(ui);
                if self.dialog.is_some() {
                    self.modal(ctx);
                }
                self.toast(ctx, rect);
            });
        self.subtitles
            .update(self.dialog == Some(Dialog::Subtitles));
        if self.dialog != Some(Dialog::Tracking) {
            self.tracking = None;
        }
        if self.dialog != Some(Dialog::Catalog) {
            self.catalog = None;
        }
        if self.dialog != Some(Dialog::Export) || !self.mobile.active || self.render.is_some() {
            self.mobile.preview = None;
        }
        #[cfg(not(windows))]
        {
            let covered = egui::Popup::is_any_open(ctx)
                && ctx.memory(|m| {
                    m.areas().visible_layer_ids().iter().any(|id| {
                        id.order == egui::Order::Foreground
                            && m.area_rect(id.id)
                                .is_some_and(|r| r.intersects(self.preview_rect))
                    })
                });
            let visible = self.shown && self.dialog.is_none() && self.store.is_some() && !covered;
            self.player.place(self.preview_rect, visible);
        }
        #[cfg(not(windows))]
        self.update_menus(ctx);
        #[cfg(feature = "ui-test")]
        if self.layer_test.is_some() {
            // Schedule the next synthetic pointer event during this frame.
            // The idle editor can otherwise wait longer than a double-click.
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if let Some(mut test) = self.framing_test.take() {
            self.test_mobile(ctx, &mut test);
            self.framing_test = Some(test);
        } else if let Some(mut test) = self.catalog_test.take() {
            self.test_catalog(ctx, &mut test);
            self.catalog_test = Some(test);
        } else {
            self.ui_test(ctx);
        }
        if self.dirty
            && !ctx.input(|i| i.pointer.any_down())
            && self.dialog != Some(Dialog::Conflict)
            && (!ctx.wants_keyboard_input()
                || self.changed_at.elapsed() > Duration::from_millis(750))
            && let Err(e) = self.save()
        {
            self.error(e);
            if self.dialog != Some(Dialog::Conflict) {
                self.show_dialog(Dialog::Conflict);
            }
        }
        self.remember_position(ctx.input(|i| i.viewport().close_requested()));
        if ctx.input(|i| i.viewport().close_requested()) && (self.dirty || self.work_in_progress())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.show_dialog(if self.dirty {
                Dialog::Conflict
            } else {
                Dialog::Close
            });
        }
    }
}
