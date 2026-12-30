use super::{
    Editor, edit::Action, inspector::limit_fades, layers::LayerAction, library::waveform, style::*,
};
use crate::language::tr;
use crate::{
    feedback::Anchor,
    library::Category,
    model::{DAY, FrameSpan, Id, Kind, Ms, Project},
};
use eframe::egui::{self, *};
use egui_phosphor::regular as i;

pub(super) const LABEL: f32 = 174.;
const BAR: f32 = 45.;
const RULER: f32 = 26.;
const VERTICAL_THRESHOLD: f32 = 5.;

pub(super) struct Rail {
    pub(super) zoom: f32,
    pub(super) scroll: f32,
    pub(super) follow: bool,
    pub(super) zoom_delta: f32,
    gesture: Option<Gesture>,
    pending_drag: Option<DragStart>,
    scrolling: Option<EdgeScroll>,
    target: Option<usize>,
    pub(super) snap: bool,
    pub(super) layer_focus: Option<Id>,
    // Losing a target must not redirect edits to an existing main clip.
    // An empty timeline can still select its first clip when it arrives.
    pub(super) lost_selection: bool,
    pub(super) reveal_layer: Option<Id>,
    pub(super) layer_name: Option<String>,
}
impl Rail {
    pub(super) fn engaged(&self) -> bool {
        self.gesture.is_some()
    }
}

impl Default for Rail {
    fn default() -> Self {
        Self {
            zoom: 1.,
            scroll: 0.,
            follow: false,
            zoom_delta: 0.,
            gesture: None,
            pending_drag: None,
            scrolling: None,
            target: None,
            snap: true,
            layer_focus: None,
            lost_selection: false,
            reveal_layer: None,
            layer_name: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Segment {
    id: Id,
    media: Option<Id>,
    at: Ms,
    duration: Ms,
    input: Ms,
    output: Ms,
    speed: f64,
    fades: (Ms, Ms),
    category: Category,
    layer_id: Option<Id>,
    lane: usize,
}
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Scrub,
    Move,
    Left,
    Right,
}
struct Gesture {
    trim: Option<VideoTrim>,
    #[cfg(windows)]
    layer_trim: Option<crate::media::windows::LayerTrim>,
    revision: u64,
    mode: Mode,
    segment: Option<Segment>,
    start: Pos2,
    vertical_drag: bool,
    scale: Scale,
    last_delta: Option<Ms>,
}

impl Gesture {
    fn begin(
        p: &Project,
        revision: u64,
        mode: Mode,
        segment: Option<Segment>,
        start: Pos2,
        scale: Scale,
    ) -> Self {
        Self {
            trim: segment
                .filter(|s| {
                    s.category == Category::Video && matches!(mode, Mode::Left | Mode::Right)
                })
                .and_then(|s| VideoTrim::capture(p, s)),
            #[cfg(windows)]
            layer_trim: segment
                .filter(|s| s.category == Category::Graphics && mode == Mode::Left)
                .and_then(|s| crate::media::windows::LayerTrim::capture(p, s.id)),
            revision,
            mode,
            segment,
            start,
            vertical_drag: false,
            scale,
            last_delta: None,
        }
    }

    fn adjust(&self, p: &mut Project, segment: Segment, delta: Ms) -> anyhow::Result<Ms> {
        if let Some(trim) = &self.trim {
            return Ok(trim.adjust(p, segment, self.mode, delta, self.scale.end));
        }
        p.check_item_music(segment.id)?;
        let next = adjust(p, segment, self.mode, delta, self.scale.end);
        #[cfg(windows)]
        if let Some(trim) = &self.layer_trim
            && let Some(layer) = p.overlays.iter_mut().find(|o| o.id == segment.id)
        {
            layer.layer_start = trim.input_at(next);
        }
        Ok(next)
    }
}

struct Lane {
    category: Category,
    layer: Option<usize>,
    bottom: f32,
}

#[derive(Clone, Copy)]
struct LayerTarget {
    id: Id,
    rect: Rect,
    locked: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Drag {
    Layer(Id),
    Entry(Id),
}

struct DragStart {
    source: Drag,
    widget: egui::Id,
    revision: u64,
}

impl Drag {
    pub(super) fn current(ctx: &Context, revision: u64) -> Option<Self> {
        let start = DragAndDrop::payload::<DragStart>(ctx)?;
        (start.revision == revision).then_some(start.source)
    }
}

impl Rail {
    // egui hit-tests the last pointer position of the frame. A fast
    // press and move can already be over a different card or handle.
    pub(super) fn remember_drag(
        &mut self,
        handle: &Response,
        source: Drag,
        revision: u64,
        button: Option<Rect>,
    ) {
        if self.pending_drag.is_none()
            && handle.enabled()
            && let Some(pt) = handle.ctx.input(|i| {
                i.pointer
                    .press_origin()
                    .filter(|_| i.pointer.primary_pressed())
            })
            && handle.interact_rect.contains(pt)
            && !button.is_some_and(|r| r.contains(pt))
            && handle.ctx.layer_id_at(pt) == Some(handle.layer_id)
        {
            self.pending_drag = Some(DragStart {
                source,
                widget: handle.id,
                revision,
            });
        }
    }

    pub(super) fn start_drag(&mut self, ctx: &Context, revision: u64) {
        let Some(start) = self.pending_drag.take() else {
            return;
        };
        if revision != start.revision
            || ctx.input(|i| i.key_pressed(Key::Escape) || i.pointer.any_pressed())
        {
            return;
        }
        let held = ctx.input(|i| i.pointer.primary_down());
        if ctx
            .input(|i| i.pointer.is_decidedly_dragging() && (held || i.pointer.primary_released()))
        {
            if held {
                ctx.set_dragged_id(start.widget);
            }
            DragAndDrop::set_payload(ctx, start);
        } else if held {
            self.pending_drag = Some(start);
        }
    }
}

fn timeline_pointer(input: &InputState) -> Option<Pos2> {
    // Use the button event at each end of a drag. A later pointer move in
    // the same frame must not change the source, time or destination.
    for event in &input.events {
        if let Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            ..
        } = event
        {
            return Some(*pos);
        }
    }
    input.pointer.interact_pos()
}

struct EdgeScroll {
    offset: f32,
    up: bool,
}

fn edge_scroll(rows: Rect, start: Pos2, pt: Pos2) -> f32 {
    let from_timeline = rows.contains(start);
    // A drag can start right at an edge. Give it enough room to cross
    // the movement threshold even on a partially visible row.
    let margin = if from_timeline {
        VERTICAL_THRESHOLD + 1.
    } else {
        0.
    };
    if !rows.expand2(vec2(0., margin)).contains(pt) {
        return 0.;
    }
    let y = pt.y.clamp(rows.top(), rows.bottom());
    let dy = (rows.top() + 18. - y).max(0.) - (y - rows.bottom() + 18.).max(0.);
    // A horizontal drag can wobble away from the edge and return. Scroll
    // only while the pointer is displaced towards that edge.
    if from_timeline && (start.y - pt.y) * dy.signum() <= VERTICAL_THRESHOLD {
        return 0.;
    }
    dy
}

impl LayerTarget {
    fn highlight(self, ui: &Ui, viewport: Rect) {
        let color = if self.locked { ALERT } else { ACCENT };
        ui.painter().with_clip_rect(viewport).rect_stroke(
            self.rect,
            3,
            Stroke::new(2., color),
            StrokeKind::Inside,
        );
        if self.locked {
            ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
        }
    }
}

#[derive(Clone, Copy)]
struct Scale {
    left: f32,
    ppms: f32,
    end: Ms,
}

impl Scale {
    fn x(self, ms: Ms) -> f32 {
        self.left + ms as f32 * self.ppms
    }
    fn ms(self, x: f32) -> Ms {
        (((x - self.left) / self.ppms).round() as Ms).clamp(0, self.end)
    }
}

fn tracks(p: &Project, height: f32, moving: Option<Segment>) -> (Vec<Lane>, Vec<Segment>) {
    let mut items: Vec<Segment> = p
        .positions()
        .map(|(at, c)| Segment {
            category: Category::Video,
            layer_id: None,
            id: c.id,
            media: Some(c.media),
            at,
            duration: c.duration(),
            input: c.in_ms,
            output: c.out_ms,
            speed: c.speed,
            fades: (c.fade_in_ms, c.fade_out_ms),
            lane: 0,
        })
        .collect();
    items.extend(p.sounds.iter().map(|a| Segment {
        layer_id: None,
        category: if p.media(a.media).is_ok_and(|m| m.music) {
            Category::Music
        } else {
            Category::Sound
        },
        id: a.id,
        media: Some(a.media),
        at: a.at_ms,
        duration: a.duration(),
        input: a.in_ms,
        output: a.out_ms,
        speed: 1.,
        fades: (a.fade_in_ms, a.fade_out_ms),
        lane: 0,
    }));
    items.extend(p.overlays.iter().map(|o| Segment {
        layer_id: Some(o.layer_id),
        category: if o.text.is_some() {
            Category::Text
        } else {
            Category::Graphics
        },
        id: o.id,
        media: o.media,
        at: o.at_ms,
        duration: o.duration_ms,
        input: o.offset_ms,
        output: o.offset_ms + o.duration_ms,
        speed: 1.,
        fades: (o.fade_in_ms, o.fade_out_ms),
        lane: 0,
    }));
    // Pack at the original time until release. If an overlap starts or
    // ends mid-drag, changing the row heights would change the drop target.
    let row_start = |s: &Segment| moving.filter(|m| m.id == s.id).map_or(s.at, |m| m.at);
    items.sort_by_key(row_start);
    let mut lanes = vec![];
    // Pack overlaps within each layer only. Empty layers still take one row.
    // The last group drawn by the compositor is the top group in the editor.
    let mut grouped = std::collections::HashMap::<_, Vec<_>>::new();
    for s in &mut items {
        let key = match s.layer_id {
            Some(id) => (Category::Graphics, Some(id)),
            None => (s.category, None),
        };
        grouped.entry(key).or_default().push(s);
    }
    let mut rows = vec![];
    for (i, layer) in p.layers.iter().enumerate().rev() {
        rows.push((
            if layer.text {
                Category::Text
            } else {
                Category::Graphics
            },
            Some(i),
        ));
    }
    rows.extend([Category::Video, Category::Music, Category::Sound].map(|c| (c, None)));
    for (category, layer) in rows {
        let key = layer.map_or((category, None), |i| {
            (Category::Graphics, Some(p.layers[i].id))
        });
        let mut ends = vec![0];
        for s in grouped.remove(&key).unwrap_or_default() {
            let start = row_start(s);
            let index = ends.iter().position(|t| *t <= start).unwrap_or(ends.len());
            if index == ends.len() {
                ends.push(0);
            }
            ends[index] = start + s.duration;
            s.lane = lanes.len() + index;
        }
        for _ in ends {
            lanes.push(Lane {
                category,
                layer,
                bottom: 0.,
            });
        }
    }
    let small = ((height - 26.) / lanes.len() as f32).floor().max(24.);
    let mut bottom = 0.;
    for lane in &mut lanes {
        bottom += if lane.category == Category::Video {
            small + 26.
        } else {
            small
        };
        lane.bottom = bottom;
    }
    // Paint the moving item at its live time, above any temporary overlap.
    if let Some(drag) = moving
        && let Some(i) = items.iter().position(|s| s.id == drag.id)
    {
        items[i..].rotate_left(1);
    }
    (lanes, items)
}

fn insertion(p: &Project, ms: Ms, moving: Option<Id>) -> usize {
    p.positions()
        .filter(|(start, c)| Some(c.id) != moving && start + c.duration() / 2 < ms)
        .count()
}

fn tick_interval(scale: Scale) -> Ms {
    let min = (80. / scale.ppms) as Ms;
    [
        10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 15000, 30000, 60000, 120000, 300000,
        600000, 1800000, 3600000, 7200000, 14400000,
    ]
    .into_iter()
    .find(|v| *v >= min)
    .unwrap_or(28_800_000)
}

impl Editor {
    pub(super) fn timeline(&mut self, ui: &mut Ui, r: Rect) {
        let duration = self.p.duration();
        let active = duration > 0;
        let bar = inside(r, 0., 0., r.width(), BAR);
        ui.painter().rect_filled(r, 0, rgb(21, 22, 27));
        ui.painter().rect_filled(bar, 0, PANEL);
        text(
            ui,
            bar.left_center() + vec2(16., 0.),
            Align2::LEFT_CENTER,
            tr("Tidslinje", "Timeline"),
            bold(15.),
            MAIN,
        );
        if action(
            ui,
            inside(bar, LABEL - 84., 7., 74., 31.),
            i::PLUS,
            tr("Lag", "Layer"),
            Btn::Soft,
        )
        .on_hover_text(tr(
            "Legg til et tomt lag øverst",
            "Add an empty layer on top",
        ))
        .clicked()
        {
            self.perform(|s| s.layer_action(LayerAction::Add));
        }
        rule(
            ui,
            pos2(r.left() + LABEL, bar.top() + 12.),
            pos2(r.left() + LABEL, bar.bottom() - 12.),
        );
        if action(
            ui,
            inside(bar, LABEL + 10., 7., 79., 31.),
            i::SCISSORS,
            tr("Del", "Split"),
            if self.can_split() {
                Btn::Quiet
            } else {
                Btn::Disabled
            },
        )
        .on_hover_text(tr("Del ved spillehodet  B", "Split at playhead  B"))
        .clicked()
        {
            self.split();
        }
        if action(
            ui,
            inside(bar, LABEL + 90., 7., 91., 31.),
            i::TEXT_T,
            tr("Tekst", "Text"),
            if active { Btn::Quiet } else { Btn::Disabled },
        )
        .on_hover_text(crate::language::hint!(
            "Legg til tittel  ⌘T",
            "Add a title  ⌘T"
        ))
        .clicked()
        {
            self.add_text();
        }
        if tool(
            ui,
            inside(bar, LABEL + 189., 7., 32., 31.),
            i::TRASH,
            tr("Fjern valgt element  ⌫", "Remove selection  ⌫"),
            false,
            self.can_edit(Action::Delete),
        ) {
            self.delete();
        }
        if tool(
            ui,
            inside(bar, LABEL + 230., 7., 32., 31.),
            i::MAGNET,
            tr("Fest til klippkanter  S", "Snap to clip edges  S"),
            self.rail.snap,
            true,
        ) {
            self.rail.snap = !self.rail.snap;
        }
        rule(
            ui,
            pos2(bar.left() + LABEL + 273., bar.top() + 12.),
            pos2(bar.left() + LABEL + 273., bar.bottom() - 12.),
        );
        for (index, (symbol, action, tip)) in [
            (
                i::COPY,
                Action::Copy,
                crate::language::hint!("Kopier  ⌘C", "Copy  ⌘C"),
            ),
            (
                i::CLIPBOARD,
                Action::Paste,
                crate::language::hint!("Lim inn ved spillehodet  ⌘V", "Paste at playhead  ⌘V"),
            ),
            (
                i::STACK_PLUS,
                Action::Duplicate,
                crate::language::hint!("Dupliser  ⌘D", "Duplicate  ⌘D"),
            ),
            (
                i::PALETTE,
                Action::PasteGrade,
                crate::language::hint!(
                    "Lim inn farger og kamera-LUT  ⌥⌘V",
                    "Paste grade and camera LUT  ⌥⌘V",
                ),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if tool(
                ui,
                inside(bar, LABEL + 285. + index as f32 * 36., 7., 32., 31.),
                symbol,
                tip,
                false,
                self.can_edit(action),
            ) {
                self.edit_action(action);
            }
        }
        if tool(
            ui,
            inside(bar, LABEL + 429., 7., 32., 31.),
            i::BOOKMARK_SIMPLE,
            tr("Merker og notater  M", "Markers and notes  M"),
            false,
            active || !self.p.markers.is_empty(),
        ) {
            self.show_markers();
        }
        let unread = self
            .p
            .feedback
            .iter()
            .filter(|n| n.status == crate::feedback::Status::Answered)
            .count();
        let button = inside(
            bar,
            LABEL + 469.,
            7.,
            if bar.width() >= 1200. { 155. } else { 42. },
            31.,
        );
        let label = if bar.width() < 1200. {
            String::new()
        } else if unread > 0 {
            crate::language::translated!("Svar   {unread}", "Replies   {unread}")
        } else {
            tr("Tilbakemelding", "Feedback").into()
        };
        if action(
            ui,
            button,
            i::CHAT_TEXT,
            &label,
            if unread > 0 {
                Btn::Active
            } else if active || !self.p.feedback.is_empty() {
                Btn::Quiet
            } else {
                Btn::Disabled
            },
        )
        .on_hover_text(crate::language::hint!(
            "Høyreklikk i bildet for å peke   ·   R / ⇧R",
            "Right-click the viewer to point   ·   R / ⇧R",
        ))
        .clicked()
        {
            self.perform(|s| s.show_feedback(None, unread > 0));
        }
        let end = bar.right() - 14.;
        text(
            ui,
            pos2(end - 260., bar.center().y),
            Align2::RIGHT_CENTER,
            if bar.width() < 1120. {
                clock(duration)
            } else if self.extra.is_empty() {
                crate::language::translated!(
                    "{} klipp    ·    {}",
                    "{} clips    ·    {}",
                    self.p.clips.len(),
                    clock(duration)
                )
            } else {
                crate::language::translated!(
                    "{} valgt    ·    {}",
                    "{} selected    ·    {}",
                    self.extra.len() + 1,
                    clock(duration)
                )
            },
            body(13.),
            SUB,
        );
        let width = r.width() - LABEL - 30.;
        // Keep the ruler stable during a ripple trim. Motion is always
        // measured against the original cut, including when dragging back.
        let total = self
            .rail
            .gesture
            .as_ref()
            .map_or(duration, |g| g.scale.end)
            .max(100);
        let max_zoom = (total as f32 / 200.).clamp(1., 25_000.);
        let before = self.rail.zoom;
        let mut zoom = before.log2() + std::mem::take(&mut self.rail.zoom_delta);
        if tool(
            ui,
            at(end - 235., bar.top() + 7., 29., 31.),
            i::MINUS,
            tr("Zoom ut", "Zoom out"),
            false,
            before > 1.,
        ) {
            zoom -= 0.5;
        }
        let track = at(end - 195., bar.top() + 8., 105., 29.);
        let res = ui
            .interact(track, ui.id().with("zoom"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        if (res.dragged() || res.clicked())
            && let Some(pos) = res.interact_pointer_pos()
        {
            zoom = ((pos.x - track.left()) / track.width()).clamp(0., 1.) * max_zoom.log2();
        }
        if tool(
            ui,
            at(end - 83., bar.top() + 7., 29., 31.),
            i::PLUS,
            tr("Zoom inn", "Zoom in"),
            false,
            before < max_zoom,
        ) {
            zoom += 0.5;
        }
        if tool(
            ui,
            at(end - 35., bar.top() + 7., 33., 31.),
            i::ARROWS_OUT_LINE_HORIZONTAL,
            tr("Vis hele filmen", "Fit timeline"),
            false,
            true,
        ) {
            zoom = 0.;
        }
        let after = zoom.exp2().clamp(1., max_zoom);
        ui.painter().rect_filled(
            at(track.left(), track.center().y - 1.5, track.width(), 3.),
            2,
            HOVER,
        );
        let knob = egui::lerp(track.x_range(), after.log2() / max_zoom.log2().max(0.01));
        ui.painter()
            .circle_filled(pos2(knob, track.center().y), 5., MAIN);
        self.rail.zoom = after;
        let ppms = after * width / total as f32;
        let content_width = width * after;
        let max_scroll = content_width - width;
        let x0 = r.left() + LABEL + 9.;
        if before != after {
            self.rail.scroll += self.head as f32 * ppms * (1. - before / after);
        }
        if ui.rect_contains_pointer(r) {
            self.rail.scroll -= ui.input(|inp| inp.smooth_scroll_delta.x);
        }
        let head = self.head as f32 * ppms;
        let follow = std::mem::take(&mut self.rail.follow) || self.playing || before != after;
        if follow && (head - self.rail.scroll > width || head - self.rail.scroll < 0.) {
            self.rail.scroll = head - width * 0.12;
        }
        self.rail.scroll = self.rail.scroll.clamp(0., max_scroll);
        let scroller = at(x0, r.bottom() - 13., width, 11.);
        if max_scroll > 0. {
            let thumb = (width / after).max(20.);
            let s = ui
                .interact(scroller, ui.id().with("pan"), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::Grab);
            if (s.dragged() || s.clicked())
                && let Some(pos) = s.interact_pointer_pos()
            {
                self.rail.scroll =
                    ((pos.x - x0 - thumb / 2.) / (width - thumb)).clamp(0., 1.) * max_scroll;
            }
            let x = x0 + (width - thumb) * self.rail.scroll / max_scroll;
            ui.painter()
                .rect_filled(inside(scroller, 0., 3., width, 5.), 3, RAISED);
            ui.painter().rect_filled(
                at(x, scroller.top() + 2., thumb, 6.),
                3,
                if s.hovered() { SOFT } else { MUTED },
            );
        }
        let scale = Scale {
            left: x0 - self.rail.scroll,
            ppms,
            end: duration,
        };
        let ruler = inside(r, LABEL, BAR, r.width() - LABEL, RULER);
        let rows = inside(
            r,
            0.,
            BAR + RULER,
            r.width(),
            r.height() - BAR - RULER - 14.,
        );
        line(ui, bar);
        self.ruler(ui, ruler, scale);
        let mut layer_action = None;
        let mut lanes_ui = child(ui, "lanes", rows);
        let mut rects = vec![];
        let mut layer_rects: Vec<(usize, Rect)> = vec![];
        let pos = ui.input(timeline_pointer);
        let mut moving = None;
        let mut drag_from = None;
        if let Some(drag) = &mut self.rail.gesture
            && drag.revision == self.revision
            && drag.mode == Mode::Move
            && let Some(layer) = drag.segment.and_then(|s| s.layer_id)
        {
            moving = drag.segment;
            // Once the user moves vertically, scrolling can put a new
            // layer at the original pointer height.
            drag.vertical_drag |=
                pos.is_some_and(|pt| (pt.y - drag.start.y).abs() > VERTICAL_THRESHOLD);
            drag_from = drag.vertical_drag.then_some(layer);
        }
        let (lanes, items) = tracks(&self.p, rows.height(), moving);
        let dragging = drag_from.is_some() || Drag::current(ui.ctx(), self.revision).is_some();
        let selected_layer = self.selected_layer();
        let empty_target = self
            .layer_for_insert()
            .filter(|&id| !self.p.overlays.iter().any(|o| o.layer_id == id));
        let height = lanes.last().unwrap().bottom;
        let max_offset = (height - rows.height()).max(0.);
        let mut scroll = ScrollArea::vertical();
        // Advance from the last visible offset before drawing, and only
        // while held. A queued scroll after drawing would change the drop
        // target between the last highlighted frame and the release.
        let dy = ui.input(|i| {
            if dragging
                && i.pointer.primary_down()
                && !i.pointer.primary_released()
                && let (Some(start), Some(pt)) = (i.pointer.press_origin(), pos)
            {
                edge_scroll(rows, start, pt)
            } else {
                0.
            }
        });
        if dy != 0.
            && let Some(prev) = &self.rail.scrolling
            && prev.up == (dy > 0.)
        {
            let dt = ui.input(|i| i.stable_dt.clamp(0., 0.05));
            scroll =
                scroll.vertical_scroll_offset((prev.offset - dy * 30. * dt).clamp(0., max_offset));
        }
        let shown = scroll
            .id_salt("tracks")
            .animated(!dragging)
            .auto_shrink([false, false])
            .show(&mut lanes_ui, |ui| {
                let area = ui.allocate_space(vec2(rows.width(), height)).1;
                #[cfg(feature = "ui-test")]
                if let Some(test) = &mut self.layer_test {
                    test.at_top = area.top() >= rows.top() - 1.;
                    test.at_bottom = area.bottom() <= rows.bottom() + 1.;
                }
                let mut top = area.top();
                for (j, lane) in lanes.iter().enumerate() {
                    let label = at(area.left(), top, LABEL, area.top() + lane.bottom - top);
                    ui.painter().rect_filled(label, 0, PANEL);
                    let row = at(label.right(), top, area.width() - LABEL, label.height());
                    if let Some(index) = lane.layer {
                        if let Some((last, group)) = layer_rects.last_mut()
                            && *last == index
                        {
                            group.max.y = row.bottom();
                        } else {
                            layer_rects.push((index, label.union(row)));
                        }
                    } else {
                        let (symbol, color) = category_style(lane.category);
                        icon(ui, label.left_center() + vec2(22., 0.), symbol, 17., color);
                        text(
                            ui,
                            label.left_center() + vec2(39., 0.),
                            Align2::LEFT_CENTER,
                            lane.category.label(),
                            body(13.),
                            SOFT,
                        );
                    }
                    ui.painter().rect_filled(
                        row,
                        0,
                        if j % 2 == 0 {
                            rgb(24, 25, 30)
                        } else {
                            rgb(21, 22, 28)
                        },
                    );
                    line(ui, Rect::from_min_max(label.min, row.max));
                    rects.push(row);
                    top = row.bottom();
                }
                for &(index, group) in &layer_rects {
                    let id = self.p.layers[index].id;
                    if self.rail.reveal_layer == Some(id) {
                        ui.scroll_to_rect(group, None);
                        self.rail.reveal_layer = None;
                    }
                    if empty_target == Some(id) && active {
                        text(
                            ui,
                            group.left_center() + vec2(LABEL + 14., 0.),
                            Align2::LEFT_CENTER,
                            tr(
                                "Dra medier hit eller trykk på Tekst",
                                "Drop media here or click Text",
                            ),
                            body(13.),
                            SUB,
                        );
                    }
                    let mut label = inside(group, 0., 0., LABEL, group.height());
                    // Keep the controls in view when one group spans many lines.
                    if label.height() > 40. && label.intersect(rows).height() >= 24. {
                        label = label.intersect(rows);
                    }
                    if ui.is_rect_visible(label)
                        && let Some(edit) =
                            self.layer_label(ui, label, index, selected_layer == Some(id))
                    {
                        layer_action = Some(edit);
                    }
                }
            });
        let offset = shown.state.offset.y;
        self.rail.scrolling = if dy > 0. && offset > 0. || dy < 0. && offset < max_offset {
            ui.ctx().request_repaint();
            Some(EdgeScroll {
                offset,
                up: dy > 0.,
            })
        } else {
            None
        };
        let draw = Rect::from_min_max(ruler.left_bottom(), rows.max);
        let mut canvas = child(ui, "segments", draw);
        let mut over = None;
        for s in &items {
            let row = rects[s.lane];
            let visible_end = (s.at + s.duration).min(duration);
            let width = ((visible_end - s.at) as f32 * ppms).max(5.);
            let seg = at(
                scale.x(s.at.min(duration)),
                row.top() + 3.,
                (width - 2.).max(3.),
                row.height() - 6.,
            );
            if !seg.intersects(draw) {
                continue;
            }
            if let Some(pt) = pos
                && seg.contains(pt)
                && draw.contains(pt)
            {
                let mode = if seg.width() >= 17. && pt.x < seg.left() + 6. {
                    Mode::Left
                } else if seg.width() >= 17. && pt.x > seg.right() - 6. {
                    Mode::Right
                } else {
                    Mode::Move
                };
                over = Some((*s, mode));
            }
            if seg.width() > 6.
                && let Some(id) = s.media
            {
                self.need_media(id);
            }
            self.draw_segment(&mut canvas, *s, seg, scale);
            if let Some(index) = lanes[s.lane].layer {
                let layer = &self.p.layers[index];
                if layer.hidden || layer.locked {
                    canvas.painter().rect_filled(
                        seg,
                        5,
                        Color32::from_black_alpha(if layer.hidden { 162 } else { 70 }),
                    );
                }
            }
        }
        rule(ui, ruler.left_top(), draw.left_bottom());
        if !active {
            let video = rects
                .iter()
                .zip(&lanes)
                .find(|(_, l)| l.category == Category::Video)
                .unwrap()
                .0;
            text(
                &canvas,
                video.center(),
                Align2::CENTER_CENTER,
                tr(
                    "Dra video fra biblioteket hit",
                    "Drag a video here from the library",
                ),
                body(14.),
                SUB,
            );
        }
        let region = Rect::from_min_max(ruler.min, draw.max);
        let target = ui.interact(
            region,
            ui.id().with("timeline_gesture"),
            Sense::click_and_drag(),
        );
        let row_target = pos.filter(|pt| draw.contains(*pt)).and_then(|pt| {
            let &(index, rect) = layer_rects.iter().find(|(_, rect)| rect.contains(pt))?;
            let layer = &self.p.layers[index];
            Some(LayerTarget {
                id: layer.id,
                rect,
                locked: layer.locked,
            })
        });
        if target.secondary_clicked() {
            self.pause();
            if let Some((segment, _)) = over {
                if !self.is_selected(segment.id) {
                    self.select(segment.id, false);
                }
            } else if let Some(pt) = pos {
                if let Some(row) = row_target {
                    self.focus_layer(row.id);
                }
                self.seek(scale.ms(pt.x), true);
            }
        }
        target.context_menu(|ui| self.timeline_menu(ui));
        let transfer = row_target.filter(|to| drag_from.is_some_and(|id| id != to.id));
        #[cfg(feature = "ui-test")]
        if let Some(test) = &mut self.layer_test {
            test.highlighted = transfer.map(|to| to.id);
        }
        if let Some(to) = transfer {
            to.highlight(ui, rows);
        }
        self.timeline_gesture(
            &target,
            pos,
            over,
            scale,
            row_target.map(|r| r.id),
            transfer,
        );
        if target.hovered()
            && let Some(pt) = pos
            && ruler.contains(pt)
            && let Some(marker) = self
                .p
                .markers
                .iter()
                .filter(|m| m.at_ms <= duration && (scale.x(m.at_ms) - pt.x).abs() <= 7.)
                .min_by(|a, b| {
                    (scale.x(a.at_ms) - pt.x)
                        .abs()
                        .total_cmp(&(scale.x(b.at_ms) - pt.x).abs())
                })
        {
            let at = marker.at_ms;
            let label = if marker.label.is_empty() {
                tr("Merke", "Marker")
            } else {
                &marker.label
            };
            target
                .clone()
                .on_hover_text(format!("{}   {}", precise(at), label));
            if target.clicked() {
                self.jump_to(at);
                if target.double_clicked() {
                    self.show_markers();
                }
            }
        }
        let play_x = scale.x(self.head);
        let painter = ui.painter().with_clip_rect(region);
        if let Some(Drag::Entry(entry)) = Drag::current(ui.ctx(), self.revision)
            && let Some(pt) = pos
            && region.contains(pt)
        {
            let ms = scale.ms(pt.x);
            let index = insertion(&self.p, ms, None);
            let kind = self.p.media(entry).ok().map(|m| m.kind);
            // Until a main track exists, the first video starts it anywhere.
            let destination =
                row_target.filter(|_| active && !matches!(kind, Some(Kind::Audio | Kind::Lut)));
            let layer = kind == Some(Kind::Video)
                && (destination.is_some() || active && ui.input(|i| i.modifiers.alt));
            if let Some(target) = destination {
                target.highlight(ui, rows);
            }
            let locked = destination.is_some_and(|t| t.locked);
            let color = if locked {
                ALERT
            } else if layer {
                rgb(255, 194, 98)
            } else {
                ACCENT
            };
            painter.vline(pt.x, region.y_range(), Stroke::new(2., color));
            if layer || locked {
                painter.text(
                    pos2(pt.x + 7., ruler.center().y),
                    Align2::LEFT_CENTER,
                    if locked {
                        tr("Laget er låst", "Layer locked")
                    } else {
                        tr("Videolag", "Video layer")
                    },
                    bold(13.),
                    color,
                );
            }
            if ui.input(|inp| inp.pointer.primary_released()) {
                let id = destination.map(|target| target.id);
                self.perform(|s| {
                    if layer {
                        s.add_video_layer(entry, ms, id)
                    } else {
                        s.add_entry(entry, ms, Some(index), id)
                    }
                });
                DragAndDrop::clear_payload(ui.ctx());
            }
        }
        if let Some(to) = self.rail.target {
            let target = self
                .p
                .positions()
                .filter(|(_, c)| Some(c.id) != self.selected)
                .nth(to)
                .map_or(duration, |(at, _)| at);
            painter.vline(scale.x(target), draw.y_range(), Stroke::new(3., ACCENT));
        }
        let marks = ui.painter().with_clip_rect(ruler);
        if let [Some(a), Some(b)] = self.review.range
            && a < b
        {
            let interval = Rect::from_min_max(
                pos2(scale.x(a), ruler.top()),
                pos2(scale.x(b), ruler.bottom()),
            );
            marks.rect_filled(
                interval,
                0,
                Color32::from_rgba_unmultiplied(70, 213, 198, 45),
            );
            marks.hline(
                interval.x_range(),
                interval.bottom() - 1.,
                Stroke::new(2., ACCENT),
            );
        }
        for time in self.review.range.into_iter().flatten() {
            marks.vline(scale.x(time), ruler.y_range(), Stroke::new(2., ACCENT));
        }
        let mut selected_thread = None;
        for n in self
            .p
            .feedback
            .iter()
            .filter(|n| n.status != crate::feedback::Status::Done)
        {
            let Some(span) = n.target.locate(&self.p) else {
                continue;
            };
            let x = scale.x(span.at_ms);
            if !(ruler.left() - 6. ..=ruler.right() + 6.).contains(&x) {
                continue;
            }
            let answered = n.status == crate::feedback::Status::Answered;
            let point = pos2(x, ruler.top() + 5.);
            marks.circle(
                point,
                4.5,
                if answered { ACCENT } else { rgb(196, 156, 255) },
                Stroke::new(1., PANEL),
            );
            if target.hovered() && pos.is_some_and(|p| p.distance(point) < 8.) {
                if let Some(m) = n.messages.last() {
                    target
                        .clone()
                        .on_hover_text(m.text.chars().take(180).collect::<String>());
                }
                if target.clicked() {
                    selected_thread = Some((n.id, span.at_ms));
                }
            }
        }
        if let Some((id, ms)) = selected_thread {
            self.jump_to(ms);
            self.perform(|s| {
                s.show_feedback(None, true)?;
                s.open_thread(id);
                Ok(())
            });
        }
        let mut last_x = f32::NEG_INFINITY;
        for m in &self.p.markers {
            if m.at_ms > duration {
                break;
            }
            let x = scale.x(m.at_ms);
            if x > ruler.right() + 6. {
                break;
            }
            if x < ruler.left() - 6. || x - last_x < 3. {
                continue;
            }
            last_x = x;
            let y = ruler.bottom() - 6.;
            marks.add(Shape::convex_polygon(
                vec![
                    pos2(x - 5., y),
                    pos2(x, y - 5.),
                    pos2(x + 5., y),
                    pos2(x, y + 5.),
                ],
                rgb(255, 194, 98),
                Stroke::new(1., PANEL),
            ));
        }
        if region.x_range().contains(play_x) {
            painter.vline(play_x, region.y_range(), Stroke::new(1.5, PLAYHEAD));
            let y = ruler.top() + 1.;
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(play_x - 6., y),
                    pos2(play_x + 6., y),
                    pos2(play_x + 6., y + 10.),
                    pos2(play_x, y + 16.),
                    pos2(play_x - 6., y + 10.),
                ],
                PLAYHEAD,
                Stroke::NONE,
            ));
        }
        if let Some(edit) = self
            .layer_drop(ui, rows, &layer_rects, pos)
            .or(layer_action)
        {
            self.perform(|s| s.layer_action(edit));
        }
    }

    fn ruler(&self, ui: &Ui, r: Rect, scale: Scale) {
        let interval = tick_interval(scale);
        let start = scale.ms(r.left()) / interval * interval;
        let mut t = start;
        let p = ui.painter().with_clip_rect(r);
        while scale.x(t) < r.right() {
            let x = scale.x(t);
            if t <= scale.end && x + 63. < r.right() {
                p.text(
                    pos2(x + 3., r.center().y - 3.),
                    Align2::LEFT_CENTER,
                    if interval >= 1000 {
                        clock(t)
                    } else {
                        precise(t)
                    },
                    mono(11.),
                    SUB,
                );
            }
            for k in 0..5 {
                let x = scale.x(t + interval * k / 5);
                p.vline(
                    x,
                    r.bottom() - if k == 0 { 7. } else { 3. }..=r.bottom(),
                    Stroke::new(1., MUTED),
                );
            }
            t += interval;
        }
    }

    fn draw_segment(&mut self, ui: &mut Ui, s: Segment, r: Rect, scale: Scale) {
        let (sym, col) = category_style(s.category);
        let selected = self.is_selected(s.id);
        let base = match s.category {
            Category::Graphics => rgb(103, 73, 41),
            Category::Video => rgb(44, 73, 112),
            Category::Text => rgb(102, 57, 77),
            Category::Sound => rgb(29, 79, 72),
            _ => rgb(71, 54, 107),
        };
        ui.painter().rect_filled(r, 5, base);
        let pad = if selected { 3. } else { 1. };
        let inner = r.shrink(pad);
        let draw = ui.clip_rect().intersect(inner);
        let m = s.media.and_then(|id| self.p.media(id).ok());
        let label = if let Some(m) = m {
            m.display_name()
        } else {
            self.p
                .overlays
                .iter()
                .find(|o| o.id == s.id)
                .and_then(|o| o.text.clone())
                .unwrap_or_default()
        };
        if draw.is_positive() && inner.width() > 4. {
            let clip = child(ui, ("paint", s.id), draw);
            let p = clip.painter();
            let video = s.category == Category::Video
                || (s.category == Category::Graphics
                    && m.is_some_and(|m| m.kind == crate::model::Kind::Video));
            let audio = matches!(s.category, Category::Sound | Category::Music);
            let mut title = inner;
            if video && let Some(m) = m {
                let h = if m.has_audio && s.category == Category::Video {
                    9.
                } else {
                    0.
                };
                let strip = inside(inner, 0., 0., inner.width(), inner.height() - h);
                let tile_w = (strip.height() * 1.75).max(52.);
                let first = ((draw.left() - strip.left()) / tile_w).floor() as u32;
                let count = ((draw.right() - strip.left()) / tile_w).ceil() as u32;
                for j in first..count {
                    let pos = strip.left() + j as f32 * tile_w;
                    let time = s.input
                        + (((pos - strip.left()) / scale.ppms) as f64 * s.speed).round() as Ms;
                    let step = (m.duration_ms / 10).max(400);
                    let sample_at = (time / step * step).min(m.duration_ms - 1);
                    let key = (m.path.clone(), sample_at);
                    if draw.width() > 6. && self.asked.insert(key.clone()) {
                        self.workers.thumbnail(m, sample_at);
                    }
                    if let Some(tex) = self
                        .thumbs
                        .get(&key)
                        .or_else(|| self.thumbs.get(&(m.path.clone(), 0)))
                    {
                        cover(
                            &clip,
                            tex,
                            at(pos, strip.top(), tile_w + 0.5, strip.height()),
                            0,
                        );
                    }
                }
                title = inside(inner, 0., 0., inner.width(), 18.);
                p.rect_filled(title, 0, Color32::from_rgba_unmultiplied(14, 20, 30, 187));
            }
            if let Some(m) = m
                && let Some(bins) = self.waves.get(&m.path)
                && (audio || s.category == Category::Video)
            {
                let h = if video { 9. } else { inner.height() };
                let wave = at(inner.left(), inner.bottom() - h, inner.width(), h);
                let length = (scale.end - s.at).clamp(0, s.duration);
                let source_end = s.input as f32 + length as f32 * s.speed as f32;
                waveform(
                    &clip,
                    wave,
                    bins,
                    s.input as f32 / m.duration_ms as f32,
                    source_end / m.duration_ms as f32,
                    if audio { col.gamma_multiply(0.64) } else { col },
                );
                if audio {
                    let name_w = p.layout_no_wrap(label.clone(), body(12.), MAIN).size().x + 32.;
                    p.rect_filled(
                        inside(
                            inner,
                            1.,
                            1.,
                            name_w.min(inner.width()),
                            inner.height() - 2.,
                        ),
                        3,
                        Color32::from_black_alpha(90),
                    );
                }
            }
            if !video
                && !audio
                && let Some(m) = m
                && let Some(tex) = self.thumbs.get(&(m.path.clone(), 0))
            {
                let side = inner.height().min(27.) - 4.;
                cover(&clip, tex, inside(inner, 3., 2., side, side), 3);
                title.min.x += side + 4.;
            } else {
                icon(
                    &clip,
                    pos2(title.left() + 12., title.center().y),
                    sym,
                    13.,
                    col,
                );
                title.min.x += 22.;
            }
            fit_text(
                &clip,
                inside(title, 2., 0., title.width() - 7., title.height()),
                &label.replace('\n', " "),
                body(12.),
                MAIN,
            );
        }
        let stroke = if selected {
            Stroke::new(2., ACCENT)
        } else {
            Stroke::new(0.8, col.gamma_multiply(0.75))
        };
        ui.painter().rect_stroke(r, 5, stroke, StrokeKind::Inside);
        if selected && r.width() > 21. && !self.p.item_locked(s.id) {
            for x in [r.left() + 2., r.right() - 5.] {
                ui.painter()
                    .rect_filled(at(x, r.center().y - 6., 3., 12.), 1, ACCENT);
            }
        }
    }

    fn timeline_gesture(
        &mut self,
        res: &Response,
        point: Option<Pos2>,
        over: Option<(Segment, Mode)>,
        scale: Scale,
        layer: Option<Id>,
        row: Option<LayerTarget>,
    ) {
        let ctx = &res.ctx;
        let left_down = ctx.input(|i| i.pointer.primary_down() && !i.pointer.primary_released());
        let pressed = res.is_pointer_button_down_on()
            && ctx.input(|i| i.pointer.primary_pressed())
            && point.is_some_and(|pt| res.rect.contains(pt));
        // A lock protects the contents, including within a mixed selection.
        // Selecting and copying those items remains available.
        let modifiers = ctx.input(|i| i.modifiers);
        if self.rail.gesture.is_none()
            && (modifiers.command || modifiers.shift)
            && let Some((segment, _)) = over
        {
            if res.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if res.clicked() {
                self.extend_selection(segment.id, modifiers.shift);
            }
            return;
        }
        if self.rail.gesture.is_none()
            && let Some((item, _)) = over
            && self.p.item_locked(item.id)
        {
            if res.hovered() {
                ctx.set_cursor_icon(CursorIcon::NotAllowed);
                res.clone()
                    .on_hover_text(tr("Laget er låst", "Layer locked"));
            }
            if (pressed || res.clicked())
                && let Some(pt) = point
            {
                self.pause();
                self.select(item.id, false);
                self.seek(scale.ms(pt.x), true);
            }
            return;
        }
        if res.hovered() {
            ctx.set_cursor_icon(match over {
                Some((_, Mode::Move)) => CursorIcon::Grab,
                Some(_) => CursorIcon::ResizeHorizontal,
                None => CursorIcon::PointingHand,
            });
        }
        if (pressed || res.clicked())
            && self.rail.gesture.is_none()
            && let Some(pt) = point
        {
            self.pause();
            let (segment, mode) = match over {
                Some((s, mode)) => {
                    self.select(s.id, false);
                    (Some(s), mode)
                }
                None => (None, Mode::Scrub),
            };
            self.rail.gesture = Some(Gesture::begin(
                &self.p,
                self.revision,
                mode,
                segment,
                pt,
                scale,
            ));
            if mode == Mode::Scrub {
                if let Some(id) = layer {
                    self.focus_layer(id);
                } else {
                    self.select_at(scale.ms(pt.x));
                }
            }
            self.seek(scale.ms(pt.x), true);
        }
        if let Some(drag) = self.rail.gesture.as_mut()
            && drag.revision == self.revision
            && let Some(pt) = point
        {
            let scale = drag.scale;
            let at = scale.ms(pt.x);
            let dx = pt.x - drag.start.x;
            let horizontal = dx.abs() > 2.;
            let moved = drag.last_delta.is_some() || horizontal;
            if let Some(segment) = drag.segment {
                if moved {
                    let mut delta = (dx / scale.ppms).round() as Ms;
                    if !horizontal && drag.mode == Mode::Move && segment.layer_id.is_some() {
                        // Returning to the original x restores the exact time,
                        // even if that time is inside a cut's snap radius.
                        delta = 0;
                    } else if self.rail.snap && segment.category != Category::Video {
                        let edge = if drag.mode == Mode::Right {
                            (segment.at + segment.duration).min(scale.end)
                        } else {
                            segment.at
                        };
                        if let Some(ms) = self
                            .p
                            .positions()
                            .map(|(t, _)| t)
                            .chain([scale.end])
                            .min_by_key(|t| (t - edge - delta).abs())
                            && (ms - edge - delta).abs() as f32 * scale.ppms < 6.
                        {
                            delta = ms - edge;
                        }
                    }
                    let changed = drag.last_delta != Some(delta);
                    drag.last_delta = Some(delta);
                    if drag.mode == Mode::Move && segment.category == Category::Video {
                        self.rail.target = Some(insertion(&self.p, at, Some(segment.id)));
                        ctx.set_cursor_icon(CursorIcon::Grabbing);
                    } else if changed {
                        let mode = drag.mode;
                        let next = match drag.adjust(&mut self.p, segment, delta) {
                            Ok(next) => next,
                            Err(error) => {
                                self.rail.gesture = None;
                                self.error(error);
                                return;
                            }
                        };
                        self.head = next.clamp(0, self.p.duration().saturating_sub(1).max(0));
                        if segment.category == Category::Video {
                            self.change(false);
                            if left_down {
                                self.preview_trim(segment.id, mode);
                            } else if self.trim_source.is_none() {
                                self.refresh();
                            }
                        } else {
                            self.change(true);
                        }
                    }
                }
            } else if (moved && self.head != at) || !left_down {
                self.seek(at, !left_down);
                if !left_down && self.rail.layer_focus.is_none() {
                    self.select_at(at);
                }
            }
        }
        if !left_down {
            if let Some(drag) = self.rail.gesture.as_ref()
                && drag.revision == self.revision
                && let Some(segment) = drag.segment
                && let Some(to) = row
                && ctx.input(|i| i.pointer.primary_released())
            {
                match self.p.move_to_layer(segment.id, to.id) {
                    Ok(()) => self.change(true),
                    Err(e) => {
                        if let Some(o) = self.p.overlays.iter_mut().find(|o| o.id == segment.id) {
                            o.at_ms = segment.at;
                        }
                        self.refresh();
                        self.error(e);
                    }
                }
            }
            if let Some(index) = self.rail.target.take()
                && let Some(drag) = self.rail.gesture.as_ref()
                && drag.revision == self.revision
                && let Some(segment) = drag.segment
                && self.p.reorder(segment.id, index).is_ok()
            {
                self.select(segment.id, true);
                self.change(true);
            }
            if self.trim_source.take().is_some() {
                self.refresh();
            }
            self.rail.gesture = None;
        }
    }

    // During an edge drag the viewer follows one graded source at native
    // speed. Seeking a single clip avoids rebuilding the movie for each
    // mouse event and lets a user recover previously trimmed-out frames.
    fn preview_trim(&mut self, id: Id, edge: Mode) {
        let Some(clip) = self.p.clips.iter().find(|c| c.id == id) else {
            return;
        };
        let Ok(source) = self.p.media(clip.media) else {
            return;
        };
        let at = if edge == Mode::Left {
            clip.in_ms
        } else {
            clip.out_ms - 1
        };
        if self.trim_source.replace(at).is_none() {
            let mut preview = self.p.clone();
            let mut full = clip.clone();
            full.in_ms = 0;
            full.out_ms = source.duration_ms;
            full.speed = 1.;
            full.volume = 0.;
            full.fade_in_ms = 0;
            full.fade_out_ms = 0;
            preview
                .media
                .retain(|m| m.id == full.media || Some(m.id) == full.grade.lut);
            preview.clips = vec![full];
            preview.overlays.clear();
            preview.sounds.clear();
            // Unused presets can reference LUTs outside this source preview.
            preview.presets.clear();
            self.loading = true;
            self.workers.refresh(&preview, self.quality, self.bypass);
        } else if self.shown && !self.loading {
            self.player.seek(at, false);
        }
    }
}

// Deltas are relative to mouse-down. A change of direction must undo
// any rounding of a feedback anchor by the previous drag sample. Keep
// just the original timing and affected endpoints, never a whole project.
struct VideoTrim {
    index: usize,
    span: Option<FrameSpan>,
    pins: Vec<(usize, Id, Anchor, Option<Anchor>)>,
}

impl VideoTrim {
    fn capture(p: &Project, s: Segment) -> Option<Self> {
        let index = p.clips.iter().position(|c| c.id == s.id)?;
        let pins = p
            .feedback
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let t = &n.target;
                (t.first.item_id == s.id || t.last.is_some_and(|a| a.item_id == s.id))
                    .then_some((i, n.id, t.first, t.last))
            })
            .collect();
        Some(Self {
            index,
            span: p.clips[index].frame_span,
            pins,
        })
    }

    fn adjust(&self, p: &mut Project, s: Segment, mode: Mode, delta: Ms, end: Ms) -> Ms {
        let left = mode == Mode::Left;
        let original = if left { s.at } else { s.at + s.duration - 1 };
        let Some(c) = p.clips.get_mut(self.index).filter(|c| c.id == s.id) else {
            return original;
        };
        (c.in_ms, c.out_ms, c.frame_span) = (s.input, s.output, self.span);
        (c.fade_in_ms, c.fade_out_ms) = s.fades;
        for &(i, id, first, last) in &self.pins {
            if let Some(note) = p.feedback.get_mut(i).filter(|n| n.id == id) {
                note.target.first = first;
                note.target.last = last;
            }
        }
        if delta == 0 {
            return original;
        }
        let retained = if left {
            s.duration - delta
        } else {
            s.duration + delta
        };
        if retained < s.duration {
            // A stretched final source millisecond may occupy several
            // timeline milliseconds. Stop at the nearest encodable mark.
            if s.output - s.input < 2 {
                return original;
            }
            for length in retained.max(1)..s.duration {
                let time = if left {
                    s.at + s.duration - length
                } else {
                    s.at + length
                };
                let mark = p.source_cut(&p.clips[self.index], s.at, time);
                if (left && mark == s.output) || (!left && mark == s.input) {
                    continue;
                }
                if mark <= s.input || mark >= s.output {
                    break;
                }
                return p
                    .trim_video_at(time, left)
                    .map_or(original, |at| if left { at } else { at - 1 });
            }
            return original;
        }

        let max = s
            .media
            .and_then(|id| p.media(id).ok())
            .map_or(DAY, |m| m.duration_ms);
        let c = &mut p.clips[self.index];
        let d = (delta as f64 * s.speed).round() as Ms;
        // The other clips keep their original durations during the drag.
        let available = DAY - (end - s.duration);
        let span = ((available as f64 * s.speed).floor() as Ms).max(s.output - s.input);
        if mode == Mode::Left {
            c.in_ms = (s.input + d).clamp((s.output - span).max(0), s.input);
        } else {
            c.out_ms = (s.output + d).clamp(s.output, max.min(s.input + span));
        }
        // A preserved fractional edge can add a few milliseconds
        // at slow speeds. Stay on the valid side of the project limit.
        if c.duration() > available {
            if mode == Mode::Left {
                c.in_ms = (c.in_ms + 1).min(s.input);
            } else {
                c.out_ms = (c.out_ms - 1).max(s.output);
            }
        }
        if !(1..=available).contains(&c.duration()) {
            (c.in_ms, c.out_ms) = (s.input, s.output);
        }
        (c.fade_in_ms, c.fade_out_ms) = s.fades;
        limit_fades(c.duration(), &mut c.fade_in_ms, &mut c.fade_out_ms);
        if mode == Mode::Left {
            s.at
        } else {
            s.at + c.duration() - 1
        }
    }
}

fn adjust(p: &mut Project, s: Segment, mode: Mode, delta: Ms, end: Ms) -> Ms {
    let max = s
        .media
        .and_then(|id| p.media(id).ok())
        .map_or(DAY, |m| m.duration_ms);
    let limit = end.saturating_sub(1).max(0);
    if let Some(a) = p.sounds.iter_mut().find(|a| a.id == s.id) {
        match mode {
            Mode::Left => {
                let n = delta.clamp(-s.input.min(s.at), s.duration - 1);
                a.in_ms = s.input + n;
                a.at_ms = (s.at + n).min(DAY - 1);
            }
            Mode::Right => {
                // A soundtrack can continue past the end of the movie. A
                // visible handle always starts at the drawn edge.
                let edge = if delta < 0 {
                    s.output.min(s.input + end - s.at)
                } else {
                    s.output
                };
                a.out_ms = (edge + delta).clamp(a.in_ms + 1, max);
            }
            _ => a.at_ms = (s.at + delta).clamp(0, limit),
        }
        (a.fade_in_ms, a.fade_out_ms) = s.fades;
        limit_fades(a.duration(), &mut a.fade_in_ms, &mut a.fade_out_ms);
        return if mode == Mode::Right {
            a.at_ms + a.duration() - 1
        } else {
            a.at_ms
        };
    }
    let gif_length = s
        .media
        .and_then(|id| p.media(id).ok())
        .filter(|m| m.kind == crate::model::Kind::Gif)
        .map(|m| m.duration_ms);
    if let Some(o) = p.overlays.iter_mut().find(|o| o.id == s.id) {
        let previous_start = o.at_ms;
        match mode {
            Mode::Left => {
                let n = delta.clamp(
                    if o.grade.is_some() {
                        (-s.at).max(-s.input)
                    } else {
                        (-s.at).max(s.duration - DAY)
                    },
                    (s.duration - 1).min(DAY - 1 - s.at),
                );
                o.at_ms = s.at + n;
                o.duration_ms = s.duration - n;
                if o.grade.is_some() {
                    o.offset_ms = s.input + n;
                } else if let Some(length) = gif_length {
                    o.offset_ms = (s.input + n).rem_euclid(length);
                }
            }
            Mode::Right => {
                let edge = if delta < 0 {
                    s.duration.min(end - s.at)
                } else {
                    s.duration
                };
                let longest = if o.grade.is_some() {
                    max - s.input
                } else {
                    DAY
                };
                o.duration_ms = (edge + delta).clamp(1, longest);
            }
            Mode::Move if delta == 0 => o.at_ms = s.at,
            _ => o.at_ms = (s.at + delta).clamp(0, limit),
        }
        (o.fade_in_ms, o.fade_out_ms) = s.fades;
        limit_fades(o.duration_ms, &mut o.fade_in_ms, &mut o.fade_out_ms);
        let start = o.at_ms;
        if mode == Mode::Left && o.grade.is_none() {
            p.trim_graphic_notes(s.id, start - previous_start);
        } else if mode == Mode::Right {
            return start + o.duration_ms - 1;
        }
        return start;
    }
    s.at
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let mut p = Project::new("Trim");
        let id = p.import(crate::model::Media {
            id: 0,
            path: std::env::temp_dir().join("source.mp4"),
            kind: crate::model::Kind::Video,
            duration_ms: 15000,
            width: 3840,
            height: 2160,
            fps: 30.,
            has_audio: true,
            prepared: false,
            sample: None,
            music: false,
            freetouse: None,
        });
        p.append(id, 1000, Some(9000)).unwrap();
        p.clips[0].speed = 2.;
        p.clips[0].fade_in_ms = 1000;
        p.clips[0].fade_out_ms = 1000;
        p.add_sound(id, 1000, 2000, Some(13000)).unwrap();
        p
    }

    #[test]
    fn left_trim_of_looping_graphic_preserves_only_visible_notes() -> anyhow::Result<()> {
        use crate::{feedback::Target, model::Kind, store::Store};
        let mut p = project();
        let mut gif = p.media[0].clone();
        gif.kind = Kind::Gif;
        gif.path = std::env::temp_dir().join("sticker.gif");
        gif.duration_ms = 400;
        gif.has_audio = false;
        let gif = p.import(gif);
        let layer = p.add_overlay(Some(gif), None, 0, 1000);
        for t in [100, 300, 900] {
            let note = Target::capture(&p, Some(layer), Some(t), None)?;
            p.comment(note, "This exact loop")?;
        }
        let positions = |p: &Project| {
            p.feedback
                .iter()
                .map(|n| n.target.locate(p).map(|s| s.at_ms))
                .collect::<Vec<_>>()
        };
        let dir = tempfile::tempdir()?;
        let store = Store::new(&dir.path().join("Loop.fjord"))?;
        store.create(p.clone())?;
        let segment = tracks(&p, 300., None)
            .1
            .into_iter()
            .find(|s| s.id == layer)
            .unwrap();
        let initial = p.clone();
        adjust(&mut p, segment, Mode::Left, 200, 4000);
        assert_eq!(p.overlays[0].offset_ms, 200);
        assert_eq!(positions(&p), [None, Some(300), Some(900)]);
        adjust(&mut p, segment, Mode::Left, 600, 4000);
        assert_eq!(p.overlays[0].offset_ms, 200);
        assert_eq!(positions(&p), [None, None, Some(900)]);
        adjust(&mut p, segment, Mode::Left, 0, 4000);
        assert_eq!(p, initial);
        adjust(&mut p, segment, Mode::Left, 200, 4000);
        store.save(1, p)?;
        let mut saved = store.load()?.project;
        assert_eq!(positions(&saved), [None, Some(300), Some(900)]);
        let right = saved.split_item(layer, 500)?;
        assert_eq!(saved.feedback[2].target.first.item_id, right);
        assert_eq!(positions(&saved), [None, Some(300), Some(900)]);
        assert_eq!(store.history(2, false, |_| Ok(()))?.project, initial);
        Ok(())
    }

    #[test]
    #[cfg(windows)]
    fn layer_handle_and_split_use_the_same_source_picture() -> anyhow::Result<()> {
        let mut p = project();
        p.fps_milli = 30000;
        let layer = p.add_overlay(Some(p.media[0].id), None, 67, 170);
        let mut split = p.clone();
        split.split_item(layer, 133)?;
        split.remove(layer)?;
        let segment = tracks(&p, 300., None)
            .1
            .into_iter()
            .find(|s| s.id == layer)
            .unwrap();
        let scale = Scale {
            left: 0.,
            ppms: 1.,
            end: 4000,
        };
        let drag = Gesture::begin(&p, 1, Mode::Left, Some(segment), Pos2::ZERO, scale);
        // The final position must not depend on intermediate pointer events.
        for delta in [40, 103, 0, 66] {
            drag.adjust(&mut p, segment, delta)?;
        }
        let mut expected = split.overlays[0].clone();
        expected.id = layer;
        assert_eq!(p.overlays[0], expected);
        drag.adjust(&mut p, segment, 0)?;
        assert_eq!(p.overlays[0].at_ms, 67);
        assert_eq!(p.overlays[0].offset_ms, 0);
        assert_eq!(p.overlays[0].layer_start, None);
        Ok(())
    }

    #[test]
    fn video_layer_trims_never_run_past_source_or_change_main_track() {
        let mut p = project();
        let old = p.clips.clone();
        let layer = p.add_overlay(Some(p.media[0].id), None, 800, 2500);
        p.overlays[0].offset_ms = 550;
        let segment = tracks(&p, 300., None)
            .1
            .into_iter()
            .find(|s| s.id == layer)
            .unwrap();
        adjust(&mut p, segment, Mode::Left, -3000, 4000);
        assert_eq!(
            (
                p.overlays[0].at_ms,
                p.overlays[0].offset_ms,
                p.overlays[0].duration_ms
            ),
            (250, 0, 3050)
        );
        adjust(&mut p, segment, Mode::Left, 400, 4000);
        assert_eq!(
            (
                p.overlays[0].at_ms,
                p.overlays[0].offset_ms,
                p.overlays[0].duration_ms
            ),
            (1200, 950, 2100)
        );
        adjust(&mut p, segment, Mode::Left, 0, 4000);
        adjust(&mut p, segment, Mode::Right, 50000, 4000);
        assert_eq!(p.overlays[0].duration_ms, 14450);
        assert_eq!(p.clips, old);
        p.validate().unwrap();
    }
    #[test]
    fn dragging_to_a_reviewed_frame_matches_quick_trim_and_round_trips() -> anyhow::Result<()> {
        use crate::feedback::Target;
        let mut p = project();
        p.fps_milli = 30000;
        p.media[0].fps = 60.;
        let clip = &mut p.clips[0];
        clip.in_ms = 0;
        clip.out_ms = 1000;
        clip.speed = 1.;
        clip.fade_in_ms = 50;
        clip.fade_out_ms = 100;
        for (at, to) in [
            (333, None),
            (300, Some(334)),
            (333, Some(501)),
            (330, None),
            (492, None),
        ] {
            p.comment(Target::capture(&p, None, Some(at), to)?, "Here")?;
        }
        for speed in [2., 0.25, 0.42, 0.5, 0.75, 1.125, 1.5, 1.9, 2.25, 3.8, 4.] {
            p.clips[0].speed = speed;
            let at = p.feedback[0].target.locate(&p).unwrap().at_ms;
            if speed == 2. {
                assert_eq!(at, 167);
            }
            let segment = tracks(&p, 300., None).1[0];
            let duration = p.duration();
            for mode in [Mode::Left, Mode::Right] {
                let delta = if mode == Mode::Left {
                    at
                } else {
                    at - duration
                };
                let mut expected = p.clone();
                expected.trim_video_at(at, mode == Mode::Left)?;
                let mut edit = p.clone();
                let baseline = VideoTrim::capture(&edit, segment).unwrap();
                let drag =
                    |edit: &mut Project, d| baseline.adjust(edit, segment, mode, d, duration);
                drag(&mut edit, delta);
                assert_eq!(
                    edit.feedback[0].target.locate(&edit),
                    expected.feedback[0].target.locate(&expected),
                    "speed {speed}, left {}",
                    mode == Mode::Left
                );
                assert_eq!(edit, expected);
                for d in [delta + 4, delta - 3, delta] {
                    drag(&mut edit, d);
                }
                assert_eq!(edit, expected);
                drag(&mut edit, 0);
                assert_eq!(edit, p);
                edit.validate()?;
            }
        }
        Ok(())
    }

    #[test]
    fn dragging_back_restores_fades_and_source_range() {
        let mut p = project();
        let before = p.clone();
        let video = tracks(&p, 200., None).1[0];
        let trim = VideoTrim::capture(&p, video).unwrap();
        trim.adjust(&mut p, video, Mode::Left, 3500, 4000);
        assert_eq!(p.clips[0].in_ms, 8000);
        assert_eq!(p.clips[0].fade_in_ms, 500);
        assert_eq!(p.clips[0].fade_out_ms, 0);
        p.validate().unwrap();
        trim.adjust(&mut p, video, Mode::Left, 0, 4000);
        assert_eq!(p, before);
    }

    #[test]
    fn extending_at_the_duration_limit_preserves_a_saveable_edit() {
        let mut p = project();
        p.media[0].duration_ms = DAY;
        let media = p.media[0].id;
        p.append(media, 0, Some(DAY - 4000)).unwrap();
        let video = tracks(&p, 200., None).1[0];
        let trim = VideoTrim::capture(&p, video).unwrap();
        trim.adjust(&mut p, video, Mode::Right, 500, DAY);
        trim.adjust(&mut p, video, Mode::Left, -500, DAY);
        assert_eq!(p.duration(), DAY);
        p.validate().unwrap();
    }

    #[test]
    fn dragging_a_replaced_song_leaves_the_timeline_unchanged() {
        let mut p = project();
        let mut source = p.media[0].clone();
        source.kind = crate::model::Kind::Audio;
        source.path = source.path.with_file_name("Mangler.mp3");
        source.freetouse = Some(crate::music::Credit {
            track_id: "12345678-beef-4000-8000-123456789012".into(),
            title: "Mangler".into(),
            artists: "Åse".into(),
        });
        source.sample = Some((1234, 5));
        let id = p.import(source);
        p.sounds[0].media = id;
        let sound = tracks(&p, 200., None).1[1];
        let scale = Scale {
            left: 0.,
            ppms: 1.,
            end: p.duration(),
        };
        for mode in [Mode::Move, Mode::Left, Mode::Right] {
            let before = p.sounds.clone();
            let drag = Gesture::begin(&p, 1, mode, Some(sound), Pos2::ZERO, scale);
            assert!(drag.adjust(&mut p, sound, -250).is_err());
            assert_eq!(p.sounds, before);
        }
        p.sounds[0].volume = 0.;
        let drag = Gesture::begin(&p, 1, Mode::Move, Some(sound), Pos2::ZERO, scale);
        drag.adjust(&mut p, sound, -250).unwrap();
        assert_eq!(p.sounds[0].at_ms, 750);
    }

    #[test]
    fn trim_long_music_from_visible_end() {
        let mut p = project();
        let sound = tracks(&p, 200., None).1[1];
        adjust(&mut p, sound, Mode::Right, -500, 4000);
        assert_eq!(p.sounds[0].duration(), 2500);
        adjust(&mut p, sound, Mode::Right, 0, 4000);
        assert_eq!(p.sounds[0].out_ms, 13000);
        p.validate().unwrap();
    }

    #[test]
    fn front_video_stays_on_the_upper_layer_when_moved_in_time() {
        let mut p = project();
        let source = p.media[0].id;
        let back = p.add_overlay(Some(source), None, 0, 1000);
        let front = p.add_overlay(Some(source), None, 500, 1000);
        let lane = |p: &Project, id| {
            tracks(p, 240., None)
                .1
                .iter()
                .find(|item| item.id == id)
                .unwrap()
                .lane
        };
        let upper = lane(&p, front);
        let lower = lane(&p, back);
        assert!(upper < lower);
        p.overlays[1].at_ms = 2000;
        assert_eq!(lane(&p, front), upper);
        assert_eq!(lane(&p, back), lower);
    }

    #[test]
    fn edge_scroll_requires_motion_towards_the_edge_for_timeline_drags() {
        let rows = at(0., 0., 400., 163.);
        for side in [1., -1.] {
            let pos = |y: f32| pos2(210., if side > 0. { y } else { rows.bottom() - y });
            let start = pos(7.);
            for y in [13., 7., 6., 2.] {
                assert_eq!(edge_scroll(rows, start, pos(y)), 0.);
            }
            assert_eq!(edge_scroll(rows, start, pos(1.)), side * 17.);
            assert_eq!(edge_scroll(rows, pos(1.), pos(-5.)), side * 18.);
            assert_eq!(edge_scroll(rows, start, pos(-20.)), 0.);
            // A drag from the library can enter from outside the panel.
            assert_eq!(edge_scroll(rows, pos(-80.), start), side * 11.);
        }
    }

    #[test]
    fn moving_into_an_overlap_keeps_the_row_stable_until_release() {
        let mut p = project();
        let row = p.add_layer();
        let id = p
            .add_overlay_to(row, None, Some("A".into()), 0, 500)
            .unwrap();
        p.add_overlay_to(row, None, Some("B".into()), 600, 500)
            .unwrap();
        let (before, items) = tracks(&p, 240., None);
        let original = items.iter().find(|s| s.id == id).copied().unwrap();
        p.overlays.iter_mut().find(|o| o.id == id).unwrap().at_ms = 700;
        let (during, items) = tracks(&p, 240., Some(original));
        assert_eq!(during.len(), before.len());
        let moving = items.last().unwrap();
        assert_eq!(
            (moving.id, moving.at, moving.lane),
            (id, 700, original.lane)
        );
        assert_eq!(tracks(&p, 240., None).0.len(), before.len() + 1);
    }

    #[test]
    fn overlapping_titles_use_independent_lanes() {
        let mut p = project();
        for start in [0, 700, 800] {
            p.add_overlay(None, Some("A".into()), start, 800);
        }
        let titles: Vec<_> = tracks(&p, 210., None)
            .1
            .into_iter()
            .filter(|s| s.category == Category::Text)
            .map(|s| s.lane)
            .collect();
        assert_eq!(titles, vec![0, 1, 0]);
    }
}
