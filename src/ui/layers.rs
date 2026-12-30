//! The label column controls whole layers. Individual items keep the normal
//! timeline gestures, even when overlapping items need several lines.
use super::{Dialog, Editor, chrome::btn, style::*, timeline::Drag};
use crate::{
    language::{tr, translated},
    model::{Id, Layer},
};
use anyhow::Result;
use eframe::egui::*;
use egui_phosphor::regular as i;

pub(super) enum LayerAction {
    Add,
    Move(Id, usize),
    Select(Id),
    Rename(Id),
    Delete(Id),
    Lock(Id, bool),
    Hide(Id, bool),
}

fn name(layer: &Layer, stack: &[Layer]) -> String {
    if !layer.name.is_empty() {
        return layer.name.clone();
    }
    // Use creation order within the same kind, so dragging a layer keeps
    // its label and a title doesn't consume a number in the graphics stack.
    let number = 1 + stack
        .iter()
        .filter(|l| l.text == layer.text && l.id < layer.id)
        .count();
    if layer.text {
        if number == 1 {
            tr("Tekst", "Text").into()
        } else {
            translated!("Tekst {number}", "Text {number}")
        }
    } else {
        translated!("Lag {number}", "Layer {number}")
    }
}

fn menu(ui: &mut Ui, layer: &Layer, index: usize, count: usize) -> Option<LayerAction> {
    let id = layer.id;
    ui.set_min_width(177.);
    let mut action = None;
    if ui
        .button(if layer.locked {
            tr("Lås opp lag", "Unlock layer")
        } else {
            tr("Lås lag", "Lock layer")
        })
        .clicked()
    {
        action = Some(LayerAction::Lock(id, !layer.locked));
    }
    ui.add_enabled_ui(!layer.locked, |ui| {
        if ui.button(tr("Gi nytt navn…", "Rename…")).clicked() {
            action = Some(LayerAction::Rename(id));
        }
        if ui
            .add_enabled(index + 1 < count, Button::new(tr("Flytt opp", "Move up")))
            .clicked()
        {
            action = Some(LayerAction::Move(id, index + 1));
        }
        if ui
            .add_enabled(index > 0, Button::new(tr("Flytt ned", "Move down")))
            .clicked()
        {
            action = Some(LayerAction::Move(id, index - 1));
        }
        ui.separator();
        let delete = ui.button(RichText::new(tr("Slett lag…", "Delete layer…")).color(ALERT));
        #[cfg(feature = "ui-test")]
        ui.ctx()
            .data_mut(|d| d.insert_temp(eframe::egui::Id::new("delete-layer"), delete.rect));
        if delete.clicked() {
            action = Some(LayerAction::Delete(id));
        }
    });
    if action.is_some() {
        ui.close();
    }
    action
}

impl Editor {
    pub(super) fn layer_label(
        &mut self,
        ui: &Ui,
        r: Rect,
        index: usize,
        selected: bool,
    ) -> Option<LayerAction> {
        let layer = &self.p.layers[index];
        let id = layer.id;
        let key = ui.id().with(("layer", id));
        let title = name(layer, &self.p.layers);
        let grip = inside(r, 0., 0., r.width() - 80., r.height());
        let handle = ui.interact(
            grip,
            key.with("grip"),
            if layer.locked {
                Sense::click()
            } else {
                Sense::click_and_drag()
            },
        );
        let mut action = None;
        if !layer.locked {
            self.rail
                .remember_drag(&handle, Drag::Layer(id), self.revision, None);
        }
        let dragging = Drag::current(ui.ctx(), self.revision) == Some(Drag::Layer(id));
        if selected || dragging || handle.hovered() {
            ui.painter()
                .rect_filled(r, 0, if selected || dragging { ACTIVE } else { RAISED });
        }
        let color = if layer.text {
            rgb(255, 149, 184)
        } else {
            rgb(255, 194, 98)
        };
        let y = r.center().y;
        let muted = layer.locked || layer.hidden;
        icon(
            ui,
            pos2(r.left() + 13., y),
            i::DOTS_SIX_VERTICAL,
            16.,
            if muted { MUTED } else { color },
        );
        fit_text(
            ui,
            inside(grip, 26., 0., grip.width() - 27., grip.height()),
            &title,
            body(13.),
            if muted {
                SUB
            } else if selected {
                MAIN
            } else {
                SOFT
            },
        );
        if clicked_twice(&handle) && !layer.locked {
            action = Some(LayerAction::Rename(id));
        } else if handle.clicked() {
            action = Some(LayerAction::Select(id));
        }
        let tooltip = if layer.locked {
            tr("Laget er låst", "Layer locked")
        } else {
            tr(
                "Dra for å flytte laget. Dobbeltklikk for å gi det nytt navn.",
                "Drag to move this layer. Double-click to rename it.",
            )
        };
        let handle = handle
            .on_hover_text(format!("{title}\n{tooltip}"))
            .on_hover_cursor(if layer.locked {
                CursorIcon::PointingHand
            } else {
                CursorIcon::Grab
            });
        if let Some(a) = Popup::context_menu(&handle)
            .show(|ui| menu(ui, layer, index, self.p.layers.len()))
            .and_then(|r| r.inner)
        {
            action = Some(a);
        }

        let button = |column: usize, symbol: &str, hint: &str, enabled: bool, on: bool| {
            let rect = at(r.right() - 28. - column as f32 * 26., y - 11., 24., 22.);
            let response = ui.interact(
                rect,
                key.with(column),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let hot = enabled && response.hovered();
            if hot || on {
                ui.painter()
                    .rect_filled(rect, 4, if hot { HOVER } else { ACTIVE });
            }
            icon(
                ui,
                rect.center(),
                symbol,
                16.,
                if on {
                    ACCENT
                } else if hot {
                    MAIN
                } else if enabled {
                    SOFT
                } else {
                    MUTED
                },
            );
            response.on_hover_text(hint).on_hover_cursor(if enabled {
                CursorIcon::PointingHand
            } else {
                CursorIcon::Default
            })
        };
        let eye = if layer.locked {
            tr("Lås opp laget først", "Unlock the layer first")
        } else if layer.hidden {
            tr(
                "Vis bildet og spill av lyden",
                "Show picture and play sound",
            )
        } else {
            tr(
                "Skjul bilde og lyd i forhåndsvisning og eksport",
                "Hide picture and sound in preview and export",
            )
        };
        if button(
            2,
            if layer.hidden { i::EYE_SLASH } else { i::EYE },
            eye,
            !layer.locked,
            layer.hidden,
        )
        .clicked()
        {
            action = Some(LayerAction::Hide(id, !layer.hidden));
        }
        let lock = if layer.locked {
            tr("Lås opp lag", "Unlock layer")
        } else {
            tr("Lås lag", "Lock layer")
        };
        if button(
            1,
            if layer.locked {
                i::LOCK_SIMPLE
            } else {
                i::LOCK_SIMPLE_OPEN
            },
            lock,
            true,
            layer.locked,
        )
        .clicked()
        {
            action = Some(LayerAction::Lock(id, !layer.locked));
        }
        let more = button(0, i::DOTS_THREE, tr("Lagmeny", "Layer menu"), true, false);
        if let Some(a) = Popup::menu(&more)
            .show(|ui| menu(ui, layer, index, self.p.layers.len()))
            .and_then(|r| r.inner)
        {
            action = Some(a);
        }
        action
    }

    pub(super) fn layer_drop(
        &self,
        ui: &Ui,
        rows: Rect,
        targets: &[(usize, Rect)],
        pos: Option<Pos2>,
    ) -> Option<LayerAction> {
        let Drag::Layer(id) = Drag::current(ui.ctx(), self.revision)? else {
            return None;
        };
        let pt = pos?;
        if !rows.contains(pt) {
            return None;
        }
        let from = self.p.layers.iter().position(|l| l.id == id)?;
        drag_label(ui, pt, name(&self.p.layers[from], &self.p.layers));
        let &(to, rect) = targets.iter().find(|(_, r)| r.contains(pt))?;
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if from == to {
            return None;
        }
        let y = if to > from { rect.top() } else { rect.bottom() };
        let paint = ui.painter().with_clip_rect(rows);
        paint.hline(
            rect.x_range(),
            y.clamp(rows.top() + 1., rows.bottom() - 1.),
            Stroke::new(2., ACCENT),
        );
        paint.circle_filled(pos2(rect.left() + 6., y), 4., ACCENT);
        if ui.input(|i| i.pointer.primary_released()) {
            DragAndDrop::clear_payload(ui.ctx());
            return Some(LayerAction::Move(id, to));
        }
        None
    }

    // A gap selects the row without selecting an item underneath it.
    pub(super) fn focus_layer(&mut self, id: Id) {
        self.choose(vec![], false);
        self.rail.layer_focus = Some(id);
    }

    pub(super) fn selected_layer(&self) -> Option<Id> {
        self.selected
            .and_then(|id| self.p.overlays.iter().find(|o| o.id == id))
            .map(|o| o.layer_id)
            .or(self.rail.layer_focus)
    }

    pub(super) fn retain_layer_focus(&mut self) {
        self.rail.layer_focus = self.rail.layer_focus.filter(|&id| self.p.layer(id).is_ok());
    }

    fn remove_layer(&mut self, id: Id) -> Result<()> {
        let active = self.selected_layer() == Some(id);
        self.p.remove_layer(id)?;
        self.reconcile_items(None, super::SharedItems::SameHistory);
        if active && self.selected.is_none() {
            self.rail.lost_selection = !self.p.clips.is_empty();
        }
        Ok(())
    }

    // A locked or hidden row can take focus without becoming an insert target.
    pub(super) fn layer_for_insert(&self) -> Option<Id> {
        self.rail
            .layer_focus
            .filter(|&id| self.p.layer(id).is_ok_and(|l| !l.locked && !l.hidden))
    }

    pub(super) fn layer_action(&mut self, edit: LayerAction) -> Result<()> {
        self.pause();
        self.library_click = None;
        let preview = match edit {
            LayerAction::Add => {
                let id = self.p.add_layer();
                self.rail.reveal_layer = Some(id);
                self.focus_layer(id);
                false
            }
            LayerAction::Move(id, to) => {
                self.p.move_layer(id, to)?;
                self.rail.reveal_layer = Some(id);
                true
            }
            LayerAction::Select(id) => {
                let items = self
                    .p
                    .overlays
                    .iter()
                    .filter(|o| o.layer_id == id)
                    .map(|o| o.id)
                    .collect();
                self.choose(items, false);
                if self.selected.is_none() {
                    self.rail.layer_focus = Some(id);
                }
                return Ok(());
            }
            LayerAction::Lock(id, locked) => {
                self.p.lock_layer(id, locked)?;
                false
            }
            LayerAction::Hide(id, hidden) => {
                self.p.hide_layer(id, hidden)?;
                true
            }
            LayerAction::Rename(id) => {
                self.rail.layer_name = None;
                self.show_dialog(Dialog::RenameLayer(id));
                return Ok(());
            }
            LayerAction::Delete(id) => {
                if self.p.overlays.iter().any(|o| o.layer_id == id) {
                    self.show_dialog(Dialog::DeleteLayer(id));
                    return Ok(());
                }
                self.remove_layer(id)?;
                false
            }
        };
        self.change(preview);
        Ok(())
    }

    pub(super) fn rename_layer_modal(&mut self, ui: &mut Ui, id: Id) {
        let Ok(layer) = self.p.layer(id) else {
            self.dialog = None;
            return;
        };
        let focus = self.rail.layer_name.is_none();
        let key = ("layer_name", id);
        if focus {
            reset_text_field(ui, key);
        }
        let value = self
            .rail
            .layer_name
            .get_or_insert_with(|| layer.name.clone());
        let field = ui.add(
            text_field(ui, key, value, false)
                .hint_text(name(layer, &self.p.layers))
                .char_limit(48)
                .desired_width(f32::INFINITY),
        );
        if focus {
            field.request_focus();
        }
        ui.label(
            RichText::new(tr(
                "La feltet stå tomt for å bruke standardnavnet.",
                "Leave blank to use the default name.",
            ))
            .color(SUB),
        );
        if btn(ui, i::CHECK, tr("Lagre navn", "Save name"), Btn::Primary)
            || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        {
            match self.p.rename_layer(id, value) {
                Ok(()) => {
                    self.dialog = None;
                    self.change(false);
                }
                Err(e) => self.error(e),
            }
        }
    }

    pub(super) fn delete_layer_modal(&mut self, ui: &mut Ui, id: Id) {
        let Ok(layer) = self.p.layer(id) else {
            self.dialog = None;
            return;
        };
        let label = name(layer, &self.p.layers);
        let count = self.p.overlays.iter().filter(|o| o.layer_id == id).count();
        ui.label(translated!(
            "Vil du slette «{label}» med alt innhold ({count})?",
            "Delete “{label}” and all its contents ({count})?"
        ));
        ui.label(
            RichText::new(tr(
                "Originalfilene blir liggende i biblioteket. Du kan angre slettingen.",
                "Original media stays in the library. You can undo this deletion.",
            ))
            .color(SUB),
        );
        ui.add_space(6.);
        let rect = ui.allocate_space(vec2(ui.available_width(), 36.)).1;
        #[cfg(feature = "ui-test")]
        ui.ctx()
            .data_mut(|d| d.insert_temp(eframe::egui::Id::new("confirm-layer"), rect));
        if action(
            ui,
            rect,
            i::TRASH,
            tr("Slett lag og innhold", "Delete layer and contents"),
            Btn::Danger,
        )
        .clicked()
        {
            self.perform(|s| {
                s.remove_layer(id)?;
                s.dialog = None;
                s.change(true);
                Ok(())
            });
        }
        if btn(ui, i::X, tr("Avbryt", "Cancel"), Btn::Soft) {
            self.dialog = None;
        }
    }
}
