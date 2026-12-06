//! Tabs (TUI/components/Tabs): a row of tabs three rows tall with rounded
//! tops on an `accent` baseline, the active one open at the bottom. When a
//! tab becomes active its bottom line parts from the middle into its sides
//! while the last one's grows back (`duration-base`, `ease-glide`), and the
//! labels cross-fade between `fg-muted` and `fg`.

use egui::{Color32, Id, Pos2, Rect, Sense, Shape, Stroke, Ui};

use super::grid::{CH, CW, Ink, RADIUS_ROUND, STROKE_LIGHT, Term, width};
use super::motion::{self, Ease};
use super::theme::{mix, pal};
use super::tokens::DURATION_BASE;

pub const ROWS: f32 = 3.0;

/// Where tab `k` of `labels` sits in a row starting at `x`. An icon takes
/// two more columns.
fn spans(x: f32, labels: &[&str], icon: usize) -> Vec<(f32, f32)> {
    let mut at = x + 2.0 * CW;
    labels
        .iter()
        .map(|l| {
            // A column of padding each side, inside the frame.
            let w = (width(l) + 4 + icon) as f32 * CW;
            let s = (at, at + w);
            at += w;
            s
        })
        .collect()
}

/// Draws the row in the top three rows of `rect`; a click picks a tab.
/// `icons` (empty for none) go before the labels, in their colour while
/// the tab is open. `tips` (empty for none) says more of each, under the
/// pointer. Returns true when `active` changed.
pub fn tabs(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    labels: &[&str],
    icons: &[(char, Color32)],
    tips: &[&str],
    active: &mut usize,
) -> bool {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let term = Term::new(ui.painter_at(rect));
    let top = rect.min.y + CH / 2.0;
    let base = rect.min.y + 2.5 * CH;
    let r = RADIUS_ROUND;
    let line = Stroke::new(STROKE_LIGHT, p.border);
    let mut changed = false;
    let mut gaps = Vec::new();
    let icon_cols = if icons.is_empty() { 0 } else { 2 };
    for (k, (x0, x1)) in spans(rect.min.x, labels, icon_cols).into_iter().enumerate() {
        let tab = Rect::from_min_max(Pos2::new(x0, rect.min.y), Pos2::new(x1, base));
        let resp = ui.interact(tab, id.with(k), Sense::click());
        if let Some(t) = tips.get(k).filter(|t| !t.is_empty()) {
            super::widgets::tooltip(&ctx, &resp, t);
        }
        if resp.clicked() && *active != k {
            *active = k;
            changed = true;
        }
        let on = *active == k;
        let open = motion::tween(
            &ctx,
            id.with(("open", k)),
            if on { 1.0 } else { 0.0 },
            DURATION_BASE,
            Ease::Glide,
        );
        // The frame: up each side, round over the top.
        let (xa, xb) = (x0 + CW / 2.0, x1 - CW / 2.0);
        let mut pts = vec![Pos2::new(xa, base), Pos2::new(xa, top + r)];
        for i in 0..=6 {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 12.0);
            pts.push(Pos2::new(xa + r + r * a.cos(), top + r + r * a.sin()));
        }
        for i in 0..=6 {
            let a = std::f32::consts::PI * (1.5 + i as f32 / 12.0);
            pts.push(Pos2::new(xb - r + r * a.cos(), top + r + r * a.sin()));
        }
        pts.push(Pos2::new(xb, base));
        term.painter.add(Shape::line(pts, line));
        let hover = if resp.hovered() && !on { 0.35 } else { 0.0 };
        let fg = mix(p.fg_muted, p.fg, open.max(hover));
        let text_x = x0 + 2.0 * CW;
        if let Some(&(icon, color)) = icons.get(k) {
            term.text(
                Pos2::new(text_x, rect.min.y + CH),
                &icon.to_string(),
                Ink::new(mix(p.fg_muted, color, open.max(hover))),
            );
        }
        term.text(
            Pos2::new(text_x + icon_cols as f32 * CW, rect.min.y + CH),
            labels[k],
            Ink::new(fg),
        );
        // The baseline parts from the middle of the active tab.
        let half = (xb - xa) / 2.0 * open;
        gaps.push(((xa + xb) / 2.0 - half, (xa + xb) / 2.0 + half));
    }
    let accent = Stroke::new(STROKE_LIGHT, p.accent);
    let mut x = rect.min.x;
    for (a, b) in gaps {
        if b - a > 0.5 {
            term.painter
                .line_segment([Pos2::new(x, base), Pos2::new(a, base)], accent);
            x = b;
        }
    }
    term.painter
        .line_segment([Pos2::new(x, base), Pos2::new(rect.max.x, base)], accent);
    if changed {
        ctx.request_repaint();
    }
    changed
}
