//! StatusBar (the Lip Gloss layout example) and Help (Bubbles help, switchable).

use egui::{Id, Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2};

use super::grid::{CH, CW, Ink, Term, truncate, width};
use super::icons;
use super::motion::{self, Ease};
use super::theme::pal;
use super::tokens;

#[derive(Clone, Copy)]
pub enum Seg {
    Selection,
    Badge,
    Accent,
}

/// A filled segment on the right of the status bar: an icon, if any, and its text.
pub struct Item {
    pub icon: Option<char>,
    pub text: String,
    pub seg: Seg,
}

impl Item {
    pub fn new(icon: Option<char>, text: impl Into<String>, seg: Seg) -> Self {
        Self {
            icon,
            text: text.into(),
            seg,
        }
    }
    fn label(&self) -> String {
        match self.icon {
            Some(i) => format!(" {i} {} ", self.text),
            None => format!(" {} ", self.text),
        }
    }
}

/// `mode` in a `highlight` segment, `text` on `bg-bar`, up to three filled segments on the right.
/// `reserve` columns are left free before the segments. Returns where the segments start.
/// With [`icons::powerline`] on, powerline arrows join the segments.
pub fn statusbar(
    ui: &mut Ui,
    rect: Rect,
    mode: &str,
    text: &str,
    items: &[Item],
    reserve: usize,
) -> f32 {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let pl = icons::powerline(&ctx);
    let term = Term::new(ui.painter().clone());
    term.fill(rect, p.bg_bar);

    // The mode segment pops in when it changes.
    let key = mode
        .bytes()
        .fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64));
    let since = motion::since(&ctx, Id::unique("status-mode"), key);
    let t = motion::progress(&ctx, since, 0.0, tokens::DURATION_BASE, Ease::Snap);
    let label = format!(" {mode} ");
    let mw = width(&label) as f32 * CW;
    let mr = Rect::from_min_size(rect.min, Vec2::new(mw, CH));
    let pop = Rect::from_center_size(mr.center(), Vec2::new(mw * t.max(0.0), CH));
    term.fill(pop, p.highlight);
    let mut tp = term.clone();
    tp.painter.multiply_opacity(t.clamp(0.0, 1.0));
    tp.text(mr.min, &label, Ink::new(p.on_highlight).bold());
    // Powerline: the mode's arrow points into the bar.
    let text_x = if pl {
        tp.text(
            Pos2::new(mr.max.x, rect.min.y),
            &icons::PL_RIGHT.to_string(),
            Ink::new(p.highlight).plain(),
        );
        mr.max.x + CW
    } else {
        mr.max.x
    };

    // Segments from the right; the first ones give way when the bar is
    // short, so put what matters least first. Powerline puts an arrow
    // before each: a full one between colours, a thin one within a colour.
    let colors = |seg: &Seg| match seg {
        Seg::Selection => (p.selection_bg, p.selection_fg),
        Seg::Badge => (p.badge_bg, p.badge_fg),
        Seg::Accent => (p.accent, p.on_highlight),
    };
    let sep = if pl { 1 } else { 0 };
    let mut shown = Vec::new();
    let mut right = rect.max.x;
    for it in items.iter().rev() {
        let w = (width(&it.label()) + sep) as f32 * CW;
        if right - w < text_x + (20 + reserve) as f32 * CW {
            break;
        }
        right -= w;
        shown.push((right, it));
    }
    for (k, &(x, it)) in shown.iter().enumerate() {
        let (bg, fg) = colors(&it.seg);
        let x = x + sep as f32 * CW;
        let s = it.label();
        term.text(Pos2::new(x, rect.min.y), &s, Ink::new(fg).bg(bg));
        if pl {
            // What lies to the left: the next segment shown, or the bar.
            let left = shown.get(k + 1).map(|(_, l)| colors(&l.seg).0);
            let cell = Rect::from_min_size(Pos2::new(x - CW, rect.min.y), Vec2::new(CW, CH));
            if left == Some(bg) {
                term.fill(cell, bg);
                term.text(
                    cell.min,
                    &icons::PL_LEFT_THIN.to_string(),
                    Ink::new(fg).plain(),
                );
            } else {
                term.fill(cell, left.unwrap_or(p.bg_bar));
                term.text(cell.min, &icons::PL_LEFT.to_string(), Ink::new(bg).plain());
            }
        }
    }
    let room = ((right - text_x) / CW) as usize;
    term.text(
        Pos2::new(text_x + CW, rect.min.y),
        &truncate(text, room.saturating_sub(2 + reserve)),
        Ink::new(p.fg_bar),
    );
    right
}

/// One-line key help. `?` (outside text fields) or a click toggles it; hidden, a faint
/// `? keys` hint stays. Returns the new shown state.
/// `keys` off while a dialog has the keyboard: `?` is then left alone.
pub fn help(ui: &mut Ui, rect: Rect, bindings: &[(&str, &str)], shown: bool, keys: bool) -> bool {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let mut shown = shown;
    let resp = ui.interact(rect, Id::unique("help-row"), Sense::click());
    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let typing = ctx.egui_wants_keyboard_input();
    if resp.clicked()
        || (keys
            && !typing
            && ui.input_mut(|i| {
                i.consume_key(Modifiers::SHIFT, Key::Questionmark)
                    || i.consume_key(Modifiers::NONE, Key::Questionmark)
            }))
    {
        shown = !shown;
    }
    let term = Term::new(ui.painter_at(rect));
    let t = motion::tween(
        &ctx,
        Id::unique("help-shown"),
        if shown { 1.0 } else { 0.0 },
        tokens::DURATION_BASE,
        Ease::Glide,
    );

    if t > 0.0 {
        let mut tt = term.clone();
        tt.painter.multiply_opacity(t);
        let mut x = rect.min.x + CW - (1.0 - t) * CW;
        let y = rect.min.y;
        for (i, (k, d)) in bindings.iter().enumerate() {
            let sep = if i > 0 { 3 } else { 0 };
            if x + (sep + width(k) + width(d) + 1) as f32 * CW > rect.max.x - 10.0 * CW {
                break;
            }
            if i > 0 {
                x = tt.text(Pos2::new(x, y), " • ", Ink::new(p.fg_faint));
            }
            x = tt.text(Pos2::new(x, y), k, Ink::new(p.fg));
            x = tt.text(Pos2::new(x + CW, y), d, Ink::new(p.fg_muted));
        }
        tt.text(Pos2::new(x, y), " • ", Ink::new(p.fg_faint));
        tt.text(Pos2::new(x + 3.0 * CW, y), "? hide", Ink::new(p.fg_muted));
    }
    if t < 1.0 {
        let mut th = term.clone();
        th.painter.multiply_opacity(1.0 - t);
        th.text(
            Pos2::new(rect.min.x + CW, rect.min.y),
            "? keys",
            Ink::new(p.fg_muted),
        );
    }
    shown
}
