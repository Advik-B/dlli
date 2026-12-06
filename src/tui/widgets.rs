//! The small parts: Button, Badge, Kbd, Stat, Sparkline, heat cells, Spinner,
//! Skeleton, EmptyState, Toasts, Tooltip and Dialog.

use egui::{
    Area, Color32, Context, CornerRadius, Id, Key, LayerId, Order, Pos2, Rect, Response, Sense,
    Shadow, Ui, UiBuilder, Vec2,
};

use super::frame::{self, Border, BoxStyle};
use super::grid::{CH, CW, Ink, RADIUS_ROUND, STROKE_LIGHT, Span, Term, fit_cols, truncate, width};
use super::motion::{self, Ease};
use super::theme::{mix, pal};
use super::tokens;

/// Huh's button: a filled run with two columns of padding.
/// `focused` marks the default action; hover looks the same, as in a terminal.
pub fn button(ui: &mut Ui, pos: Pos2, label: &str, focused: bool) -> Response {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let w = (width(label) + 4) as f32 * CW;
    let rect = Rect::from_min_size(pos, Vec2::new(w, CH));
    let resp = ui.interact(
        rect,
        ui.scope_id()
            .with(("button", label, pos.x as i32, pos.y as i32)),
        Sense::click(),
    );
    let on = focused || resp.hovered() || resp.has_focus();
    let t = motion::tween(
        &ctx,
        resp.id.with("wipe"),
        if on { 1.0 } else { 0.0 },
        tokens::DURATION_BASE,
        Ease::Glide,
    );

    let term = Term::new(ui.painter().clone());
    if t > 0.01 && focused {
        let glow = Shadow {
            offset: [0, 0],
            blur: 12,
            spread: 0,
            color: p.shadow_glow,
        };
        term.painter.add(glow.as_shape(rect, CornerRadius::ZERO));
    }
    term.fill(rect, p.bg_control);
    // The highlight wipes in from the left.
    let wipe = Rect::from_min_size(rect.min, Vec2::new(rect.width() * t, CH));
    term.fill(wipe, p.highlight);
    term.text(
        pos + Vec2::new(2.0 * CW, 0.0),
        label,
        Ink::new(mix(p.fg, p.on_highlight, t)),
    );
    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

#[derive(Clone, Copy)]
pub enum Tone {
    Badge,
    Highlight,
    Selection,
    Muted,
}

/// A filled title run with one column of padding. Returns the end x.
pub fn badge(term: &Term, ctx: &Context, pos: Pos2, text: &str, tone: Tone) -> f32 {
    let p = pal(ctx);
    let (bg, fg) = match tone {
        Tone::Badge => (p.badge_bg, p.badge_fg),
        Tone::Highlight => (p.highlight, p.on_highlight),
        Tone::Selection => (p.selection_bg, p.selection_fg),
        Tone::Muted => (p.bg_control, p.fg),
    };
    term.text(pos, &format!(" {text} "), Ink::new(fg).bg(bg))
}

/// `ctrl+k` as ` ctrl `+` k `. Returns the end x.
pub fn kbd(term: &Term, ctx: &Context, pos: Pos2, keys: &str) -> f32 {
    let p = pal(ctx);
    let mut x = pos.x;
    for (i, k) in keys.split('+').enumerate() {
        if i > 0 {
            x = term.text(Pos2::new(x, pos.y), "+", Ink::new(p.fg_muted));
        }
        x = term.text(
            Pos2::new(x, pos.y),
            &format!(" {k} "),
            Ink::new(p.fg).bg(p.bg_control),
        );
    }
    x
}

/// A label over a big value (`scale` cells per character).
pub fn stat(
    term: &Term,
    ctx: &Context,
    pos: Pos2,
    label: &str,
    value: &str,
    unit: &str,
    scale: f32,
) -> Rect {
    let p = pal(ctx);
    term.text(pos, label, Ink::new(p.fg_muted));
    let vy = pos.y + CH;
    let end = term.spans_scaled(
        Pos2::new(pos.x, vy),
        &[(value, Ink::new(p.fg).bold())],
        scale,
    );
    if !unit.is_empty() {
        term.text(
            Pos2::new(end + CW, vy + (scale - 1.0) * CH),
            unit,
            Ink::new(p.fg_muted).fine(),
        );
    }
    Rect::from_min_max(pos, Pos2::new(end, vy + scale * CH))
}

const SPARK: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// One row of `▁▂▃▅▇` for values between `lo` and `hi`.
pub fn sparkline(values: &[f32], lo: f32, hi: f32) -> String {
    let span = (hi - lo).max(1e-6);
    values
        .iter()
        .map(|v| SPARK[(((v - lo) / span) * 7.0).round().clamp(0.0, 7.0) as usize])
        .collect()
}

/// A density cell: ` ░▒▓█` for 0..=1.
pub fn heat(v: f32) -> char {
    [' ', '░', '▒', '▓', '█'][((v.clamp(0.0, 1.0)) * 4.0).round() as usize]
}

/// A bar `cols` wide filled to `frac`, with eighth-blocks at the end.
pub fn bar(frac: f32, cols: usize) -> (String, String) {
    const EIGHTHS: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    let cells = frac.clamp(0.0, 1.0) * cols as f32;
    let full = cells.floor() as usize;
    let mut s = "█".repeat(full);
    let rem = ((cells - full as f32) * 8.0).floor() as usize;
    if full < cols && rem > 0 {
        s.push(EIGHTHS[rem]);
    }
    let empty = cols - width(&s);
    (s, "░".repeat(empty))
}

/// The Bubbles `dot` spinner, ten frames a second.
pub fn spinner(ctx: &Context) -> char {
    const FRAMES: [char; 8] = ['⣾', '⣽', '⣻', '⢿', '⡿', '⣟', '⣯', '⣷'];
    if motion::reduced(ctx) {
        return FRAMES[0];
    }
    ctx.request_repaint_after_secs(0.1);
    FRAMES[((ctx.input(|i| i.time) * 10.0) as usize) % FRAMES.len()]
}

/// Runs of `░` in `fg-faint` with a six-column `fg-muted` band sweeping across.
pub fn skeleton(term: &Term, ctx: &Context, rect: Rect, lines: usize) {
    let p = pal(ctx);
    let cols = (rect.width() / CW) as usize;
    let sweep = if motion::reduced(ctx) {
        None
    } else {
        ctx.request_repaint();
        let t = ctx.input(|i| i.time) as f32;
        Some(((t / 1.4).fract() * (cols + 12) as f32) as i32 - 6)
    };
    for l in 0..lines {
        let y = rect.min.y + l as f32 * CH * 2.0;
        if y + CH > rect.max.y {
            break;
        }
        let w = if l + 1 == lines {
            cols * 6 / 10
        } else {
            cols.saturating_sub((l * 7) % 9)
        };
        for c in 0..w {
            let lit = sweep.is_some_and(|s| (c as i32) >= s && (c as i32) < s + 6);
            let color = if lit { p.fg_muted } else { p.fg_faint };
            term.text(
                Pos2::new(rect.min.x + c as f32 * CW, y),
                "░",
                Ink::new(color),
            );
        }
    }
}

/// What a screen shows when there is nothing in it yet. Prints mark, title, help,
/// button in that order. Returns true when the button was clicked.
pub fn empty_state(
    ui: &mut Ui,
    rect: Rect,
    title: &str,
    help: &str,
    action: Option<&str>,
    key: u64,
) -> bool {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let since = motion::since(&ctx, ui.scope_id().with("empty"), key);
    let step = |i: usize| {
        motion::progress(
            &ctx,
            since,
            i as f32 * 0.09,
            tokens::DURATION_BASE,
            Ease::Glide,
        )
    };

    // The help wraps to the room there is (whole words), the title cuts.
    let room = (fit_cols(rect.width()).saturating_sub(2)).max(14);
    let lines: Vec<String> = textwrap::wrap(help, room)
        .into_iter()
        .map(|l| l.into_owned())
        .collect();
    let title = truncate(title, room);
    let more = lines.len().saturating_sub(1) as f32 * CH;
    let w = lines
        .iter()
        .map(|l| width(l))
        .chain([width(&title), 14])
        .max()
        .unwrap_or(14) as f32
        * CW;
    let h = 9.0 * CH + more;
    let x = rect.min.x + (((rect.width() - w) / 2.0) / CW).floor().max(1.0) * CW;
    let y = rect.min.y + (((rect.height() - h) / 2.0) / CH).floor().max(1.0) * CH;

    // The mark: a rounded box holding a prompt. No cursor, so it doesn't look like a field.
    let mut t0 = Term::new(ui.painter().clone());
    t0.painter.multiply_opacity(step(0));
    let mark = Rect::from_min_size(Pos2::new(x, y), Vec2::new(7.0 * CW, 3.0 * CH));
    frame::draw(
        &t0,
        mark,
        &BoxStyle {
            reveal: step(0),
            ..BoxStyle::new(Border::Rounded, p.border)
        },
    );
    t0.text(Pos2::new(x + 3.0 * CW, y + CH), ">", Ink::new(p.highlight));

    let mut t1 = Term::new(ui.painter().clone());
    t1.painter.multiply_opacity(step(1));
    t1.text(
        Pos2::new(x, y + 4.0 * CH),
        &title,
        Ink::new(p.accent).bold(),
    );
    let mut t2 = Term::new(ui.painter().clone());
    t2.painter.multiply_opacity(step(2));
    for (i, l) in lines.iter().enumerate() {
        t2.text(
            Pos2::new(x, y + (5 + i) as f32 * CH),
            l,
            Ink::new(p.fg_muted),
        );
    }

    match action {
        Some(label) if step(3) > 0.0 => {
            ui.scope(|ui| {
                ui.multiply_opacity(step(3));
                button(ui, Pos2::new(x, y + 7.0 * CH + more), label, true).clicked()
            })
            .inner
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    Success,
    Error,
    Warning,
    Info,
}

impl Level {
    pub fn mark(self) -> &'static str {
        match self {
            Level::Success => "✓",
            Level::Error => "*",
            Level::Warning => "!",
            Level::Info => "•",
        }
    }
    pub fn color(self, ctx: &Context) -> Color32 {
        let p = pal(ctx);
        match self {
            Level::Success => p.success,
            Level::Error => p.error,
            Level::Warning => p.warning,
            Level::Info => p.info,
        }
    }
}

#[derive(Clone, Debug)]
struct Toast {
    level: Level,
    text: String,
    /// When it was raised, by the clock: the frame's time is when the frame
    /// began, and a dialog that held the frame (Save as) would leave a toast
    /// raised after it already gone.
    born: std::time::Instant,
    serial: u64,
}

/// One toast at a time: the newest replaces the last.
#[derive(Default)]
pub struct Toasts {
    current: Option<Toast>,
    serial: u64,
}

impl Toasts {
    pub fn push(&mut self, ctx: &Context, level: Level, text: impl Into<String>) {
        self.serial += 1;
        self.current = Some(Toast {
            level,
            text: text.into(),
            born: std::time::Instant::now(),
            serial: self.serial,
        });
        ctx.request_repaint();
    }

    /// Draws the current toast at the bottom right of `area`.
    pub fn show(&mut self, ctx: &Context, area: Rect) {
        let Some(t) = self.current.clone() else {
            return;
        };
        let p = pal(ctx);
        let age = t.born.elapsed().as_secs_f32();
        let life = 4.0;

        let text = truncate(&t.text, 48);
        let cols = width(&text) + 2 + 6;
        let rect = Rect::from_min_size(
            Pos2::new(area.max.x - (cols as f32 + 2.0) * CW, area.max.y - 4.0 * CH),
            Vec2::new(cols as f32 * CW, 3.0 * CH),
        );
        let id = Id::unique(("toast", t.serial));
        let layer = LayerId::new(Order::Foreground, id);
        let hovered = ctx
            .pointer_hover_pos()
            .is_some_and(|pos| rect.contains(pos));
        if hovered {
            // Hovering holds the timer.
            if let Some(cur) = &mut self.current {
                cur.born =
                    std::time::Instant::now() - std::time::Duration::from_secs_f32(age.min(1.0));
            }
        }
        let enter = motion::progress(ctx, age, 0.0, tokens::DURATION_BASE, Ease::Glide);
        let leave = if age > life {
            motion::progress(ctx, age - life, 0.0, tokens::DURATION_FAST, Ease::Glide)
        } else {
            0.0
        };
        if leave >= 1.0 {
            self.current = None;
            return;
        }
        ctx.request_repaint_after_secs(0.25);
        let r = rect.translate(Vec2::new(0.0, (1.0 - enter) * CH));
        let mut term = Term::new(ctx.layer_painter(layer));
        term.painter.multiply_opacity(enter * (1.0 - leave));
        let color = t.level.color(ctx);
        frame::draw(
            &term,
            r,
            &BoxStyle {
                fill: p.bg,
                elevated: Some(p.shadow_overlay),
                ..BoxStyle::new(Border::Rounded, color)
            },
        );
        let spans: [Span; 2] = [
            (&format!("{} ", t.level.mark()), Ink::new(color).bold()),
            (&text, Ink::new(p.fg)),
        ];
        term.spans(Pos2::new(r.min.x + 2.0 * CW, r.min.y + CH), &spans);
    }
}

/// Which target's tooltip is showing, and since when.
#[derive(Clone, Copy)]
struct TipShown {
    id: Id,
    at: f64,
}

/// A one-line hint by the mouse, as Dear ImGui does it: once the pointer
/// has rested on the target for 450ms, a rounded `bg-raised` box with a
/// border and a shadow appears just below and right of the pointer, and
/// follows it until it leaves the target. Near the window's right or bottom
/// edge it goes on the other side of the pointer.
/// A click on the target puts it away until the pointer leaves, as VS
/// Code's tooltips do. Docs don't go in these: they go in a card the
/// pointer can move onto (`editor::card::show`).
pub fn tooltip(ctx: &Context, resp: &Response, text: &str) {
    let key = Id::unique("tooltip-shown");
    let shown = ctx
        .data(|d| d.get_temp::<TipShown>(key))
        .filter(|s| s.id == resp.id);
    let pointer = ctx.pointer_hover_pos();
    // A click on the target puts its tooltip away until the pointer
    // leaves it, as VS Code's do.
    let gone_key = Id::unique("tooltip-dismissed");
    let gone = ctx.data(|d| d.get_temp::<Id>(gone_key)) == Some(resp.id);
    let (true, Some(pointer)) = (resp.hovered(), pointer) else {
        if shown.is_some() {
            ctx.data_mut(|d| d.remove::<TipShown>(key));
        }
        if gone {
            ctx.data_mut(|d| d.remove::<Id>(gone_key));
        }
        return;
    };
    if gone || ctx.input(|i| i.pointer.any_pressed()) {
        ctx.data_mut(|d| {
            d.insert_temp(gone_key, resp.id);
            d.remove::<TipShown>(key);
        });
        return;
    }
    let now = ctx.input(|i| i.time);
    // When a tooltip was last on screen, any target's.
    let last_key = Id::unique("tooltip-last");
    let at = match shown {
        Some(s) => s.at,
        None => {
            // Straight over from another control's tooltip, as with a held
            // key (motion::since): it shows at once, finished.
            let last: Option<f64> = ctx.data(|d| d.get_temp(last_key));
            let at = if last.is_some_and(|l| now - l < motion::SKIM) {
                now - 3600.0
            } else {
                // Otherwise once the pointer rests; the clock restarts
                // whenever it moves.
                let since = ctx.input(|i| i.pointer.time_since_last_movement());
                let delay = 0.45;
                if since < delay {
                    ctx.request_repaint_after_secs(delay - since);
                    return;
                }
                now
            };
            ctx.data_mut(|d| d.insert_temp(key, TipShown { id: resp.id, at }));
            at
        }
    };
    ctx.data_mut(|d| d.insert_temp(last_key, now));
    let p = pal(ctx);
    let t = motion::progress(
        ctx,
        (now - at) as f32,
        0.0,
        tokens::DURATION_FAST,
        Ease::Glide,
    );
    let screen = ctx.content_rect();

    // Padding around the text, and where the box goes from the pointer's
    // tip: clear of the arrow (or hand) cursor, as ImGui places it.
    const PAD: f32 = 3.0;
    const OFFSET: Vec2 = Vec2::new(12.0, 20.0);
    let room = ((screen.width() - 2.0) / CW) as usize;
    let text = &truncate(text, room.saturating_sub(2).max(1));
    let size = Vec2::new((width(text) + 2) as f32 * CW, CH + 2.0 * PAD);
    let mut min = pointer + OFFSET;
    if min.x + size.x > screen.max.x - 1.0 {
        min.x = (pointer.x - 4.0 - size.x).max(screen.min.x + 1.0);
    }
    if min.y + size.y > screen.max.y - 1.0 {
        min.y = (pointer.y - 4.0 - size.y).max(screen.min.y + 1.0);
    }
    let bubble = Rect::from_min_size(min, size);

    let layer = LayerId::new(Order::Tooltip, Id::unique("tooltip-layer"));
    let mut term = Term::new(ctx.layer_painter(layer));
    term.painter.multiply_opacity(t);
    let radius = CornerRadius::same(RADIUS_ROUND as u8);
    term.painter.rect_filled(
        bubble.translate(Vec2::new(3.0, 4.0)),
        radius,
        p.shadow_overlay,
    );
    term.painter.rect(
        bubble,
        radius,
        p.bg_raised,
        egui::Stroke::new(STROKE_LIGHT, p.border),
        egui::StrokeKind::Inside,
    );
    term.text(
        Pos2::new(bubble.min.x + CW, bubble.min.y + PAD),
        text,
        Ink::new(p.fg),
    );
}

pub struct DialogOut {
    pub close: bool,
}

/// A floating box over a scrim. `body` draws into the inside rect.
pub fn dialog(
    ctx: &Context,
    id: Id,
    title: &str,
    cols: usize,
    rows: usize,
    body: impl FnOnce(&mut Ui, Rect),
) -> DialogOut {
    let p = pal(ctx);
    let screen = ctx.content_rect();
    let since = motion::since(ctx, id.with("open"), 1);
    let t = motion::progress(ctx, since, 0.0, tokens::DURATION_BASE, Ease::Snap);
    let mut close = false;

    Area::new(id.with("scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let r = ui.interact(screen, id.with("scrim-hit"), Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                p.scrim.gamma_multiply(t.clamp(0.0, 1.0)),
            );
            if r.clicked() {
                close = true;
            }
        });

    let size = Vec2::new(cols as f32 * CW, rows as f32 * CH);
    let pos = Pos2::new(
        ((screen.center().x - size.x / 2.0) / CW).round() * CW,
        ((screen.center().y - size.y / 2.0) / CH).round() * CH + (1.0 - t) * 6.0,
    );
    let area = Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let rect = Rect::from_min_size(pos, size);
            ui.allocate_rect(rect, Sense::click());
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
            frame::title(&term, rect, title, Ink::new(p.accent).bold(), p.bg);
            let inner = Rect::from_min_max(
                rect.min + Vec2::new(2.0 * CW, CH),
                rect.max - Vec2::new(2.0 * CW, CH),
            );
            let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
            body(&mut child, inner);
        });
    ctx.move_to_top(area.response.layer_id);
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        close = true;
    }
    DialogOut { close }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltips_wait_then_show_at_once_from_one_to_the_next() {
        let ctx = Context::default();
        let a = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(50.0, 20.0));
        let b = Rect::from_min_size(Pos2::new(60.0, 0.0), Vec2::new(50.0, 20.0));
        // A frame at time `t`, the pointer moving to `to` if given; returns
        // which target's tooltip shows and how far into its fade it is.
        let frame = |t: f64, to: Option<(f32, f32)>| {
            let input = egui::RawInput {
                time: Some(t),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0))),
                events: to
                    .map(|(x, y)| vec![egui::Event::PointerMoved(Pos2::new(x, y))])
                    .unwrap_or_default(),
                ..Default::default()
            };
            let mut out = None;
            ctx.run_ui(input, |ui| {
                for (name, r) in [("a", a), ("b", b)] {
                    let resp = ui.interact(r, Id::unique(name), Sense::hover());
                    tooltip(ui.ctx(), &resp, name);
                }
                let shown = ui
                    .ctx()
                    .data(|d| d.get_temp::<TipShown>(Id::unique("tooltip-shown")));
                out = shown.map(|s| (s.id, t - s.at));
            })
            .textures_delta
            .clear();
            out
        };
        // Onto a: nothing until the pointer has rested.
        assert_eq!(frame(10.0, Some((10.0, 10.0))), None);
        assert_eq!(frame(10.2, None), None);
        let (id, since) = frame(10.5, None).unwrap();
        assert_eq!((id, since), (Id::unique("a"), 0.0));
        // Straight over to b: shown at once, finished.
        let (id, since) = frame(10.6, Some((80.0, 10.0))).unwrap();
        assert_eq!(id, Id::unique("b"));
        assert!(since > 60.0);
        // Off both, a pause, then back onto a: it waits again.
        assert_eq!(frame(10.7, Some((200.0, 10.0))), None);
        assert_eq!(frame(12.0, Some((10.0, 10.0))), None);
        assert_eq!(frame(12.1, None), None);
    }
}
