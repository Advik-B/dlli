//! Pick: a dropdown list under a field, in the menus' look. Optionally with a
//! filter line on top that the caller matches against (the caller owns the
//! items, so it can rank them). ↑↓, page keys and the wheel move; Enter or a
//! click picks; Escape or a click anywhere else closes it.

use egui::{Area, Context, Id, Key, LayerId, Modifiers, Order, Pos2, Rect, Sense, Vec2};

use super::frame::{self, Border, BoxStyle};
use super::grid::{CH, CW, Ink, Term, truncate, width};
use super::input::input;
use super::presence::{self, Exit, Look};
use super::theme::pal;

pub struct PickItem {
    pub label: String,
    /// Faint text at the right.
    pub hint: String,
    /// Chars of `label` to show as matched.
    pub marks: Vec<usize>,
}

impl PickItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            hint: String::new(),
            marks: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PickState {
    /// The row under the bar.
    pub hot: usize,
    top: usize,
    /// The filter line's text, when there is one.
    pub filter: String,
    /// Set up on the first frame: the bar on the current item.
    started: bool,
    /// The filter line has had keyboard focus. Until it has, it keeps asking:
    /// the click that opened the list can take focus away from it.
    focused: bool,
}

pub enum PickOut {
    Chose(usize),
    Close,
    Stay,
}

/// The list's frame and rows, below `anchor` (the field it drops from, which
/// is left out of "a click anywhere else"). `current` gets a ✓ and the bar to
/// start with. At most `rows` items show at a time.
#[allow(clippy::too_many_arguments)]
pub fn pick(
    ctx: &Context,
    id: Id,
    anchor: Rect,
    items: &[PickItem],
    current: Option<usize>,
    st: &mut PickState,
    filter: bool,
    rows: usize,
) -> PickOut {
    let p = pal(ctx);
    let n = items.len();
    let shown = n.clamp(1, rows.max(1));
    let label_w = items.iter().map(|it| width(&it.label)).max().unwrap_or(0);
    let hint_w = items.iter().map(|it| width(&it.hint)).max().unwrap_or(0);
    let screen = ctx.content_rect();
    let max_cols = ((screen.width() / CW) as usize).saturating_sub(2);
    // frame | ✓␠ | label | gap | hint | frame
    let mut cols = 1 + 1 + 2 + label_w + if hint_w > 0 { 3 + hint_w } else { 0 } + 1 + 1;
    cols = cols
        .max((anchor.width() / CW) as usize + 2)
        .max(24)
        .min(max_cols.max(24));
    let head = if filter { 1 } else { 0 };
    let h = (shown + head + 2) as f32 * CH;
    // Below the field if it fits, else above.
    let mut min = Pos2::new(anchor.min.x - CW, anchor.max.y);
    if min.y + h > screen.max.y && anchor.min.y - h >= screen.min.y {
        min.y = anchor.min.y - h;
    }
    min.x = min.x.min(screen.max.x - cols as f32 * CW).max(screen.min.x);
    let rect = Rect::from_min_size(min, Vec2::new(cols as f32 * CW, h));
    let body = Rect::from_min_max(
        rect.min + Vec2::new(CW, CH * (1 + head) as f32),
        rect.max - Vec2::new(CW, CH),
    );

    if !st.started {
        st.started = true;
        st.hot = current.unwrap_or(0);
        st.top = st.hot.saturating_sub(shown / 2);
    }
    st.hot = st.hot.min(n.saturating_sub(1));

    let mut out = PickOut::Stay;
    ctx.input_mut(|i| {
        let page = shown.saturating_sub(1).max(1);
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            st.hot = (st.hot + 1).min(n.saturating_sub(1));
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            st.hot = st.hot.saturating_sub(1);
        }
        if i.consume_key(Modifiers::NONE, Key::PageDown) {
            st.hot = (st.hot + page).min(n.saturating_sub(1));
        }
        if i.consume_key(Modifiers::NONE, Key::PageUp) {
            st.hot = st.hot.saturating_sub(page);
        }
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            out = PickOut::Close;
        }
        if i.consume_key(Modifiers::NONE, Key::Enter) && n > 0 {
            out = PickOut::Chose(st.hot);
        }
    });
    // Keep the bar in view.
    if st.hot < st.top {
        st.top = st.hot;
    } else if st.hot >= st.top + shown {
        st.top = st.hot + 1 - shown;
    }
    st.top = st.top.min(n.saturating_sub(shown));

    // Unfolds from what opened it, and folds back up as it goes.
    presence::keep(
        ctx,
        LayerId::new(Order::Foreground, id),
        Look::slide(Vec2::new(0.0, -4.0), Exit::Rise(4.0)).fast(),
    );
    let area = Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            let term = Term::new(ui.painter().clone());
            // Catch clicks and the wheel over the whole box, so nothing under it gets them.
            let back = ui.interact(rect, id.with("back"), Sense::click());
            frame::draw(
                &term,
                rect,
                &BoxStyle {
                    fill: p.bg,
                    elevated: Some(p.shadow_overlay),
                    ..BoxStyle::new(Border::Rounded, p.accent)
                },
            );
            if filter {
                let field = Rect::from_min_size(
                    rect.min + Vec2::new(CW, CH),
                    Vec2::new(rect.width() - 2.0 * CW, CH),
                );
                let fo = input(
                    ui,
                    field,
                    id.with("filter"),
                    &mut st.filter,
                    "type to filter",
                    "/ ",
                    !st.focused,
                );
                st.focused |= fo.response.has_focus();
                if fo.changed {
                    st.hot = 0;
                    st.top = 0;
                }
            }
            if back.hovered() && n > shown {
                let dy = ui.input(|i| i.smooth_scroll_delta.y);
                let acc_id = id.with("wheel");
                let mut acc: f32 = ctx.data(|d| d.get_temp(acc_id)).unwrap_or(0.0) + dy;
                let steps = (acc / CH).trunc();
                acc -= steps * CH;
                ctx.data_mut(|d| d.insert_temp(acc_id, acc));
                if steps != 0.0 {
                    let top = (st.top as i64 - steps as i64).clamp(0, (n - shown) as i64) as usize;
                    st.hot = st.hot.clamp(top, top + shown - 1);
                    st.top = top;
                }
            }
            if n == 0 {
                term.text(
                    body.min + Vec2::new(CW, 0.0),
                    "nothing matches",
                    Ink::new(p.fg_faint),
                );
                return;
            }
            let label_room = ((body.width() / CW) as usize)
                .saturating_sub(3 + if hint_w > 0 { hint_w + 2 } else { 0 })
                .max(4);
            for (k, i) in (st.top..(st.top + shown).min(n)).enumerate() {
                let it = &items[i];
                let y = body.min.y + k as f32 * CH;
                let r = Rect::from_min_size(Pos2::new(body.min.x, y), Vec2::new(body.width(), CH));
                let resp = ui.interact(r, id.with(("item", i)), Sense::click());
                if resp.hovered() && ctx.input(|i| i.pointer.delta() != Vec2::ZERO) {
                    st.hot = i;
                }
                if resp.clicked() {
                    out = PickOut::Chose(i);
                }
                let hot = st.hot == i;
                if hot {
                    term.fill(r, p.selection_bg);
                }
                let fg = if hot { p.selection_fg } else { p.fg };
                if current == Some(i) {
                    term.text(
                        Pos2::new(r.min.x + CW, y),
                        "✓",
                        Ink::new(if hot { p.selection_fg } else { p.success }),
                    );
                }
                let label = truncate(&it.label, label_room);
                let mut x = r.min.x + 3.0 * CW;
                for (ci, ch) in label.chars().enumerate() {
                    let ink = if it.marks.contains(&ci) {
                        Ink::new(if hot { p.selection_fg } else { p.accent }).bold()
                    } else {
                        Ink::new(fg)
                    };
                    x = term.text(Pos2::new(x, y), &ch.to_string(), ink);
                }
                if !it.hint.is_empty() {
                    let hc = if hot { p.selection_fg } else { p.fg_muted };
                    term.text_right(Pos2::new(r.max.x - CW, y), &it.hint, Ink::new(hc));
                }
            }
            if n > shown {
                let bar = frame::scroll_thumb(
                    ui,
                    &term,
                    id.with("bar"),
                    rect,
                    (st.top as f32 / n as f32, shown as f32 / n as f32),
                    p.accent,
                    p.highlight,
                );
                if let Some(s) = bar.seek {
                    let top = s.row(n, shown);
                    st.hot = st.hot.clamp(top, top + shown - 1);
                    st.top = top;
                }
            }
        });

    // A click anywhere else closes it.
    let layer = area.response.layer_id;
    let elsewhere = ctx.input(|i| i.pointer.any_pressed())
        && ctx
            .pointer_interact_pos()
            .is_some_and(|pos| !anchor.contains(pos) && ctx.layer_id_at(pos) != Some(layer));
    if elsewhere && matches!(out, PickOut::Stay) {
        out = PickOut::Close;
    }
    ctx.move_to_top(layer);
    out
}
