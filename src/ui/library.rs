use super::{Editor, Tab, platform, style::*, timeline::Drag};
use crate::language::tr;
use crate::{
    clipboard::Bundle,
    library::{Category, Entry, Sort},
    model::{Id, Kind, Ms},
};
use anyhow::{Result, ensure};
use eframe::egui::*;
use egui_phosphor::regular as i;

// The first click can select an existing use and move the playhead.
// Keep the original insertion point without changing that selection.
pub(super) struct LibraryInsert {
    id: Id,
    at: Ms,
    preferred_layer: Option<Id>,
}

pub(super) fn waveform(ui: &Ui, r: Rect, bins: &[f32], start: f32, end: f32, color: Color32) {
    if bins.is_empty() || r.width() < 2. {
        return;
    }
    let visible = ui.clip_rect().intersect(r);
    let x0 = ((visible.left() - r.left()) / 3.).ceil() as i32;
    let x1 = ((visible.right() - r.left()) / 3.).floor() as i32;
    for j in x0..=x1 {
        let x = j as f32 * 3.;
        let t = eframe::egui::lerp(start..=end, x / r.width());
        let idx = ((t * bins.len() as f32) as usize).min(bins.len() - 1);
        let h = (bins[idx].sqrt() * r.height()).clamp(1., r.height());
        ui.painter()
            .rect_filled(at(r.left() + x, r.center().y - h / 2., 1.8, h), 1, color);
    }
}

const GAP: f32 = 5.;

fn columns(width: f32, grid: bool) -> usize {
    if grid {
        ((width + GAP) / 132.).floor().max(2.) as usize
    } else {
        1
    }
}

impl Editor {
    pub(super) fn library(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0, PANEL);
        let header = inside(r, 0., 0., r.width(), 50.);
        text(
            ui,
            header.left_center() + vec2(16., 0.),
            Align2::LEFT_CENTER,
            tr("Bibliotek", "Library"),
            bold(16.),
            MAIN,
        );
        for (grid, x, sym, hint) in [
            (true, 163., i::SQUARES_FOUR, tr("Rutenett", "Grid view")),
            (false, 135., i::LIST, tr("Liste", "List view")),
        ] {
            if tool(
                ui,
                inside(header, r.width() - x, 11., 27., 28.),
                sym,
                hint,
                self.prefs.grid == grid,
                true,
            ) {
                self.prefs.grid = grid;
                self.perform(|s| s.prefs.save());
            }
        }
        if action(
            ui,
            inside(header, r.width() - 101., 10., 89., 30.),
            i::PLUS,
            tr("Importer", "Import"),
            if self.importing {
                Btn::Disabled
            } else {
                Btn::Soft
            },
        )
        .on_hover_text(crate::language::hint!(
            "Importer medier  ⌘I",
            "Import media  ⌘I"
        ))
        .clicked()
        {
            self.perform(|s| s.import_panel(false));
        }
        let search = inside(r, 14., 53., r.width() - 28., 30.);
        ui.painter().rect_filled(search, 7, BG);
        icon(
            ui,
            search.left_center() + vec2(16., 0.),
            i::MAGNIFYING_GLASS,
            16.,
            SUB,
        );
        let search_input = ui.put(
            inside(search, 30., 3., search.width() - 56., 24.),
            text_field(ui, "library_query", &mut self.query, false)
                .frame(false)
                .margin(Margin::symmetric(0, 3))
                .text_color(MAIN)
                .hint_text(tr("Søk i medier og tekst", "Search media and text"))
                .font(body(13.)),
        );
        if std::mem::take(&mut self.search_requested) {
            search_input.request_focus();
        }
        if !self.query.is_empty()
            && tool(
                ui,
                inside(search, search.width() - 26., 3., 23., 24.),
                i::X,
                tr("Tøm søk", "Clear search"),
                false,
                true,
            )
        {
            self.query.clear();
        }
        let w = (r.width() - 63.) / 2.;
        let row = inside(r, 14., 91., r.width() - 28., 27.);
        let mut a = child(ui, "categories", inside(row, 0., 0., w, 27.));
        let (sym, _) = category_style(self.category);
        ComboBox::from_id_salt("filter")
            .width(w)
            .selected_text(format!("{sym}  {}", self.category.label()))
            .show_ui(&mut a, |ui| {
                for cat in Category::ALL {
                    let (sym, _) = category_style(cat);
                    ui.selectable_value(
                        &mut self.category,
                        cat,
                        format!("{sym}   {}", cat.label()),
                    );
                }
            })
            .response
            .on_hover_text(tr("Filtrer etter type", "Filter by type"));
        let mut b = child(ui, "sort", inside(row, w + 5., 0., w, 27.));
        ComboBox::from_id_salt("sort_by")
            .width(w)
            .selected_text(if self.sort == Sort::Timeline {
                tr("Tidslinje", "Timeline")
            } else {
                self.sort.label()
            })
            .show_ui(&mut b, |ui| {
                for sort in [Sort::Added, Sort::Name, Sort::Duration, Sort::Timeline] {
                    ui.selectable_value(&mut self.sort, sort, sort.label());
                }
            })
            .response
            .on_hover_text(tr("Sorter biblioteket", "Sort library"));
        if tool(
            ui,
            inside(row, row.width() - 27., 0., 27., 27.),
            if self.reverse {
                i::SORT_DESCENDING
            } else {
                i::SORT_ASCENDING
            },
            tr("Snu sortering", "Reverse sort order"),
            false,
            true,
        ) {
            self.reverse = !self.reverse;
        }
        let items = self
            .p
            .library(self.category, self.sort, self.reverse, &self.query);
        let list = inside(r, 6., 128., r.width() - 12., r.height() - 162.);
        let footer = inside(r, 0., r.height() - 34., r.width(), 34.);
        if items.is_empty() {
            let y = list.center().y;
            let x = list.center().x;
            if self.importing {
                ui.put(at(x - 13., y - 24., 26., 26.), Spinner::new().color(ACCENT));
            } else {
                icon(
                    ui,
                    pos2(x, y - 23.),
                    if self.query.is_empty() {
                        i::FOLDER_SIMPLE
                    } else {
                        i::MAGNIFYING_GLASS
                    },
                    32.,
                    MUTED,
                );
            }
            let msg = if self.importing {
                tr("Leser filer …", "Reading media …")
            } else if !self.query.is_empty() {
                tr("Ingen treff", "No results")
            } else if self.category == Category::Text {
                crate::language::hint!("Legg til tekst med ⌘T", "Add text with ⌘T")
            } else {
                tr("Ingen filer her ennå", "No files here yet")
            };
            text(
                ui,
                pos2(x, y + 13.),
                Align2::CENTER_CENTER,
                msg,
                body(14.),
                SUB,
            );
        }
        let mut sub = child(ui, "media_rows", list);
        let grid = self.prefs.grid;
        let width = list.width() - 4.;
        let count = columns(width, grid);
        let cell = (width + GAP) / count as f32 - GAP;
        let height = if grid {
            (cell - 10.) * 9. / 16. + 35.
        } else {
            58.
        };
        sub.spacing_mut().item_spacing.y = GAP;
        ScrollArea::vertical()
            .id_salt(("media_list", grid, self.category))
            .auto_shrink([false, false])
            .show_rows(&mut sub, height, items.len().div_ceil(count), |ui, rows| {
                for index in rows {
                    let line = ui.allocate_space(vec2(width, height)).1;
                    for (j, item) in items.iter().skip(index * count).take(count).enumerate() {
                        let row = inside(line, j as f32 * (cell + GAP), 0., cell, height);
                        self.media_card(ui, row, item, grid);
                    }
                }
            });
        rule(ui, footer.left_top(), footer.right_top());
        if let Some((name, index, total)) = &self.import_file {
            ui.put(
                inside(footer, 12., 9., 16., 16.),
                Spinner::new().size(16.).color(ACCENT),
            );
            fit_text(
                ui,
                inside(footer, 37., 0., footer.width() - 47., 34.),
                &format!("{index}/{total}   {name}"),
                body(12.),
                SOFT,
            );
        } else {
            let audition =
                !self.p.clips.is_empty() && self.p.media.iter().any(|m| m.kind == Kind::Audio);
            if action(
                ui,
                inside(footer, 5., 3., 116., 28.),
                i::MUSIC_NOTES,
                tr("Finn musikk", "Find music"),
                Btn::Quiet,
            )
            .on_hover_text(tr(
                "Søk og lytt på Free To Use",
                "Browse and listen on Free To Use",
            ))
            .clicked()
            {
                self.perform(Self::open_catalog);
            }
            if !audition {
                text(
                    ui,
                    footer.right_center() - vec2(14., 0.),
                    Align2::RIGHT_CENTER,
                    crate::language::translated!("{} elementer", "{} items", items.len()),
                    body(12.),
                    SUB,
                );
            }
            if audition
                && action(
                    ui,
                    inside(footer, footer.width() - 129., 3., 124., 28.),
                    i::HEADPHONES,
                    tr("Prøv musikk", "Audition music"),
                    Btn::Quiet,
                )
                .on_hover_text(tr(
                    "Sammenlign musikk til filmen  U",
                    "Compare music with your cut  U",
                ))
                .clicked()
            {
                self.perform(|s| s.open_music(None));
            }
        }
        if let Some(Drag::Entry(id)) = Drag::current(ui.ctx(), self.revision)
            && let Some(pt) = ui.ctx().pointer_hover_pos()
        {
            let name = items
                .iter()
                .find(|e| e.id == id)
                .map(|e| e.name.clone())
                .unwrap_or_default();
            drag_label(ui, pt, name);
        }
    }

    fn media_card(&mut self, ui: &mut Ui, row: Rect, item: &Entry, grid: bool) {
        let id = item.id;
        let (sym, col) = category_style(item.category);
        let selected = self.focused == Some(id)
            || (self.selected == Some(id) && item.category == Category::Text);
        #[cfg(feature = "ui-test")]
        if self.catalog_test.is_some() && item.category == Category::Music {
            ui.ctx()
                .data_mut(|d| d.insert_temp(eframe::egui::Id::new("music_card"), row.center()));
        }
        let res = ui
            .interact(row, ui.id().with(("entry", id)), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Grab);
        if selected || res.hovered() {
            ui.painter()
                .rect_filled(row, 7, if selected { ACTIVE } else { RAISED });
        }
        let thumb = if grid {
            inside(row, 5., 5., row.width() - 10., row.height() - 35.)
        } else {
            inside(row, 7., 8., 70., 42.)
        };
        ui.painter().rect_filled(thumb, 5, col.gamma_multiply(0.14));
        self.need_media(id);
        let m = self.p.media(id).ok();
        let skim = if let Some(m) = m
            && m.kind == Kind::Video
            && res.hovered()
            && let Some(point) = res.hover_pos()
            && thumb.contains(point)
        {
            let ratio = ((point.x - thumb.left()) / thumb.width()).clamp(0., 1.);
            let at =
                (((ratio * m.duration_ms as f32) as Ms / 80) * 80).min((m.duration_ms - 1).max(0));
            if self.skim_request != Some((id, at)) {
                self.workers.skim(m, at);
                self.skim_request = Some((id, at));
            }
            Some((point.x, at))
        } else {
            None
        };
        let texture = m.and_then(|m| {
            if skim.is_some()
                && let Some((path, tex)) = &self.skim_frame
                && *path == m.path
            {
                return Some(tex);
            }
            self.thumbs.get(&(m.path.clone(), 0))
        });
        if let Some(tex) = texture {
            cover(ui, tex, thumb, 5);
        } else if let Some(bins) = m.and_then(|m| self.waves.get(&m.path)) {
            waveform(ui, thumb.shrink(5.), bins, 0., 1., col);
        } else if grid && item.category == Category::Text {
            let txt = &item.name.replace('\n', " ");
            fit_text(ui, thumb.shrink(10.), txt, display(18.), MAIN);
        } else {
            icon(ui, thumb.center(), sym, 23., col);
        }
        if let Some((x, _)) = skim {
            ui.painter()
                .vline(x, thumb.y_range(), Stroke::new(1.5, ACCENT));
        }
        if grid && selected {
            ui.painter()
                .rect_stroke(thumb, 5, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
        }
        if item.first_use_ms.is_some() {
            let pos = thumb.left_bottom() + vec2(10., -10.);
            ui.painter().circle_filled(pos, 6., ON_ACCENT);
            icon(ui, pos, i::CHECK, 10., ACCENT);
        }
        let meta = match m {
            Some(m) if m.kind == Kind::Video => format!(
                "{}  ·  {}",
                if m.width.max(m.height) >= 3800 {
                    "4K".into()
                } else {
                    format!("{}p", m.width.min(m.height))
                },
                short_duration(m.duration_ms)
            ),
            Some(m) if m.kind == Kind::Gif => format!("GIF  ·  {} ms", m.duration_ms),
            _ if item.duration_ms > 0 => {
                format!(
                    "{}  ·  {}",
                    item.category.label(),
                    short_duration(item.duration_ms)
                )
            }
            _ => item.category.label().to_string(),
        };
        let add = if grid {
            let label = if let Some((_, at)) = skim {
                precise(at)
            } else if item.duration_ms > 0 {
                short_duration(item.duration_ms)
            } else {
                item.category.label().to_owned()
            };
            let glyphs = ui.painter().layout_no_wrap(label, bold(11.), MAIN);
            let badge = at(
                thumb.right() - glyphs.size().x - 12.,
                thumb.bottom() - 21.,
                glyphs.size().x + 8.,
                17.,
            );
            ui.painter()
                .rect_filled(badge, 4, Color32::from_black_alpha(200));
            ui.painter()
                .galley(badge.center() - glyphs.size() / 2., glyphs, MAIN);
            let y = row.bottom() - 15.;
            icon(ui, pos2(row.left() + 13., y), sym, 14., col);
            fit_text(
                ui,
                at(row.left() + 24., y - 10., row.width() - 30., 20.),
                &item.name.replace('\n', " "),
                body(12.),
                if selected { ACCENT } else { MAIN },
            );
            let a = at(thumb.right() - 26., thumb.top() + 3., 23., 23.);
            ui.painter().rect_filled(
                a,
                6,
                Color32::from_black_alpha(if res.hovered() { 220 } else { 145 }),
            );
            a
        } else {
            fit_text(
                ui,
                inside(row, 87., 7., row.width() - 121., 22.),
                &item.name.replace('\n', " "),
                bold(13.),
                MAIN,
            );
            icon(ui, row.min + vec2(94., 39.), sym, 14., col);
            fit_text(
                ui,
                inside(row, 106., 30., row.width() - 126., 19.),
                &meta,
                body(12.),
                SUB,
            );
            inside(row, row.width() - 31., 15., 27., 28.)
        };
        let res = if skim.is_some() {
            res
        } else {
            res.on_hover_ui(|ui| {
                ui.strong(&item.name);
                ui.label(meta);
            })
        };
        self.rail
            .remember_drag(&res, Drag::Entry(id), self.revision, Some(add));
        let add_btn = hit(ui, ("add", id), add);
        #[cfg(feature = "ui-test")]
        if item.category == Category::Text && self.layer_test.is_some() {
            ui.ctx()
                .data_mut(|d| d.insert_temp(eframe::egui::Id::new(("copy-title", id)), add));
        }
        if add_btn.hovered() {
            ui.painter().rect_filled(add, 6, HOVER);
        }
        icon(
            ui,
            add.center(),
            if item.category == Category::Text {
                i::COPY_SIMPLE
            } else {
                i::PLUS
            },
            17.,
            if add_btn.hovered() {
                ACCENT
            } else if grid {
                MAIN
            } else {
                SUB
            },
        );
        let title = match item.category {
            Category::Video => tr("Legg bakerst i filmen", "Append to movie"),
            Category::Text => tr("Kopier tittel til spillehodet", "Copy title to playhead"),
            Category::Lut => tr("Bruk på valgt videoklipp", "Apply to selected video"),
            _ => tr("Legg ved spillehodet", "Insert at playhead"),
        };
        let add = add_btn.on_hover_text(title).clicked();
        let double_click = clicked_twice(&res);
        if add {
            self.library_click = None;
            self.perform(|s| s.add_entry(id, s.insert_at(), None, None));
        } else if double_click
            && let Some(first) = self.library_click.take()
            && first.id == id
        {
            self.perform(|s| s.insert_entry(first, None, None));
        } else if res.clicked() {
            self.library_click = Some(self.library_insert(id, self.insert_at()));
            // A LUT double-click targets the currently selected clip.
            if item.category != Category::Lut
                && let (Some(first), Some(target)) = (item.first_use_ms, item.first_item_id)
            {
                self.select(target, false);
                self.seek(first, true);
            }
            self.focused = Some(id);
        }
        res.context_menu(|ui| {
            if ui.button(title).clicked() {
                ui.close();
                self.perform(|s| s.add_entry(id, s.insert_at(), None, None));
            }
            if !self.p.clips.is_empty()
                && matches!(item.category, Category::Sound | Category::Music)
                && ui
                    .button(tr("Prøv med filmen   U", "Audition with movie   U"))
                    .clicked()
            {
                ui.close();
                self.perform(|s| s.open_music(Some(id)));
            }
            if matches!(item.category, Category::Sound | Category::Music)
                && ui
                    .button(if item.category == Category::Sound {
                        tr("Flytt til Musikk", "Move to Music")
                    } else {
                        tr("Flytt til Lyd", "Move to Audio")
                    })
                    .clicked()
            {
                ui.close();
                self.perform(|s| {
                    s.p.classify(id, item.category == Category::Sound)?;
                    s.change(false);
                    Ok(())
                });
            }
            if let Ok(m) = self.p.media(id) {
                if let Some(credit) = &m.freetouse {
                    ui.separator();
                    ui.hyperlink_to("Free To Use", crate::music::catalog::SOURCE);
                    if ui.button(tr("Kopier kreditering", "Copy credit")).clicked() {
                        ui.ctx().copy_text(credit.text());
                        ui.close();
                    }
                    ui.separator();
                }
                let video = m.kind == Kind::Video;
                let audio = m.has_audio;
                if video
                    && !self.p.clips.is_empty()
                    && ui
                        .button(tr("Legg til som videolag", "Add as video layer"))
                        .clicked()
                {
                    ui.close();
                    self.perform(|s| s.add_video_layer(id, s.insert_at(), None));
                }
                if video
                    && audio
                    && ui
                        .button(tr("Legg til bare lyd", "Add audio only"))
                        .clicked()
                {
                    ui.close();
                    self.perform(|s| {
                        let a = s.p.add_sound(id, s.insert_at(), 0, None)?;
                        s.select(a, true);
                        s.change(true);
                        Ok(())
                    });
                }
                if ui
                    .button(tr("Koble til original", "Relink original"))
                    .clicked()
                {
                    ui.close();
                    self.perform(|s| s.choose_link(Some(id)));
                }
                if ui
                    .button(crate::language::hint!("Vis i Finder", "Show in Finder"))
                    .clicked()
                {
                    ui.close();
                    if let Ok(m) = self.p.media(id) {
                        platform::reveal(&m.path);
                    }
                }
            }
        });
    }

    pub(super) fn add_video_layer(&mut self, media: Id, time: Ms, layer: Option<Id>) -> Result<()> {
        let end = self.p.duration();
        ensure!(
            end > 0,
            tr(
                "Legg en video på hovedsporet først",
                "Add a video to the main track first"
            )
        );
        let source = self.p.media(media)?;
        ensure!(
            source.kind == Kind::Video,
            tr("Velg en video", "Select a video")
        );
        let at = time.clamp(0, end - 1);
        let span = source.duration_ms.min(end - at);
        let id = if let Some(layer) = layer.or_else(|| self.layer_for_insert()) {
            self.p.add_overlay_to(layer, Some(media), None, at, span)?
        } else {
            self.p.add_overlay(Some(media), None, at, span)
        };
        self.tab = Tab::Picture;
        self.select(id, true);
        self.change(true);
        self.notify(tr(
            "Videolag lagt til uten lyd. Se Lyd for å justere volumet.",
            "Video layer added muted. Use Audio to adjust its volume.",
        ));
        Ok(())
    }

    fn library_insert(&self, id: Id, at: Ms) -> LibraryInsert {
        LibraryInsert {
            id,
            at,
            preferred_layer: self.layer_for_insert(),
        }
    }

    pub(super) fn add_entry(
        &mut self,
        id: Id,
        at: Ms,
        index: Option<usize>,
        layer: Option<Id>,
    ) -> Result<()> {
        self.insert_entry(self.library_insert(id, at), index, layer)
    }

    fn insert_entry(
        &mut self,
        insert: LibraryInsert,
        index: Option<usize>,
        drop_layer: Option<Id>,
    ) -> Result<()> {
        let LibraryInsert {
            id,
            at,
            preferred_layer,
        } = insert;
        self.pause();
        let at = at.clamp(0, (self.p.duration() - 1).max(0));
        let layer = drop_layer.or(preferred_layer);
        let result = if let Some(t) = self
            .p
            .overlays
            .iter()
            .find(|o| o.id == id && o.text.is_some())
        {
            // Only an explicit drop onto another row can reveal a hidden
            // title. The empty row selected by + Layer is just a default.
            let target = if self.p.layer(t.layer_id)?.hidden {
                drop_layer
            } else {
                layer
            };
            if let Some(row) = target {
                let mut title = t.clone();
                title.at_ms = at;
                self.p.copy_overlays([title], row)?[0]
            } else {
                // A library title is a timeline item. Ordinary copy preserves
                // its layer's visibility without replacing the clipboard.
                Bundle::capture(&self.p, &[id])?.paste(&mut self.p, at)?[0]
            }
        } else {
            let m = self.p.media(id)?;
            ensure!(
                m.kind == Kind::Video || !self.p.clips.is_empty(),
                tr("Legg til video først", "Add a video first")
            );
            match m.kind {
                Kind::Video => {
                    let new = self.p.append(id, 0, None)?;
                    if let Some(index) = index {
                        self.p.reorder(new, index.min(self.p.clips.len() - 1))?;
                    }
                    new
                }
                Kind::Audio => {
                    m.check_music_source()?;
                    self.p.add_sound(id, at, 0, None)?
                }
                Kind::Image | Kind::Gif => {
                    let span = (self.p.duration() - at).clamp(1, 3000);
                    if let Some(layer) = layer {
                        self.p.add_overlay_to(layer, Some(id), None, at, span)?
                    } else {
                        self.p.add_overlay(Some(id), None, at, span)
                    }
                }
                Kind::Lut => {
                    // A drop supplies its own time. The library button uses
                    // the displayed frame, including at the end of the movie.
                    let point = if index.is_some() {
                        at
                    } else {
                        self.displayed_at()
                    };
                    let target = self.grade_target(point)?;
                    self.p.grade_mut(target).unwrap().lut = Some(id);
                    self.tab = Tab::Grade;
                    target
                }
            }
        };
        self.select(result, true);
        self.change(true);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::columns;
    #[test]
    fn grid_reflows_on_resize_and_list_stays_one_column() {
        for (width, expected) in [(236., 2), (295., 2), (396., 3), (545., 4), (800., 6)] {
            assert_eq!(columns(width, true), expected);
            assert_eq!(columns(width, false), 1);
        }
    }
}
