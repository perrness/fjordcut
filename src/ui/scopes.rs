use super::{Editor, style::*, workers::Measurement};
use crate::{
    language::tr,
    model::Ms,
    scopes::{Metrics, View},
};
use eframe::egui::*;
use egui_phosphor::regular as i;
use std::time::{Duration, Instant};

#[cfg(not(windows))]
unsafe extern "C" {
    fn fc_scopes_enable(enabled: bool);
}

pub(super) struct Panel {
    pub active: bool,
    last_request: Instant,
    view: View,
    sample: Option<Sample>,
}

struct Sample {
    at: Ms,
    values: Metrics,
    plot: TextureHandle,
    vector: TextureHandle,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            active: false,
            last_request: Instant::now(),
            view: View::Waveform,
            sample: None,
        }
    }
}

impl Panel {
    pub fn received(&mut self, ctx: &Context, m: Measurement) {
        if !self.active || m.mode != self.view {
            return;
        }
        let update = |name: &str, old: Option<&TextureHandle>, image: ColorImage| {
            if let Some(mut texture) = old.cloned() {
                texture.set(image, TextureOptions::LINEAR);
                texture
            } else {
                ctx.load_texture(name, image, TextureOptions::LINEAR)
            }
        };
        let prev = self.sample.as_ref();
        self.sample = Some(Sample {
            at: m.at,
            values: m.metrics,
            plot: update("waveform", prev.map(|s| &s.plot), m.chart),
            vector: update("vector", prev.map(|s| &s.vector), m.vector),
        });
    }

    #[cfg(all(feature = "ui-test", not(windows)))]
    pub fn chroma(&self) -> Option<(Ms, f32)> {
        self.sample
            .as_ref()
            .map(|s| (s.at, s.values.mean_chroma_pct))
    }

    #[cfg(all(feature = "ui-test", not(windows)))]
    pub fn ready(&self) -> bool {
        self.sample.is_some()
    }
}

impl Editor {
    pub(super) fn set_scopes(&mut self, enabled: bool) {
        self.scopes.active = enabled;
        #[cfg(windows)]
        {
            self.player.scopes = enabled;
        }
        self.scopes.sample = None;
        #[cfg(not(windows))]
        unsafe {
            fc_scopes_enable(enabled)
        };
        if enabled {
            self.refresh();
        }
    }

    pub(super) fn scope_panel(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0, PANEL);
        let top = inside(r, 13., 6., r.width() - 26., 34.);
        text(
            ui,
            top.left_center(),
            Align2::LEFT_CENTER,
            tr("Fargemåling", "Video scopes"),
            bold(16.),
            MAIN,
        );
        if tool(
            ui,
            inside(top, top.width() - 30., 2., 30., 30.),
            i::X,
            tr("Tilbake til biblioteket", "Back to library"),
            false,
            true,
        ) {
            self.set_scopes(false);
            return;
        }
        let mut mode = self.scopes.view;
        let tabs = inside(r, 12., 46., r.width() - 24., 28.);
        let width = tabs.width() / 3.;
        for (index, (v, name)) in [
            (View::Waveform, tr("Bølge", "Waveform")),
            (View::Parade, "RGB"),
            (View::Histogram, "Histogram"),
        ]
        .into_iter()
        .enumerate()
        {
            let button = inside(tabs, index as f32 * width, 0., width - 2., 28.);
            let res = hit(ui, ("scope", index), button);
            if res.clicked() {
                mode = v;
            }
            let active = self.scopes.view == v;
            if active || res.hovered() {
                ui.painter()
                    .rect_filled(button, 6, if active { ACTIVE } else { RAISED });
            }
            text(
                ui,
                button.center(),
                Align2::CENTER_CENTER,
                name,
                bold(12.),
                if active { ACCENT } else { SOFT },
            );
        }
        if mode != self.scopes.view {
            self.scopes.view = mode;
            self.scopes.sample = None;
            self.refresh();
        }
        if self.scopes.last_request.elapsed() >= Duration::from_millis(100) {
            self.scopes.last_request = Instant::now();
            let _ = self.workers.scopes.try_send(mode);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(100));
        let area = inside(r, 12., 85., r.width() - 24., r.height() - 91.);
        let Some(s) = self.scopes.sample.as_ref().filter(|_| self.shown) else {
            text(
                ui,
                area.center(),
                Align2::CENTER_CENTER,
                tr("Venter på bilde", "Waiting for video"),
                body(13.),
                SUB,
            );
            return;
        };
        let mut sub = child(ui, "monitor", area);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut sub, |ui| {
                let w = area.width() - 3.;
                let header = ui.allocate_space(vec2(w, 20.)).1;
                text(
                    ui,
                    header.left_center(),
                    Align2::LEFT_CENTER,
                    match mode {
                        View::Waveform => tr("Lysnivå", "Luma"),
                        View::Parade => "RGB Parade",
                        _ => "RGB",
                    },
                    bold(13.),
                    MAIN,
                );
                text(
                    ui,
                    header.right_center(),
                    Align2::RIGHT_CENTER,
                    precise(s.at),
                    mono(11.),
                    SUB,
                );
                let plot = ui.allocate_space(vec2(w, (w * 0.5).clamp(112., 195.))).1;
                let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
                let canvas = if mode == View::Histogram {
                    plot
                } else {
                    for (fraction, label) in [(0., "100"), (0.5, "50"), (1., "0")] {
                        text(
                            ui,
                            pos2(
                                plot.left() + 21.,
                                plot.top() + 7. + (plot.height() - 14.) * fraction,
                            ),
                            Align2::RIGHT_CENTER,
                            label,
                            mono(10.),
                            SUB,
                        );
                    }
                    inside(plot, 26., 0., w - 26., plot.height())
                };
                ui.painter().image(s.plot.id(), canvas, uv, Color32::WHITE);
                ui.add_space(7.);
                let h = (w * 0.5).clamp(115., 205.);
                let grid = ui.allocate_space(vec2(w, h)).1;
                let vector = inside(grid, 0., 0., h, h);
                ui.painter()
                    .image(s.vector.id(), vector, uv, Color32::WHITE);
                let values = &s.values;
                let x = vector.right() + 12.;
                let y = grid.top() + 8.;
                for (i, (name, value)) in [
                    (tr("Snittlys", "Mean luma"), values.mean_luma_pct),
                    (tr("Nær sort", "Near black"), values.near_black_pct),
                    (tr("Nær hvitt", "Near white"), values.near_white_pct),
                ]
                .into_iter()
                .enumerate()
                {
                    let pos = pos2(x, y + i as f32 * (h / 3.));
                    text(ui, pos, Align2::LEFT_CENTER, name, body(12.), SUB);
                    text(
                        ui,
                        pos + vec2(0., 18.),
                        Align2::LEFT_CENTER,
                        format!("{value:.1} %"),
                        mono(14.),
                        MAIN,
                    );
                }
                let bar = ui.allocate_space(vec2(w, 18.)).1;
                text(
                    ui,
                    bar.left_center(),
                    Align2::LEFT_CENTER,
                    tr("Vektorskop", "Vectorscope"),
                    body(12.),
                    SOFT,
                );
                text(
                    ui,
                    bar.right_center(),
                    Align2::RIGHT_CENTER,
                    "Rec.709  ·  SDR",
                    body(12.),
                    SUB,
                );
                ui.add_space(4.);
                let fields = ui.allocate_space(vec2(w, 27.)).1;
                let palette = &values.palette;
                for (idx, color) in [&palette.shadows, &palette.midtones, &palette.highlights]
                    .into_iter()
                    .enumerate()
                {
                    let cell = inside(fields, idx as f32 * w / 3., 0., w / 3. - 3., 26.);
                    let col = color
                        .as_ref()
                        .and_then(|v| Color32::from_hex(v).ok())
                        .unwrap_or(BG);
                    ui.painter().rect_filled(cell, 5, col);
                    if let Some(code) = color {
                        let res = hit(ui, ("copy_swatch", idx), cell);
                        if res.clicked() {
                            ui.ctx().copy_text(code.to_owned());
                        }
                        res.on_hover_text(format!("{}  {code}", tr("Kopier", "Copy")));
                    }
                }
            });
    }
}
