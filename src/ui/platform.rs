//! AppKit-only services. The player is deliberately !Send: NSViews are
//! created, laid out and destroyed on the thread running the event loop.
use crate::language::tr;
use crate::{
    media::{self, Scene, answer},
    model::Ms,
};
use anyhow::{Context, Result, bail};
use eframe::{CreationContext, egui::Rect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::{CString, c_char, c_void},
    path::{Path, PathBuf},
    ptr::NonNull,
};

unsafe extern "C" {
    fn fc_player(parent: *mut c_void) -> *mut c_void;
    fn fc_player_drop(player: *mut c_void);
    fn fc_place(player: *mut c_void, x: f64, y: f64, w: f64, h: f64, visible: bool);
    fn fc_video_time(player: *mut c_void, at: Ms, to_picture: bool) -> Ms;
    fn fc_seek(player: *mut c_void, at: Ms, exact: bool);
    fn fc_rate(player: *mut c_void, rate: i32);
    fn fc_rewind(player: *mut c_void, at: Ms);
    fn fc_play(player: *mut c_void, playing: bool);
    fn fc_load(player: *mut c_void, scene: *mut c_void, at: Ms, playing: bool);
    fn fc_position(player: *mut c_void) -> Ms;
    fn fc_player_error(player: *mut c_void) -> *mut c_char;
    fn fc_panel(
        kind: *const c_char,
        name: *const c_char,
        base: *const c_char,
        ext: *const c_char,
    ) -> *mut c_char;
    fn fc_reveal(file: *const c_char);
}

pub struct Player(NonNull<c_void>);

pub(super) fn play_song(
    m: &crate::model::Media,
    from: Ms,
    progress: &media::Progress,
) -> Result<()> {
    unsafe extern "C" {
        fn fc_music_preview(
            path: *const c_char,
            from: Ms,
            report: extern "C" fn(*mut c_void, f64) -> bool,
            ctx: *mut c_void,
        ) -> *mut c_char;
    }
    extern "C" fn report(ctx: *mut c_void, fraction: f64) -> bool {
        use std::sync::atomic::Ordering;
        // The synchronous native call never retains this borrowed pointer.
        let progress = unsafe { &*ctx.cast::<media::Progress>() };
        progress
            .permille
            .store((fraction * 1000.) as u32, Ordering::Relaxed);
        !progress.cancelled.load(Ordering::Relaxed)
    }
    let path = media::string(&m.path)?;
    unsafe {
        answer::<i32>(fc_music_preview(
            path.as_ptr(),
            from,
            report,
            std::ptr::from_ref(progress).cast_mut().cast(),
        ))?;
    }
    Ok(())
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe { fc_player_drop(self.0.as_ptr()) }
    }
}
impl Player {
    pub fn new(cc: &CreationContext<'_>) -> Result<Self> {
        let RawWindowHandle::AppKit(h) = cc.window_handle()?.as_raw() else {
            bail!(tr("Fjordcut krever macOS", "Fjordcut requires macOS"));
        };
        let p = unsafe { fc_player(h.ns_view.as_ptr()) };
        Ok(Self(NonNull::new(p).context(tr(
            "Kunne ikke starte avspilleren",
            "Could not start the player",
        ))?))
    }
    pub fn place(&self, r: Rect, visible: bool) {
        unsafe {
            fc_place(
                self.0.as_ptr(),
                r.left().into(),
                r.top().into(),
                r.width().into(),
                r.height().into(),
                visible,
            )
        }
    }
    pub fn load(&self, scene: Option<&Scene>, at: Ms, play_until: Option<Ms>) {
        let raw = scene.map_or(std::ptr::null_mut(), |s| s.handle.as_ptr());
        unsafe { fc_load(self.0.as_ptr(), raw, at, play_until.is_some()) }
    }
    pub fn step_time(&self, fps: u32, duration: Ms, head: Ms, frames: i32) -> Ms {
        let picture = |at| unsafe { fc_video_time(self.0.as_ptr(), at, true) };
        let time = crate::model::step_frame(fps, picture(duration), picture(head), frames);
        unsafe { fc_video_time(self.0.as_ptr(), time, false) }
    }
    pub fn seek(&self, at: Ms, exact: bool) {
        unsafe { fc_seek(self.0.as_ptr(), at, exact) }
    }
    // AVPlayer uses a prepared composition. The shared transport stops it
    // at the out point. Only the Windows decoder opens new files as it goes.
    pub fn play_until(&self, _end: Ms) {
        unsafe { fc_play(self.0.as_ptr(), true) }
    }
    pub fn pause(&self) {
        unsafe { fc_play(self.0.as_ptr(), false) }
    }
    pub fn rate(&self, speed: i8) {
        unsafe { fc_rate(self.0.as_ptr(), speed.into()) }
    }
    pub fn rewind(&self, at: Ms) {
        unsafe { fc_rewind(self.0.as_ptr(), at) }
    }
    pub fn position(&self) -> Ms {
        unsafe { fc_position(self.0.as_ptr()) }
    }
    pub fn error(&self) -> Option<String> {
        let p = unsafe { fc_player_error(self.0.as_ptr()) };
        if p.is_null() {
            None
        } else {
            unsafe { answer(p).ok() }
        }
    }
}

pub fn panel(mode: &str, base: Option<&Path>, name: &str) -> Result<Vec<PathBuf>> {
    let ext = match mode {
        "import" | "relink" => media::SUPPORTED.join(","),
        "export" => media::extension(Path::new(name)),
        "lut" => "cube".into(),
        "folder" => String::new(),
        _ => "fjord".into(),
    };
    let mode = CString::new(mode)?;
    let name = CString::new(name)?;
    let base = media::string(base.unwrap_or_else(|| Path::new("")))?;
    let ext = CString::new(ext)?;
    unsafe {
        answer(fc_panel(
            mode.as_ptr(),
            name.as_ptr(),
            base.as_ptr(),
            ext.as_ptr(),
        ))
    }
}

pub fn reveal(path: &Path) {
    if let Ok(path) = media::string(path) {
        unsafe { fc_reveal(path.as_ptr()) }
    }
}

#[cfg(feature = "ui-test")]
impl Player {
    pub fn has_scene(&self) -> bool {
        unsafe extern "C" {
            fn fc_test_has_scene(player: *mut c_void) -> bool;
        }
        unsafe { fc_test_has_scene(self.0.as_ptr()) }
    }

    pub fn ready(&self) -> bool {
        unsafe extern "C" {
            fn fc_ready(player: *mut c_void) -> bool;
        }
        unsafe { fc_ready(self.0.as_ptr()) }
    }
}

pub fn watch_files() {
    unsafe extern "C" {
        fn fc_watch_files();
    }
    unsafe { fc_watch_files() }
}

pub fn pending_file() -> Option<PathBuf> {
    unsafe extern "C" {
        fn fc_pending_file() -> *mut c_char;
    }
    let p = unsafe { fc_pending_file() };
    if p.is_null() {
        None
    } else {
        unsafe { answer(p).ok() }
    }
}
