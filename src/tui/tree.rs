//! TreeView: `▸`/`▾` on nodes with children, faint guides, a selection bar that
//! glides (`bg-raised`, `selection-bg` with focus), and children sliding in on open.
//!
//! Opening a node grows a gap under it that its children slide into, and
//! the rows below glide down with it. Closing keeps a copy of the children
//! for a moment, fading in a gap that shuts as the rows below glide up.
//!
//! The caller owns the tree and hands over the visible rows already flattened.

use std::sync::Arc;

use egui::{Color32, Key, Modifiers, Pos2, Rect, Stroke, Ui, Vec2};

use super::grid::{CH, CW, Ink, STROKE_LIGHT, Term, truncate};
use super::list::{Fold, ListOpts, ListOut, ListState, list};
use super::motion::{self, Ease};
use super::theme::pal;
use super::tokens::{self, Palette};

#[derive(Clone, Debug)]
pub struct TreeRow {
    pub depth: usize,
    /// `None` for a leaf, `Some(open)` for a node with children.
    pub open: Option<bool>,
    pub icon: Option<(char, Color32)>,
    pub label: String,
    pub ink: Ink,
    /// Muted text after the label: a count, a status word.
    pub suffix: Option<(String, Ink)>,
}

#[derive(Default, Debug)]
pub struct TreeOut {
    pub list: ListOut,
    /// Row whose node should open or close.
    pub toggle: Option<usize>,
}

/// A node that just closed: what its children looked like, as many as fit
/// on screen, for the copy that fades as the gap shuts.
#[derive(Clone)]
struct Closing {
    at: usize,
    rows: Arc<Vec<TreeRow>>,
    when: f64,
}

fn parent_of(rows: &[TreeRow], i: usize) -> Option<usize> {
    let d = rows[i].depth;
    (0..i).rev().find(|&j| rows[j].depth < d)
}

/// The rows after `at` that are inside its subtree.
fn end_of_subtree(rows: &[TreeRow], at: usize) -> usize {
    (at + 1..rows.len())
        .find(|&j| rows[j].depth <= rows[at].depth)
        .unwrap_or(rows.len())
}

/// One row: guides, the ▸/▾ mark, the icon, the label and its suffix.
fn paint_row(t: &Term, r: Rect, row: &TreeRow, lit: bool, p: &Palette) {
    // Guides: a faint │ under each open ancestor.
    for d in 0..row.depth {
        let x = r.min.x + (d * 2) as f32 * CW + CW;
        t.vline(
            x - CW,
            r.min.y,
            r.max.y,
            Stroke::new(STROKE_LIGHT, p.fg_faint),
        );
    }
    let mut x = r.min.x + (row.depth * 2) as f32 * CW + CW;
    let fg = if lit { p.selection_fg } else { row.ink.color };
    let mark = match row.open {
        Some(true) => "▾ ",
        Some(false) => "▸ ",
        None => "  ",
    };
    x = t.text(
        Pos2::new(x, r.min.y),
        mark,
        Ink::new(if lit { p.selection_fg } else { p.fg_muted }),
    );
    if let Some((icon, color)) = row.icon {
        let c = if lit { p.selection_fg } else { color };
        x = t.text(Pos2::new(x, r.min.y), &format!("{icon} "), Ink::new(c));
    }
    let room = ((r.max.x - x) / CW).floor().max(0.0) as usize;
    let label = truncate(&row.label, room.saturating_sub(1));
    x = t.text(Pos2::new(x, r.min.y), &label, row.ink.with_color(fg));
    if let Some((s, ink)) = &row.suffix {
        let room = ((r.max.x - x) / CW).floor() as usize;
        if room > 2 {
            let s = truncate(s, room - 2);
            let c = if lit { p.selection_fg } else { ink.color };
            t.text(Pos2::new(x + CW, r.min.y), &s, ink.with_color(c));
        }
    }
}

pub fn tree(
    ui: &mut Ui,
    rect: Rect,
    rows: &[TreeRow],
    state: &mut ListState,
    opts: ListOpts,
) -> TreeOut {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let n = rows.len();
    let mut out = TreeOut::default();
    let visible = (rect.height() / CH) as usize;

    // Left/Right before the list sees the keys.
    if opts.focused && n > 0 {
        let sel = state.selected.min(n - 1);
        let typing = ctx.egui_wants_keyboard_input();
        let (right, left, space) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowRight)
                    || (!typing && i.consume_key(Modifiers::NONE, Key::L)),
                i.consume_key(Modifiers::NONE, Key::ArrowLeft)
                    || (!typing && i.consume_key(Modifiers::NONE, Key::H)),
                !typing && i.consume_key(Modifiers::NONE, Key::Space),
            )
        });
        match rows[sel].open {
            Some(false) if right => out.toggle = Some(sel),
            Some(true) if right && sel + 1 < n => state.select(sel + 1, n, visible),
            Some(true) if left => out.toggle = Some(sel),
            _ if left => {
                if let Some(pi) = parent_of(rows, sel) {
                    state.select(pi, n, visible);
                }
            }
            _ => {}
        }
        if space && rows[sel].open.is_some() {
            out.toggle = Some(sel);
        }
    }

    // Children of a node that just opened slide in, as the gap they go in
    // grows.
    let opened_id = opts.id.with("opened");
    let closing_id = opts.id.with("closing");
    let opened: Option<(usize, f64)> = ctx.data(|d| d.get_temp(opened_id));
    let now = ctx.input(|i| i.time);
    let opened = opened.filter(|&(at, _)| at < n && rows[at].open == Some(true));
    let subtree_end = opened.map(|(at, _)| end_of_subtree(rows, at)).unwrap_or(0);
    let mut fold = None;
    if let Some((at, when)) = opened {
        let k = motion::progress(
            &ctx,
            (now - when) as f32,
            0.0,
            tokens::DURATION_BASE,
            Ease::Glide,
        );
        if k < 1.0 {
            let len = subtree_end - at - 1;
            let full = len.min(visible) as f32;
            fold = Some(Fold {
                at,
                len,
                gap: k * full,
                full,
            });
        }
    }

    // A node that just closed: its children fade in a gap that shuts.
    let closing: Option<Closing> = ctx
        .data(|d| d.get_temp(closing_id))
        .filter(|c: &Closing| c.at < n && rows[c.at].open == Some(false));
    let mut ghost = None;
    if let Some(c) = &closing {
        let k = motion::progress(
            &ctx,
            (now - c.when) as f32,
            0.0,
            tokens::DURATION_FAST,
            Ease::Glide,
        );
        if k < 1.0 {
            let gap = (1.0 - k) * c.rows.len() as f32;
            fold = Some(Fold {
                at: c.at,
                len: 0,
                gap,
                full: 0.0,
            });
            ghost = Some((c.rows.clone(), gap, 1.0 - k));
        }
    }
    if fold.is_some() {
        ctx.request_repaint();
    }

    let lopts = ListOpts {
        bar_unfocused: p.bg_raised,
        fold,
        ..opts
    };
    let list_out = list(ui, rect, n, state, lopts, |t, r, st| {
        let row = &rows[st.index];
        let mut r = r;
        let mut t = t.clone();
        if let Some((at, when)) = opened
            && st.index > at
            && st.index < subtree_end
        {
            let step = (st.index - at - 1).min(12) as f32 * motion::STAGGER_TREE;
            let k = motion::progress(
                &ctx,
                (now - when) as f32,
                step,
                tokens::DURATION_BASE,
                Ease::Glide,
            );
            t.painter.multiply_opacity(k);
            r = r.translate(Vec2::new(-(1.0 - k) * CW * 2.0, 0.0));
        }
        paint_row(&t, r, row, st.lit, &p);
    });

    // The closed children, fading in what's left of their gap.
    if let (Some((ghost_rows, gap, alpha)), Some(y0)) = (ghost, list_out.fold_y) {
        let clip = Rect::from_min_max(
            Pos2::new(rect.min.x, y0),
            Pos2::new(rect.max.x, y0 + gap * CH),
        )
        .intersect(rect);
        if clip.is_positive() {
            let mut painter = ui.painter_at(clip);
            painter.multiply_opacity(alpha);
            let t = Term::new(painter);
            for (j, row) in ghost_rows.iter().enumerate() {
                let r = Rect::from_min_size(
                    Pos2::new(rect.min.x, y0 + j as f32 * CH),
                    Vec2::new(rect.width(), CH),
                );
                if r.min.y >= clip.max.y {
                    break;
                }
                paint_row(&t, r, row, false, &p);
            }
        }
    }

    if let Some(i) = list_out
        .activated
        .filter(|&i| rows.get(i).is_some_and(|r| r.open.is_some()))
    {
        out.toggle = Some(i);
    }
    // A click on the ▸/▾ mark toggles too.
    if let (Some(i), Some(pos)) = (list_out.clicked, ui.input(|i| i.pointer.interact_pos())) {
        let row = &rows[i];
        let mark_x = rect.min.x + (row.depth * 2) as f32 * CW + CW;
        if row.open.is_some() && pos.x >= mark_x && pos.x < mark_x + 2.0 * CW {
            out.toggle = Some(i);
        }
    }
    match out.toggle.map(|i| (i, rows[i].open)) {
        Some((i, Some(false))) => ctx.data_mut(|d| {
            d.insert_temp(opened_id, (i, now));
            d.remove::<Closing>(closing_id);
        }),
        Some((i, Some(true))) => {
            // Copy what's on screen of the children before they go.
            let end = end_of_subtree(rows, i).min(i + 1 + visible);
            let kept = Closing {
                at: i,
                rows: Arc::new(rows[i + 1..end].to_vec()),
                when: now,
            };
            ctx.data_mut(|d| {
                d.insert_temp(closing_id, kept);
                d.remove::<(usize, f64)>(opened_id);
            });
        }
        _ => {}
    }
    out.list = list_out;
    out
}
