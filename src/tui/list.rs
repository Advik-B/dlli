//! The engine under List, Table, TreeView, the hex view and the strings view:
//! fixed one-row items, scrolling that settles on whole rows, a selection bar
//! that glides between rows, and rows that stagger in on first show.

use egui::{Color32, Id, Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2};

use super::frame::Seek;
use super::grid::{CH, Term, fit_rows};
use super::motion::{self, Ease};
use super::theme::pal;
use super::tokens;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListState {
    pub selected: usize,
    /// First visible row, whole rows (the target; the view glides to it).
    pub top: usize,
}

impl ListState {
    pub fn select(&mut self, i: usize, n: usize, visible: usize) {
        self.selected = i.min(n.saturating_sub(1));
        self.reveal(n, visible);
    }

    /// Scrolls just enough to show the selection.
    pub fn reveal(&mut self, n: usize, visible: usize) {
        if visible == 0 {
            return;
        }
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + visible {
            self.top = self.selected + 1 - visible;
        }
        self.top = self.top.min(n.saturating_sub(visible));
    }

    /// Puts row `i` near the top third of the view (jumps from elsewhere).
    pub fn center_on(&mut self, i: usize, n: usize, visible: usize) {
        self.selected = i.min(n.saturating_sub(1));
        self.top = self
            .selected
            .saturating_sub(visible / 3)
            .min(n.saturating_sub(visible));
    }
}

#[derive(Clone, Copy)]
pub struct ListOpts {
    pub id: Id,
    /// Takes keys this frame.
    pub focused: bool,
    /// Changing it replays the stagger (a new file was loaded).
    pub appear_key: u64,
    pub stagger: bool,
    /// Selection bar when focused, and when not.
    pub bar: Color32,
    pub bar_unfocused: Color32,
    /// Where the scroll bar on the frame sent the view.
    pub seek: Option<Seek>,
    /// A subtree opening or closing (`tui::tree`).
    pub fold: Option<Fold>,
}

/// A gap after row `at` that grows or shrinks, `gap` rows tall out of
/// `full`. Rows `at + 1 ..= at + len` show only within the gap, and the rows
/// after them sit `full - gap` rows higher than they rest. Opening, `len`
/// rows grow from nothing; closing, `len` and `full` are 0 and the rows
/// below rise as the gap shuts. `full` is at most a screen, so a subtree of
/// thousands opens as fast as one of ten.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fold {
    pub at: usize,
    pub len: usize,
    pub gap: f32,
    pub full: f32,
}

impl Fold {
    /// How far row `i` sits from where it rests, in rows.
    fn dy(&self, i: usize) -> f32 {
        if i > self.at + self.len {
            self.gap - self.full
        } else {
            0.0
        }
    }

    fn inside(&self, i: usize) -> bool {
        i > self.at && i <= self.at + self.len
    }
}

impl ListOpts {
    pub fn new(ui: &Ui, id: Id) -> Self {
        let p = pal(ui.ctx());
        Self {
            id,
            focused: false,
            appear_key: 0,
            stagger: true,
            bar: p.selection_bg,
            // bg-raised is the hover fill: a selection without focus
            // must still read as different from a row under the pointer.
            bar_unfocused: p.bg_control,
            seek: None,
            fold: None,
        }
    }
    pub fn focused(mut self, f: bool) -> Self {
        self.focused = f;
        self
    }
    pub fn appear(mut self, key: u64) -> Self {
        self.appear_key = key;
        self
    }
    pub fn no_stagger(mut self) -> Self {
        self.stagger = false;
        self
    }
    pub fn seek(mut self, seek: Option<Seek>) -> Self {
        self.seek = seek;
        self
    }
    pub fn fold(mut self, fold: Option<Fold>) -> Self {
        self.fold = fold;
        self
    }
    pub fn bar(mut self, focused: Color32, unfocused: Color32) -> Self {
        self.bar = focused;
        self.bar_unfocused = unfocused;
        self
    }
}

/// The row under the pointer and the one it just left, for the hover fade.
#[derive(Clone, Copy, Default)]
struct Hover {
    row: Option<usize>,
    at: f64,
    prev: Option<usize>,
    left: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct RowState {
    pub index: usize,
    pub selected: bool,
    pub hovered: bool,
    /// Selected and the list has focus: text goes `selection-fg`.
    pub lit: bool,
}

#[derive(Default, Debug)]
pub struct ListOut {
    pub clicked: Option<usize>,
    /// Double click or Enter.
    pub activated: Option<usize>,
    pub secondary: Option<usize>,
    pub changed: bool,
    /// Scroll position for a thumb: (start, len) as fractions.
    pub thumb: (f32, f32),
    pub visible: usize,
    /// The list took a click this frame (focus it).
    pub interacted: bool,
    /// Where the fold's gap starts on screen, while there is one.
    pub fold_y: Option<f32>,
}

/// Arrow-ish keys a focused list reacts to. Letters only when no text field has focus.
pub fn nav_keys(ui: &Ui, state: &mut ListState, n: usize, visible: usize) -> bool {
    let typing = ui.ctx().egui_wants_keyboard_input();
    let before = state.selected;
    ui.input_mut(|i| {
        let page = visible.saturating_sub(1).max(1);
        let down = i.consume_key(Modifiers::NONE, Key::ArrowDown)
            || (!typing && i.consume_key(Modifiers::NONE, Key::J));
        let up = i.consume_key(Modifiers::NONE, Key::ArrowUp)
            || (!typing && i.consume_key(Modifiers::NONE, Key::K));
        if down {
            state.selected = (state.selected + 1).min(n.saturating_sub(1));
        }
        if up {
            state.selected = state.selected.saturating_sub(1);
        }
        if i.consume_key(Modifiers::NONE, Key::PageDown) {
            state.selected = (state.selected + page).min(n.saturating_sub(1));
        }
        if i.consume_key(Modifiers::NONE, Key::PageUp) {
            state.selected = state.selected.saturating_sub(page);
        }
        if (!typing && i.consume_key(Modifiers::NONE, Key::Home))
            || (!typing && i.consume_key(Modifiers::NONE, Key::G))
        {
            state.selected = 0;
        }
        if (!typing && i.consume_key(Modifiers::NONE, Key::End))
            || (!typing && i.consume_key(Modifiers::SHIFT, Key::G))
        {
            state.selected = n.saturating_sub(1);
        }
    });
    if state.selected != before {
        state.reveal(n, visible);
        true
    } else {
        false
    }
}

/// Draws `n` rows into `rect`, calling `row` for each visible one with a painter
/// clipped to the list and faded while it staggers in.
pub fn list(
    ui: &mut Ui,
    rect: Rect,
    n: usize,
    state: &mut ListState,
    opts: ListOpts,
    mut row: impl FnMut(&Term, Rect, RowState),
) -> ListOut {
    let ctx = ui.ctx().clone();
    let mut out = ListOut::default();
    let visible = fit_rows(rect.height());
    out.visible = visible;
    if n == 0 {
        state.selected = 0;
        state.top = 0;
    }
    state.selected = state.selected.min(n.saturating_sub(1));
    if let Some(s) = opts.seek {
        state.top = s.row(n, visible);
        if s.snap {
            motion::jump(&ctx, opts.id.with("top"), state.top as f32);
        }
    }
    state.top = state.top.min(n.saturating_sub(visible));

    let resp = ui.interact(rect, opts.id, Sense::click());
    if opts.focused && n > 0 && nav_keys(ui, state, n, visible) {
        out.changed = true;
    }
    if opts.focused && n > 0 && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        out.activated = Some(state.selected);
    }

    // Wheel: whole rows.
    if resp.hovered() && n > visible {
        let rows = wheel_rows(ui.ctx(), opts.id);
        if rows != 0 {
            let top = state.top as i64 + rows;
            state.top = top.clamp(0, (n - visible) as i64) as usize;
        }
    }

    let hover_row = resp.hover_pos().and_then(|p| {
        let shown_top = state.top as f32;
        let i = ((p.y - rect.min.y) / CH + shown_top).floor();
        (i >= 0.0 && (i as usize) < n).then_some(i as usize)
    });
    if resp.clicked() || resp.double_clicked() || resp.secondary_clicked() {
        out.interacted = true;
        if let Some(i) = hover_row {
            if i != state.selected {
                out.changed = true;
            }
            state.selected = i;
            if resp.double_clicked() {
                out.activated = Some(i);
            } else if resp.secondary_clicked() {
                out.secondary = Some(i);
            } else {
                out.clicked = Some(i);
            }
        }
    }

    // Motion: the view and the bar glide; both come to rest on whole rows.
    let top = motion::tween(
        &ctx,
        opts.id.with("top"),
        state.top as f32,
        tokens::DURATION_FAST,
        Ease::Glide,
    );
    let bar_y = motion::tween(
        &ctx,
        opts.id.with("bar"),
        state.selected as f32,
        tokens::DURATION_FAST,
        Ease::Snap,
    );
    let since = if opts.stagger {
        motion::since(&ctx, opts.id.with("appear"), opts.appear_key)
    } else {
        f32::MAX
    };

    let fold = opts.fold;
    let dy = |i: usize| fold.map_or(0.0, |f| f.dy(i));
    let row_y = |i: usize| rect.min.y + (i as f32 - top + dy(i)) * CH;
    out.fold_y = fold.map(|f| row_y(f.at + 1));

    let painter = ui.painter_at(rect);
    let term = Term::new(painter.clone());
    if n > 0 {
        let p = pal(&ctx);
        let bar_rect = Rect::from_min_size(
            Pos2::new(
                rect.min.x,
                rect.min.y + (bar_y - top + dy(state.selected)) * CH,
            ),
            Vec2::new(rect.width(), CH),
        );
        // The hover fill fades in on the row under the pointer, and out on
        // the one it left.
        let now = ctx.input(|i| i.time);
        let hid = opts.id.with("hover");
        let mut hv: Hover = ctx.data(|d| d.get_temp(hid)).unwrap_or_default();
        let cur = hover_row.filter(|&h| h != state.selected);
        if cur != hv.row {
            hv = Hover {
                row: cur,
                at: now,
                prev: hv.row,
                left: now,
            };
            ctx.data_mut(|d| d.insert_temp(hid, hv));
        }
        let fade_in = motion::progress(
            &ctx,
            (now - hv.at) as f32,
            0.0,
            tokens::DURATION_FAST,
            Ease::Glide,
        );
        let fade_out = 1.0
            - motion::progress(
                &ctx,
                (now - hv.left) as f32,
                0.0,
                tokens::DURATION_FAST,
                Ease::Glide,
            );
        if fade_in < 1.0 || fade_out > 0.0 {
            ctx.request_repaint();
        }
        for (h, a) in [(hv.prev, fade_out), (cur, fade_in)] {
            let Some(h) = h.filter(|&h| h != state.selected && h < n) else {
                continue;
            };
            if a > 0.0 {
                let r = Rect::from_min_size(
                    Pos2::new(rect.min.x, row_y(h)),
                    Vec2::new(rect.width(), CH),
                );
                term.fill(r, p.bg_raised.gamma_multiply(a));
            }
        }
        term.fill(
            bar_rect,
            if opts.focused {
                opts.bar
            } else {
                opts.bar_unfocused
            },
        );
    }

    let first = top.floor().max(0.0) as usize;
    // Rows below an opening subtree start higher up, so more of them show.
    let lift = fold.map_or(0, |f| (f.full - f.gap).ceil().max(0.0) as usize);
    let last = (first + visible + 2 + lift).min(n);
    // An opening subtree shows only as far as its gap reaches.
    let gap_clip = fold.map(|f| {
        let y0 = row_y(f.at + 1);
        Rect::from_min_max(
            Pos2::new(rect.min.x, y0),
            Pos2::new(rect.max.x, y0 + f.gap.max(0.0) * CH),
        )
        .intersect(rect)
    });
    for i in first..last {
        let y = row_y(i);
        if y >= rect.max.y {
            continue;
        }
        let mut r = Rect::from_min_size(Pos2::new(rect.min.x, y), Vec2::new(rect.width(), CH));
        let mut rp = painter.clone();
        if let (Some(f), Some(clip)) = (fold, gap_clip)
            && f.inside(i)
        {
            if !clip.is_positive() {
                continue;
            }
            rp = rp.with_clip_rect(clip);
        }
        if opts.stagger && since < 10.0 {
            let delay = motion::stagger_delay(i.saturating_sub(first), motion::STAGGER_LIST);
            let t = motion::progress(&ctx, since, delay, tokens::DURATION_BASE, Ease::Glide);
            rp.multiply_opacity(t);
            r = r.translate(Vec2::new(0.0, (1.0 - t) * CH / 2.0));
        }
        let selected = i == state.selected;
        let st = RowState {
            index: i,
            selected,
            hovered: hover_row == Some(i),
            lit: selected && opts.focused,
        };
        row(&Term::new(rp), r, st);
    }

    out.thumb = if n == 0 {
        (0.0, 1.0)
    } else {
        (top / n as f32, (visible as f32 / n as f32).min(1.0))
    };
    out
}

/// Whole rows the wheel moved this frame (positive is down the content),
/// carrying the remainder in `id` so slow and smooth scrolling add up.
pub fn wheel_rows(ctx: &egui::Context, id: Id) -> i64 {
    let dy = ctx.input(|i| i.smooth_scroll_delta.y);
    if dy == 0.0 {
        return 0;
    }
    let acc_id = id.with("wheel");
    let mut acc: f32 = ctx.data(|d| d.get_temp(acc_id)).unwrap_or(0.0);
    acc += dy;
    let steps = (acc / CH).trunc();
    acc -= steps * CH;
    ctx.data_mut(|d| d.insert_temp(acc_id, acc));
    -(steps as i64)
}
