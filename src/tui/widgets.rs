//! The small parts: Button, Badge, Kbd, Stat, Sparkline, heat cells, Spinner,
//! Skeleton, EmptyState, Toasts, Tooltip and Dialog.

use egui::{
    Area, Color32, Context, CornerRadius, Id, Key, LayerId, Modifiers, Order, Pos2, Rect, Response,
    Sense, Shadow, Ui, UiBuilder, Vec2,
};

use super::frame::{self, Border, BoxStyle};
use super::grid::{CH, CW, Ink, RADIUS_ROUND, STROKE_LIGHT, Span, Term, fit_cols, truncate, width};
use super::motion::{self, Ease};
use super::presence::{self, Exit, Look};
use super::theme::{mix, pal};
use super::tokens;
use super::tokens::Palette;

/// Huh's button: a filled run with two columns of padding.
/// `focused` marks the default action; hover looks the same, as in a terminal.
pub fn button(ui: &mut Ui, pos: Pos2, label: &str, focused: bool) -> Response {
    button_ex(ui, pos, label, focused, focused)
}

/// A button `lit` with `highlight` (the default, or the one the pointer is
/// on) that glows only with `glow`: keyboard focus, so a dialog opened by
/// mouse shows no focus ring.
pub fn button_ex(ui: &mut Ui, pos: Pos2, label: &str, lit: bool, glow: bool) -> Response {
    button_in(ui, pos, label, lit, glow, 0.0)
}

/// A button for a row of a list (a setting's `Clear…`): its fill stands two
/// pixels clear of the rows above and below, so two on rows in a row read
/// as two.
pub fn row_button(ui: &mut Ui, pos: Pos2, label: &str) -> Response {
    button_in(ui, pos, label, false, false, 2.0)
}

fn button_in(ui: &mut Ui, pos: Pos2, label: &str, lit: bool, glow: bool, inset: f32) -> Response {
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
    let on = lit || resp.hovered() || resp.has_focus();
    let t = motion::tween(
        &ctx,
        resp.id.with("wipe"),
        if on { 1.0 } else { 0.0 },
        tokens::DURATION_BASE,
        Ease::Glide,
    );
    // A press sinks the fill a little, so a click is felt.
    let press = motion::tween(
        &ctx,
        resp.id.with("press"),
        if resp.is_pointer_button_down_on() {
            1.0
        } else {
            0.0
        },
        tokens::DURATION_FAST,
        Ease::Glide,
    );

    let term = Term::new(ui.painter().clone());
    if t > 0.01 && glow {
        let glow = Shadow {
            offset: [0, 0],
            blur: 12,
            spread: 0,
            color: p.shadow_glow,
        };
        term.painter.add(glow.as_shape(rect, CornerRadius::ZERO));
    }
    let fill = rect.shrink2(Vec2::new(0.0, inset));
    term.fill(fill, p.bg_control);
    // The highlight wipes in from the left.
    let wipe = Rect::from_min_size(fill.min, Vec2::new(fill.width() * t, fill.height()));
    term.fill(wipe, mix(p.highlight, p.bg, press * 0.25));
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

/// `bar`, catching up with `frac` over `DURATION_SLOW` (README: progress
/// eases forward). A bar that goes back, a new job, starts there at once.
pub fn bar_eased(ctx: &Context, id: Id, frac: f32, cols: usize) -> (String, String) {
    let shown: Option<f32> = ctx.data(|d| d.get_temp(id.with("bar-last")));
    if shown.is_some_and(|s| frac < s) {
        motion::jump(ctx, id, frac);
    }
    ctx.data_mut(|d| d.insert_temp(id.with("bar-last"), frac));
    let f = motion::tween(ctx, id, frac, tokens::DURATION_SLOW, Ease::Glide);
    bar(f, cols)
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
        // A newer toast takes its place while this one fades.
        presence::keep(ctx, layer, Look::exit(Exit::Fade));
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
    // Fades as it goes. Straight over to another target it stays, as one
    // layer, so nothing fades.
    presence::keep(ctx, layer, Look::exit(Exit::Fade));
}

/// TUI Switch: a one-cell knob on a heavy four-column track, `█━━━` off and
/// `━━━█` on. Off is `fg-muted` on `fg-faint`, on is all `success`; the knob
/// glides with `ease-snap` and the colours cross-fade. For settings that take
/// effect at once. Click it to flip it.
pub fn switch(ui: &mut Ui, pos: Pos2, on: bool) -> Response {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let rect = Rect::from_min_size(pos, Vec2::new(4.0 * CW, CH));
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("switch", pos.x as i32, pos.y as i32)),
        Sense::click(),
    );
    let k = motion::tween(
        &ctx,
        resp.id.with("knob"),
        if on { 1.0 } else { 0.0 },
        tokens::DURATION_FAST,
        Ease::Snap,
    );
    let hot = motion::tween(
        &ctx,
        resp.id.with("hot"),
        if resp.hovered() { 1.0 } else { 0.0 },
        tokens::DURATION_FAST,
        Ease::Glide,
    );
    let c = k.clamp(0.0, 1.0);
    let track = mix(mix(p.fg_faint, p.success, c), p.fg, hot * 0.2);
    let knob = mix(mix(p.fg_muted, p.success, c), p.fg, hot * 0.2);
    let term = Term::new(ui.painter().clone());
    term.hline(
        rect.min.x,
        rect.max.x,
        rect.min.y,
        egui::Stroke::new(super::grid::STROKE_HEAVY, track),
    );
    let x = rect.min.x + k * 3.0 * CW;
    term.painter.rect_filled(
        Rect::from_min_size(Pos2::new(x, rect.min.y + 2.0), Vec2::new(CW, CH - 4.0)),
        CornerRadius::same(2),
        knob,
    );
    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// TUI SegmentedControl: two to four choices on a `bg-control` run, the
/// chosen one under a `highlight` thumb that glides to it (`duration-fast`,
/// `ease-snap`). Segments are as wide as the longest label plus four columns.
/// Returns the segment clicked.
pub fn segmented(ui: &mut Ui, pos: Pos2, options: &[&str], sel: usize, id: Id) -> Option<usize> {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let seg = (options.iter().map(|o| width(o)).max().unwrap_or(0) + 4) as f32 * CW;
    let rects: Vec<Rect> = (0..options.len())
        .map(|i| Rect::from_min_size(pos + Vec2::new(i as f32 * seg, 0.0), Vec2::new(seg, CH)))
        .collect();
    let resps: Vec<Response> = rects
        .iter()
        .enumerate()
        .map(|(i, r)| ui.interact(*r, id.with(("seg", i)), Sense::click()))
        .collect();
    let x = motion::tween(
        &ctx,
        id.with("thumb"),
        sel as f32,
        tokens::DURATION_FAST,
        Ease::Snap,
    );

    let term = Term::new(ui.painter().clone());
    let all = Rect::from_min_max(rects[0].min, rects[rects.len() - 1].max);
    term.fill(all, p.bg_control);
    for (i, r) in resps.iter().enumerate() {
        let hot = motion::tween(
            &ctx,
            id.with(("seg-hot", i)),
            if r.hovered() && i != sel { 1.0 } else { 0.0 },
            tokens::DURATION_FAST,
            Ease::Glide,
        );
        if hot > 0.0 {
            term.fill(rects[i], mix(p.bg_control, p.bg_raised, hot));
        }
        if r.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    term.fill(
        Rect::from_min_size(pos + Vec2::new(x * seg, 0.0), Vec2::new(seg, CH)),
        p.highlight,
    );
    for (i, o) in options.iter().enumerate() {
        let under = (1.0 - (x - i as f32).abs()).clamp(0.0, 1.0);
        term.text_center(rects[i], o, Ink::new(mix(p.fg, p.on_highlight, under)));
    }
    resps.iter().position(|r| r.clicked())
}

/// `‹ value ›`, `cols` wide: the arrows are buttons that step the value
/// down and up, and a new value rolls in from half a row below. Returns -1,
/// 0 or 1.
pub fn stepper(ui: &mut Ui, pos: Pos2, value: &str, cols: usize, id: Id) -> i32 {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let rect = Rect::from_min_size(pos, Vec2::new(cols as f32 * CW, CH));
    let left = Rect::from_min_size(pos, Vec2::new(2.0 * CW, CH));
    let right = Rect::from_min_size(
        Pos2::new(rect.max.x - 2.0 * CW, pos.y),
        Vec2::new(2.0 * CW, CH),
    );
    let term = Term::new(ui.painter().clone());
    let mut step = 0;
    for (r, glyph, d) in [(left, "‹", -1), (right, "›", 1)] {
        let resp = ui.interact(r, id.with(("step", d)), Sense::click());
        let hot = motion::tween(
            &ctx,
            id.with(("step-hot", d)),
            if resp.hovered() { 1.0 } else { 0.0 },
            tokens::DURATION_FAST,
            Ease::Glide,
        );
        term.painter.rect_filled(
            r,
            CornerRadius::same(RADIUS_ROUND as u8),
            mix(p.bg, p.bg_raised, hot),
        );
        term.text_center(r, glyph, Ink::new(mix(p.fg_muted, p.highlight, hot)).bold());
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            step = d;
        }
    }
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        value.hash(&mut h);
        h.finish()
    };
    let k = motion::progress(
        &ctx,
        motion::since(&ctx, id.with("value"), key),
        0.0,
        tokens::DURATION_FAST,
        Ease::Glide,
    );
    let mid = Rect::from_min_max(
        Pos2::new(left.max.x, pos.y),
        Pos2::new(right.min.x, pos.y + CH),
    );
    let mut t = Term::new(ui.painter().with_clip_rect(mid));
    t.painter.multiply_opacity(k);
    t.text_center(
        mid.translate(Vec2::new(0.0, (1.0 - k) * CH / 2.0)),
        value,
        Ink::new(p.fg).bold(),
    );
    step
}
/// What a dialog's user did this frame.
#[derive(Default)]
pub struct DialogOut {
    /// Esc, a click on the scrim or on `×`.
    pub close: bool,
    /// The action button pressed: clicked, or Enter on the lit one.
    pub action: Option<usize>,
}

/// A modal: the TUI Dialog. A floating Box over a scrim with the title and
/// an optional icon in its top border, `×` at its top right, two columns of
/// padding, and buttons in a row at the bottom, the affirmative first, with
/// muted key chips at the right of that row.
///
/// Mouse first: every action is a button, `×` and the scrim close it, and
/// the button under the pointer is the one that's lit. Keys come after: Enter
/// presses the lit button, ←/→ and Tab move between them (and only then does
/// the focus glow show), Esc closes.
///
/// It comes in as the spec says, the scrim fading and the panel popping up
/// six pixels with `ease-snap`, then its body and last its buttons (README:
/// containers, then content, then actions). It leaves faster, sinking back
/// without overshoot (`presence`).
pub struct Dialog<'a> {
    id: Id,
    title: &'a str,
    icon: Option<(char, Color32)>,
    cols: usize,
    rows: usize,
    actions: &'a [&'a str],
    hints: Option<&'a [(&'a str, &'a str)]>,
    tight: bool,
    enter: bool,
}

impl<'a> Dialog<'a> {
    pub fn new(id: Id, title: &'a str) -> Self {
        Self {
            id,
            title,
            icon: None,
            cols: 40,
            rows: 1,
            actions: &[],
            hints: None,
            tight: false,
            enter: true,
        }
    }

    /// An icon before the title, in its tone.
    pub fn icon(mut self, glyph: char, color: Color32) -> Self {
        self.icon = Some((glyph, color));
        self
    }

    /// The body's size in cells. The dialog grows to fit its title and
    /// buttons, and shrinks to fit the window.
    pub fn body(mut self, cols: usize, rows: usize) -> Self {
        self.cols = cols;
        self.rows = rows;
        self
    }

    /// The buttons, the affirmative one first.
    pub fn actions(mut self, labels: &'a [&'a str]) -> Self {
        self.actions = labels;
        self
    }

    /// Key chips, as `(key, what it does)`. By default they name Enter and
    /// Esc for the buttons. Without buttons they sit in the bottom border.
    pub fn hints(mut self, hints: &'a [(&'a str, &'a str)]) -> Self {
        self.hints = Some(hints);
        self
    }

    /// No padding row above the body and one column less at the sides: for
    /// a search box that sits right under the title (the palette, search).
    pub fn tight(mut self) -> Self {
        self.tight = true;
        self
    }

    /// Enter is the body's (a list that opens its rows with it), not the
    /// buttons'.
    pub fn no_enter(mut self) -> Self {
        self.enter = false;
        self
    }

    pub fn show(self, ctx: &Context, body: impl FnOnce(&mut Ui, Rect)) -> DialogOut {
        let p = pal(ctx);
        let id = self.id;
        let screen = ctx.content_rect();
        let since = motion::enter(ctx, id.with("open"));
        let mut out = DialogOut::default();

        // Which button the keyboard moved to: none until a key does.
        let kb_id = id.with("kb");
        let mut kb: Option<usize> = if since == 0.0 {
            None
        } else {
            ctx.data(|d| d.get_temp(kb_id)).flatten()
        };

        let actions = self.actions;
        let hints: Vec<(String, String)> = match self.hints {
            Some(h) => h
                .iter()
                .map(|(k, w)| (k.to_string(), w.to_string()))
                .collect(),
            None => match actions {
                [] => vec![("esc".into(), "close".into())],
                [one] => vec![
                    ("esc".into(), "close".into()),
                    ("enter".into(), one.to_lowercase()),
                ]
                .into_iter()
                .filter(|(k, _)| k == "esc" || one.to_lowercase() != "close")
                .rev()
                .collect(),
                [first, ..] => vec![
                    ("enter".into(), first.to_lowercase()),
                    ("esc".into(), "cancel".into()),
                ],
            },
        };

        // Size: the body, grown to fit the title, the buttons and the chips.
        let pad_x = if self.tight { 2 } else { 3 };
        let top = if self.tight { 1 } else { 2 };
        let bottom = match (actions.is_empty(), self.tight) {
            (false, _) => 3,
            (true, true) => 1,
            (true, false) => 2,
        };
        let actions_w: usize =
            actions.iter().map(|a| width(a) + 4).sum::<usize>() + actions.len().saturating_sub(1);
        let hints_w = hints_width(&hints);
        let title_w = width(self.title) + if self.icon.is_some() { 2 } else { 0 } + 2 + 6;
        let content = self
            .cols
            .max(if actions.is_empty() {
                hints_w + 2
            } else {
                actions_w + hints_w + 4
            })
            .max(title_w.saturating_sub(2 * pad_x - 2));
        let cols = (content + 2 * pad_x).min(fit_cols(screen.width()).saturating_sub(2));
        let rows = (top + self.rows + bottom)
            .min(super::grid::fit_rows(screen.height()).saturating_sub(2));
        let size = Vec2::new(cols as f32 * CW, rows as f32 * CH);
        let pos = Pos2::new(
            ((screen.center().x - size.x / 2.0) / CW).round() * CW,
            ((screen.center().y - size.y / 2.0) / CH).round() * CH,
        );
        let rect = Rect::from_min_size(pos, size);

        let scrim = Area::new(id.with("scrim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let r = ui.interact(screen, id.with("scrim-hit"), Sense::click());
                ui.painter()
                    .rect_filled(screen, CornerRadius::ZERO, p.scrim);
                if r.clicked() {
                    out.close = true;
                }
            });
        presence::keep(
            ctx,
            scrim.response.layer_id,
            Look::slide(Vec2::ZERO, Exit::Fade),
        );

        let area = Area::new(id)
            .order(Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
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
                dialog_title(&term, rect, self.icon, self.title, &p);
                if close_button(ui, rect, id) {
                    out.close = true;
                }

                let body_rect = Rect::from_min_max(
                    rect.min + Vec2::new(pad_x as f32 * CW, top as f32 * CH),
                    Pos2::new(
                        rect.max.x - pad_x as f32 * CW,
                        (rect.min.y + (top + self.rows) as f32 * CH)
                            .min(rect.max.y - bottom as f32 * CH),
                    ),
                );
                let k_body = motion::progress(
                    ctx,
                    since,
                    motion::STAGGER_LIST,
                    tokens::DURATION_BASE,
                    Ease::Glide,
                );
                let mut child = ui.new_child(UiBuilder::new().max_rect(body_rect));
                child.multiply_opacity(k_body);
                body(&mut child, body_rect);

                let k_act = motion::progress(
                    ctx,
                    since,
                    2.0 * motion::STAGGER_LIST,
                    tokens::DURATION_BASE,
                    Ease::Glide,
                );
                if actions.is_empty() {
                    if !hints.is_empty() {
                        let mut t = Term::new(ui.painter().clone());
                        t.painter.multiply_opacity(k_act);
                        let y = rect.max.y - CH;
                        let right = rect.max.x - 2.0 * CW;
                        t.fill(
                            Rect::from_min_max(
                                Pos2::new(right - (hints_w + 2) as f32 * CW, y),
                                Pos2::new(right, y + CH),
                            ),
                            p.bg,
                        );
                        key_hints(&t, &p, Pos2::new(right - CW, y), &hints);
                    }
                    return;
                }
                let y = rect.max.y - 2.0 * CH;
                let row =
                    Rect::from_min_max(Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y + CH));
                let mut aui = ui.new_child(UiBuilder::new().max_rect(row));
                aui.multiply_opacity(k_act);
                let mut x = body_rect.min.x;
                let rects: Vec<Rect> = actions
                    .iter()
                    .map(|a| {
                        let r = Rect::from_min_size(
                            Pos2::new(x, y),
                            Vec2::new((width(a) + 4) as f32 * CW, CH),
                        );
                        x = r.max.x + CW;
                        r
                    })
                    .collect();
                // The one under the pointer is lit; else the keyboard's;
                // else the affirmative one.
                let hovered = ctx
                    .pointer_hover_pos()
                    .and_then(|ptr| rects.iter().position(|r| r.contains(ptr)));
                let lit = hovered.or(kb).unwrap_or(0);
                for (i, a) in actions.iter().enumerate() {
                    if button_ex(&mut aui, rects[i].min, a, i == lit, kb == Some(i)).clicked() {
                        out.action = Some(i);
                    }
                }
                let t = Term::new(aui.painter().clone());
                key_hints(&t, &p, Pos2::new(body_rect.max.x, y), &hints);
            });
        // Over whatever is open already (Settings under its confirm): the
        // scrim dims it, the panel sits on the scrim.
        ctx.move_to_top(scrim.response.layer_id);
        ctx.move_to_top(area.response.layer_id);
        presence::keep(
            ctx,
            area.response.layer_id,
            Look::slide(Vec2::new(0.0, 6.0), Exit::Drop(6.0)).ease(Ease::Snap),
        );

        // Keys, after the body has had its pick of them.
        let typing = ctx.egui_wants_keyboard_input();
        if !actions.is_empty() {
            let n = actions.len();
            let (next, prev, enter) = ctx.input_mut(|i| {
                let tab = i.consume_key(Modifiers::NONE, Key::Tab);
                let back = i.consume_key(Modifiers::SHIFT, Key::Tab);
                let right = !typing && i.consume_key(Modifiers::NONE, Key::ArrowRight);
                let left = !typing && i.consume_key(Modifiers::NONE, Key::ArrowLeft);
                let enter = self.enter && !typing && i.consume_key(Modifiers::NONE, Key::Enter);
                (tab || right, back || left, enter)
            });
            let cur = kb.unwrap_or(0);
            if next {
                kb = Some((cur + 1) % n);
            } else if prev {
                kb = Some((cur + n - 1) % n);
            }
            if enter {
                out.action = Some(kb.unwrap_or(0));
            }
        }
        ctx.data_mut(|d| d.insert_temp(kb_id, kb));
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            out.close = true;
        }
        out
    }
}

/// The title in the top border, after an optional icon in its tone.
fn dialog_title(term: &Term, rect: Rect, icon: Option<(char, Color32)>, title: &str, p: &Palette) {
    let x = rect.min.x + 2.0 * CW;
    let icon_w = if icon.is_some() { 2 } else { 0 };
    let cols = (width(title) + icon_w + 2).min(fit_cols(rect.width()).saturating_sub(9));
    let chip = Rect::from_min_size(Pos2::new(x, rect.min.y), Vec2::new(cols as f32 * CW, CH));
    // Clear the border line behind it, but only inside the panel's fill,
    // which reaches half a column above the line: a full cell would poke
    // out over the scrim.
    term.fill(frame_band(chip), p.bg);
    let clip = Term::new(term.painter.with_clip_rect(chip));
    let mut tx = x + CW;
    if let Some((glyph, color)) = icon {
        tx = clip.text(
            Pos2::new(tx, rect.min.y),
            &format!("{glyph} "),
            Ink::new(color),
        );
    }
    clip.text(Pos2::new(tx, rect.min.y), title, Ink::new(p.accent).bold());
}

/// `×` at the top right of a dialog: it reddens under the pointer, as a
/// window's close button does. True when clicked.
fn close_button(ui: &mut Ui, rect: Rect, id: Id) -> bool {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let r = Rect::from_min_size(
        Pos2::new(rect.max.x - 5.0 * CW, rect.min.y),
        Vec2::new(3.0 * CW, CH),
    );
    let resp = ui.interact(r, id.with("close-x"), Sense::click());
    let hot = motion::tween(
        &ctx,
        id.with("close-x-hot"),
        if resp.hovered() { 1.0 } else { 0.0 },
        tokens::DURATION_FAST,
        Ease::Glide,
    );
    let term = Term::new(ui.painter().clone());
    term.fill(frame_band(r), p.bg);
    if hot > 0.0 {
        // A pill on the frame line, centred on the glyph.
        let pill = Rect::from_center_size(r.center(), Vec2::new(r.width(), CH - 4.0));
        term.painter.rect_filled(
            pill,
            CornerRadius::same(RADIUS_ROUND as u8),
            p.error.gamma_multiply(hot),
        );
    }
    term.text_center(
        r,
        "×",
        Ink::new(mix(p.fg_muted, Color32::WHITE, hot)).bold(),
    );
    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    tooltip(&ctx, &resp, "Close (esc)");
    resp.clicked()
}

/// The part of a top-border cell `r` that lies inside an elevated box's
/// fill: from half a column above the frame line down to the row's foot.
fn frame_band(r: Rect) -> Rect {
    Rect::from_min_max(Pos2::new(r.min.x, r.min.y + (CH - CW) / 2.0), r.max)
}
fn hints_width(hints: &[(String, String)]) -> usize {
    hints
        .iter()
        .map(|(k, w)| width(k) + 2 + 1 + width(w))
        .sum::<usize>()
        + 2 * hints.len().saturating_sub(1)
}

/// Muted key chips ending at `right`: ` enter  reset   esc  cancel`. They
/// say what the keys do; the buttons are the way in.
fn key_hints(term: &Term, p: &Palette, right: Pos2, hints: &[(String, String)]) {
    let mut x = right.x - hints_width(hints) as f32 * CW;
    for (i, (k, w)) in hints.iter().enumerate() {
        if i > 0 {
            x += 2.0 * CW;
        }
        x = term.text(
            Pos2::new(x, right.y),
            &format!(" {k} "),
            Ink::new(p.fg_muted).bg(p.bg_control),
        );
        x = term.text(Pos2::new(x + CW, right.y), w, Ink::new(p.fg_muted));
    }
}

/// A message line with its object in `highlight` (TUI Dialog: "put the
/// object of the action in highlight"). `parts` alternate: plain text, the
/// object, plain text… Returns the end x.
pub fn say(term: &Term, ctx: &Context, pos: Pos2, parts: &[&str]) -> f32 {
    let p = pal(ctx);
    let spans: Vec<Span> = parts
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let ink = if i % 2 == 1 {
                Ink::new(p.highlight).bold()
            } else {
                Ink::new(p.fg)
            };
            (*s, ink)
        })
        .collect();
    term.spans(pos, &spans)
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
