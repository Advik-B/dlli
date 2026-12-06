//! DockArea: panels as tabs in left, right, bottom and center regions, or floating
//! as Windows (Qt's QMainWindow dock areas with QDockWidgets).
//!
//! - Drag a tab: dropped within five columns of the left/right edge or three rows of
//!   the bottom it docks there; on a region's tab row it joins that region; anywhere
//!   else it floats. A floating window dragged onto a target docks again, and one
//!   that crosses the edge of dlli's window gets a window of its own (see `float`).
//! - The one-cell handles between regions resize in whole cells, 8 cells to half.
//! - Alt+←/→/↓ dock the focused panel to that side, Alt+↑ to the center,
//!   Alt+Shift+F floats it (Alt+F is the File menu), Alt+W closes it,
//!   Ctrl+Tab cycles tabs. A floating panel moves with Alt+Shift+arrows,
//!   resizes with Ctrl+Alt+arrows and folds with Alt+Shift+C.

use egui::{
    Color32, CursorIcon, Id, Key, Modifiers, Order, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2,
};
use serde::{Deserialize, Serialize};

use super::frame::{self, Border, BoxStyle};
use super::grid::{CH, CW, Ink, STROKE_HEAVY, Term, fit_cols, fit_rows, snap, truncate, width};
use super::motion::{self, Ease};
use super::theme::pal;
use super::tokens;

mod float;

pub trait Panel: Copy + Eq + std::hash::Hash + std::fmt::Debug + Send + Sync + 'static {
    fn title(self) -> &'static str;
    fn closable(self) -> bool {
        true
    }
    /// A Nerd Font icon shown before the title.
    fn icon(self) -> Option<char> {
        None
    }
    /// The icon and the title, as tabs and frames show them.
    fn label(self) -> String {
        match self.icon() {
            Some(i) => format!("{i} {}", self.title()),
            None => self.title().to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Right,
    Bottom,
    Center,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Center, Side::Right, Side::Bottom];
    fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Bottom => "bottom",
            Side::Center => "center",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Region<P> {
    pub panels: Vec<P>,
    #[serde(default)]
    pub active: usize,
    /// Columns for left/right, rows for bottom; unused for center.
    #[serde(default)]
    pub size: usize,
}

impl<P: Panel> Region<P> {
    pub fn new(panels: Vec<P>, size: usize) -> Self {
        Self {
            panels,
            active: 0,
            size,
        }
    }
    pub fn active(&self) -> Option<P> {
        self.panels
            .get(self.active.min(self.panels.len().saturating_sub(1)))
            .copied()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Floating<P> {
    pub panel: P,
    /// Position and size in cells, relative to the dock area.
    pub x: i32,
    pub y: i32,
    pub cols: i32,
    pub rows: i32,
    #[serde(default)]
    pub collapsed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout<P> {
    pub left: Region<P>,
    pub right: Region<P>,
    pub bottom: Region<P>,
    pub center: Region<P>,
    pub floating: Vec<Floating<P>>,
}

impl<P: Panel> Layout<P> {
    pub fn region(&self, side: Side) -> &Region<P> {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
            Side::Bottom => &self.bottom,
            Side::Center => &self.center,
        }
    }

    pub fn region_mut(&mut self, side: Side) -> &mut Region<P> {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
            Side::Bottom => &mut self.bottom,
            Side::Center => &mut self.center,
        }
    }

    pub fn side_of(&self, p: P) -> Option<Side> {
        Side::ALL
            .into_iter()
            .find(|&s| self.region(s).panels.contains(&p))
    }

    pub fn is_open(&self, p: P) -> bool {
        self.side_of(p).is_some() || self.floating.iter().any(|f| f.panel == p)
    }

    /// Is `p` the panel you can see in its region (or floating)?
    pub fn is_shown(&self, p: P) -> bool {
        self.floating.iter().any(|f| f.panel == p)
            || Side::ALL
                .into_iter()
                .any(|s| self.region(s).active() == Some(p))
    }

    pub fn remove(&mut self, p: P) {
        for s in Side::ALL {
            let r = self.region_mut(s);
            if let Some(i) = r.panels.iter().position(|&x| x == p) {
                r.panels.remove(i);
                if r.active > i || r.active >= r.panels.len() {
                    r.active = r.active.saturating_sub(1);
                }
            }
        }
        self.floating.retain(|f| f.panel != p);
    }

    pub fn dock(&mut self, p: P, side: Side) {
        self.remove(p);
        let r = self.region_mut(side);
        r.panels.push(p);
        r.active = r.panels.len() - 1;
    }

    pub fn float(&mut self, p: P, x: i32, y: i32, cols: i32, rows: i32) {
        self.remove(p);
        self.floating.push(Floating {
            panel: p,
            x,
            y,
            cols,
            rows,
            collapsed: false,
        });
    }

    /// Makes `p` the visible tab of its region (or brings its window to the front).
    pub fn show(&mut self, p: P) {
        if let Some(s) = self.side_of(p) {
            let r = self.region_mut(s);
            r.active = r.panels.iter().position(|&x| x == p).unwrap_or(0);
        } else if let Some(i) = self.floating.iter().position(|f| f.panel == p) {
            let f = self.floating.remove(i);
            self.floating.push(f);
        }
    }
}

/// Where things are this frame.
struct Geo {
    regions: Vec<(Side, Rect)>,
    handles: Vec<(Side, Rect)>,
}

fn clamp_size(size: usize, total: usize, min: usize) -> usize {
    size.clamp(min, (total / 2).max(min))
}

/// Columns the side regions may share: the centre keeps at least half.
fn side_room(cols: usize, handles: usize) -> usize {
    (cols / 2).saturating_sub(handles)
}

/// The left and right regions' widths, 0 for an empty one. When the two
/// want more than `side_room` (a small window), both give way in
/// proportion, to no less than 8 columns each.
fn side_widths<P: Panel>(l: &Layout<P>, cols: usize) -> (usize, usize) {
    let want = |r: &Region<P>| {
        if r.panels.is_empty() {
            0
        } else {
            clamp_size(r.size, cols, 8)
        }
    };
    let (lw, rw) = (want(&l.left), want(&l.right));
    let room = side_room(cols, usize::from(lw > 0) + usize::from(rw > 0));
    if lw + rw <= room {
        return (lw, rw);
    }
    let fit = |w: usize| {
        if w == 0 {
            0
        } else {
            (w * room / (lw + rw)).max(8)
        }
    };
    (fit(lw), fit(rw))
}

fn geometry<P: Panel>(rect: Rect, l: &Layout<P>) -> Geo {
    let cols = fit_cols(rect.width());
    let rows = fit_rows(rect.height());
    let mut regions = Vec::new();
    let mut handles = Vec::new();
    let x0 = rect.min.x;
    let y0 = rect.min.y;
    let xmax = x0 + cols as f32 * CW;
    let ymax = y0 + rows as f32 * CH;

    let (lw, rw) = side_widths(l, cols);
    let mut mid_l = x0;
    let mut mid_r = xmax;
    if lw > 0 {
        let w = lw as f32 * CW;
        regions.push((
            Side::Left,
            Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x0 + w, ymax)),
        ));
        handles.push((
            Side::Left,
            Rect::from_min_max(Pos2::new(x0 + w, y0), Pos2::new(x0 + w + CW, ymax)),
        ));
        mid_l = x0 + w + CW;
    }
    if rw > 0 {
        let w = rw as f32 * CW;
        regions.push((
            Side::Right,
            Rect::from_min_max(Pos2::new(xmax - w, y0), Pos2::new(xmax, ymax)),
        ));
        handles.push((
            Side::Right,
            Rect::from_min_max(Pos2::new(xmax - w - CW, y0), Pos2::new(xmax - w, ymax)),
        ));
        mid_r = xmax - w - CW;
    }
    let mut center_bottom = ymax;
    if !l.bottom.panels.is_empty() {
        let h = clamp_size(l.bottom.size, rows, 4) as f32 * CH;
        regions.push((
            Side::Bottom,
            Rect::from_min_max(Pos2::new(mid_l, ymax - h), Pos2::new(mid_r, ymax)),
        ));
        // Rows are twice as tall as columns are wide, so a handle row of its
        // own would leave twice the gap the side handles do. The handle is
        // the centre's bottom row instead, where its frame's border runs.
        handles.push((
            Side::Bottom,
            Rect::from_min_max(Pos2::new(mid_l, ymax - h - CH), Pos2::new(mid_r, ymax - h)),
        ));
        center_bottom = ymax - h;
    }
    regions.push((
        Side::Center,
        Rect::from_min_max(Pos2::new(mid_l, y0), Pos2::new(mid_r, center_bottom)),
    ));
    Geo { regions, handles }
}

/// Regions glide to where the layout puts them: a panel docked, closed or
/// moved, or a side toggled, reflows over `DURATION_BASE` instead of at
/// once. Resizing the window or dragging a handle follows at once.
fn glide(ctx: &egui::Context, id: Id, rect: Rect, mut geo: Geo) -> Geo {
    let rect_id = id.with("geo-rect");
    let last: Option<Rect> = ctx.data(|d| d.get_temp(rect_id));
    let dragging = geo
        .handles
        .iter()
        .any(|(s, _)| ctx.dragged_id() == Some(id.with(("handle", *s))));
    let follow = dragging || last != Some(rect);
    if last != Some(rect) {
        ctx.data_mut(|d| d.insert_temp(rect_id, rect));
    }
    // A side that just opened grows from its outer edge.
    let sides_id = id.with("geo-sides");
    let before: Option<Vec<Side>> = ctx.data(|d| d.get_temp(sides_id));
    let now: Vec<Side> = geo.regions.iter().map(|(s, _)| *s).collect();
    if before.as_ref() != Some(&now) {
        ctx.data_mut(|d| d.insert_temp(sides_id, now));
    }
    let new = |s: Side| before.as_ref().is_some_and(|b| !b.contains(&s));
    let shut = |s: Side, r: Rect| match s {
        Side::Left => Rect::from_min_max(r.min, Pos2::new(r.min.x, r.max.y)),
        Side::Right => Rect::from_min_max(Pos2::new(r.max.x, r.min.y), r.max),
        Side::Bottom => Rect::from_min_max(Pos2::new(r.min.x, r.max.y), r.max),
        Side::Center => r,
    };
    for (key, list) in [("geo", &mut geo.regions), ("geo-handle", &mut geo.handles)] {
        for (side, r) in list.iter_mut() {
            let rid = id.with((key, *side));
            if !follow && new(*side) {
                motion::jump(ctx, rid, shut(*side, *r));
            }
            if follow {
                motion::jump(ctx, rid, *r);
            } else {
                *r = motion::tween(ctx, rid, *r, tokens::DURATION_BASE, Ease::Glide);
            }
        }
    }
    geo
}

#[derive(Clone, Copy, Debug)]
enum DragKind<P> {
    Tab(P),
    Window(P),
}

#[derive(Clone, Copy, Debug)]
struct DragState<P> {
    kind: DragKind<P>,
}

/// Where a drag would land.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Side(Side),
    Float,
}

fn target_at(rect: Rect, geo: &Geo, pos: Pos2) -> Target {
    // Outside the window it floats: in a window of its own.
    if !rect.contains(pos) {
        return Target::Float;
    }
    if pos.x < rect.min.x + 5.0 * CW {
        return Target::Side(Side::Left);
    }
    if pos.x > rect.max.x - 5.0 * CW {
        return Target::Side(Side::Right);
    }
    if pos.y > rect.max.y - 3.0 * CH {
        return Target::Side(Side::Bottom);
    }
    for (side, r) in &geo.regions {
        let tabs = Rect::from_min_size(r.min, Vec2::new(r.width(), CH));
        if tabs.contains(pos) {
            return Target::Side(*side);
        }
    }
    Target::Float
}

fn target_rect<P: Panel>(rect: Rect, geo: &Geo, l: &Layout<P>, t: Side) -> Rect {
    if let Some((_, r)) = geo.regions.iter().find(|(s, _)| *s == t) {
        return *r;
    }
    let w = l.region(t).size.max(8) as f32 * CW;
    match t {
        Side::Left => Rect::from_min_max(rect.min, Pos2::new(rect.min.x + w, rect.max.y)),
        Side::Right => Rect::from_min_max(Pos2::new(rect.max.x - w, rect.min.y), rect.max),
        Side::Bottom => Rect::from_min_max(
            Pos2::new(rect.min.x, rect.max.y - l.bottom.size.max(4) as f32 * CH),
            rect.max,
        ),
        Side::Center => rect,
    }
}

pub struct DockOut<P> {
    /// The panel that took focus by a click this frame.
    pub focus: Option<P>,
}

/// What a panel body reports back: a scroll position for the thumb on the frame.
#[derive(Default, Clone, Copy)]
pub struct BodyOut {
    pub thumb: Option<(f32, f32)>,
}

/// What the dock tells a panel body as it draws it.
#[derive(Default, Clone, Copy)]
pub struct BodyIn {
    pub focused: bool,
    /// The scroll bar on its frame was pressed or dragged last frame.
    pub seek: Option<frame::Seek>,
}

/// A panel body: `body(ui, panel, rect, input)` draws one panel.
pub type Body<'a, P> = dyn FnMut(&mut Ui, P, Rect, BodyIn) -> BodyOut + 'a;

/// Where a panel's scroll bar leaves its seek for the next frame.
fn seek_id<P: Panel>(panel: P) -> Id {
    Id::unique("dock-seek").with(panel)
}

/// How a panel body is drawn: whether it has the keys, its scroll bar's
/// colour, and how far it sits from where it rests (a tab coming in).
pub(super) struct BodyLook {
    pub focused: bool,
    pub color: Color32,
    pub shift: Vec2,
}

/// Draws a panel's body in `ui`, inside `frame_r`'s box, handing it the
/// seek its scroll bar left last frame, then the scroll bar on the box's
/// right line. Returns whether the bar was pressed.
pub(super) fn draw_body<P: Panel>(
    ui: &mut Ui,
    term: &Term,
    panel: P,
    frame_r: Rect,
    look: BodyLook,
    body: &mut Body<'_, P>,
) -> bool {
    let BodyLook {
        focused,
        color,
        shift,
    } = look;
    let ctx = ui.ctx().clone();
    let sid = seek_id(panel);
    let seek = ctx.data_mut(|d| d.remove_temp::<frame::Seek>(sid));
    // The body only: the box and its scroll bar stay put.
    let inner = frame::inner(frame_r).translate(shift);
    let bo = body(ui, panel, inner, BodyIn { focused, seek });
    let Some(thumb) = bo.thumb else {
        return false;
    };
    // The body was clipped to its inside; the bar is on the frame line.
    ui.set_clip_rect(frame_r);
    let bar = frame::scroll_thumb(
        ui,
        term,
        sid.with("bar"),
        frame_r,
        thumb,
        color,
        pal(&ctx).highlight,
    );
    if let Some(s) = bar.seek {
        ctx.data_mut(|d| d.insert_temp(sid, s));
    }
    bar.pressed
}

/// Lays out and draws the dock. `body` draws one panel.
pub fn dock<P: Panel>(
    ui: &mut Ui,
    rect: Rect,
    layout: &mut Layout<P>,
    focused: Option<P>,
    // Floating panels stay on screen when dlli's window is minimised.
    floats_stay: bool,
    body: &mut Body<'_, P>,
) -> DockOut<P> {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let id = Id::unique("dock");
    let mut out = DockOut { focus: None };
    // Keys first, so the panels are laid out and drawn where they now are.
    keyboard(ui, rect, layout, focused);
    let geo = glide(&ctx, id, rect, geometry(rect, layout));
    let mut drag: Option<DragState<P>> = ctx.data(|d| d.get_temp(id.with("drag")));
    // Esc calls a drag off: the panel stays where it was (a window stays
    // where it has been moved to, but doesn't dock).
    if drag.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<DragState<P>>(id.with("drag")));
        drag = None;
    }

    let ptr = float::Pointer::read(&ctx);
    // Float and close clicks in a tab row wait until every panel is drawn: done
    // at once, the panel would be drawn docked and floating in the same frame.
    let mut float_req: Option<(P, i32, i32)> = None;
    let mut remove_req: Option<P> = None;
    let mut show_req: Option<P> = None;

    // Handles.
    for (side, hr) in &geo.handles {
        let resp = ui.interact(*hr, id.with(("handle", *side)), Sense::drag());
        let vertical = *side != Side::Bottom;
        if resp.hovered() || resp.dragged() {
            ctx.set_cursor_icon(if vertical {
                CursorIcon::ResizeColumn
            } else {
                CursorIcon::ResizeRow
            });
        }
        if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
            // The other side keeps the width it shows, and this one takes
            // at most what's left of the room, so the handle stays under
            // the pointer in a small window too.
            let cols = fit_cols(rect.width());
            let (lw, rw) = side_widths(layout, cols);
            let room = side_room(cols, usize::from(lw > 0) + usize::from(rw > 0));
            match side {
                Side::Left => {
                    let c = ((pos.x - rect.min.x) / CW).round().max(0.0) as usize;
                    if rw > 0 {
                        layout.right.size = rw;
                    }
                    layout.left.size = c.min(room.saturating_sub(rw)).max(8);
                }
                Side::Right => {
                    let c = ((rect.max.x - pos.x) / CW).round().max(0.0) as usize;
                    if lw > 0 {
                        layout.left.size = lw;
                    }
                    layout.right.size = c.min(room.saturating_sub(lw)).max(8);
                }
                Side::Bottom => {
                    layout.bottom.size = ((rect.max.y - pos.y) / CH).round().max(4.0) as usize;
                }
                Side::Center => {}
            }
        }
        let on = resp.hovered() || resp.dragged();
        let t = motion::tween(
            &ctx,
            resp.id,
            if on { 1.0 } else { 0.0 },
            tokens::DURATION_FAST,
            Ease::Linear,
        );
        if t > 0.0 {
            let c = p.accent.gamma_multiply(t);
            let s = Stroke::new(STROKE_HEAVY, c);
            if vertical {
                ui.painter()
                    .vline(hr.center().x, hr.min.y + CH / 2.0..=hr.max.y - CH / 2.0, s);
            } else {
                ui.painter()
                    .hline(hr.min.x + CW / 2.0..=hr.max.x - CW / 2.0, hr.center().y, s);
            }
        }
    }

    // Docked regions.
    for (side, r) in &geo.regions {
        let reg = layout.region(*side).clone();
        let active = reg.active();
        let has_focus = focused.is_some() && reg.panels.contains(&focused.unwrap());
        let term = Term::new(ui.painter().clone());

        let since = motion::since(&ctx, id.with(("reveal", *side)), 1);
        let reveal = motion::progress(&ctx, since, 0.0, tokens::DURATION_SLOW, Ease::InOut);
        let border = if reg.panels.is_empty() {
            Border::Dashed
        } else {
            Border::Rounded
        };
        let color = motion::tween(
            &ctx,
            id.with(("frame", *side)),
            if has_focus { p.accent } else { p.border },
            tokens::DURATION_BASE,
            Ease::Linear,
        );
        frame::draw(
            &term,
            *r,
            &BoxStyle {
                reveal,
                ..BoxStyle::new(border, color)
            },
        );

        // Tabs in the top border. Those that don't fit go behind a » n
        // chip at the end; the front tab always gets a place.
        let tools_w = 6.0 * CW;
        let mut x = r.min.x + 2.0 * CW;
        let tabs_max = r.max.x - tools_w - CW;
        let tab_w = |p: P| width(&format!(" {} ", p.label())) as f32 * CW;
        let mut shown: Vec<usize> = (0..reg.panels.len()).collect();
        let total: f32 = reg.panels.iter().map(|&p| tab_w(p)).sum();
        if total > tabs_max - x {
            let room = tabs_max - x - 6.0 * CW;
            let mut used = 0.0;
            shown.clear();
            for (i, &p) in reg.panels.iter().enumerate() {
                if used + tab_w(p) > room {
                    break;
                }
                used += tab_w(p);
                shown.push(i);
            }
            if let Some(&front) = reg.panels.get(reg.active)
                && !shown.contains(&reg.active)
            {
                while used + tab_w(front) > room
                    && let Some(last) = shown.pop()
                {
                    used -= tab_w(reg.panels[last]);
                }
                shown.push(reg.active);
            }
        }
        let hidden: Vec<usize> = (0..reg.panels.len())
            .filter(|i| !shown.contains(i))
            .collect();
        for &i in &shown {
            let panel = reg.panels[i];
            let label = format!(" {} ", panel.label());
            let w = (width(&label) as f32 * CW).min((tabs_max - x).max(0.0));
            if w < 3.0 * CW {
                break;
            }
            // A tab slides to its place: when one beside it closes or moves,
            // the rest close up instead of jumping.
            let tx = motion::tween(
                &ctx,
                id.with(("tab-x", Id::unique(panel).value())),
                x - r.min.x,
                tokens::DURATION_FAST,
                Ease::Glide,
            );
            let tr = Rect::from_min_size(Pos2::new(r.min.x + tx, r.min.y), Vec2::new(w, CH));
            let resp = ui.interact(tr, id.with(("tab", *side, i)), Sense::click_and_drag());
            if resp.clicked() {
                layout.region_mut(*side).active = i;
                out.focus = Some(panel);
            }
            if resp.drag_started() {
                ctx.data_mut(|d| {
                    d.insert_temp(
                        id.with("drag"),
                        DragState {
                            kind: DragKind::Tab(panel),
                        },
                    )
                });
            }
            let is_on = active == Some(panel);
            let dragging =
                matches!(drag, Some(DragState { kind: DragKind::Tab(dp) }) if dp == panel);
            let target_c = if dragging {
                p.highlight
            } else if is_on || resp.hovered() {
                p.fg
            } else {
                p.fg_muted
            };
            let c = motion::tween(
                &ctx,
                resp.id.with("c"),
                target_c,
                tokens::DURATION_FAST,
                Ease::Linear,
            );
            term.fill(tr, p.bg);
            let mut ink = Ink::new(c);
            if is_on {
                ink = ink.bold();
            }
            let text = truncate(&label, (w / CW) as usize);
            term.text(tr.min, &text, ink);
            x += w;
        }
        if !hidden.is_empty() {
            let label = format!(" » {} ", hidden.len());
            let cr = Rect::from_min_size(
                Pos2::new(x, r.min.y),
                Vec2::new(width(&label) as f32 * CW, CH),
            );
            let resp = ui.interact(cr, id.with(("more", *side)), Sense::click());
            term.fill(cr, p.bg);
            term.text(
                cr.min,
                &label,
                Ink::new(if resp.hovered() { p.fg } else { p.fg_muted }),
            );
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            let menu_id = id.with(("more-menu", *side));
            if !super::menubar::context_menu_open::<P>(&ctx, menu_id) {
                super::widgets::tooltip(&ctx, &resp, "More tabs");
            }
            let open = resp.clicked().then(|| {
                let items = hidden
                    .iter()
                    .map(|&i| {
                        let it = super::menubar::Item::new(reg.panels[i].title(), reg.panels[i]);
                        match reg.panels[i].icon() {
                            Some(c) => it.icon(c),
                            None => it,
                        }
                    })
                    .collect();
                (Pos2::new(cr.min.x, cr.max.y), items)
            });
            if let Some(panel) = super::menubar::context_menu(&ctx, menu_id, open) {
                show_req = Some(panel);
            }
        }

        // Tools for the active panel: ⊡ float, × close.
        if let Some(panel) = active {
            let tx = r.max.x - tools_w;
            term.fill(
                Rect::from_min_size(Pos2::new(tx, r.min.y), Vec2::new(tools_w - 2.0 * CW, CH)),
                p.bg,
            );
            let float_r = Rect::from_min_size(Pos2::new(tx + CW, r.min.y), Vec2::new(CW, CH));
            let close_r = Rect::from_min_size(Pos2::new(tx + 3.0 * CW, r.min.y), Vec2::new(CW, CH));
            let fr = ui.interact(
                float_r.expand(2.0),
                id.with(("float", *side)),
                Sense::click(),
            );
            term.text(
                float_r.min,
                "⊡",
                Ink::new(if fr.hovered() {
                    p.highlight
                } else {
                    p.fg_muted
                }),
            );
            super::widgets::tooltip(&ctx, &fr, "Float  alt+shift+f");
            if fr.clicked() {
                let fx = ((r.min.x - rect.min.x) / CW) as i32 + 4;
                let fy = ((r.min.y - rect.min.y) / CH) as i32 + 2;
                float_req = Some((panel, fx, fy));
                out.focus = Some(panel);
            }
            if panel.closable() {
                let cr = ui.interact(
                    close_r.expand(2.0),
                    id.with(("close", *side)),
                    Sense::click(),
                );
                term.text(
                    close_r.min,
                    "×",
                    Ink::new(if cr.hovered() { p.error } else { p.fg_muted }),
                );
                super::widgets::tooltip(&ctx, &cr, "Close  alt+w");
                if cr.clicked() {
                    remove_req = Some(panel);
                }
            }
        }

        let inner = frame::inner(*r);
        match active {
            Some(panel) => {
                // A press anywhere in the body focuses the panel, unless a
                // float or popup lies over that spot. The body's own widgets
                // cover it, so ask the pointer, not a widget's hover.
                let layer = ui.layer_id();
                let press = ctx.input(|i| {
                    i.pointer
                        .any_pressed()
                        .then_some(i.pointer.interact_pos())
                        .flatten()
                });
                let pressed_here = press.is_some_and(|p| {
                    inner.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l == layer)
                });
                if pressed_here {
                    out.focus = Some(panel);
                }
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(inner)
                        .id_salt(("dockbody", *side)),
                );
                child.set_clip_rect(inner);
                let mut c2 = child;
                // Another tab's content comes in from the side it was on.
                let key = Id::unique(panel).value();
                let idx = reg.active as f32;
                let last_id = id.with(("tab-last", *side));
                let last: Option<(u64, f32)> = ctx.data(|d| d.get_temp(last_id));
                let dir = match last {
                    Some((k, at)) if k != key => (idx - at).signum(),
                    _ => 0.0,
                };
                ctx.data_mut(|d| d.insert_temp(last_id, (key, idx)));
                let (shift, shown) = motion::shift(&ctx, id.with(("tab-shift", *side)), key, dir);
                if reveal * shown < 1.0 {
                    c2.multiply_opacity(reveal * shown);
                    ctx.request_repaint();
                }
                let color = if has_focus { p.accent } else { p.fg_muted };
                let pressed = draw_body(
                    &mut c2,
                    &term,
                    panel,
                    *r,
                    BodyLook {
                        focused: focused == Some(panel),
                        color,
                        shift,
                    },
                    body,
                );
                if pressed {
                    out.focus = Some(panel);
                }
            }
            None => {
                term.text_center(inner, "Drop a panel here", Ink::new(p.fg_faint));
            }
        }
    }

    // Floating windows, back to front.
    let reqs = float::floats(
        &ctx,
        id,
        rect,
        &geo,
        layout,
        focused,
        ptr,
        floats_stay,
        body,
        &mut out,
    );
    if let Some(fi) = reqs.to_front
        && fi + 1 != layout.floating.len()
    {
        let f = layout.floating.remove(fi);
        layout.floating.push(f);
    }
    if let Some((panel, side)) = reqs.dock {
        layout.dock(panel, side);
        out.focus = Some(panel);
    }
    if let Some(panel) = reqs.close {
        layout.remove(panel);
    }
    if let Some(panel) = show_req {
        layout.show(panel);
        out.focus = Some(panel);
    }
    if let Some((panel, x, y)) = float_req {
        // Near the panel, but inside dlli's window: across its edge a float
        // becomes a window of its own, which ⊡ shouldn't do.
        let (cols, rows) = (
            fit_cols(rect.width()) as i32,
            fit_rows(rect.height()) as i32,
        );
        let (w, h) = (40.min(cols - 2).max(20), 14.min(rows - 2).max(4));
        let x = x.clamp(0, (cols - w).max(0));
        let y = y.clamp(0, (rows - h).max(0));
        layout.float(panel, x, y, w, h);
    }
    if let Some(panel) = remove_req {
        layout.remove(panel);
    }

    // Dragging a tab or window: show the target and a ghost; drop on release.
    if let Some(d) = drag {
        let released = !ptr.down;
        let pos = ptr.pos.unwrap_or(rect.center());
        let target = target_at(rect, &geo, pos);
        let (panel, is_tab) = match d.kind {
            DragKind::Tab(p) => (p, true),
            DragKind::Window(p) => (p, false),
        };
        let layer = egui::LayerId::new(Order::Tooltip, id.with("ghost"));
        // The drag preview fades in, and out when it's dropped.
        crate::tui::presence::keep(
            &ctx,
            layer,
            crate::tui::presence::Look::slide(Vec2::ZERO, crate::tui::presence::Exit::Fade).fast(),
        );
        let term = Term::new(ctx.layer_painter(layer));
        let hint = match target {
            Target::Side(s) => format!("dock {}", s.name()),
            Target::Float => "float".to_owned(),
        };
        if let Target::Side(s) = target {
            // The outline glides from spot to spot as the pointer moves.
            let tr = motion::tween(
                &ctx,
                id.with("drop-target"),
                target_rect(rect, &geo, layout, s),
                tokens::DURATION_FAST,
                Ease::Glide,
            );
            term.painter
                .rect_filled(frame::lines(tr), 4.0, p.highlight.gamma_multiply(0.12));
            frame::draw(&term, tr, &BoxStyle::new(Border::Rounded, p.highlight));
            term.text_center(tr, &hint, Ink::new(p.highlight).bold());
        }
        if is_tab {
            let cols = width(&panel.label()).max(width(&hint)) + 6;
            let gr = Rect::from_min_size(
                pos + Vec2::new(CW, CH / 2.0),
                Vec2::new(cols as f32 * CW, 3.0 * CH),
            );
            frame::draw(
                &term,
                gr,
                &BoxStyle {
                    fill: p.bg,
                    elevated: Some(p.shadow_overlay),
                    ..BoxStyle::new(Border::Rounded, p.highlight)
                },
            );
            term.text(
                gr.min + Vec2::new(2.0 * CW, CH),
                &panel.label(),
                Ink::new(p.fg).bold(),
            );
            term.text_right(
                Pos2::new(gr.max.x - 2.0 * CW, gr.min.y + CH),
                &hint,
                Ink::new(p.highlight),
            );
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        }
        if released {
            if is_tab {
                match target {
                    Target::Side(s) => layout.dock(panel, s),
                    Target::Float => {
                        let cell = snap(pos - rect.min.to_vec2());
                        layout.float(panel, (cell.x / CW) as i32, (cell.y / CH) as i32, 40, 14);
                    }
                }
                out.focus = Some(panel);
            }
            ctx.data_mut(|d| d.remove::<DragState<P>>(id.with("drag")));
        }
    }
    out
}

fn keyboard<P: Panel>(ui: &Ui, rect: Rect, layout: &mut Layout<P>, focused: Option<P>) {
    let Some(panel) = focused else { return };
    // A floating panel moves a cell at a time with Alt+Shift+arrows, grows
    // and shrinks with Ctrl+Alt+arrows, and folds with Alt+Shift+C. These go
    // first: Alt+arrow would take Alt+Shift+arrow too.
    if let Some(fi) = layout.floating.iter().position(|f| f.panel == panel) {
        let arrows = |i: &mut egui::InputState, m: Modifiers| {
            let mut v = (0, 0);
            for (k, d) in [
                (Key::ArrowLeft, (-1, 0)),
                (Key::ArrowRight, (1, 0)),
                (Key::ArrowUp, (0, -1)),
                (Key::ArrowDown, (0, 1)),
            ] {
                if i.consume_key(m, k) {
                    v = (v.0 + d.0, v.1 + d.1);
                }
            }
            v
        };
        let (mv, size, fold) = ui.input_mut(|i| {
            (
                arrows(i, Modifiers::ALT | Modifiers::SHIFT),
                arrows(i, Modifiers::CTRL | Modifiers::ALT),
                i.consume_key(Modifiers::ALT | Modifiers::SHIFT, Key::C),
            )
        });
        let f = &mut layout.floating[fi];
        f.x += mv.0;
        f.y += mv.1;
        f.cols = (f.cols + size.0).clamp(20, 400);
        f.rows = (f.rows + size.1).clamp(4, 200);
        if fold {
            f.collapsed = !f.collapsed;
        }
    }
    // Alt+arrow exactly: with Shift it moves a float, not the panel.
    let (l, r, d, u, f, w, tab) = ui.input_mut(|i| {
        (
            !i.modifiers.shift && i.consume_key(Modifiers::ALT, Key::ArrowLeft),
            !i.modifiers.shift && i.consume_key(Modifiers::ALT, Key::ArrowRight),
            !i.modifiers.shift && i.consume_key(Modifiers::ALT, Key::ArrowDown),
            !i.modifiers.shift && i.consume_key(Modifiers::ALT, Key::ArrowUp),
            i.consume_key(Modifiers::ALT | Modifiers::SHIFT, Key::F),
            i.consume_key(Modifiers::ALT, Key::W),
            i.consume_key(Modifiers::CTRL, Key::Tab),
        )
    });
    let to = [
        (l, Side::Left),
        (r, Side::Right),
        (d, Side::Bottom),
        (u, Side::Center),
    ]
    .into_iter()
    .find(|(k, _)| *k)
    .map(|(_, s)| s);
    if let Some(s) = to {
        layout.dock(panel, s);
    }
    if f {
        let x = (fit_cols(rect.width()) / 4) as i32;
        let y = (fit_rows(rect.height()) / 4) as i32;
        layout.float(panel, x, y, 40, 14);
    }
    if w && panel.closable() {
        layout.remove(panel);
    }
    if tab && let Some(s) = layout.side_of(panel) {
        let reg = layout.region_mut(s);
        reg.active = (reg.active + 1) % reg.panels.len().max(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
    enum T {
        A,
        B,
        C,
    }
    impl Panel for T {
        fn title(self) -> &'static str {
            "t"
        }
    }

    fn layout() -> Layout<T> {
        Layout {
            left: Region::new(vec![T::A], 26),
            right: Region::new(vec![], 30),
            bottom: Region::new(vec![T::C], 8),
            center: Region::new(vec![T::B], 0),
            floating: vec![],
        }
    }

    #[test]
    fn outside_the_window_floats() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0 * CW, 40.0 * CH));
        let geo = geometry(rect, &layout());
        let left = Pos2::new(2.0 * CW, 10.0 * CH);
        assert_eq!(target_at(rect, &geo, left), Target::Side(Side::Left));
        let beyond = Pos2::new(-30.0 * CW, 10.0 * CH);
        assert_eq!(target_at(rect, &geo, beyond), Target::Float);
    }

    #[test]
    fn dock_moves_between_regions() {
        let mut l = layout();
        l.dock(T::A, Side::Right);
        assert_eq!(l.side_of(T::A), Some(Side::Right));
        assert!(l.left.panels.is_empty());
        l.float(T::A, 1, 1, 40, 10);
        assert_eq!(l.side_of(T::A), None);
        assert!(l.is_open(T::A) && l.is_shown(T::A));
        l.remove(T::A);
        assert!(!l.is_open(T::A));
    }

    /// At 80 columns, sides that asked for 35 and 30 leave the centre half.
    #[test]
    fn a_small_window_keeps_half_for_the_centre() {
        let mut l = layout();
        l.left.size = 35;
        l.right = Region::new(vec![T::C], 30);
        l.bottom.panels.clear();
        let width = |cols: f32| {
            let g = geometry(
                Rect::from_min_size(Pos2::ZERO, Vec2::new(cols * CW, 24.0 * CH)),
                &l,
            );
            let w = |s| g.regions.iter().find(|(x, _)| *x == s).unwrap().1.width() / CW;
            (w(Side::Left), w(Side::Right), w(Side::Center))
        };
        let (lw, rw, cw) = width(80.0);
        assert!(cw >= 40.0, "{lw} {rw} {cw}");
        assert!(lw > rw && rw >= 8.0, "{lw} {rw}");
        // With room to spare, each side is as wide as it asked.
        assert_eq!(width(200.0), (35.0, 30.0, 133.0));
    }

    #[test]
    fn geometry_is_on_the_grid() {
        let l = layout();
        let g = geometry(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 540.0)), &l);
        for (_, r) in g.regions.iter().chain(g.handles.iter()) {
            assert_eq!(r.min.x % CW, 0.0);
            assert_eq!(r.max.x % CW, 0.0);
            assert_eq!(r.min.y % CH, 0.0);
            assert_eq!(r.max.y % CH, 0.0);
        }
    }
}
