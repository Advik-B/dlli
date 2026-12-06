//! Selecting text in rows of cells that were painted, not laid out as
//! widgets (run results, script output). Drag to select; ctrl+c or the
//! right-click menu copies. What's copied is each row's whole text, even
//! where the row was cut short to fit.

use egui::{Event, Id, Pos2, Rect, Ui};

use super::grid::{CW, Ink, Term, width};
use super::menubar::{Item, context_menu};
use super::theme::pal;

/// A place in the text: (row, char).
type Cell = (usize, usize);

#[derive(Clone, Copy, Default)]
struct State {
    anchor: Cell,
    head: Cell,
    /// The primary button went down over the rows and is still down.
    pressing: bool,
    /// There is a selection (it may still be empty: anchor == head).
    active: bool,
    /// The row under the pointer when the menu opened.
    menu_row: Option<usize>,
}

#[derive(Clone)]
enum Act<A> {
    Copy,
    All,
    Other(A),
}

/// A row as it was painted.
struct Row {
    index: usize,
    rect: Rect,
    /// Where its first character starts.
    text_x: f32,
}

/// Collects the rows as they are painted, then handles the pointer and
/// keys and paints the selection under them.
pub struct Select {
    id: Id,
    area: Rect,
    painter: egui::Painter,
    rows: Vec<Row>,
}

impl Select {
    /// `painter` is the one the rows are painted with.
    pub fn begin(painter: &egui::Painter, id: Id, area: Rect) -> Self {
        Self {
            id,
            area,
            painter: painter.clone(),
            rows: Vec::new(),
        }
    }

    /// Row `index` was painted in `rect`, its text starting at `text_x`.
    pub fn row(&mut self, index: usize, rect: Rect, text_x: f32) {
        self.rows.push(Row {
            index,
            rect,
            text_x,
        });
    }

    /// Whether there's something selected to copy.
    pub fn has_selection(ui: &Ui, id: Id) -> bool {
        let st: State = ui.ctx().data(|d| d.get_temp(id).unwrap_or_default());
        st.active && st.anchor != st.head
    }

    /// Forgets the selection (the rows changed under it).
    pub fn clear(ui: &Ui, id: Id) {
        ui.ctx().data_mut(|d| d.remove::<State>(id));
    }

    /// What's selected, as `finish` would copy it; None if nothing is.
    pub fn selected_text(
        ctx: &egui::Context,
        id: Id,
        n: usize,
        text: impl Fn(usize) -> String,
    ) -> Option<String> {
        let st: State = ctx.data(|d| d.get_temp(id).unwrap_or_default());
        if !st.active || st.anchor == st.head || st.anchor.0 >= n || st.head.0 >= n {
            return None;
        }
        let (a, b) = if st.anchor <= st.head {
            (st.anchor, st.head)
        } else {
            (st.head, st.anchor)
        };
        Some(cut(a, b, n, &text))
    }

    /// [`Self::clear`], with only the context to hand.
    pub fn forget(ctx: &egui::Context, id: Id) {
        ctx.data_mut(|d| d.remove::<State>(id));
    }

    /// After the rows: drag, ctrl+c and the right-click menu. `n` rows in
    /// all, `text(i)` is row i's whole text, and `extra(row)` adds items to
    /// the menu for the row it was opened on; what one of those asked for
    /// comes back.
    pub fn finish<A: Clone + Send + Sync + 'static>(
        self,
        ui: &Ui,
        n: usize,
        text: impl Fn(usize) -> String,
        extra: impl FnOnce(Option<usize>) -> Vec<(String, A)>,
    ) -> Option<A> {
        let ctx = ui.ctx().clone();
        let mut st: State = ctx.data(|d| d.get_temp(self.id).unwrap_or_default());
        if st.active && (st.anchor.0 >= n || st.head.0 >= n) {
            st = State::default();
        }
        let len = |i: usize| width(&text(i));
        let cell_at = |pos: Pos2| -> Option<Cell> {
            let first = self.rows.first()?;
            let last = self.rows.last()?;
            if pos.y < first.rect.min.y {
                return Some((first.index, 0));
            }
            if pos.y >= last.rect.max.y {
                return Some((last.index, len(last.index)));
            }
            let r = self
                .rows
                .iter()
                .find(|r| pos.y >= r.rect.min.y && pos.y < r.rect.max.y)?;
            let col = ((pos.x - r.text_x) / CW).round().max(0.0) as usize;
            Some((r.index, col.min(len(r.index))))
        };

        let (pressed, press, pos, down, dragging, secondary) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.is_decidedly_dragging(),
                i.pointer.secondary_clicked(),
            )
        });
        let over = |p: Option<Pos2>| p.is_some_and(|p| self.area.contains(p));
        let menu_id = self.id.with("menu");
        let menu_open = super::menubar::context_menu_open::<Act<A>>(&ctx, menu_id);
        if pressed && !menu_open {
            st.active = false;
            st.pressing = over(press);
            if st.pressing
                && let Some(c) = press.and_then(cell_at)
            {
                st.anchor = c;
                st.head = c;
            }
        }
        if st.pressing
            && down
            && dragging
            && let Some(c) = pos.and_then(cell_at)
        {
            st.head = c;
            st.active = true;
        }
        if !down {
            st.pressing = false;
        }

        let (a, b) = if st.anchor <= st.head {
            (st.anchor, st.head)
        } else {
            (st.head, st.anchor)
        };
        let selected = |a: Cell, b: Cell| cut(a, b, n, &text);

        // The selection goes over the rows: its fill, and the text on it
        // again in the selection's own colour, so it reads on any theme.
        if st.active && a != b {
            let p = pal(&ctx);
            for r in self
                .rows
                .iter()
                .filter(|r| r.index >= a.0 && r.index <= b.0)
            {
                let t = text(r.index);
                let from = if r.index == a.0 { a.1 } else { 0 };
                // Past the end of a row that goes on: one cell for the line break.
                let to = if r.index == b.0 { b.1 } else { width(&t) + 1 };
                let x0 = (r.text_x + from as f32 * CW).max(r.rect.min.x);
                let x1 = (r.text_x + to as f32 * CW).min(r.rect.max.x);
                if x1 <= x0 {
                    continue;
                }
                let cell =
                    Rect::from_min_max(Pos2::new(x0, r.rect.min.y), Pos2::new(x1, r.rect.max.y));
                let painter = self
                    .painter
                    .with_clip_rect(cell.intersect(self.painter.clip_rect()));
                painter.rect_filled(cell, 0.0, p.selection_bg);
                let part: String = t.chars().skip(from).take(to.saturating_sub(from)).collect();
                Term::new(painter).text(
                    Pos2::new(r.text_x + from as f32 * CW, r.rect.min.y),
                    &part,
                    Ink::new(p.selection_fg),
                );
            }
        }

        // ctrl+c, unless a text field has the keys.
        if st.active && a != b && !ctx.egui_wants_keyboard_input() {
            let copy = ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)));
            if copy {
                ctx.copy_text(selected(a, b));
            }
        }

        let mut open = None;
        if secondary && over(pos) && n > 0 {
            st.menu_row = pos.and_then(cell_at).map(|c| c.0);
            let mut items = Vec::new();
            if st.active && a != b {
                items.push(Item::new("Copy", Act::Copy).key("ctrl+c"));
            }
            items.push(Item::new("Copy all", Act::All));
            for (label, act) in extra(st.menu_row) {
                items.push(Item::new(label, Act::Other(act)));
            }
            open = pos.map(|p| (p, items));
        }
        let chosen = context_menu(&ctx, menu_id, open);
        let out = match chosen {
            Some(Act::Copy) => {
                ctx.copy_text(selected(a, b));
                None
            }
            Some(Act::All) => {
                let all: Vec<String> = (0..n).map(&text).collect();
                ctx.copy_text(all.join("\n"));
                None
            }
            Some(Act::Other(x)) => Some(x),
            None => None,
        };
        ctx.data_mut(|d| d.insert_temp(self.id, st));
        out
    }
}

/// The text from `a` to `b`, row by row, of `n` rows whose text is `text`.
fn cut(a: Cell, b: Cell, n: usize, text: &impl Fn(usize) -> String) -> String {
    let mut out = Vec::new();
    for i in a.0..=b.0.min(n.saturating_sub(1)) {
        let t = text(i);
        let from = if i == a.0 { a.1 } else { 0 };
        let to = if i == b.0 { b.1 } else { width(&t) };
        out.push(
            t.chars()
                .skip(from)
                .take(to.saturating_sub(from))
                .collect::<String>(),
        );
    }
    out.join("\n")
}
