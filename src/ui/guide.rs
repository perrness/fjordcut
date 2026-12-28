//! Small offline reader for the very same two manuals in the repository.
//! The shared format is chapter headings, subheadings, paragraphs and key tables.
use super::{Editor, style::*};
use crate::language::tr;
use eframe::egui::*;
use egui_phosphor::regular as i;

const NO: &str = include_str!("../../docs/Manual-no.md");
const EN: &str = include_str!("../../docs/Manual-en.md");

#[derive(Default)]
pub(super) struct Guide {
    pub page: usize,
    pub query: String,
}

fn chapters(input: &str) -> Vec<(&str, &str)> {
    input
        .split("\n## ")
        .skip(1)
        .filter_map(|section| section.split_once('\n'))
        .collect()
}
fn key_row(line: &str) -> Option<(&str, &str)> {
    let (key, action) = line.strip_prefix('|')?.strip_suffix('|')?.split_once('|')?;
    (!matches!(key.trim(), "Key" | "Tast" | "---")).then_some((key.trim(), action.trim()))
}
fn matches(line: &str, terms: &str) -> bool {
    let lower = line.to_lowercase();
    terms.split_whitespace().all(|s| lower.contains(s))
}
fn draw_section(ui: &mut Ui, heading: &str, body_text: &str, query: &str) -> usize {
    let whole = matches(heading, query);
    let mut count = 0;
    for row in body_text.lines().map(str::trim) {
        let shortcut = key_row(row);
        if row.is_empty() || row.starts_with('|') && shortcut.is_none() {
            continue;
        }
        if !whole && !matches(row, query) {
            continue;
        }
        if count == 0 {
            if !query.is_empty() {
                ui.add_space(8.);
            }
            ui.label(RichText::new(heading).font(bold(18.)).color(MAIN));
        }
        count += 1;
        if let Some((key, action)) = shortcut {
            let r = ui.allocate_space(vec2(ui.available_width(), 27.)).1;
            let w = ui
                .painter()
                .layout_no_wrap(key.to_owned(), bold(13.), MAIN)
                .size()
                .x;
            let chip = inside(r, 0., 1., (w + 18.).max(32.), 25.);
            ui.painter().rect_filled(chip, 6, RAISED);
            text(
                ui,
                chip.center(),
                Align2::CENTER_CENTER,
                key,
                bold(13.),
                ACCENT,
            );
            fit_text(
                ui,
                inside(r, 150., 0., r.width() - 150., 27.),
                action,
                body(13.5),
                SOFT,
            );
        } else if let Some(label) = row.strip_prefix("### ") {
            ui.add_space(4.);
            ui.label(RichText::new(label).font(bold(14.)).color(ACCENT));
        } else {
            ui.label(RichText::new(row).font(body(14.)).color(SOFT));
            ui.add_space(3.);
        }
    }
    count
}

impl Editor {
    pub(super) fn open_guide(&mut self, shortcuts: bool) {
        self.guide.query.clear();
        self.guide.page = if shortcuts { chapters(NO).len() - 1 } else { 0 };
        self.show_dialog(super::Dialog::Help);
    }
    pub(super) fn help_modal(&mut self, ui: &mut Ui) {
        let contents = chapters(crate::language::hint!(NO, EN));
        let w = ui.available_width();
        let guide = &mut self.guide;
        let search = ui.allocate_space(vec2(w, 34.)).1;
        ui.painter().rect_filled(search, 8, BG);
        icon(
            ui,
            search.left_center() + vec2(18., 0.),
            i::MAGNIFYING_GLASS,
            17.,
            SUB,
        );
        let input = ui.put(
            inside(search, 33., 3., w - 67., 28.),
            text_field(ui, "guide_search", &mut guide.query, false)
                .hint_text(tr(
                    "Søk i håndboken og alle hurtigtaster",
                    "Search the manual and shortcuts",
                ))
                .margin(Margin::symmetric(0, 4))
                .font(body(14.))
                .frame(false),
        );
        if ui.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
            input.request_focus();
        }
        if !guide.query.is_empty()
            && tool(
                ui,
                inside(search, w - 31., 4., 26., 26.),
                i::X,
                tr("Tøm søk", "Clear search"),
                false,
                true,
            )
        {
            guide.query.clear();
        }
        ui.add_space(10.);
        let h = (ui.ctx().content_rect().height() - 212.).clamp(226., 462.);
        let area = ui.allocate_space(vec2(w, h)).1;
        let nav = inside(area, 0., 0., 180., h);
        let mut sidebar = child(ui, "index", nav);
        sidebar.spacing_mut().item_spacing.y = 4.;
        let icons = [
            i::PLAY_CIRCLE,
            i::SQUARES_FOUR,
            i::SCISSORS,
            i::STACK,
            i::HEADPHONES,
            i::PALETTE,
            i::CHAT_CIRCLE,
            i::CLOCK_COUNTER_CLOCKWISE,
            i::EXPORT,
            i::KEYBOARD,
        ];
        ScrollArea::vertical()
            .id_salt("guide_nav")
            .show(&mut sidebar, |ui| {
                for (index, (label, _)) in contents.iter().enumerate() {
                    let rect = ui.allocate_space(vec2(174., 34.)).1;
                    let res = hit(ui, index, rect);
                    let active = index == guide.page && guide.query.trim().is_empty();
                    if res.clicked() {
                        guide.page = index;
                        guide.query.clear();
                    }
                    if active || res.hovered() {
                        ui.painter()
                            .rect_filled(rect, 7, if active { ACTIVE } else { RAISED });
                    }
                    let color = if active { ACCENT } else { SOFT };
                    icon(
                        ui,
                        rect.left_center() + vec2(18., 0.),
                        icons.get(index).copied().unwrap_or(i::BOOK_OPEN),
                        17.,
                        color,
                    );
                    text(
                        ui,
                        rect.left_center() + vec2(36., 0.),
                        Align2::LEFT_CENTER,
                        label,
                        body(13.),
                        color,
                    );
                }
            });
        let at = nav.right() + 10.;
        rule(ui, pos2(at, nav.top()), pos2(at, nav.bottom()));
        let mut content = child(ui, "pages", inside(area, 210., 0., w - 210., h));
        let query = guide.query.trim().to_lowercase();
        ScrollArea::vertical()
            .id_salt(("manual_text", guide.page))
            .auto_shrink([false, false])
            .show(&mut content, |ui| {
                if input.changed() {
                    ui.scroll_to_cursor(Some(Align::TOP));
                }
                ui.set_max_width((ui.available_width() - 10.).max(1.));
                let mut count = 0;
                for (index, (heading, body_text)) in contents.iter().enumerate() {
                    if query.is_empty() && index != guide.page {
                        continue;
                    }
                    count += draw_section(ui, heading, body_text, &query);
                }
                if count == 0 {
                    ui.colored_label(
                        SUB,
                        tr(
                            "Ingen treff. Prøv et kortere søk.",
                            "No results. Try a shorter search.",
                        ),
                    );
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn windows_manuals_explain_in_app_updates() {
        for (manual, phrases) in [
            (
                NO,
                [
                    "kontrollerer signaturen",
                    "avbryte nedlastingen",
                    "Installer og start på nytt",
                    "installeres når du avslutter",
                ],
            ),
            (
                EN,
                [
                    "checks its signature",
                    "cancel the download",
                    "Install and restart",
                    "install when you quit",
                ],
            ),
        ] {
            let text = crate::language::windows_hint(manual);
            assert!(text.contains("0.1.5") && text.contains("Fjordcut.exe"));
            assert!(!text.contains("0.1.4"));
            for phrase in phrases {
                assert!(
                    text.contains(phrase),
                    "Missing update instructions: {phrase}"
                );
            }
        }
    }

    #[test]
    fn both_manuals_have_all_chapters_and_shortcuts() {
        let mut rows = vec![];
        for input in [crate::language::hint!(NO), crate::language::hint!(EN)] {
            #[cfg(windows)]
            assert!(
                !input.contains(['⌘', '⌥', '⇧'])
                    && !input.contains("Finder")
                    && !input.contains("Mac")
                    && !input.contains("macOS")
                    && !input.contains("Fjordcut →")
                    && input.contains("Fjordcut.exe")
                    && input.contains("FFprobe")
                    && (input.contains("per minute of the entire movie")
                        || input.contains("per minutt av hele filmen"))
            );
            let parts = chapters(input);
            assert_eq!(parts.len(), 10);
            assert!(
                parts
                    .iter()
                    .all(|(title, text)| !title.is_empty() && text.trim().len() > 120)
            );
            let keys = parts
                .last()
                .unwrap()
                .1
                .lines()
                .filter_map(key_row)
                .collect::<Vec<_>>();
            assert!(keys.len() >= 34);
            assert!(keys.iter().any(|(key, _)| key.contains(if cfg!(windows) {
                "Shift+R"
            } else {
                "⇧R"
            })));
            rows.push(keys.len());
        }
        assert_eq!(rows[0], rows[1]);
        assert!(matches("Bytt D-Log M til Rec.709", "rec.709 log"));
    }
}
