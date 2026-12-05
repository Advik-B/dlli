//! DockArea: panels as tabs in left, right, bottom and center regions, or floating
//! as Windows (Qt's QMainWindow dock areas with QDockWidgets).
//!
//! - Drag a tab: dropped within five columns of the left/right edge or three rows of
//!   the bottom it docks there; on a region's tab row it joins that region; anywhere
//!   else it floats. A floating window dragged onto a target docks again.
//! - The one-cell handles between regions resize in whole cells, 8 cells to half.
//! - Alt+←/→/↓ dock the focused panel to that side, Alt+↑ to the center,
//!   Alt+F floats it, Alt+W closes it, Ctrl+Tab cycles tabs.

use egui::{
    Area, CursorIcon, Id, Key, Modifiers, Order, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2,
};
use serde::{Deserialize, Serialize};

use super::frame::{self, Border, BoxStyle};
use super::grid::{CH, CW, Ink, STROKE_HEAVY, Term, fit_cols, fit_rows, snap, truncate, width};
use super::motion::{self, Ease};
use super::theme::pal;
use super::tokens;

pub trait Panel: Copy + Eq + std::hash::Hash + std::fmt::Debug + Send + Sync + 'static {
    fn title(self) -> &'static str;
    fn closable(self) -> bool {
        true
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

fn geometry<P: Panel>(rect: Rect, l: &Layout<P>) -> Geo {
    let cols = fit_cols(rect.width());
    let rows = fit_rows(rect.height());
    let mut regions = Vec::new();
    let mut handles = Vec::new();
    let x0 = rect.min.x;
    let y0 = rect.min.y;
    let xmax = x0 + cols as f32 * CW;
    let ymax = y0 + rows as f32 * CH;

    let mut mid_l = x0;
    let mut mid_r = xmax;
    if !l.left.panels.is_empty() {
        let w = clamp_size(l.left.size, cols, 8) as f32 * CW;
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
    if !l.right.panels.is_empty() {
        let w = clamp_size(l.right.size, cols, 8) as f32 * CW;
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
        handles.push((
            Side::Bottom,
            Rect::from_min_max(Pos2::new(mid_l, ymax - h - CH), Pos2::new(mid_r, ymax - h)),
        ));
        center_bottom = ymax - h - CH;
    }
    regions.push((
        Side::Center,
        Rect::from_min_max(Pos2::new(mid_l, y0), Pos2::new(mid_r, center_bottom)),
    ));
    Geo { regions, handles }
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

/// Lays out and draws the dock. `body(ui, panel, rect, focused)` draws one panel.
pub fn dock<P: Panel>(
    ui: &mut Ui,
    rect: Rect,
    layout: &mut Layout<P>,
    focused: Option<P>,
    body: &mut dyn FnMut(&mut Ui, P, Rect, bool) -> BodyOut,
) -> DockOut<P> {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let id = Id::unique("dock");
    let mut out = DockOut { focus: None };
    let geo = geometry(rect, layout);
    let drag: Option<DragState<P>> = ctx.data(|d| d.get_temp(id.with("drag")));

    keyboard(ui, rect, layout, focused);
    // Float and close clicks in a tab row wait until every panel is drawn: done
    // at once, the panel would be drawn docked and floating in the same frame.
    let mut float_req: Option<(P, i32, i32)> = None;
    let mut remove_req: Option<P> = None;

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
            let r = layout.region_mut(*side);
            r.size = match side {
                Side::Left => ((pos.x - rect.min.x) / CW).round().max(8.0) as usize,
                Side::Right => ((rect.max.x - pos.x) / CW).round().max(8.0) as usize,
                Side::Bottom => ((rect.max.y - pos.y) / CH).round().max(4.0) as usize,
                Side::Center => r.size,
            };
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

        // Tabs in the top border.
        let tools_w = 6.0 * CW;
        let mut x = r.min.x + 2.0 * CW;
        let tabs_max = r.max.x - tools_w - CW;
        for (i, &panel) in reg.panels.iter().enumerate() {
            let label = format!(" {} ", panel.title());
            let w = (width(&label) as f32 * CW).min((tabs_max - x).max(0.0));
            if w < 3.0 * CW {
                break;
            }
            let tr = Rect::from_min_size(Pos2::new(x, r.min.y), Vec2::new(w, CH));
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
            let shown = truncate(&label, (w / CW) as usize);
            term.text(tr.min, &shown, ink);
            x += w;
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
            super::widgets::tooltip(&ctx, &fr, "float");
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
                super::widgets::tooltip(&ctx, &cr, "close");
                if cr.clicked() {
                    remove_req = Some(panel);
                }
            }
        }

        let inner = frame::inner(*r);
        match active {
            Some(panel) => {
                let hit = ui.interact(inner, id.with(("body", *side)), Sense::hover());
                if hit.hovered() && ctx.input(|i| i.pointer.any_pressed()) {
                    out.focus = Some(panel);
                }
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(inner)
                        .id_salt(("dockbody", *side)),
                );
                child.set_clip_rect(inner);
                let mut c2 = child;
                if reveal < 1.0 {
                    c2.multiply_opacity(reveal);
                }
                let bo = body(&mut c2, panel, inner, focused == Some(panel));
                if let Some((s, l)) = bo.thumb {
                    frame::scroll_thumb(
                        &term,
                        *r,
                        s,
                        l,
                        if has_focus { p.accent } else { p.fg_muted },
                    );
                }
            }
            None => {
                term.text_center(inner, "Drop a panel here", Ink::new(p.fg_faint));
            }
        }
    }

    // Floating windows, back to front.
    let n_float = layout.floating.len();
    let mut to_front = None;
    let mut dock_req: Option<(P, Side)> = None;
    let mut close_req = None;
    for fi in 0..n_float {
        let f = layout.floating[fi].clone();
        let wid = id.with(("win", format!("{:?}", f.panel)));
        let front = fi + 1 == n_float;
        let target_px = rect.min + Vec2::new(f.x as f32 * CW, f.y as f32 * CH);
        let drag_px: Option<Pos2> = ctx.data(|d| d.get_temp(wid.with("dragpos")));
        let resize_px: Option<Vec2> = ctx.data(|d| d.get_temp(wid.with("resize")));
        let shown_pos = motion::tween(
            &ctx,
            wid.with("pos"),
            drag_px.unwrap_or(target_px),
            if drag_px.is_some() {
                0.0
            } else {
                tokens::DURATION_FAST
            },
            Ease::Snap,
        );
        let full = resize_px.unwrap_or(Vec2::new(f.cols as f32 * CW, f.rows as f32 * CH));
        let size = if f.collapsed {
            Vec2::new(full.x, 2.0 * CH)
        } else {
            full
        };
        let wr = Rect::from_min_size(shown_pos, size);

        let area = Area::new(wid)
            .order(Order::Middle)
            .fixed_pos(wr.min)
            .show(&ctx, |ui| {
                let bg_resp = ui.allocate_rect(Rect::from_min_size(wr.min, size), Sense::click());
                if bg_resp.clicked() || bg_resp.drag_started() {
                    to_front = Some(fi);
                    out.focus = Some(f.panel);
                }
                let term = Term::new(ui.painter().clone());
                let dragging = drag_px.is_some() || resize_px.is_some();
                let color = if dragging {
                    p.highlight
                } else if front {
                    p.accent
                } else {
                    p.border
                };
                frame::draw(
                    &term,
                    wr,
                    &BoxStyle {
                        fill: p.bg,
                        elevated: Some(p.shadow_overlay),
                        ..BoxStyle::new(Border::Rounded, color)
                    },
                );

                // Title row: drag to move, double-click or ▾ to collapse, × to close.
                let title_r = Rect::from_min_size(wr.min, Vec2::new(wr.width(), CH));
                let tr = ui.interact(title_r, wid.with("title"), Sense::click_and_drag());
                if tr.double_clicked() {
                    layout.floating[fi].collapsed = !f.collapsed;
                }
                if tr.dragged()
                    && let Some(pos) = tr.interact_pointer_pos()
                {
                    let grab: Vec2 =
                        ctx.data(|d| d.get_temp(wid.with("grab")))
                            .unwrap_or_else(|| {
                                let g = pos - wr.min;
                                ctx.data_mut(|d| d.insert_temp(wid.with("grab"), g));
                                g
                            });
                    ctx.data_mut(|d| {
                        d.insert_temp(wid.with("dragpos"), pos - grab);
                        d.insert_temp(
                            id.with("drag"),
                            DragState {
                                kind: DragKind::Window(f.panel),
                            },
                        );
                    });
                    ctx.set_cursor_icon(CursorIcon::Grabbing);
                }
                if tr.drag_stopped() {
                    let at = drag_px.unwrap_or(wr.min);
                    let cell = snap(at - rect.min.to_vec2());
                    let fl = &mut layout.floating[fi];
                    fl.x = (cell.x / CW) as i32;
                    fl.y = ((cell.y / CH) as i32).max(0);
                    ctx.data_mut(|d| {
                        d.remove::<Pos2>(wid.with("dragpos"));
                        d.remove::<Vec2>(wid.with("grab"));
                    });
                    if let Some(pos) = ctx.pointer_latest_pos()
                        && let Target::Side(s) = target_at(rect, &geo, pos)
                    {
                        dock_req = Some((f.panel, s));
                    }
                }

                let arrow = if f.collapsed { "▸" } else { "▾" };
                let label = truncate(
                    &format!("{arrow} {}", f.panel.title()),
                    ((wr.width() / CW) as usize).saturating_sub(8),
                );
                let tink = if front {
                    Ink::new(p.fg).bold()
                } else {
                    Ink::new(p.fg_muted)
                };
                frame::title(&term, wr, &label, tink, p.bg);
                let close_r = Rect::from_min_size(
                    Pos2::new(wr.max.x - 4.0 * CW, wr.min.y),
                    Vec2::new(3.0 * CW, CH),
                );
                term.fill(close_r, p.bg);
                let cr = ui.interact(close_r, wid.with("close"), Sense::click());
                term.text(
                    close_r.min + Vec2::new(CW, 0.0),
                    "×",
                    Ink::new(if cr.hovered() { p.error } else { p.fg_muted }),
                );
                if cr.clicked() && f.panel.closable() {
                    close_req = Some(f.panel);
                }
                let arrow_r = Rect::from_min_size(
                    Pos2::new(wr.min.x + 3.0 * CW, wr.min.y),
                    Vec2::new(CW, CH),
                );
                if ui
                    .interact(arrow_r, wid.with("collapse"), Sense::click())
                    .clicked()
                {
                    layout.floating[fi].collapsed = !f.collapsed;
                }

                if !f.collapsed {
                    let inner = frame::inner(wr);
                    let mut child =
                        ui.new_child(UiBuilder::new().max_rect(inner).id_salt(("floatbody", fi)));
                    child.set_clip_rect(inner);
                    let bo = body(&mut child, f.panel, inner, focused == Some(f.panel));
                    if let Some((s, l)) = bo.thumb {
                        frame::scroll_thumb(
                            &term,
                            wr,
                            s,
                            l,
                            if front { p.accent } else { p.fg_muted },
                        );
                    }

                    // The resize grip: a heavy stroke over the bottom-right arc.
                    let grip = Rect::from_min_size(
                        wr.max - Vec2::new(2.0 * CW, CH),
                        Vec2::new(2.0 * CW, CH),
                    );
                    let gr = ui.interact(grip, wid.with("grip"), Sense::drag());
                    if gr.hovered() || gr.dragged() {
                        ctx.set_cursor_icon(CursorIcon::ResizeNwSe);
                    }
                    if gr.dragged()
                        && let Some(pos) = gr.interact_pointer_pos()
                    {
                        let sz = (pos - wr.min).max(Vec2::new(20.0 * CW, 5.0 * CH));
                        ctx.data_mut(|d| d.insert_temp(wid.with("resize"), sz));
                    }
                    if gr.drag_stopped()
                        && let Some(sz) = resize_px
                    {
                        layout.floating[fi].cols = (sz.x / CW).round() as i32;
                        layout.floating[fi].rows = (sz.y / CH).round() as i32;
                        ctx.data_mut(|d| d.remove::<Vec2>(wid.with("resize")));
                    }
                    let gc = if gr.hovered() || gr.dragged() {
                        p.highlight
                    } else if front {
                        p.accent
                    } else {
                        p.fg_faint
                    };
                    let l = frame::lines(wr);
                    let s = Stroke::new(STROKE_HEAVY, gc);
                    term.painter.hline(l.max.x - CW..=l.max.x - 4.0, l.max.y, s);
                    term.painter
                        .vline(l.max.x, l.max.y - CH / 2.0..=l.max.y - 4.0, s);
                    term.painter.line_segment(
                        [
                            Pos2::new(l.max.x - 4.0, l.max.y),
                            Pos2::new(l.max.x, l.max.y - 4.0),
                        ],
                        s,
                    );
                }
            });
        if front {
            ctx.move_to_top(area.response.layer_id);
        }
    }
    if let Some(fi) = to_front
        && fi + 1 != layout.floating.len()
    {
        let f = layout.floating.remove(fi);
        layout.floating.push(f);
    }
    if let Some((panel, side)) = dock_req {
        layout.dock(panel, side);
        out.focus = Some(panel);
    }
    if let Some(panel) = close_req {
        layout.remove(panel);
    }
    if let Some((panel, x, y)) = float_req {
        layout.float(panel, x, y, 40, 14);
    }
    if let Some(panel) = remove_req {
        layout.remove(panel);
    }

    // Dragging a tab or window: show the target and a ghost; drop on release.
    if let Some(d) = drag {
        let released = ctx.input(|i| !i.pointer.any_down());
        let pos = ctx.pointer_latest_pos().unwrap_or(rect.center());
        let target = target_at(rect, &geo, pos);
        let (panel, is_tab) = match d.kind {
            DragKind::Tab(p) => (p, true),
            DragKind::Window(p) => (p, false),
        };
        let layer = egui::LayerId::new(Order::Tooltip, id.with("ghost"));
        let term = Term::new(ctx.layer_painter(layer));
        let hint = match target {
            Target::Side(s) => format!("dock {}", s.name()),
            Target::Float => "float".to_owned(),
        };
        if let Target::Side(s) = target {
            let tr = target_rect(rect, &geo, layout, s);
            term.painter
                .rect_filled(frame::lines(tr), 4.0, p.highlight.gamma_multiply(0.12));
            frame::draw(&term, tr, &BoxStyle::new(Border::Rounded, p.highlight));
            term.text_center(tr, &hint, Ink::new(p.highlight).bold());
        }
        if is_tab {
            let cols = width(panel.title()).max(width(&hint)) + 6;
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
                panel.title(),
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
    let (l, r, d, u, f, w, tab) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::ALT, Key::ArrowLeft),
            i.consume_key(Modifiers::ALT, Key::ArrowRight),
            i.consume_key(Modifiers::ALT, Key::ArrowDown),
            i.consume_key(Modifiers::ALT, Key::ArrowUp),
            i.consume_key(Modifiers::ALT, Key::F),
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
