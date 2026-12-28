//! Named time points for a review with the editor or an MCP client.
use super::{Dialog, Editor, style::*};
use crate::{language::tr, model::Ms};
use eframe::egui::*;
use egui_phosphor::regular as i;

#[derive(Default)]
pub(super) struct Notes {
    pub(super) label: String,
    focus: bool,
}

impl Editor {
    pub(super) fn show_markers(&mut self) {
        self.notes.label = self
            .p
            .markers
            .iter()
            .find(|m| m.at_ms == self.head)
            .map(|m| m.label.clone())
            .unwrap_or_default();
        self.notes.focus = true;
        self.show_dialog(Dialog::Markers);
    }

    pub(super) fn jump_to(&mut self, at: Ms) {
        self.seek(at, true);
        self.select_at(at);
        self.rail.follow = true;
    }

    pub(super) fn adjacent(&mut self, forward: bool, marks: bool) {
        let end = self.p.duration();
        let allowed = |t: &Ms| {
            if forward {
                *t > self.head && *t <= end
            } else {
                *t < self.head
            }
        };
        let closest = |t: &Ms| t.abs_diff(self.head);
        let at = if marks {
            self.p
                .markers
                .iter()
                .map(|m| m.at_ms)
                .filter(allowed)
                .min_by_key(closest)
        } else {
            self.p
                .positions()
                .map(|(t, _)| t)
                .chain([end])
                .filter(allowed)
                .min_by_key(closest)
        };
        if let Some(time) = at {
            self.jump_to(time);
        } else if marks {
            self.notify(tr(
                "Ingen flere merker i denne retningen",
                "No more markers in this direction",
            ));
        }
    }

    pub(super) fn markers_modal(&mut self, ui: &mut Ui) {
        let end = self.p.duration();
        let current = self.p.markers.iter().any(|m| m.at_ms == self.head);
        let mut submit = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(precise(self.head))
                    .font(mono(14.))
                    .color(ACCENT),
            );
            let entry = ui.add_sized(
                [ui.available_width() - 112., 34.],
                text_field(ui, ("marker", self.head), &mut self.notes.label, false)
                    .char_limit(120)
                    .hint_text(tr("Notat, scene eller kapittel", "Note, scene or chapter"))
                    .font(body(14.))
                    .vertical_align(Align::Center)
                    .margin(Margin::symmetric(9, 5)),
            );
            if self.notes.focus {
                entry.request_focus();
                self.notes.focus = false;
            }
            submit = entry.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let r = ui.allocate_space(vec2(ui.available_width(), 34.)).1;
            submit |= action(
                ui,
                r,
                i::BOOKMARK_SIMPLE,
                if current {
                    tr("Lagre", "Save")
                } else {
                    tr("Legg til", "Add")
                },
                Btn::Primary,
            )
            .clicked();
        });
        if submit {
            match self.p.set_marker(self.head, &self.notes.label) {
                Ok(_) => {
                    self.change(false);
                    self.dialog = None;
                }
                Err(e) => self.error(e),
            }
            return;
        }
        ui.add_space(9.);
        ui.label(
            RichText::new(crate::language::hint!(
                "Merker beholder tidspunktet når du klipper. Hopp mellom dem med ⇧↑ og ⇧↓.",
                "Markers stay at their times as you edit. Jump between them with ⇧↑ and ⇧↓.",
            ))
            .color(SUB),
        );
        if self.p.markers.is_empty() {
            return;
        }
        ui.add_space(5.);
        ui.separator();
        let mut go = None;
        let mut edit = None;
        let mut remove = None;
        let mut relocate = None;
        ScrollArea::vertical()
            .max_height(310.)
            .auto_shrink([false, true])
            .show_rows(ui, 35., self.p.markers.len(), |ui, range| {
                for j in range {
                    let m = &self.p.markers[j];
                    let active = m.at_ms <= end;
                    let row = ui.allocate_space(vec2(ui.available_width(), 35.)).1;
                    let r = inside(row, 0., 0., row.width() - 77., 35.);
                    let response = ui.interact(r, ui.id().with(m.id), Sense::click());
                    if response.hovered() {
                        ui.painter().rect_filled(r, 5, HOVER);
                        if active {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                    }
                    let color = if !active {
                        ALERT
                    } else if m.at_ms == self.head {
                        ACCENT
                    } else {
                        SOFT
                    };
                    text(
                        ui,
                        r.left_center() + vec2(5., 0.),
                        Align2::LEFT_CENTER,
                        precise(m.at_ms),
                        mono(12.),
                        color,
                    );
                    let name = if m.label.is_empty() {
                        tr("Merke", "Marker")
                    } else {
                        &m.label
                    };
                    fit_text(
                        ui,
                        inside(r, 110., 0., r.width() - 114., r.height()),
                        name,
                        body(14.),
                        MAIN,
                    );
                    if response.clicked() && active {
                        go = Some(m.at_ms);
                    }
                    response.on_hover_text(if active {
                        name
                    } else {
                        tr("Etter filmens slutt", "Beyond the end of the film")
                    });
                    let button = at(row.right() - 73., row.top() + 2., 31., 31.);
                    if active {
                        if tool(
                            ui,
                            button,
                            i::PENCIL_SIMPLE,
                            tr("Rediger notat", "Edit note"),
                            false,
                            true,
                        ) {
                            edit = Some(m.at_ms);
                        }
                    } else if tool(
                        ui,
                        button,
                        i::ARROW_BEND_LEFT_DOWN,
                        tr("Flytt til spillehodet", "Move to playhead"),
                        false,
                        !current,
                    ) {
                        relocate = Some(m.id);
                    }
                    if tool(
                        ui,
                        button.translate(vec2(37., 0.)),
                        i::TRASH,
                        tr("Fjern merke", "Remove marker"),
                        false,
                        true,
                    ) {
                        remove = Some(m.id);
                    }
                }
            });
        ui.separator();
        let r = ui.allocate_space(vec2(246., 32.)).1;
        if action(
            ui,
            r,
            i::COPY,
            tr("Kopier tider og notater", "Copy times and notes"),
            Btn::Quiet,
        )
        .clicked()
        {
            let notes = self
                .p
                .markers
                .iter()
                .filter(|m| m.at_ms < end)
                .map(|m| format!("{} {}", clock(m.at_ms), m.label))
                .collect::<Vec<_>>()
                .join("\n");
            if !notes.is_empty() {
                self.ctx.copy_text(notes);
                self.notify(tr("Tider og notater kopiert", "Times and notes copied"));
            }
        }
        if let Some(at) = go {
            self.jump_to(at);
            self.dialog = None;
        }
        if let Some(at) = edit {
            self.jump_to(at);
            self.show_markers();
        }
        if let Some(id) = remove {
            self.perform(|s| {
                s.p.remove(id)?;
                s.change(false);
                if current && !s.p.markers.iter().any(|m| m.at_ms == s.head) {
                    s.notes.label.clear();
                }
                Ok(())
            });
        }
        if let Some(id) = relocate {
            self.perform(|s| {
                s.p.move_marker(id, s.head)?;
                s.change(false);
                s.show_markers();
                Ok(())
            });
        }
    }
}
