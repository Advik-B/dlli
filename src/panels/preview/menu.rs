//! Menus: `bar` draws the menu as the program shows it, a bar with a dropdown
//! open (point at others to open them), and `items` lists every item with its
//! command ID.

use egui::{Pos2, Rect, Sense, Stroke, Ui, Vec2};

use super::wireframe::mnemonic_text;
use super::{Pane, Previews, about, launch, live_error, open_button, views};
use crate::dlglive;
use crate::pe::res::{self, Menu, MenuItem};
use crate::tui::frame::{self, Border, BoxStyle};
use crate::tui::grid::{CH, CW, Ink, STROKE_LIGHT, Term, fit_cols, truncate, width};
use crate::tui::list::{ListOpts, ListState};
use crate::tui::table::{Col, table};

const VIEWS: &[&str] = &["bar", "items"];

#[derive(Default)]
pub(super) struct State {
    view: usize,
    /// The open dropdowns: a bar item, then the item whose submenu is open at
    /// each level. `None` until the user picks one: the first opens itself.
    pub(super) open: Option<Vec<usize>>,
}

pub(super) fn ui(ui: &mut Ui, pane: &Pane, m: &Menu, st: &mut Previews) {
    let p = &pane.p;
    let x = views(ui, pane, VIEWS, &mut st.menu.view);
    if open_button(ui, pane, x, "open the menus") {
        launch(ui.ctx(), pane, dlglive::Content::Menu(m.clone()), st);
    }
    let all = m.walk();
    let items = all.iter().filter(|(_, it)| !it.separator).count();
    match live_error(st, pane.i) {
        Some(e) => about(pane, &format!("error: {e}"), Ink::new(p.error)),
        None => about(
            pane,
            &format!(
                "{} menu · {} on the bar · {items} items",
                if m.extended { "extended" } else { "classic" },
                m.items.len()
            ),
            Ink::new(p.fg_muted),
        ),
    }
    let view_r = Rect::from_min_max(pane.body.min + Vec2::new(0.0, 2.0 * CH), pane.body.max);
    match VIEWS[st.menu.view] {
        "bar" => bar(ui, pane, view_r, m, st),
        _ => list(ui, pane, view_r, &all, &mut st.table),
    }
}

/// What an item shows, `&` marks kept (so the mnemonic can be underlined).
fn text(it: &MenuItem) -> &str {
    match it.label().0 {
        "" if it.owner_draw => "(drawn by the program)",
        "" => "(no text)",
        t => t,
    }
}

/// The width of [`text`] on screen, without its `&` marks.
fn text_w(it: &MenuItem) -> usize {
    width(&res::mnemonic(text(it)).0)
}

/// Every flag worth knowing, in words.
fn states(it: &MenuItem) -> String {
    let mut v = Vec::new();
    match (it.checked, it.radio) {
        (true, true) => v.push("checked (radio)"),
        (true, false) => v.push("checked"),
        (false, true) => v.push("radio"),
        _ => {}
    }
    for (on, word) in [
        (it.grayed, "grayed"),
        (it.default, "default"),
        (it.column_break, "new column"),
        (it.right, "right"),
        (it.owner_draw, "owner-drawn"),
    ] {
        if on {
            v.push(word);
        }
    }
    v.join(", ")
}

/// Popups in classic menus have no ID; separators never do.
fn id_text(it: &MenuItem) -> String {
    if it.separator || (it.items.is_some() && it.id == 0) {
        "-".into()
    } else {
        it.id.to_string()
    }
}

/// One open dropdown, in cells from the top-left of the content.
struct Drop<'a> {
    items: &'a [MenuItem],
    frame: Rect,
    /// Each item's row, inside the frame.
    rows: Vec<Rect>,
    /// Lines between columns (items that start a new column), as cell x.
    splits: Vec<f32>,
    /// Some item opens a submenu, so every row leaves room for `▸`.
    arrow: bool,
}

impl<'a> Drop<'a> {
    fn new(items: &'a [MenuItem], x: f32, y: f32) -> Self {
        let mut cols: Vec<Vec<usize>> = vec![Vec::new()];
        for (n, it) in items.iter().enumerate() {
            if it.column_break && !cols.last().unwrap().is_empty() {
                cols.push(Vec::new());
            }
            cols.last_mut().unwrap().push(n);
        }
        let arrow = items.iter().any(|it| it.items.is_some());
        let mut rows = vec![Rect::NOTHING; items.len()];
        let mut splits = Vec::new();
        let mut cx = x + 1.0;
        let mut tall = 0;
        for (ci, col) in cols.iter().enumerate() {
            if ci > 0 {
                splits.push(cx);
                cx += 1.0;
            }
            let label = col.iter().map(|&n| text_w(&items[n])).max().unwrap_or(0);
            let key = col
                .iter()
                .map(|&n| width(items[n].label().1))
                .max()
                .unwrap_or(0);
            // pad | mark ␠ | label | ␠␠␠ key | ␠▸ | pad
            let w = 1 + 2 + label + if key > 0 { 3 + key } else { 0 } + 2 * arrow as usize + 1;
            for (r, &n) in col.iter().enumerate() {
                rows[n] = Rect::from_min_size(
                    Pos2::new(cx, y + 1.0 + r as f32),
                    Vec2::new(w as f32, 1.0),
                );
            }
            cx += w as f32;
            tall = tall.max(col.len());
        }
        Drop {
            items,
            frame: Rect::from_min_max(Pos2::new(x, y), Pos2::new(cx + 1.0, y + tall as f32 + 2.0)),
            rows,
            splits,
            arrow,
        }
    }

    fn translate(&mut self, dx: f32) {
        let d = Vec2::new(dx, 0.0);
        self.frame = self.frame.translate(d);
        for r in &mut self.rows {
            *r = r.translate(d);
        }
        for s in &mut self.splits {
            *s += dx;
        }
    }
}

/// The bar's items laid out on lines `cols` wide, from column 1: wrapped like
/// Windows wraps them, right-justified ones at the end of the last line.
fn bar_layout(items: &[MenuItem], cols: f32) -> (Vec<Rect>, f32) {
    let w = |it: &MenuItem| (text_w(it) + 2) as f32;
    let split = items.iter().position(|it| it.right).unwrap_or(items.len());
    let mut out = Vec::with_capacity(items.len());
    let (mut x, mut y) = (1.0, 0.0);
    for it in &items[..split] {
        if x > 1.0 && (x + w(it) > cols || it.column_break) {
            (x, y) = (1.0, y + 1.0);
        }
        out.push(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w(it), 1.0)));
        x += w(it);
    }
    let right: f32 = items[split..].iter().map(w).sum();
    if split < items.len() {
        if x + right > cols && x > 1.0 {
            y += 1.0;
            x = 1.0;
        }
        let mut rx = (cols - right).max(x);
        for it in &items[split..] {
            out.push(Rect::from_min_size(Pos2::new(rx, y), Vec2::new(w(it), 1.0)));
            rx += w(it);
        }
    }
    (out, y + 1.0)
}

fn bar(ui: &mut Ui, pane: &Pane, view_r: Rect, m: &Menu, st: &mut Previews) {
    let p = &pane.p;
    // The last row says what the pointer is over.
    let area = Rect::from_min_max(view_r.min, view_r.max - Vec2::new(0.0, 2.0 * CH));
    let cols = fit_cols(area.width()) as f32;
    let (bars, bar_rows) = bar_layout(&m.items, cols - 1.0);

    // The open dropdowns, each beside the item that opened it.
    let path = st.menu.open.clone().unwrap_or_else(|| {
        m.items
            .iter()
            .position(|it| it.items.is_some())
            .into_iter()
            .collect()
    });
    let mut drops: Vec<Drop> = Vec::new();
    if let Some(&top) = path.first()
        && let Some(sub) = m.items.get(top).and_then(|it| it.items.as_deref())
    {
        drops.push(Drop::new(sub, (bars[top].min.x - 1.0).max(0.0), bar_rows));
        for &k in &path[1..] {
            let last = drops.last().unwrap();
            let Some(sub) = last.items.get(k).and_then(|it| it.items.as_deref()) else {
                break;
            };
            let (row, left, right) = (last.rows[k], last.frame.min.x, last.frame.max.x);
            let mut d = Drop::new(sub, right, row.min.y - 1.0);
            // No room on the right: open to the left, or failing that slide
            // left over the parent, like Windows does.
            let w = d.frame.width();
            if right + w > cols {
                let x = if left - w >= 0.0 {
                    left - w
                } else {
                    (cols - w).max(0.0)
                };
                d.translate(x - right);
            }
            drops.push(d);
        }
    }

    // Wheel scrolling, when the dropdowns run past the panel.
    let content = drops.iter().fold(
        Vec2::new(cols, bar_rows),
        |s, d| s.max(d.frame.max.to_vec2() + Vec2::splat(1.0)), // + shadow
    );
    let room = Vec2::new(cols, (area.height() / CH).floor());
    let max = (content - room).max(Vec2::ZERO);
    if ui
        .interact(area, ui.scope_id().with("menu-area"), Sense::hover())
        .hovered()
    {
        let wheel = ui.input(|i| i.smooth_scroll_delta);
        st.scroll -= Vec2::new(wheel.x / CW, wheel.y / CH);
    }
    st.scroll = st.scroll.clamp(Vec2::ZERO, max);
    let origin = area.min - Vec2::new(st.scroll.x.round() * CW, st.scroll.y.round() * CH);
    let px = |c: Rect| {
        Rect::from_min_max(
            origin + Vec2::new(c.min.x * CW, c.min.y * CH),
            origin + Vec2::new(c.max.x * CW, c.max.y * CH),
        )
    };
    let term = Term::new(ui.painter_at(area));
    let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
    let mut next = None;
    let mut hot: Option<&MenuItem> = None;

    // The bar: bg-bar across, the open item lit.
    term.fill(
        px(Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(content.x, bar_rows),
        )),
        p.bg_bar,
    );
    let mut labels = Vec::new();
    for (n, (it, r)) in m.items.iter().zip(&bars).enumerate() {
        let r = px(*r);
        let resp = ui.interact(
            r.intersect(area),
            ui.scope_id().with(("menu-bar", n)),
            Sense::click(),
        );
        let open = path.first() == Some(&n);
        if resp.clicked() {
            next = Some(if open { Vec::new() } else { vec![n] });
        } else if resp.hovered() && moved && !path.is_empty() && !open {
            next = Some(vec![n]);
        }
        if resp.hovered() {
            hot = Some(it);
        }
        let (fg, bg) = if open {
            (p.on_highlight, p.highlight)
        } else if resp.hovered() {
            (p.fg, p.bg_raised)
        } else if it.grayed {
            (p.fg_faint, p.bg_bar)
        } else {
            (p.fg_bar, p.bg_bar)
        };
        term.fill(r, bg);
        labels.push((r.min + Vec2::new(CW, 0.0), it, fg));
    }
    // Text after every fill: a mnemonic's underline reaches the next line.
    for (at, it, fg) in labels {
        mnemonic_text(&term, at, text(it), Ink::new(fg), usize::MAX);
    }

    for (k, d) in drops.iter().enumerate() {
        let f = px(d.frame);
        frame::draw(
            &term,
            f,
            &BoxStyle {
                fill: p.bg,
                elevated: Some(p.shadow_overlay),
                ..BoxStyle::new(Border::Rounded, p.border)
            },
        );
        for &s in &d.splits {
            term.vline(
                origin.x + s * CW,
                f.min.y + CH,
                f.max.y - CH,
                Stroke::new(STROKE_LIGHT, p.fg_faint),
            );
        }
        let mut shown = Vec::new();
        for (n, (it, r)) in d.items.iter().zip(&d.rows).enumerate() {
            let r = px(*r);
            if it.separator {
                term.hline(
                    r.min.x,
                    r.max.x,
                    r.min.y,
                    Stroke::new(STROKE_LIGHT, p.fg_faint),
                );
                continue;
            }
            let resp = ui.interact(
                r.intersect(area),
                ui.scope_id().with(("menu-item", k, n)),
                Sense::click(),
            );
            if resp.hovered() {
                hot = Some(it);
                if moved || resp.clicked() {
                    let mut to = path[..=k].to_vec();
                    if it.items.is_some() {
                        to.push(n);
                    }
                    if to != path {
                        next = Some(to);
                    }
                }
            }
            // Lit: under the pointer, or the way to an open submenu.
            let lit = resp.hovered() || path.get(k + 1) == Some(&n);
            if lit {
                term.fill(r, p.selection_bg);
            }
            shown.push((r, it, lit));
        }
        for (r, it, lit) in shown {
            let fg = match (lit, it.grayed) {
                (true, _) => p.selection_fg,
                (false, true) => p.fg_faint,
                _ => p.fg,
            };
            let y = r.min.y;
            if it.checked {
                let mark_c = if lit { p.selection_fg } else { p.success };
                let mark = if it.radio { "●" } else { "✓" };
                term.text(Pos2::new(r.min.x + CW, y), mark, Ink::new(mark_c));
            }
            let mut ink = Ink::new(fg);
            if it.default {
                ink = ink.bold();
            }
            if it.label().0.is_empty() {
                ink = ink.italic().with_color(if lit { fg } else { p.fg_muted });
            }
            mnemonic_text(
                &term,
                Pos2::new(r.min.x + 3.0 * CW, y),
                text(it),
                ink,
                usize::MAX,
            );
            let end = r.max.x - CW - if d.arrow { 2.0 * CW } else { 0.0 };
            let kc = if lit { p.selection_fg } else { p.fg_muted };
            term.text_right(Pos2::new(end, y), it.label().1, Ink::new(kc));
            if it.items.is_some() {
                term.text(Pos2::new(r.max.x - 2.0 * CW, y), "▸", Ink::new(fg));
            }
        }
    }
    if let Some(to) = next {
        st.menu.open = Some(to);
        ui.ctx().request_repaint();
    }

    // The line at the bottom: the item under the pointer, or a hint.
    let y = view_r.max.y - CH;
    let (line, ink) = match hot {
        Some(it) => {
            let (label, _) = res::mnemonic(text(it));
            let mut parts = vec![format!("\"{label}\"")];
            let id = id_text(it);
            if id != "-" {
                parts.push(format!("id {id}"));
            }
            let keys = it.label().1;
            if !keys.is_empty() {
                parts.push(keys.to_owned());
            }
            let s = states(it);
            if !s.is_empty() {
                parts.push(s);
            }
            (parts.join(" · "), Ink::new(pane.p.fg))
        }
        None => (
            "point at an item for its ID".to_owned(),
            Ink::new(pane.p.fg_faint),
        ),
    };
    let max = fit_cols(view_r.width()).saturating_sub(2);
    pane.term
        .text(Pos2::new(view_r.min.x + CW, y), &truncate(&line, max), ink);
    if max != 0 && (content.y > room.y || content.x > room.x) {
        pane.term.text_right(
            Pos2::new(view_r.max.x - CW, y),
            "scroll for more",
            Ink::new(pane.p.fg_faint),
        );
    }
}

const COLS: [Col; 4] = [
    Col::grow("Item", 22),
    Col::new("Keys", 8),
    Col::num("ID", 6),
    Col::new("State", 10),
];

/// Every item, indented by depth. Clicks only, like the other tables here.
fn list(ui: &mut Ui, pane: &Pane, area: Rect, all: &[(usize, &MenuItem)], state: &mut ListState) {
    let p = &pane.p;
    let opts = ListOpts::new(ui, ui.scope_id().with("menu-items"));
    table(ui, area, &COLS, all.len(), state, opts, |r, k| {
        let (depth, it) = all[r];
        let pad = "  ".repeat(depth);
        let muted = Some(Ink::new(p.fg_muted));
        match k {
            0 if it.separator => (format!("{pad}────────"), Some(Ink::new(p.fg_faint))),
            0 => {
                let mut t = pad + &res::mnemonic(text(it)).0;
                if it.items.is_some() {
                    t.push_str(" ▸");
                }
                let ink = if it.grayed {
                    Ink::new(p.fg_muted)
                } else if it.default || depth == 0 {
                    Ink::new(p.fg).bold()
                } else {
                    Ink::new(p.fg)
                };
                (t, Some(ink))
            }
            1 => (it.label().1.to_owned(), muted),
            2 => (id_text(it), Some(Ink::new(p.fg_muted).plain())),
            _ => (states(it), muted),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(text: &str) -> MenuItem {
        MenuItem {
            text: text.into(),
            ..Default::default()
        }
    }

    #[test]
    fn bar_wraps_and_keeps_help_right() {
        let mut items = vec![item("&File"), item("&Edit"), item("&View"), item("&Help")];
        items[3].right = true;
        // Room for everything: Help at the right end of the one line.
        let (r, lines) = bar_layout(&items, 40.0);
        assert_eq!(lines, 1.0);
        assert_eq!(r[0].min.x, 1.0);
        assert_eq!(r[3].max.x, 40.0);
        // Too narrow: the bar wraps.
        let (r, lines) = bar_layout(&items, 14.0);
        assert!(lines > 1.0);
        assert!(r.iter().all(|r| r.max.x <= 14.0));
    }

    #[test]
    fn dropdown_columns_split_at_breaks() {
        let mut items = vec![item("One"), item("Two\tCtrl+2"), item("Three")];
        items[2].column_break = true;
        let d = Drop::new(&items, 0.0, 1.0);
        assert_eq!(d.splits.len(), 1);
        assert_eq!(d.rows[0].min.y, d.rows[2].min.y);
        assert!(d.rows[2].min.x > d.rows[1].max.x);
        // Two rows tall plus the frame.
        assert_eq!(d.frame.height(), 4.0);
    }
}
