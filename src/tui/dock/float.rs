//! Floating panels. One that fits in dlli's window is drawn there, as an egui
//! Area. Once any of it crosses the window's edge it gets an OS window of its
//! own, the way Dear ImGui's multi-viewports work: an egui viewport, owned by
//! dlli's window so it stays above it, and with no taskbar button. Moving and
//! resizing follow the screen cursor rather than one window's pointer, so a
//! single drag can carry a panel out and back in.
//!
//! When dlli's window is minimised, every floating panel either gets a window
//! of its own and stays where it was on screen, or goes away with dlli
//! (the `floats_stay` setting).

use egui::{
    Area, Color32, Context, CursorIcon, Id, Order, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2,
    ViewportBuilder, ViewportCommand, ViewportId,
};

use super::{
    Body, BodyLook, DockOut, DragKind, DragState, Floating, Geo, Layout, Panel, Side, Target,
    draw_body,
};
use crate::tui::frame::{self, Border, BoxStyle};
use crate::tui::grid::{CH, CW, Ink, RADIUS_OVERLAY, STROKE_HEAVY, Term, snap, truncate};
use crate::tui::motion::{self, Ease};
use crate::tui::theme::pal;
use crate::tui::tokens;
use crate::win;

const MIN: Vec2 = Vec2::new(20.0 * CW, 5.0 * CH);

/// The mouse, read once a frame. Where the OS can tell us, it's read from
/// there: a drag can leave every window we have, and then no window gets
/// pointer events.
#[derive(Clone, Copy)]
pub(super) struct Pointer {
    /// In dlli's window, in points.
    pub pos: Option<Pos2>,
    pub down: bool,
    /// dlli's client area on screen, in physical pixels. Only known where
    /// panels can have windows of their own.
    origin: Option<Pos2>,
    ppp: f32,
    /// dlli's window is minimised. Windows parks it far off screen then, so
    /// `origin` is where it was before.
    minimised: bool,
}

impl Pointer {
    pub fn read(ctx: &Context) -> Self {
        let ppp = ctx.pixels_per_point();
        let minimised = win::minimised() || ctx.input(|i| i.viewport().minimized == Some(true));
        let key = Id::unique("dlli-window-origin");
        let origin = if minimised {
            ctx.data(|d| d.get_temp::<Pos2>(key))
        } else {
            let o = win::client_origin();
            if let Some(o) = o {
                ctx.data_mut(|d| d.insert_temp(key, o));
            }
            o
        };
        if let (Some((c, down)), Some(o)) = (win::cursor(), origin) {
            return Self {
                pos: Some(((c - o) / ppp).to_pos2()),
                down,
                origin: Some(o),
                ppp,
                minimised,
            };
        }
        Self {
            pos: ctx.pointer_latest_pos(),
            down: ctx.input(|i| i.pointer.any_down()),
            origin: None,
            ppp,
            minimised,
        }
    }
}

/// A move or resize in progress, kept from the press until the button is let go.
#[derive(Clone, Copy)]
enum Op {
    /// The cursor's offset from the window's corner.
    Move(Vec2),
    /// The window's far corner's offset from the cursor.
    Resize(Vec2),
}

/// Layout changes the dock makes once every panel is drawn.
pub(super) struct Reqs<P> {
    pub to_front: Option<usize>,
    pub dock: Option<(P, Side)>,
    pub close: Option<P>,
}

/// What a window's frame reports from one frame of input.
#[derive(Default)]
struct WinOut {
    clicked: bool,
    collapse: bool,
    close: bool,
    grab_title: bool,
    grab_grip: bool,
    /// The title and × tabs, which stick up above the box's fill.
    tabs: Vec<Rect>,
}

#[derive(Clone, Copy)]
struct Look {
    front: bool,
    busy: bool,
    native: bool,
    focused: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn floats<P: Panel>(
    ctx: &Context,
    id: Id,
    rect: Rect,
    geo: &Geo,
    layout: &mut Layout<P>,
    focused: Option<P>,
    ptr: Pointer,
    stay: bool,
    body: &mut Body<'_, P>,
    out: &mut DockOut<P>,
) -> Reqs<P> {
    let content = ctx.content_rect();
    let minimised = ptr.minimised;
    // How far dlli's window moved since the last frame, in points.
    let moved = match ptr.origin {
        Some(o) if !minimised => ctx.data_mut(|d| {
            let last = d.get_temp::<Pos2>(id.with("origin"));
            d.insert_temp(id.with("origin"), o);
            last.map(|last| (o - last) / ptr.ppp)
        }),
        _ => None,
    }
    .unwrap_or(Vec2::ZERO);
    let mut reqs = Reqs {
        to_front: None,
        dock: None,
        close: None,
    };
    let n = layout.floating.len();
    for fi in 0..n {
        let panel = layout.floating[fi].panel;
        let wid = id.with(("win", format!("{panel:?}")));
        let op: Option<Op> = ctx.data(|d| d.get_temp(wid.with("op")));

        // A panel with a window of its own stays where it is on screen when
        // dlli's window moves. Its place is kept relative to dlli's window,
        // so it moves the other way: whole cells in the layout, the rest here.
        let mut nudge: Vec2 = ctx
            .data(|d| d.get_temp(wid.with("nudge")))
            .unwrap_or_default();
        let was_native = ctx
            .data(|d| d.get_temp(wid.with("native")))
            .unwrap_or(false);
        let held = was_native && moved != Vec2::ZERO && op.is_none();
        if held {
            nudge -= moved;
            let cells = Vec2::new((nudge.x / CW).trunc(), (nudge.y / CH).trunc());
            let fl = &mut layout.floating[fi];
            fl.x += cells.x as i32;
            fl.y += cells.y as i32;
            nudge -= cells * Vec2::new(CW, CH);
        }

        let f = layout.floating[fi].clone();
        let cells_at = |f: &Floating<P>| rect.min + Vec2::new(f.x as f32 * CW, f.y as f32 * CH);
        let mut at = cells_at(&f) + nudge;
        let mut full = Vec2::new(f.cols as f32 * CW, f.rows as f32 * CH);

        if let (Some(op), Some(c)) = (op, ptr.pos) {
            match op {
                Op::Move(grab) => at = c - grab,
                Op::Resize(grab) => full = (c + grab - at).max(MIN),
            }
        }
        let busy = op.is_some() && ptr.down;
        if busy {
            ctx.request_repaint();
            if matches!(op, Some(Op::Move(_))) {
                ctx.set_cursor_icon(CursorIcon::Grabbing);
            }
        } else if let Some(op) = op {
            // Let go: settle on the grid, or dock if dropped on a target.
            let fl = &mut layout.floating[fi];
            match op {
                Op::Move(_) => {
                    let cell = snap(at - rect.min.to_vec2());
                    fl.x = (cell.x / CW) as i32;
                    fl.y = (cell.y / CH) as i32;
                    at = cells_at(fl);
                    nudge = Vec2::ZERO;
                    if let Some(c) = ptr.pos
                        && !minimised
                        && ctx.data(|d| d.get_temp::<DragState<P>>(id.with("drag")).is_some())
                        && let Target::Side(s) = super::target_at(rect, geo, c)
                    {
                        reqs.dock = Some((f.panel, s));
                    }
                    ctx.data_mut(|d| d.remove::<DragState<P>>(id.with("drag")));
                }
                Op::Resize(_) => {
                    fl.cols = (full.x / CW).round() as i32;
                    fl.rows = (full.y / CH).round() as i32;
                }
            }
            ctx.data_mut(|d| d.remove::<Op>(wid.with("op")));
        }
        ctx.data_mut(|d| d.insert_temp(wid.with("nudge"), nudge));

        let shown = motion::tween(
            ctx,
            wid.with("pos"),
            at,
            if busy || held {
                0.0
            } else {
                tokens::DURATION_FAST
            },
            Ease::Snap,
        );
        let size = if f.collapsed {
            Vec2::new(full.x, 2.0 * CH)
        } else {
            full
        };
        let wr = Rect::from_min_size(shown, size);
        // Minimised, dlli's window isn't on screen to draw a panel in: each
        // one gets a window of its own, or goes away with dlli.
        let native = ptr.origin.is_some()
            && if minimised {
                stay
            } else {
                !content.contains_rect(wr)
            };
        ctx.data_mut(|d| d.insert_temp(wid.with("native"), native));
        let look = Look {
            front: fi + 1 == n,
            busy,
            native,
            focused: focused == Some(f.panel),
        };

        let w = if let (true, Some(origin)) = (look.native, ptr.origin) {
            let title = format!("{} · dlli", f.panel.title());
            // The window is the box, nothing else: Windows cuts it to its
            // shape, without the border and rounding it would add, so it looks
            // just as it does inside dlli's window.
            // The panel draws at its own monitor's scale, which needn't be
            // dlli's: size the window by that, place it by dlli's.
            let fppp: f32 = ctx.data(|d| d.get_temp(wid.with("ppp"))).unwrap_or(ptr.ppp);
            let phys = Rect::from_min_size(origin + wr.min.to_vec2() * ptr.ppp, wr.size() * fppp);
            // Where it was made. The builder keeps saying so, so egui sends no
            // moves of its own: they'd go through logical pixels, and the ones
            // below are physical, like the cursor.
            let made: Rect = ctx.data_mut(|d| {
                *d.get_temp_mut_or_insert_with(wid.with("made"), || {
                    Rect::from_min_size((phys.min.to_vec2() / ptr.ppp).to_pos2(), wr.size())
                })
            });
            let builder = ViewportBuilder::default()
                .with_title(title.clone())
                .with_decorations(false)
                .with_resizable(false)
                .with_taskbar(false)
                .with_active(false)
                .with_position(made.min)
                .with_inner_size(made.size());
            let w = ctx.show_viewport_immediate(ViewportId::from_hash_of(wid), builder, |ui, _| {
                let local = Rect::from_min_size(Pos2::ZERO, wr.size());
                let own = ui.ctx().pixels_per_point();
                ui.ctx().data_mut(|d| d.insert_temp(wid.with("ppp"), own));
                let mut w = window(ui, wid, local, &f, fi, look, body);
                if ui.ctx().input(|i| i.viewport().close_requested()) {
                    if f.panel.closable() {
                        w.close = true;
                    } else {
                        ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
                    }
                }
                w
            });
            // Cut it to what's drawn: the box's fill stops short of the top
            // and bottom edges, and only the tabs reach up there.
            let px = |r: Rect| Rect::from_min_max(r.min * fppp, r.max * fppp);
            let local = Rect::from_min_size(Pos2::ZERO, wr.size());
            win::place_float(
                &title,
                phys,
                px(frame::lines(local).expand(CW / 2.0)),
                RADIUS_OVERLAY * fppp,
                &w.tabs.iter().copied().map(px).collect::<Vec<_>>(),
            );
            w
        } else {
            ctx.data_mut(|d| d.remove::<Rect>(wid.with("made")));
            let area = Area::new(wid)
                .order(Order::Middle)
                .fixed_pos(wr.min)
                .show(ctx, |ui| window(ui, wid, wr, &f, fi, look, body));
            // A panel popped out fades and rises in; docked again, it fades.
            crate::tui::presence::keep(
                ctx,
                area.response.layer_id,
                crate::tui::presence::Look::slide(
                    Vec2::new(0.0, 6.0),
                    crate::tui::presence::Exit::Fade,
                ),
            );
            if look.front {
                ctx.move_to_top(area.response.layer_id);
            }
            area.inner
        };

        if w.clicked {
            reqs.to_front = Some(fi);
            out.focus = Some(f.panel);
        }
        if w.collapse {
            layout.floating[fi].collapsed = !f.collapsed;
        }
        if w.close && f.panel.closable() {
            reqs.close = Some(f.panel);
        }
        if op.is_none()
            && let Some(c) = ptr.pos
        {
            let start = if w.grab_title {
                ctx.data_mut(|d| {
                    d.insert_temp(
                        id.with("drag"),
                        DragState {
                            kind: DragKind::Window(f.panel),
                        },
                    )
                });
                Some(Op::Move(c - wr.min))
            } else if w.grab_grip {
                Some(Op::Resize(wr.max - c))
            } else {
                None
            };
            if let Some(op) = start {
                ctx.data_mut(|d| d.insert_temp(wid.with("op"), op));
            }
        }
    }
    reqs
}

/// One floating window's frame, title row, body and resize grip, in `wr`.
fn window<P: Panel>(
    ui: &mut Ui,
    wid: Id,
    wr: Rect,
    f: &Floating<P>,
    fi: usize,
    look: Look,
    body: &mut Body<'_, P>,
) -> WinOut {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let mut out = WinOut::default();

    let bg = ui.allocate_rect(wr, Sense::click());
    // A press anywhere on the window focuses it, the body's widgets too:
    // they cover `bg`, so ask the pointer.
    let layer = ui.layer_id();
    let press = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then_some(i.pointer.interact_pos())
            .flatten()
    });
    let pressed_here =
        press.is_some_and(|p| wr.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l == layer));
    out.clicked = bg.clicked() || bg.drag_started() || pressed_here;
    let term = Term::new(ui.painter().clone());
    let color = if look.busy {
        p.highlight
    } else if look.focused {
        p.accent
    } else {
        p.border
    };
    frame::draw(
        &term,
        wr,
        &BoxStyle {
            fill: p.bg,
            // An overlay's rounded shape, without its shadow.
            elevated: Some(Color32::TRANSPARENT),
            ..BoxStyle::new(Border::Rounded, color)
        },
    );

    // Title row: drag to move, double-click or ▾ to collapse, × to close
    // (not on a panel that can't be closed).
    let title_r = Rect::from_min_size(wr.min, Vec2::new(wr.width(), CH));
    let tr = ui.interact(title_r, wid.with("title"), Sense::click_and_drag());
    out.collapse = tr.double_clicked();
    out.grab_title = tr.drag_started();

    let arrow = if f.collapsed { "▸" } else { "▾" };
    let label = truncate(
        &format!("{arrow} {}", f.panel.label()),
        ((wr.width() / CW) as usize).saturating_sub(8),
    );
    let tink = if look.front {
        Ink::new(p.fg).bold()
    } else {
        Ink::new(p.fg_muted)
    };
    let title_end = frame::title(&term, wr, &label, tink, p.bg);
    let close_r = Rect::from_min_size(
        Pos2::new(wr.max.x - 4.0 * CW, wr.min.y),
        Vec2::new(3.0 * CW, CH),
    );
    let closable = f.panel.closable();
    out.tabs = vec![Rect::from_min_max(
        wr.min + Vec2::new(2.0 * CW, 0.0),
        Pos2::new(title_end, wr.min.y + CH),
    )];
    if closable {
        out.tabs.push(close_r);
        term.fill(close_r, p.bg);
        let cr = ui.interact(close_r, wid.with("close"), Sense::click());
        term.text(
            close_r.min + Vec2::new(CW, 0.0),
            "×",
            Ink::new(if cr.hovered() { p.error } else { p.fg_muted }),
        );
        out.close = cr.clicked();
    }
    let arrow_r = Rect::from_min_size(Pos2::new(wr.min.x + 3.0 * CW, wr.min.y), Vec2::new(CW, CH));
    let ar = ui.interact(arrow_r, wid.with("collapse"), Sense::click());
    if ar.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if ar.clicked() {
        out.collapse = true;
    }

    if f.collapsed {
        return out;
    }
    let inner = frame::inner(wr);
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt(("floatbody", fi)));
    child.set_clip_rect(inner);
    let color = if look.front { p.accent } else { p.fg_muted };
    draw_body(
        &mut child,
        &term,
        f.panel,
        wr,
        BodyLook {
            focused: look.focused,
            color,
            shift: Vec2::ZERO,
        },
        body,
    );

    // The resize grip: a heavy stroke over the bottom-right arc.
    let grip = Rect::from_min_size(wr.max - Vec2::new(2.0 * CW, CH), Vec2::new(2.0 * CW, CH));
    let gr = ui.interact(grip, wid.with("grip"), Sense::drag());
    if gr.hovered() || gr.dragged() {
        ctx.set_cursor_icon(CursorIcon::ResizeNwSe);
    }
    out.grab_grip = gr.drag_started();
    let gc = if gr.hovered() || gr.dragged() {
        p.highlight
    } else if look.front {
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
    out
}
