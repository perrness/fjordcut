use super::egui::{self, *};
use crate::library::Category;
use crate::model::Ms;
use egui_phosphor::regular as i;
use std::{fs, hash::Hash};

pub const BG: Color32 = rgb(16, 17, 21);
pub const PANEL: Color32 = rgb(26, 27, 32);
pub const RAISED: Color32 = rgb(37, 39, 46);
pub const HOVER: Color32 = rgb(49, 52, 61);
pub const BORDER: Color32 = rgb(53, 55, 63);
pub const MAIN: Color32 = rgb(239, 241, 246);
pub const SOFT: Color32 = rgb(184, 189, 203);
pub const SUB: Color32 = rgb(150, 156, 173);
pub const MUTED: Color32 = rgb(106, 111, 127);
pub const ACCENT: Color32 = rgb(92, 235, 202);
pub const ON_ACCENT: Color32 = rgb(9, 44, 42);
pub const ACTIVE: Color32 = rgb(33, 65, 63);
pub const ALERT: Color32 = rgb(255, 133, 114);
pub const PLAYHEAD: Color32 = rgb(255, 120, 96);
pub const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn theme(ctx: &Context) {
    // AppKit positions the native viewer in window points. Keep the rest of
    // the UI in those same points (Retina display scaling still applies).
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
    let mut fonts = FontDefinitions::default();
    let family = FontFamily::Proportional;
    #[cfg(windows)]
    let (dir, faces, symbols, unicode) = (
        std::path::PathBuf::from(
            std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()),
        )
        .join("Fonts"),
        [
            ("body", "segoeui.ttf", 0, family.clone()),
            ("bold", "segoeuib.ttf", 0, FontFamily::Name("bold".into())),
            (
                "display",
                "seguisb.ttf",
                0,
                FontFamily::Name("display".into()),
            ),
            ("time", "consola.ttf", 0, FontFamily::Monospace),
        ],
        "seguisym.ttf",
        ["msyh.ttc", "msgothic.ttc"],
    );
    #[cfg(not(windows))]
    let (dir, faces, symbols, unicode) = (
        std::path::PathBuf::from("/System/Library/Fonts"),
        [
            ("body", "HelveticaNeue.ttc", 0, family.clone()),
            (
                "bold",
                "HelveticaNeue.ttc",
                1,
                FontFamily::Name("bold".into()),
            ),
            (
                "display",
                "Avenir Next.ttc",
                2,
                FontFamily::Name("display".into()),
            ),
            ("time", "SFNSMono.ttf", 0, FontFamily::Monospace),
        ],
        "Apple Symbols.ttf",
        ["Supplemental/Arial Unicode.ttf", "STHeiti Light.ttc"],
    );
    for (name, path, index, family) in faces {
        let fallback = fonts.families[&FontFamily::Proportional].clone();
        let family_fonts = fonts.families.entry(family).or_insert(fallback);
        if let Ok(bytes) = fs::read(dir.join(path)) {
            let mut data = FontData::from_owned(bytes);
            data.index = index;
            fonts.font_data.insert(name.into(), data.into());
            family_fonts.insert(0, name.into());
        }
    }
    if let Ok(bytes) = fs::read(dir.join(symbols)) {
        fonts
            .font_data
            .insert("symbols".into(), FontData::from_owned(bytes).into());
        for family in fonts.families.values_mut() {
            family.push("symbols".into());
        }
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    // Match the subtitle renderer for drafts and text edits as well.
    let supplemental =
        || fs::read(dir.join(unicode[0])).or_else(|_| fs::read(dir.join(unicode[1])));
    #[cfg(windows)]
    let unicode = crate::files::subtitle_font().or_else(|_| supplemental());
    #[cfg(not(windows))]
    let unicode = supplemental();
    if let Ok(bytes) = unicode {
        fonts
            .font_data
            .insert("unicode".into(), FontData::from_owned(bytes).into());
        for family in fonts.families.values_mut() {
            family.push("unicode".into());
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Dark);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(7., 7.);
        s.spacing.interact_size.y = 26.;
        s.spacing.button_padding = vec2(10., 5.);
        s.spacing.combo_height = 240.;
        s.spacing.scroll.floating = true;
        s.spacing.scroll.bar_width = 5.;
        s.animation_time = 0.12;
        s.visuals.panel_fill = BG;
        s.visuals.window_fill = PANEL;
        s.visuals.window_corner_radius = 12.into();
        s.visuals.window_stroke = Stroke::new(1., BORDER);
        s.visuals.window_shadow = Shadow {
            offset: [0, 8],
            blur: 32,
            spread: 2,
            color: Color32::from_black_alpha(95),
        };
        s.visuals.selection.bg_fill = ACTIVE;
        s.visuals.selection.stroke = Stroke::new(1., ACCENT);
        s.visuals.widgets.inactive.bg_fill = RAISED;
        s.visuals.widgets.inactive.weak_bg_fill = RAISED;
        s.visuals.widgets.hovered.weak_bg_fill = HOVER;
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1., MUTED);
        s.visuals.widgets.active.bg_stroke = Stroke::new(1., ACCENT);
        s.visuals.widgets.active.weak_bg_fill = ACTIVE;
        s.visuals.extreme_bg_color = BG;
        s.visuals.widgets.noninteractive.fg_stroke.color = SOFT;
        s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., BORDER);
        for style in [
            &mut s.visuals.widgets.inactive,
            &mut s.visuals.widgets.hovered,
            &mut s.visuals.widgets.active,
        ] {
            style.corner_radius = 6.into();
            style.fg_stroke.color = MAIN;
        }
        s.text_styles.insert(TextStyle::Body, body(14.));
        s.text_styles.insert(TextStyle::Button, body(14.));
        s.text_styles.insert(TextStyle::Heading, bold(19.));
    });
}

pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}
pub fn at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn inside(rect: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    at(rect.left() + x, rect.top() + y, w, h)
}

pub fn child(ui: &mut Ui, id: impl Hash, rect: Rect) -> Ui {
    let mut sub = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    sub.set_clip_rect(ui.clip_rect().intersect(rect));
    sub
}

pub fn text(ui: &Ui, pos: Pos2, align: Align2, value: impl ToString, font: FontId, color: Color32) {
    ui.painter().text(pos, align, value, font, color);
}

/// Modal controls reuse the same egui ID across projects. Start with an
/// empty undo stack and cursor whenever the user opens a new edit.
pub(super) fn reset_text_field(ui: &Ui, key: impl Hash) {
    TextEdit::store_state(ui.ctx(), ui.make_persistent_id(key), Default::default());
}

/// Keep a paste or cut separate from the previous burst of typing.
/// egui normally merges fast changes into a single undo step.
pub(super) fn text_field<'a>(
    ui: &Ui,
    key: impl Hash,
    buffer: &'a mut String,
    multiline: bool,
) -> TextEdit<'a> {
    let id = ui.make_persistent_id(key);
    if ui.memory(|m| m.has_focus(id))
        && ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::Cut | Event::Paste(_)))
        })
        && let Some(mut state) = TextEdit::load_state(ui.ctx(), id)
        && let Some(cursor) = state.cursor.char_range()
    {
        let mut undo = state.undoer();
        undo.add_undo(&(cursor, buffer.clone()));
        state.set_undoer(undo);
        TextEdit::store_state(ui.ctx(), id, state);
    }
    let field = if multiline {
        TextEdit::multiline(buffer)
    } else {
        TextEdit::singleline(buffer)
    };
    field.id(id)
}

pub fn fit_text(ui: &Ui, r: Rect, value: &str, font: FontId, color: Color32) {
    if r.width() <= 0. || !ui.is_rect_visible(r) {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(value.into(), font, color);
    job.wrap.max_width = r.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = ui.painter().layout_job(job);
    ui.painter()
        .with_clip_rect(r.intersect(ui.clip_rect()))
        .galley(pos2(r.left(), r.center().y - g.size().y / 2.), g, color);
}

pub fn rule(ui: &Ui, a: Pos2, b: Pos2) {
    ui.painter().line_segment([a, b], Stroke::new(1., BORDER));
}

pub fn line(ui: &Ui, r: Rect) {
    rule(ui, r.left_bottom(), r.right_bottom());
}

pub fn icon(ui: &Ui, pos: Pos2, symbol: &str, size: f32, color: Color32) {
    text(ui, pos, Align2::CENTER_CENTER, symbol, body(size), color);
}

pub fn hit(ui: &Ui, id: impl Hash, r: Rect) -> Response {
    ui.interact(r, ui.id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}

/// egui counts clicks across widgets. A click on a nearby button must
/// neither trigger nor swallow a double-click on a layer name or card.
pub(super) fn clicked_twice(response: &Response) -> bool {
    let ctx = &response.ctx;
    if !ctx.input(|i| i.pointer.any_click()) {
        return false;
    }
    let key = response.id.with("first-click");
    let previous = ctx.data_mut(|d| d.remove_temp::<f64>(key));
    if !response.clicked() {
        return false;
    }
    let now = ctx.input(|i| i.time);
    let delay = ctx.options(|o| o.input_options.max_double_click_delay);
    if previous.is_some_and(|time| now - time < delay) {
        return true;
    }
    ctx.data_mut(|d| d.insert_temp(key, now));
    false
}

pub(super) fn drag_label(ui: &Ui, pt: Pos2, name: String) {
    Area::new(egui::Id::new("dnd"))
        .order(Order::Tooltip)
        .interactable(false)
        .fixed_pos(pt + vec2(12., 14.))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.colored_label(ACCENT, name);
            });
        });
}

pub fn tool(ui: &Ui, r: Rect, symbol: &str, hint: &str, active: bool, enabled: bool) -> bool {
    let res = ui.interact(
        r,
        ui.id().with((hint, symbol)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hot = enabled && res.hovered();
    if hot || active {
        ui.painter()
            .rect_filled(r, 6, if active { ACTIVE } else { HOVER });
    }
    icon(
        ui,
        r.center(),
        symbol,
        19.,
        if !enabled {
            MUTED
        } else if active {
            ACCENT
        } else if hot {
            MAIN
        } else {
            SOFT
        },
    );
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    enabled && res.on_hover_text(hint).clicked()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    Primary,
    Quiet,
    Soft,
    Active,
    Danger,
    Disabled,
}

pub fn action(ui: &Ui, r: Rect, symbol: &str, label: &str, style: Btn) -> Response {
    action_with_id(ui, (label, symbol), r, symbol, label, style)
}

pub fn action_with_id(
    ui: &Ui,
    name: impl Hash,
    r: Rect,
    symbol: &str,
    label: &str,
    style: Btn,
) -> Response {
    let res = if style == Btn::Disabled {
        ui.interact(r, ui.id().with(name), Sense::hover())
    } else {
        hit(ui, name, r)
    };
    let hot = res.hovered();
    let pressed = res.is_pointer_button_down_on();
    let (bg, fg) = match style {
        Btn::Primary => (
            if pressed {
                rgb(67, 183, 160)
            } else if hot {
                rgb(130, 250, 220)
            } else {
                ACCENT
            },
            ON_ACCENT,
        ),
        Btn::Active => (ACTIVE, ACCENT),
        Btn::Quiet => (
            if hot { HOVER } else { Color32::TRANSPARENT },
            if hot { MAIN } else { SOFT },
        ),
        Btn::Soft => (if hot { HOVER } else { RAISED }, MAIN),
        Btn::Danger => (if hot { rgb(80, 45, 45) } else { RAISED }, ALERT),
        Btn::Disabled => (RAISED, MUTED),
    };
    let big = r.height() >= 40.;
    ui.painter().rect_filled(r, if big { 10 } else { 7 }, bg);
    let ff = if style == Btn::Primary {
        bold(if big { 16. } else { 13.5 })
    } else {
        body(if big { 16. } else { 13.5 })
    };
    let w = ui
        .painter()
        .layout_no_wrap(label.into(), ff.clone(), fg)
        .size()
        .x;
    let offset = if !symbol.is_empty() {
        if big { 14. } else { 11. }
    } else {
        0.
    };
    if offset > 0. {
        icon(
            ui,
            r.center() - vec2(w / 2. + offset * 0.45, 0.),
            symbol,
            if big { 21. } else { 17. },
            fg,
        );
    }
    text(
        ui,
        r.center() + vec2(offset, 0.),
        Align2::CENTER_CENTER,
        label,
        ff,
        fg,
    );
    res
}

pub fn cover(ui: &Ui, texture: &TextureHandle, r: Rect, radius: u8) {
    let a = texture.aspect_ratio();
    let b = r.aspect_ratio();
    let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2((b / a).min(1.), (a / b).min(1.)));
    Image::new(texture)
        .uv(uv)
        .corner_radius(radius)
        .paint_at(ui, r);
}

pub fn category_style(cat: Category) -> (&'static str, Color32) {
    match cat {
        Category::All => (i::SQUARES_FOUR, SOFT),
        Category::Video => (i::FILM_STRIP, rgb(123, 178, 255)),
        Category::Music => (i::MUSIC_NOTES, rgb(190, 154, 248)),
        Category::Sound => (i::WAVEFORM, rgb(104, 218, 183)),
        Category::Graphics => (i::STACK, rgb(240, 181, 95)),
        Category::Text => (i::TEXT_T, rgb(247, 150, 176)),
        Category::Lut => (i::CUBE, rgb(111, 210, 233)),
    }
}

pub fn logo(ui: &Ui, rect: Rect) {
    let point = |x: f32, y: f32| rect.min + vec2(x * rect.width(), y * rect.height());
    for (pts, color) in [
        (
            vec![(0.04, 0.85), (0.39, 0.15), (0.63, 0.15), (0.28, 0.85)],
            ACCENT,
        ),
        (
            vec![(0.52, 0.57), (0.73, 0.15), (0.97, 0.15), (0.76, 0.57)],
            rgb(153, 191, 255),
        ),
        (
            vec![(0.38, 0.85), (0.47, 0.67), (0.71, 0.67), (0.62, 0.85)],
            rgb(104, 151, 228),
        ),
    ] {
        ui.painter().add(Shape::convex_polygon(
            pts.into_iter().map(|(x, y)| point(x, y)).collect(),
            color,
            Stroke::NONE,
        ));
    }
}

pub fn clock(ms: Ms) -> String {
    let t = ms.max(0) / 1000;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{:02}:{:02}", t / 60, t % 60)
    }
}

pub fn short_duration(ms: Ms) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        clock(ms)
    }
}
pub fn precise(ms: Ms) -> String {
    format!("{}.{:03}", clock(ms), ms.max(0) % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitle_draft_and_editor_can_display_recognized_text() {
        let ctx = Context::default();
        theme(&ctx);
        let _ = ctx.run(RawInput::default(), |ctx| {
            for size in [15., 16.] {
                assert!(ctx.fonts_mut(|f| f.has_glyphs(&body(size), "Blåbær 你好海 こんにちは")));
            }
        });
    }

    #[test]
    fn keyboard_zoom_keeps_window_and_video_in_the_same_coordinates() {
        let ctx = Context::default();
        theme(&ctx);
        for pressed in [true, false, true, false] {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1050., 680.))),
                modifiers: Modifiers::COMMAND,
                ..Default::default()
            };
            input.events.push(Event::Key {
                key: Key::Plus,
                physical_key: Some(Key::Plus),
                pressed,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            });
            let _ = ctx.run(input, |_| {});
        }
        assert_eq!(ctx.zoom_factor(), 1.);
    }
}
