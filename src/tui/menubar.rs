//! MenuBar and Menu: Qt's QMenuBar with QMenus, drawn as TUI.
//! Labels take `&` before the mnemonic letter; Alt+letter opens, F10 opens the first.

use egui::{
    Area, Context, Id, Key, LayerId, Modifiers, Order, Pos2, Rect, Sense, Stroke, Ui, Vec2,
};

use super::frame::{self, Border, BoxStyle};
use super::grid::{CH, CW, Ink, STROKE_LIGHT, Term, width};
use super::icons;
use super::motion::{self, Ease};
use super::presence::{self, Exit, Look};
use super::theme::pal;
use super::tokens;

#[derive(Clone, Debug)]
pub enum Item<A> {
    Action {
        label: String,
        shortcut: String,
        action: A,
        checked: Option<bool>,
        enabled: bool,
        /// Shown in a column before the labels while menu icons are on.
        icon: Option<char>,
    },
    Separator,
}

impl<A> Item<A> {
    pub fn new(label: impl Into<String>, action: A) -> Self {
        Item::Action {
            label: label.into(),
            shortcut: String::new(),
            action,
            checked: None,
            enabled: true,
            icon: None,
        }
    }
    pub fn icon(mut self, c: char) -> Self {
        if let Item::Action { icon, .. } = &mut self {
            *icon = Some(c);
        }
        self
    }
    pub fn key(mut self, s: &str) -> Self {
        if let Item::Action { shortcut, .. } = &mut self {
            *shortcut = s.to_owned();
        }
        self
    }
    pub fn checked(mut self, on: bool) -> Self {
        if let Item::Action { checked, .. } = &mut self {
            *checked = Some(on);
        }
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        if let Item::Action { enabled, .. } = &mut self {
            *enabled = on;
        }
        self
    }
    fn selectable(&self) -> bool {
        matches!(self, Item::Action { enabled: true, .. })
    }
}

pub struct Menu<A> {
    /// With `&` before the mnemonic: `&File`.
    pub label: &'static str,
    pub items: Vec<Item<A>>,
}

#[derive(Clone, Copy, Default, Debug)]
struct State {
    open: Option<usize>,
    hot: usize,
    /// Opened from the keyboard: keep the selection on the first item.
    by_key: bool,
    /// The first item shown, when the menu is taller than the room below it.
    top: usize,
}

pub struct BarOut<A> {
    pub action: Option<A>,
    /// Rects of the menu titles (not draggable title-bar space).
    pub title_rects: Vec<Rect>,
    pub open: bool,
}

fn split_mnemonic(label: &str) -> (String, Option<usize>, Option<char>) {
    match label.find('&') {
        Some(i) => {
            let clean = format!("{}{}", &label[..i], &label[i + 1..]);
            let ch = label[i + 1..].chars().next();
            (clean, Some(label[..i].chars().count()), ch)
        }
        None => (label.to_owned(), None, None),
    }
}

/// Draws the menu titles in `row` starting at `x`, and the open menu below.
pub fn menubar<A: Clone>(
    ui: &mut Ui,
    id: Id,
    x: f32,
    row: Rect,
    menus: &[Menu<A>],
    keys: bool,
) -> BarOut<A> {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let mut st: State = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut out = BarOut {
        action: None,
        title_rects: Vec::new(),
        open: false,
    };

    // Keys that open menus, unless a dialog has the keyboard.
    let typing = ctx.egui_wants_keyboard_input();
    ui.input_mut(|i| {
        if !keys {
            return;
        }
        if i.consume_key(Modifiers::NONE, Key::F10) {
            st = State {
                open: if st.open.is_some() { None } else { Some(0) },
                hot: 0,
                by_key: true,
                top: 0,
            };
        }
        // Alt+Shift+letter belongs to the dock (alt+shift+f floats).
        if !typing && !i.modifiers.shift {
            for (mi, m) in menus.iter().enumerate() {
                if let (_, _, Some(ch)) = split_mnemonic(m.label)
                    && let Some(key) = Key::from_name(&ch.to_ascii_uppercase().to_string())
                    && i.consume_key(Modifiers::ALT, key)
                {
                    st = State {
                        open: Some(mi),
                        hot: 0,
                        by_key: true,
                        top: 0,
                    };
                }
            }
        }
    });

    let term = Term::new(ui.painter().clone());
    let mut tx = x;
    let text_y = row.center().y - CH / 2.0;
    let mut rects = Vec::new();
    for (mi, m) in menus.iter().enumerate() {
        let (label, mn, _) = split_mnemonic(m.label);
        let w = (width(&label) + 2) as f32 * CW;
        let r = Rect::from_min_size(Pos2::new(tx, row.min.y), Vec2::new(w, row.height()));
        let resp = ui.interact(r, id.with(("title", mi)), Sense::click());
        if resp.clicked() {
            st = if st.open == Some(mi) {
                State::default()
            } else {
                State {
                    open: Some(mi),
                    hot: 0,
                    by_key: false,
                    top: 0,
                }
            };
        } else if resp.hovered() && st.open.is_some() && st.open != Some(mi) {
            st = State {
                open: Some(mi),
                hot: 0,
                by_key: false,
                top: 0,
            };
        }
        let on = st.open == Some(mi);
        let (fg, bg) = if on {
            (p.on_highlight, p.highlight)
        } else if resp.hovered() {
            (p.fg, p.bg_raised)
        } else {
            (p.fg_bar, p.bg_bar)
        };
        // Hover and open colours ease over rather than flip.
        let fg = motion::tween(
            &ctx,
            id.with(("title-fg", mi)),
            fg,
            tokens::DURATION_FAST,
            Ease::Glide,
        );
        let bg = motion::tween(
            &ctx,
            id.with(("title-bg", mi)),
            bg,
            tokens::DURATION_FAST,
            Ease::Glide,
        );
        term.fill(r, bg);
        let mut cx = tx + CW;
        for (ci, ch) in label.chars().enumerate() {
            let mut ink = Ink::new(fg);
            if Some(ci) == mn {
                ink = ink.underline();
            }
            cx = term.text(Pos2::new(cx, text_y), &ch.to_string(), ink);
        }
        rects.push(r);
        tx += w;
    }
    out.title_rects = rects.clone();

    if let Some(mi) = st.open {
        let menu = &menus[mi];
        let anchor = Pos2::new(rects[mi].min.x - CW, row.max.y);
        match dropdown(&ctx, id.with(("menu", mi)), anchor, &menu.items, &mut st) {
            DropOut::Chose(a) => {
                out.action = Some(a);
                st = State::default();
            }
            DropOut::Close => st = State::default(),
            DropOut::Move(d) => {
                let n = menus.len() as i32;
                st = State {
                    open: Some(((mi as i32 + d).rem_euclid(n)) as usize),
                    hot: 0,
                    by_key: true,
                    top: 0,
                };
            }
            DropOut::Stay => {}
        }
        // A click anywhere else closes it.
        let clicked_elsewhere = ctx.input(|i| i.pointer.any_pressed())
            && ctx.pointer_interact_pos().is_some_and(|pos| {
                !rects.iter().any(|r| r.contains(pos))
                    && !ctx
                        .layer_id_at(pos)
                        .is_some_and(|l| l.id == id.with(("menu", mi)))
            });
        if clicked_elsewhere {
            st = State::default();
        }
    }
    out.open = st.open.is_some();
    ctx.data_mut(|d| d.insert_temp(id, st));
    out
}

enum DropOut<A> {
    Chose(A),
    Close,
    Move(i32),
    Stay,
}

/// Columns the icons take before the labels: none unless menu icons are
/// on and an item has one.
fn icon_cols<A>(ctx: &Context, items: &[Item<A>]) -> usize {
    let any = items
        .iter()
        .any(|it| matches!(it, Item::Action { icon: Some(_), .. }));
    if any && icons::menu_icons(ctx) { 2 } else { 0 }
}

/// A dropdown's outer size: frame, check mark, icons, labels, gap, keys.
fn drop_size<A>(ctx: &Context, items: &[Item<A>]) -> Vec2 {
    let label_w = items
        .iter()
        .map(|it| match it {
            Item::Action { label, .. } => width(label),
            Item::Separator => 0,
        })
        .max()
        .unwrap_or(0);
    let key_w = items
        .iter()
        .map(|it| match it {
            Item::Action { shortcut, .. } => width(shortcut),
            Item::Separator => 0,
        })
        .max()
        .unwrap_or(0);
    // frame | ✓␠ | icon␠ | label | gap | key | frame
    let cols = 1 + 1 + 2 + icon_cols(ctx, items) + label_w + 3 + key_w + 1 + 1;
    let rows = items.len() + 2;
    Vec2::new(cols as f32 * CW, rows as f32 * CH)
}

fn dropdown<A: Clone>(
    ctx: &Context,
    id: Id,
    anchor: Pos2,
    items: &[Item<A>],
    st: &mut State,
) -> DropOut<A> {
    let p = pal(ctx);
    // Taller than the room below it: show what fits and scroll, with ▲/▼
    // in the frame saying there's more.
    let full = drop_size(ctx, items);
    let icon_w = icon_cols(ctx, items) as f32 * CW;
    let room = ((ctx.content_rect().max.y - anchor.y) / CH).floor() as usize;
    let shown = items.len().min(room.saturating_sub(2).max(3));
    let rect = Rect::from_min_size(anchor, Vec2::new(full.x, (shown + 2) as f32 * CH));

    // Keyboard.
    let selectable: Vec<usize> = (0..items.len())
        .filter(|&i| items[i].selectable())
        .collect();
    if !selectable.contains(&st.hot) {
        st.hot = selectable.first().copied().unwrap_or(0);
    }
    let mut result = DropOut::Stay;
    ctx.input_mut(|i| {
        let pos = selectable.iter().position(|&s| s == st.hot).unwrap_or(0);
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) && !selectable.is_empty() {
            st.hot = selectable[(pos + 1) % selectable.len()];
            st.by_key = true;
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowUp) && !selectable.is_empty() {
            st.hot = selectable[(pos + selectable.len() - 1) % selectable.len()];
            st.by_key = true;
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
            result = DropOut::Move(1);
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
            result = DropOut::Move(-1);
        }
        // Items numbered `1 name` (recent files) answer to their digit.
        for (d, key) in [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ]
        .into_iter()
        .enumerate()
        {
            let prefix = format!("{} ", d + 1);
            if let Some(Item::Action { action, .. }) = items.iter().find(|it| {
                matches!(it, Item::Action { label, enabled: true, .. } if label.starts_with(&prefix))
            }) && i.consume_key(Modifiers::NONE, key)
            {
                result = DropOut::Chose(action.clone());
            }
        }
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            result = DropOut::Close;
        }
        if (i.consume_key(Modifiers::NONE, Key::Enter)
            || i.consume_key(Modifiers::NONE, Key::Space))
            && let Some(Item::Action {
                action,
                enabled: true,
                ..
            }) = items.get(st.hot)
        {
            result = DropOut::Chose(action.clone());
        }
    });

    // The wheel scrolls; keys bring the hot item into view.
    let hover = ctx.input(|i| i.pointer.hover_pos());
    let wheel = if hover.is_some_and(|h| rect.contains(h)) {
        crate::tui::list::wheel_rows(ctx, id)
    } else {
        0
    };
    if wheel != 0 {
        st.top = (st.top as i64 + wheel).max(0) as usize;
    } else if st.by_key {
        if st.hot < st.top {
            st.top = st.hot;
        } else if st.hot >= st.top + shown {
            st.top = st.hot + 1 - shown;
        }
    }
    st.top = st.top.min(items.len() - shown);
    let top = st.top;

    // Unfolds from what opened it, and folds back up as it goes.
    presence::keep(
        ctx,
        LayerId::new(Order::Foreground, id),
        Look::slide(Vec2::new(0.0, -4.0), Exit::Rise(4.0)).fast(),
    );
    Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            let term = Term::new(ui.painter().clone());
            frame::draw(
                &term,
                rect,
                &BoxStyle {
                    fill: p.bg,
                    elevated: Some(p.shadow_overlay),
                    ..BoxStyle::new(Border::Rounded, p.accent)
                },
            );
            let body =
                Rect::from_min_max(rect.min + Vec2::new(CW, CH), rect.max - Vec2::new(CW, CH));
            let bar_y = motion::tween(
                ctx,
                id.with("bar"),
                st.hot as f32 - top as f32,
                tokens::DURATION_FAST,
                Ease::Snap,
            );
            if top > 0 {
                term.text(
                    Pos2::new(rect.max.x - 3.0 * CW, rect.min.y),
                    "▲",
                    Ink::new(p.accent),
                );
            }
            if top + shown < items.len() {
                term.text(
                    Pos2::new(rect.max.x - 3.0 * CW, rect.max.y - CH),
                    "▼",
                    Ink::new(p.accent),
                );
            }
            if !selectable.is_empty() && (top..top + shown).contains(&st.hot) {
                let bar = Rect::from_min_size(
                    Pos2::new(body.min.x, body.min.y + bar_y * CH),
                    Vec2::new(body.width(), CH),
                );
                term.fill(bar, p.selection_bg);
            }
            for (i, it) in items.iter().enumerate().skip(top).take(shown) {
                let y = body.min.y + (i - top) as f32 * CH;
                let r = Rect::from_min_size(Pos2::new(body.min.x, y), Vec2::new(body.width(), CH));
                match it {
                    Item::Separator => {
                        term.hline(r.min.x, r.max.x, y, Stroke::new(STROKE_LIGHT, p.fg_faint));
                    }
                    Item::Action {
                        label,
                        shortcut,
                        action,
                        checked,
                        enabled,
                        icon,
                    } => {
                        let resp = ui.interact(r, id.with(("item", i)), Sense::click());
                        if resp.hovered()
                            && *enabled
                            && ctx.input(|i| i.pointer.delta() != Vec2::ZERO)
                        {
                            st.hot = i;
                            st.by_key = false;
                        }
                        if resp.clicked() && *enabled {
                            result = DropOut::Chose(action.clone());
                        }
                        let hot = st.hot == i;
                        let fg = if !enabled {
                            p.fg_faint
                        } else if hot {
                            p.selection_fg
                        } else {
                            p.fg
                        };
                        // Unavailable items say so with a mark, not only grey.
                        let mark = match checked {
                            Some(true) => "✓",
                            _ if !enabled => "–",
                            _ => " ",
                        };
                        let mark_c = if hot {
                            p.selection_fg
                        } else if !enabled {
                            p.fg_faint
                        } else {
                            p.success
                        };
                        term.text(Pos2::new(r.min.x + CW, y), mark, Ink::new(mark_c));
                        if icon_w > 0.0
                            && let Some(c) = icon
                        {
                            let ic = if hot {
                                p.selection_fg
                            } else if !enabled {
                                p.fg_faint
                            } else {
                                p.fg_muted
                            };
                            term.text(
                                Pos2::new(r.min.x + 3.0 * CW, y),
                                &c.to_string(),
                                Ink::new(ic),
                            );
                        }
                        term.text(
                            Pos2::new(r.min.x + 3.0 * CW + icon_w, y),
                            label,
                            Ink::new(fg),
                        );
                        let kc = if hot { p.selection_fg } else { p.fg_muted };
                        term.text_right(Pos2::new(r.max.x - CW, y), shortcut, Ink::new(kc));
                    }
                }
            }
        });
    result
}

/// What a right-click menu remembers between frames.
#[derive(Clone)]
struct Popup<A> {
    at: Pos2,
    items: Vec<Item<A>>,
    st: State,
}

/// A right-click menu: pass `open` on the frame it's asked for (where, and
/// what it offers); it stays until something is chosen, esc, or a click
/// elsewhere. Returns the chosen action.
pub fn context_menu<A: Clone + Send + Sync + 'static>(
    ctx: &Context,
    id: Id,
    open: Option<(Pos2, Vec<Item<A>>)>,
) -> Option<A> {
    let key = id.with("context menu");
    if let Some((at, items)) = open {
        let p = Popup {
            at,
            items,
            st: State {
                open: Some(0),
                ..State::default()
            },
        };
        ctx.data_mut(|d| d.insert_temp(key, p));
    }
    let mut m: Popup<A> = ctx.data(|d| d.get_temp(key))?;
    // Keep it on screen: flip left or up from the pointer if it would spill.
    let size = drop_size(ctx, &m.items);
    let screen = ctx.content_rect();
    let mut at = m.at;
    if at.x + size.x > screen.max.x {
        at.x = (at.x - size.x).max(screen.min.x);
    }
    if at.y + size.y > screen.max.y {
        at.y = (at.y - size.y).max(screen.min.y);
    }
    let mut chosen = None;
    let mut done = false;
    match dropdown(ctx, key, at, &m.items, &mut m.st) {
        DropOut::Chose(a) => {
            chosen = Some(a);
            done = true;
        }
        DropOut::Close => done = true,
        DropOut::Move(_) | DropOut::Stay => {}
    }
    let clicked_elsewhere = ctx.input(|i| i.pointer.any_pressed())
        && ctx
            .pointer_interact_pos()
            .is_some_and(|pos| !ctx.layer_id_at(pos).is_some_and(|l| l.id == key));
    if done || clicked_elsewhere {
        ctx.data_mut(|d| d.remove::<Popup<A>>(key));
    } else {
        ctx.data_mut(|d| d.insert_temp(key, m));
    }
    chosen
}

/// Whether the right-click menu `id` is open: the list under it should
/// leave the keys to it.
pub fn context_menu_open<A: Clone + Send + Sync + 'static>(ctx: &Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<Popup<A>>(id.with("context menu")).is_some())
}
