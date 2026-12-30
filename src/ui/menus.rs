//! Native menu commands enter egui as normal keystrokes or clipboard events.
//! Text fields retain their own select, paste and undo behavior.
use super::{Dialog, Editor, edit::Action};
use crate::language::tr;
#[cfg(not(windows))]
use crate::media::answer;
use eframe::egui::{self, Context, Event, Key, Modifiers, RawInput};
use serde_json::json;
#[cfg(not(windows))]
use std::ffi::{CStr, CString, c_char};
use std::{cell::RefCell, collections::VecDeque};

#[cfg(not(windows))]
unsafe extern "C" {
    fn fc_menus(descriptors: *const c_char, enabled: u64);
    fn fc_paste_text() -> *mut c_char;
}

#[derive(Default)]
struct Inbox {
    #[cfg(not(windows))]
    ctx: Option<Context>,
    events: VecDeque<String>,
}
thread_local! { static INBOX:RefCell<Inbox>=RefCell::default(); }

// AppKit calls only with a literal command from the installed menu model.
#[cfg(not(windows))]
#[unsafe(no_mangle)]
unsafe extern "C" fn fc_menu_command(verb: *const c_char) {
    let cmd = unsafe { CStr::from_ptr(verb) }
        .to_string_lossy()
        .into_owned();
    let ctx = INBOX.with(|q| {
        let mut q = q.borrow_mut();
        q.events.push_back(cmd);
        q.ctx.clone()
    });
    if let Some(ctx) = ctx {
        ctx.request_repaint();
    }
}

const IDLE: u64 = 1;
const PROJECT: u64 = 2;
const MOVIE: u64 = 4;
const SELECTED: u64 = 8;
const UNDO: u64 = 16;
const REDO: u64 = 32;
const TEXT: u64 = 64;
const CLIPBOARD: u64 = 128;
const GRADE: u64 = 256;
const ALL: u64 = 512;
const EDITABLE: u64 = 1024;
const SPLIT: u64 = 2048;
const CLEAR: u64 = 4096;

fn descriptors() -> serde_json::Value {
    let file = tr("Arkiv", "File");
    let edit = tr("Rediger", "Edit");
    let timeline = tr("Tidslinje", "Timeline");
    let view = tr("Vis", "View");
    json!([
        [
            file,
            [
                [tr("Nytt prosjekt…", "New Project…"), "new", "n", IDLE, 0],
                [tr("Åpne prosjekt…", "Open Project…"), "open", "o", IDLE, 0],
                [
                    tr("Importer medier…", "Import Media…"),
                    "import",
                    "i",
                    IDLE,
                    0
                ],
                [],
                [tr("Lagre", "Save"), "save", "s", PROJECT, 0],
                [
                    tr("Lagre en kopi…", "Save a Copy…"),
                    "copy_project",
                    "s",
                    PROJECT,
                    1
                ],
                [
                    tr("Arbeidsversjoner…", "Project Versions…"),
                    "versions",
                    "s",
                    PROJECT,
                    2
                ],
                [
                    tr("Prosjektinnstillinger…", "Project Settings…"),
                    "settings",
                    "",
                    PROJECT,
                    0
                ],
                [],
                [tr("KI-assistent…", "AI Assistant…"), "connect", "", IDLE, 0],
                [
                    tr("Eksporter film…", "Export Movie…"),
                    "export",
                    "e",
                    MOVIE,
                    0
                ],
                [],
                [tr("Lukk vindu", "Close Window"), "close", "w", 0, 0]
            ]
        ],
        [
            edit,
            [
                [tr("Angre", "Undo"), "undo", "z", UNDO | TEXT, 0],
                [tr("Gjør om", "Redo"), "redo", "z", REDO | TEXT, 1],
                [],
                [tr("Klipp ut", "Cut"), "cut", "x", EDITABLE | TEXT, 0],
                [tr("Kopier", "Copy"), "copy", "c", SELECTED | TEXT, 0],
                [tr("Lim inn", "Paste"), "paste", "v", CLIPBOARD | TEXT, 0],
                [
                    tr("Lim inn farger", "Paste Grade"),
                    "paste_grade",
                    "v",
                    GRADE,
                    2
                ],
                [tr("Dupliser", "Duplicate"), "duplicate", "d", SELECTED, 0],
                [
                    tr("Kopier klippreferanse", "Copy Clip Reference"),
                    "reference",
                    "c",
                    MOVIE,
                    1
                ],
                [tr("Slett", "Delete"), "delete", "", EDITABLE, 0],
                [],
                [tr("Marker alt", "Select All"), "all", "a", ALL | TEXT, 0],
                [
                    tr("Fjern markering", "Deselect All"),
                    "clear",
                    "a",
                    CLEAR,
                    1
                ]
            ]
        ],
        [
            timeline,
            [
                [
                    tr("Del ved spillehodet", "Split at Playhead"),
                    "split",
                    "b",
                    SPLIT,
                    0
                ],
                [
                    tr("Trim starten til spillehodet", "Trim Start to Playhead"),
                    "trim_start",
                    "",
                    MOVIE,
                    0
                ],
                [
                    tr("Trim slutten til spillehodet", "Trim End to Playhead"),
                    "trim_end",
                    "",
                    MOVIE,
                    0
                ],
                [tr("Legg til tittel", "Add Title"), "title", "t", MOVIE, 0],
                [
                    tr("Lag undertekster…", "Generate Subtitles…"),
                    "subtitles",
                    "",
                    MOVIE,
                    0
                ],
                [
                    tr("Gi tilbakemelding…", "Leave Feedback…"),
                    "feedback",
                    "",
                    MOVIE,
                    0
                ],
                [
                    tr("Vis samtaler…", "Show Threads…"),
                    "threads",
                    "",
                    PROJECT,
                    0
                ],
                [tr("Sett start", "Mark In"), "mark_in", "", MOVIE, 0],
                [tr("Sett slutt", "Mark Out"), "mark_out", "", MOVIE, 0],
                [
                    tr("Fjern tidsrom", "Clear Range"),
                    "clear_range",
                    "",
                    PROJECT,
                    0
                ],
                [
                    tr("Merker og notater…", "Markers and Notes…"),
                    "markers",
                    "",
                    PROJECT,
                    0
                ],
                [],
                [
                    tr("Spill av eller sett på pause", "Play or Pause"),
                    "play",
                    "",
                    MOVIE,
                    0
                ],
                [
                    tr("Forrige klippepunkt", "Previous Edit"),
                    "previous",
                    "",
                    MOVIE,
                    0
                ],
                [tr("Neste klippepunkt", "Next Edit"), "next", "", MOVIE, 0],
                [
                    tr("Spill utvalget", "Play Selection"),
                    "range",
                    "",
                    MOVIE,
                    0
                ],
                [
                    tr("Gjenta utvalget", "Loop Selection"),
                    "loop",
                    "",
                    MOVIE,
                    0
                ],
                [
                    tr("Finn musikk…", "Find Music…"),
                    "find_music",
                    "",
                    PROJECT,
                    0
                ],
                [tr("Prøv musikk…", "Audition Music…"), "music", "", MOVIE, 0]
            ]
        ],
        [
            view,
            [
                [tr("Zoom inn", "Zoom In"), "zoom_in", "+", MOVIE, 0],
                [tr("Zoom ut", "Zoom Out"), "zoom_out", "-", MOVIE, 0],
                [tr("Vis hele filmen", "Fit Timeline"), "fit", "0", MOVIE, 0],
                [],
                [
                    tr("Stor visning", "Toggle Large Viewer"),
                    "viewer",
                    "",
                    PROJECT,
                    0
                ],
                [tr("Fargemåling", "Toggle Scopes"), "scopes", "", PROJECT, 0],
                [
                    tr("Søk i biblioteket", "Search Library"),
                    "search",
                    "f",
                    PROJECT,
                    0
                ],
                [
                    tr("Håndbok og hurtigtaster…", "Guide and Shortcuts…"),
                    "help",
                    "/",
                    IDLE,
                    0
                ],
                [
                    tr("Bytt til engelsk", "Switch to Norwegian"),
                    "language",
                    "",
                    IDLE,
                    0
                ]
            ]
        ]
    ])
}

impl Editor {
    fn menu_flags(&self, ctx: &Context) -> u64 {
        let typing = ctx.wants_keyboard_input();
        let mut flags = if typing { TEXT } else { 0 };
        let idle = !typing && (cfg!(windows) || !egui::Popup::is_any_open(ctx));
        if idle && self.dialog.is_none() {
            if !self.importing {
                flags |= IDLE;
            }
            if self.store.is_some() {
                flags |= PROJECT | CLIPBOARD;
                if !self.p.clips.is_empty() {
                    flags |= MOVIE;
                }
                if self.can_edit(Action::SelectAll) {
                    flags |= ALL;
                }
                if self.can_edit(Action::PasteGrade) {
                    flags |= GRADE;
                }
                if self.can_edit(Action::Delete) {
                    flags |= EDITABLE;
                }
                if self.can_split() {
                    flags |= SPLIT;
                }
                if self.selected.is_some() {
                    flags |= SELECTED;
                }
                if self.can_edit(Action::Clear) {
                    flags |= CLEAR;
                }
                if self.can_undo || self.dirty {
                    flags |= UNDO;
                }
                if self.can_redo && !self.dirty {
                    flags |= REDO;
                }
            }
        } else if idle && let Some(round) = self.review_round() {
            flags |= if round.undone { REDO } else { UNDO };
        }
        flags
    }

    #[cfg(windows)]
    pub(super) fn windows_menu(&self, ui: &mut egui::Ui) {
        if self.dialog.is_some() {
            return;
        }
        let flags = self.menu_flags(ui.ctx());
        egui::Area::new("windows-menu".into())
            .movable(false)
            .fixed_pos(egui::pos2(10., 14.))
            .show(ui.ctx(), |ui| {
                ui.spacing_mut().button_padding = egui::vec2(6., 6.);
                ui.menu_button(
                    format!("{} {}", egui_phosphor::regular::LIST, tr("Meny", "Menu")),
                    |ui| {
                        ui.set_min_width(180.);
                        let send = |verb: &str| {
                            INBOX.with(|inbox| inbox.borrow_mut().events.push_back(verb.into()));
                            self.ctx.request_repaint();
                        };
                        for group in descriptors().as_array().unwrap() {
                            ui.menu_button(group[0].as_str().unwrap(), |ui| {
                                for item in group[1].as_array().unwrap() {
                                    if item.as_array().unwrap().is_empty() {
                                        ui.separator();
                                        continue;
                                    }
                                    let mask = item[3].as_u64().unwrap();
                                    let mut button = egui::Button::new(item[0].as_str().unwrap());
                                    let key = item[2].as_str().unwrap();
                                    if !key.is_empty() {
                                        let extra = match item[4].as_u64() {
                                            Some(1) => "Shift+",
                                            Some(2) => "Alt+",
                                            _ => "",
                                        };
                                        button = button.shortcut_text(format!(
                                            "Ctrl+{extra}{}",
                                            key.to_uppercase()
                                        ));
                                    }
                                    if ui
                                        .add_enabled(mask == 0 || flags & mask != 0, button)
                                        .clicked()
                                    {
                                        send(item[1].as_str().unwrap());
                                        egui::Popup::close_all(ui.ctx());
                                    }
                                }
                            });
                        }
                        ui.separator();
                        if ui
                            .button(tr("Se etter oppdateringer…", "Check for Updates…"))
                            .clicked()
                        {
                            send("updates");
                            ui.close();
                        }
                    },
                );
            });
    }

    #[cfg(not(windows))]
    pub(super) fn update_menus(&mut self, ctx: &Context) {
        let flags = self.menu_flags(ctx);
        let state = (self.prefs.english, flags);
        if self.menu_state == Some(state) {
            return;
        }
        let new = self
            .menu_state
            .is_none_or(|old| old.0 != state.0)
            .then(|| CString::new(descriptors().to_string()).expect("only static menu strings"));
        if self.menu_state.is_none() {
            INBOX.with(|q| q.borrow_mut().ctx = Some(ctx.clone()));
        }
        self.menu_state = Some(state);
        unsafe { fc_menus(new.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()), flags) }
    }

    pub(super) fn menu_input(&mut self, input: &mut RawInput) {
        let (verb, more) = INBOX.with(|q| {
            let mut q = q.borrow_mut();
            (q.events.pop_front(), !q.events.is_empty())
        });
        let Some(verb) = verb else {
            return;
        };
        if more {
            self.ctx.request_repaint();
        }
        let cmd = Modifiers {
            mac_cmd: !cfg!(windows),
            ctrl: cfg!(windows),
            command: true,
            ..Modifiers::default()
        };
        let none = Modifiers::NONE;
        let mut key = |key, modifiers| {
            input.modifiers = modifiers;
            for pressed in [true, false] {
                input.events.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    modifiers,
                    repeat: false,
                });
            }
        };
        match verb.as_str() {
            "close" => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "new" => key(Key::N, cmd),
            "open" => key(Key::O, cmd),
            "import" => key(Key::I, cmd),
            "save" => key(Key::S, cmd),
            "copy_project" => key(Key::S, cmd | Modifiers::SHIFT),
            "versions" => key(Key::S, cmd | Modifiers::ALT),
            "export" => key(Key::E, cmd),
            "undo" => key(Key::Z, cmd),
            "redo" => key(Key::Z, cmd | Modifiers::SHIFT),
            "copy" => input.events.push(Event::Copy),
            "cut" => input.events.push(Event::Cut),
            "paste" | "paste_grade" => {
                input.modifiers = if verb == "paste_grade" {
                    cmd | Modifiers::ALT
                } else {
                    cmd
                };
                #[cfg(all(feature = "ui-test", not(windows)))]
                if self.test.folder.is_some() {
                    let value = if matches!(self.dialog, Some(Dialog::Versions | Dialog::Project)) {
                        "Vestavind".to_owned()
                    } else {
                        self.clipboard.marker.clone()
                    };
                    input.events.push(Event::Paste(value));
                    return;
                }
                #[cfg(windows)]
                if let Ok(s) = clipboard_win::get_clipboard_string() {
                    input.events.push(Event::Paste(s.replace("\r\n", "\n")));
                }
                #[cfg(not(windows))]
                let data = unsafe { fc_paste_text() };
                #[cfg(not(windows))]
                if !data.is_null()
                    && let Ok(s) = unsafe { answer::<String>(data) }
                    && !s.is_empty()
                {
                    input.events.push(Event::Paste(s.replace("\r\n", "\n")));
                }
            }
            "all" => key(Key::A, cmd),
            "clear" => key(Key::A, cmd | Modifiers::SHIFT),
            "duplicate" => key(Key::D, cmd),
            "delete" => key(Key::Delete, none),
            "split" => key(Key::B, cmd),
            "title" => key(Key::T, cmd),
            "subtitles" => self.open_subtitles(),
            "markers" => key(Key::M, none),
            "reference" => self.perform(Self::quick_reference),
            "feedback" => key(Key::R, none),
            "threads" => key(Key::R, Modifiers::SHIFT),
            "mark_in" => key(Key::I, none),
            "mark_out" => key(Key::O, none),
            "clear_range" => self.review.range = [None, None],
            "trim_start" => key(Key::Q, none),
            "trim_end" => key(Key::W, none),
            "play" => key(Key::Space, none),
            "previous" => key(Key::ArrowUp, none),
            "next" => key(Key::ArrowDown, none),
            "zoom_in" => key(Key::Plus, cmd),
            "zoom_out" => key(Key::Minus, cmd),
            "fit" => key(Key::Num0, cmd),
            "scopes" => key(Key::G, none),
            "range" => key(Key::P, none),
            "loop" => key(Key::P, Modifiers::SHIFT),
            "search" => key(Key::F, cmd),
            "music" => key(Key::U, none),
            "find_music" => self.perform(Self::open_catalog),
            "viewer" => key(Key::F, none),
            "settings" => self.show_dialog(Dialog::Project),
            "connect" => self.show_dialog(Dialog::Connect),
            "help" => self.open_guide(true),
            "updates" => {
                self.show_dialog(Dialog::Updates);
                self.updates.start(&self.workers);
            }
            "language" => self.switch_language(),
            _ => (),
        }
    }
}
