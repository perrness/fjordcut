use super::{
    Editor,
    inspector::{heading, slider, sub_button},
    style::*,
};
use crate::{
    color::Grade,
    grading::{Curve, Palette, Wheel},
    language::tr,
    model::Media,
};
use eframe::egui::*;
use egui_phosphor::regular as i;

#[derive(Default, Clone, Copy, PartialEq)]
pub(super) enum Page {
    #[default]
    Basic,
    Wheels,
    Curves,
    Presets,
}
pub(super) struct ColorPanel {
    pub page: Page,
    wheel: usize,
    channel: usize,
    knot: Option<usize>,
    preset_name: String,
    colors: [String; 3],
    amount: f32,
}
impl Default for ColorPanel {
    fn default() -> Self {
        Self {
            page: Page::Basic,
            wheel: 0,
            channel: 0,
            knot: None,
            preset_name: String::new(),
            colors: ["#156481".into(), "#A39683".into(), "#FFC076".into()],
            amount: 0.22,
        }
    }
}

const RED: Color32 = rgb(255, 125, 117);
const GREEN: Color32 = rgb(116, 221, 145);
const BLUE: Color32 = rgb(114, 175, 255);

fn hint(ui: &mut Ui, msg: &str) {
    ui.label(RichText::new(msg).size(12.5).color(SUB));
}

fn navigation(
    ui: &Ui,
    rect: Rect,
    id: &str,
    labels: [&str; 4],
    colors: [Color32; 4],
    current: usize,
) -> usize {
    let width = rect.width() / 4.;
    let mut selected = current;
    for (i, label) in labels.into_iter().enumerate() {
        let r = inside(rect, i as f32 * width, 0., width, rect.height());
        let res = hit(ui, (id, i), r);
        if res.clicked() {
            selected = i;
        }
        if res.hovered() {
            ui.painter().rect_filled(r.shrink(2.), 4, RAISED);
        }
        let active = i == current;
        text(
            ui,
            r.center() - vec2(0., 1.),
            Align2::CENTER_CENTER,
            label,
            bold(12.),
            if active || res.hovered() {
                colors[i]
            } else {
                SUB
            },
        );
        if active {
            ui.painter().rect_filled(
                at(r.left() + 4., r.bottom() - 2., width - 8., 2.),
                1,
                colors[i],
            );
        }
    }
    selected
}

fn wheel(ui: &Ui, rect: Rect, value: &mut Wheel, label: &str, selected: bool) -> bool {
    let radius = ((rect.width() - 13.) / 2.).min(60.);
    let center = rect.center_top() + vec2(0., radius + 22.);
    let body = Rect::from_center_size(center, Vec2::splat(radius * 2.));
    let res = ui
        .interact(
            body,
            ui.id().with(("wheel", label)),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::Crosshair)
        .on_hover_text(tr(
            "Dra for å balansere fargen. Dobbeltklikk for å nullstille.",
            "Drag to balance color. Double-click to reset.",
        ));
    let mut active = res.clicked() || res.dragged();
    if res.double_clicked() {
        *value = Wheel::default();
    } else if active && let Some(pt) = res.interact_pointer_pos() {
        let offset = (pt - center) / radius;
        let len = offset.length().max(1.);
        value.x = offset.x / len;
        value.y = -offset.y / len;
    }
    let p = ui.painter();
    text(
        ui,
        rect.center_top() + vec2(0., 9.),
        Align2::CENTER_CENTER,
        label,
        bold(13.),
        if selected { ACCENT } else { SOFT },
    );
    p.circle_filled(center, radius + 2., BG);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, rgb(80, 83, 90));
    for step in 0..=72u32 {
        let t = step as f32 / 72.;
        let unit = Vec2::angled(-std::f32::consts::TAU * t);
        let hue: Color32 = ecolor::Hsva::new(t, 0.9, 0.95, 1.).into();
        mesh.colored_vertex(center + unit * radius, hue);
        if step > 0 {
            mesh.add_triangle(0, step, step + 1);
        }
    }
    p.add(Shape::mesh(mesh));
    let stroke = Stroke::new(0.7, Color32::from_white_alpha(75));
    p.hline(body.x_range(), center.y, stroke);
    p.vline(center.x, body.y_range(), stroke);
    p.circle_stroke(center, radius * 0.5, stroke);
    p.circle_stroke(
        center,
        radius + 1.,
        Stroke::new(1., if selected { ACCENT } else { BORDER }),
    );
    let pt = center + vec2(value.x, -value.y) * radius;
    p.circle_filled(pt, 5., Color32::from_black_alpha(185));
    p.circle_stroke(pt, 3.9, Stroke::new(1.6, Color32::WHITE));
    let rail = inside(rect, 9., rect.height() - 18., rect.width() - 18., 17.);
    let control = ui
        .interact(
            rail,
            ui.id().with(("wheel_master", label)),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .on_hover_text(tr(
            "Lysnivå. Dobbeltklikk for å nullstille.",
            "Level. Double-click to reset.",
        ));
    if control.double_clicked() {
        value.level = 0.;
        active = true;
    } else if (control.dragged() || control.clicked())
        && let Some(pos) = control.interact_pointer_pos()
    {
        value.level = ((pos.x - rail.center().x) * 2. / rail.width()).clamp(-1., 1.);
        active = true;
    }
    let y = rail.center().y;
    p.hline(rail.x_range(), y, Stroke::new(3., BORDER));
    let x = rail.center().x + value.level * rail.width() * 0.5;
    p.line_segment([rail.center(), pos2(x, y)], Stroke::new(3., ACCENT));
    p.circle_filled(pos2(x, y), 4., MAIN);
    active
}

fn wheel_names() -> [&'static str; 4] {
    ["Lift", "Gamma", "Gain", "Offset"]
}

impl Editor {
    pub(super) fn grade_navigation(&mut self, ui: &Ui, r: Rect) {
        let pages = [Page::Basic, Page::Wheels, Page::Curves, Page::Presets];
        let choice = navigation(
            ui,
            r,
            "color_page",
            [
                tr("Stil", "Basic"),
                tr("Hjul", "Wheels"),
                tr("Kurver", "Curves"),
                tr("Maler", "Presets"),
            ],
            [ACCENT; 4],
            self.color_panel.page as usize,
        );
        self.color_panel.page = pages[choice];
    }

    pub(super) fn grade_ui(&mut self, ui: &mut Ui, g: &mut Grade, m: &Media) {
        match self.color_panel.page {
            Page::Basic => self.basic_grade(ui, g, m),
            Page::Wheels => self.wheels(ui, g),
            Page::Curves => self.curves(ui, g),
            Page::Presets => self.presets(ui, g),
        }
        ui.add_space(5.);
        if sub_button(
            ui,
            i::COPY,
            tr("Bruk farger på alle klipp", "Apply grade to all clips"),
        ) {
            for clip in &mut self.p.clips {
                clip.grade = *g;
            }
            let locked = self.p.locked_layers();
            for overlay in &mut self.p.overlays {
                if overlay.grade.is_some() && !locked.contains(&overlay.layer_id) {
                    overlay.grade = Some(*g);
                }
            }
            self.change(true);
            self.notify(tr(
                "Fargene er kopiert til alle ulåste klipp",
                "Grade copied to all unlocked clips",
            ));
        }
    }

    fn wheels(&mut self, ui: &mut Ui, g: &mut Grade) {
        let controls = &mut g.wheels;
        let mut values = [
            &mut controls.lift,
            &mut controls.gamma,
            &mut controls.gain,
            &mut controls.offset,
        ];
        let width = ui.available_width();
        let w = (width - 6.) / 2.;
        let h = (w - 13.).min(120.) + 45.;
        let r = ui.allocate_space(vec2(width, h * 2. + 6.)).1;
        let names = wheel_names();
        let selected = &mut self.color_panel.wheel;
        for (n, value) in values.iter_mut().enumerate() {
            let cell = inside(
                r,
                (n % 2) as f32 * (w + 6.),
                (n / 2) as f32 * (h + 6.),
                w,
                h,
            );
            if wheel(ui, cell, value, names[n], *selected == n) {
                *selected = n;
            }
        }
        ui.separator();
        let w = &mut values[*selected];
        let desc = [
            tr("Svartpunkt", "Blacks"),
            tr("Mellomtoner", "Midtones"),
            tr("Høylys", "Highlights"),
            tr("Hele bildet", "Whole image"),
        ];
        let row = ui.allocate_space(vec2(width, 24.)).1;
        text(
            ui,
            row.left_center(),
            Align2::LEFT_CENTER,
            format!("{}  ·  {}", names[*selected], desc[*selected]),
            bold(13.),
            MAIN,
        );
        if tool(
            ui,
            inside(row, width - 26., -1., 26., 25.),
            i::ARROW_COUNTER_CLOCKWISE,
            tr("Nullstill hjulet", "Reset this wheel"),
            false,
            true,
        ) {
            **w = Wheel::default();
        }
        slider(ui, tr("Nivå", "Level"), &mut w.level, -1.0..=1., 0.);
        slider(ui, "X", &mut w.x, -1.0..=1., 0.);
        slider(ui, "Y", &mut w.y, -1.0..=1., 0.);
        let length = w.x.hypot(w.y).max(1.);
        w.x /= length;
        w.y /= length;
        hint(
            ui,
            tr(
                "Dra i hjulet for farge og under hjulet for lys. Dobbeltklikk for å nullstille.",
                "Drag inside a wheel for color, or below for level. Double-click to reset.",
            ),
        );
        if sub_button(
            ui,
            i::ARROW_COUNTER_CLOCKWISE,
            tr("Nullstill alle hjul", "Reset all wheels"),
        ) {
            g.wheels = Default::default();
        }
    }

    fn curves(&mut self, ui: &mut Ui, g: &mut Grade) {
        let state = &mut self.color_panel;
        let w = ui.available_width();
        let channels = ui.allocate_space(vec2(w, 28.)).1;
        let colors = [MAIN, RED, GREEN, BLUE];
        let channel = navigation(
            ui,
            channels,
            "channel",
            [
                "RGB",
                tr("Rød", "Red"),
                tr("Grønn", "Green"),
                tr("Blå", "Blue"),
            ],
            colors,
            state.channel,
        );
        if state.channel != channel {
            state.channel = channel;
            state.knot = None;
        }
        let curves = &mut g.curves;
        let mut all = [
            &mut curves.master,
            &mut curves.red,
            &mut curves.green,
            &mut curves.blue,
        ];
        let frame = ui.allocate_space(vec2(w, (w * 0.83).min(280.))).1;
        let plot = frame.shrink(8.);
        ui.painter().rect_filled(frame, 6, BG);
        let screen = |v: [f32; 2]| {
            pos2(
                plot.left() + v[0] * plot.width(),
                plot.bottom() - v[1] * plot.height(),
            )
        };
        let pointer = |pt: Pos2| {
            [
                ((pt.x - plot.left()) / plot.width()).clamp(0., 1.),
                ((plot.bottom() - pt.y) / plot.height()).clamp(0., 1.),
            ]
        };
        for j in 0..=8 {
            let f = j as f32 / 8.;
            let stroke = Stroke::new(if j % 2 == 0 { 1. } else { 0.5 }, BORDER);
            ui.painter().vline(screen([f, f]).x, plot.y_range(), stroke);
            ui.painter().hline(plot.x_range(), screen([f, f]).y, stroke);
        }
        ui.painter().line_segment(
            [plot.left_bottom(), plot.right_top()],
            Stroke::new(1., MUTED),
        );
        let res = ui
            .interact(
                frame,
                ui.id().with(("curve", channel)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Crosshair);
        let curve = &mut all[channel];
        if state.knot.is_some_and(|i| i >= curve.points().len()) {
            state.knot = None;
        }
        if let Some(pos) = res.interact_pointer_pos() {
            let closest = |pos: Pos2, c: &Curve| {
                c.points()
                    .iter()
                    .position(|p| screen(*p).distance(pos) <= 9.)
            };
            if res.secondary_clicked() {
                if let Some(i) = closest(pos, curve)
                    && curve.remove(i)
                {
                    state.knot = None;
                }
            } else if res.drag_started() || res.clicked() {
                let down = if res.drag_started() {
                    ui.input(|i| i.pointer.press_origin()).unwrap_or(pos)
                } else {
                    pos
                };
                let [x, y] = pointer(down);
                state.knot = closest(down, curve).or_else(|| curve.insert(x, y));
            }
            if (res.dragged() || res.drag_stopped())
                && let Some(i) = state.knot
            {
                let [x, y] = pointer(pos);
                curve.adjust(i, x, y);
            }
        }
        for (idx, c) in all.iter().enumerate() {
            if idx != channel && **c == Curve::default() {
                continue;
            }
            let samples = (0..=180)
                .map(|i| {
                    let x = i as f32 / 180.;
                    screen([x, c.sample(x)])
                })
                .collect();
            let stroke = if idx == channel {
                Stroke::new(2., colors[idx])
            } else {
                Stroke::new(1.2, colors[idx].gamma_multiply(0.56))
            };
            ui.painter().add(Shape::line(samples, stroke));
        }
        let curve = &mut all[channel];
        for (i, k) in curve.points().iter().enumerate() {
            let center = screen(*k);
            ui.painter().circle_filled(
                center,
                4.5,
                if state.knot == Some(i) { ACCENT } else { BG },
            );
            ui.painter()
                .circle_stroke(center, 4.5, Stroke::new(1.6, colors[channel]));
        }
        if let Some(i) = state.knot {
            let [mut x, mut y] = curve.points()[i];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.label(tr("Inn", "In"));
                let interior = i > 0 && i + 1 < curve.points().len();
                ui.add_enabled(
                    interior,
                    DragValue::new(&mut x)
                        .speed(0.001)
                        .range(0.0..=1.)
                        .fixed_decimals(3),
                );
                ui.label(tr("Ut", "Out"));
                ui.add(
                    DragValue::new(&mut y)
                        .speed(0.001)
                        .range(0.0..=1.)
                        .fixed_decimals(3),
                );
                curve.adjust(i, x, y);
                if ui.add_enabled(interior, Button::new(i::TRASH)).clicked() {
                    curve.remove(i);
                    state.knot = None;
                }
            });
        }
        hint(
            ui,
            tr(
                "Klikk for å legge til et punkt. Dra for å justere og høyreklikk for å fjerne.",
                "Click to add a point. Drag to adjust and right-click to remove.",
            ),
        );
        if sub_button(
            ui,
            i::ARROW_COUNTER_CLOCKWISE,
            tr("Nullstill valgt kurve", "Reset selected curve"),
        ) {
            **curve = Curve::default();
            state.knot = None;
        }
    }

    fn presets(&mut self, ui: &mut Ui, g: &mut Grade) {
        heading(ui, tr("Prosjektmaler", "Project presets"));
        let w = ui.available_width();
        let r = ui.allocate_space(vec2(w, 30.)).1;
        ui.put(
            inside(r, 0., 0., w - 36., 30.),
            text_field(ui, "preset_name", &mut self.color_panel.preset_name, false)
                .hint_text(tr("Navn på ny mal", "New preset name"))
                .char_limit(48),
        );
        if tool(
            ui,
            inside(r, w - 30., 0., 30., 30.),
            i::FLOPPY_DISK,
            tr(
                "Lagre farger fra valgt klipp",
                "Save grade from selected clip",
            ),
            false,
            !self.color_panel.preset_name.trim().is_empty(),
        ) {
            match self.p.save_preset(&self.color_panel.preset_name, *g) {
                Ok(()) => {
                    self.color_panel.preset_name.clear();
                    self.change(false);
                }
                Err(e) => self.error(e),
            }
        }
        let mut remove = None;
        for (name, grade) in &self.p.presets {
            let row = ui.allocate_space(vec2(w, 28.)).1;
            let rect = inside(row, 0., 0., w - 34., 28.);
            let response = hit(ui, ("preset", name), rect);
            let active = grade == g;
            ui.painter().rect_filled(
                rect,
                5,
                if active {
                    ACTIVE
                } else if response.hovered() {
                    HOVER
                } else {
                    RAISED
                },
            );
            fit_text(
                ui,
                rect.shrink2(vec2(9., 0.)),
                name,
                bold(13.),
                if active { ACCENT } else { MAIN },
            );
            if response.clicked() {
                *g = *grade;
            }
            if ui
                .push_id(name, |ui| {
                    tool(
                        ui,
                        inside(row, w - 28., 0., 28., 28.),
                        i::TRASH,
                        tr("Fjern mal", "Remove preset"),
                        false,
                        true,
                    )
                })
                .inner
            {
                remove = Some(name.clone());
            }
        }
        if let Some(name) = remove {
            self.p.presets.remove(&name);
            self.change(false);
        }
        hint(
            ui,
            tr(
                "Lagrer hjul, kurver, skyveknapper og kamera-LUT sammen i prosjektet.",
                "Save wheels, curves, sliders and the camera LUT together in this project.",
            ),
        );
        ui.separator();
        heading(ui, tr("Fargepalett", "Color palette"));
        let state = &mut self.color_panel;
        for (k, label) in [
            tr("Skygger", "Shadows"),
            tr("Mellomtoner", "Midtones"),
            tr("Høylys", "Highlights"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = ui.allocate_space(vec2(w, 28.)).1;
            text(
                ui,
                row.left_center(),
                Align2::LEFT_CENTER,
                label,
                body(13.),
                SOFT,
            );
            let hex = state.colors[k].trim().trim_start_matches('#');
            let parsed = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6);
            let swatch = parsed.map_or(ALERT, |v| rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
            ui.painter()
                .rect_filled(inside(row, w - 116., 3., 22., 22.), 5, swatch);
            ui.put(
                inside(row, w - 86., 1., 86., 26.),
                text_field(ui, ("swatch", k), &mut state.colors[k], false)
                    .char_limit(7)
                    .font(mono(13.)),
            );
        }
        slider(
            ui,
            tr("Styrke", "Strength"),
            &mut state.amount,
            0.0..=1.,
            0.,
        );
        if sub_button(
            ui,
            i::PALETTE,
            tr("Bruk palett på hjulene", "Apply palette to wheels"),
        ) {
            let palette = Palette {
                shadows: Some(state.colors[0].clone()),
                midtones: Some(state.colors[1].clone()),
                highlights: Some(state.colors[2].clone()),
                strength: Some(state.amount),
            };
            match palette.apply(&mut g.wheels) {
                Ok(()) => state.page = Page::Wheels,
                Err(e) => self.error(e),
            }
        }
    }
}
