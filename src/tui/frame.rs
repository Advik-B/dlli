//! Box: Lip Gloss borders on the cell grid, with titles in the border,
//! a draw-in reveal, and a scroll thumb that rides the right line.

use egui::{Color32, CornerRadius, Pos2, Rect, Shape, Stroke, Vec2, epaint::PathStroke};

use super::grid::{
    CH, CW, Ink, RADIUS_OVERLAY, RADIUS_ROUND, STROKE_HEAVY, STROKE_LIGHT, Term, width,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Border {
    Normal,
    #[default]
    Rounded,
    Thick,
    Double,
    /// Rounded and dashed: an empty drop target.
    Dashed,
}

/// The centre lines a border is drawn on, for a box that fills `rect` in whole cells.
pub fn lines(rect: Rect) -> Rect {
    Rect::from_min_max(
        Pos2::new(rect.min.x + CW / 2.0, rect.min.y + CH / 2.0),
        Pos2::new(rect.max.x - CW / 2.0, rect.max.y - CH / 2.0),
    )
}

/// The inside of a box: one column in on each side, one row down and up.
pub fn inner(rect: Rect) -> Rect {
    Rect::from_min_max(rect.min + Vec2::new(CW, CH), rect.max - Vec2::new(CW, CH))
}

/// Closed outline starting at the top-left corner, clockwise, with arcs of `radius`.
fn outline_path(r: Rect, radius: f32) -> Vec<Pos2> {
    let mut pts = Vec::new();
    let arc = |pts: &mut Vec<Pos2>, c: Pos2, from: f32| {
        for i in 0..=6 {
            let a = (from + 90.0 * i as f32 / 6.0).to_radians();
            pts.push(c + Vec2::new(a.cos(), a.sin()) * radius);
        }
    };
    if radius <= 0.0 {
        return vec![
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
    }
    arc(
        &mut pts,
        Pos2::new(r.min.x + radius, r.min.y + radius),
        180.0,
    );
    arc(
        &mut pts,
        Pos2::new(r.max.x - radius, r.min.y + radius),
        270.0,
    );
    arc(&mut pts, Pos2::new(r.max.x - radius, r.max.y - radius), 0.0);
    arc(
        &mut pts,
        Pos2::new(r.min.x + radius, r.max.y - radius),
        90.0,
    );
    pts.push(pts[0]);
    pts
}

fn path_len(pts: &[Pos2]) -> f32 {
    pts.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// The first `len` of a polyline.
fn take_len(pts: &[Pos2], mut len: f32) -> Vec<Pos2> {
    let mut out = vec![pts[0]];
    for w in pts.windows(2) {
        let d = w[0].distance(w[1]);
        if len >= d {
            out.push(w[1]);
            len -= d;
        } else {
            out.push(w[0] + (w[1] - w[0]) * (len / d.max(1e-3)));
            break;
        }
    }
    out
}

/// The part of a polyline between lengths `a` and `b`.
fn sub_path(pts: &[Pos2], a: f32, b: f32) -> Vec<Pos2> {
    let mut out = Vec::new();
    let mut at = 0.0;
    for w in pts.windows(2) {
        let d = w[0].distance(w[1]).max(1e-3);
        let (s, e) = (at, at + d);
        if e > a && s < b {
            let t0 = ((a - s) / d).clamp(0.0, 1.0);
            let t1 = ((b - s) / d).clamp(0.0, 1.0);
            let p0 = w[0] + (w[1] - w[0]) * t0;
            if out.last() != Some(&p0) {
                out.push(p0);
            }
            out.push(w[0] + (w[1] - w[0]) * t1);
        }
        at = e;
    }
    out
}

/// Dashes half a column long, one column apart, like `╌`.
fn dashed(term: &Term, pts: &[Pos2], stroke: Stroke) {
    let total = path_len(pts);
    let mut at = 0.0;
    while at < total {
        let piece = sub_path(pts, at, (at + CW / 2.0).min(total));
        if piece.len() >= 2 {
            term.painter.add(Shape::line(
                piece,
                PathStroke::new(stroke.width, stroke.color),
            ));
        }
        at += CW;
    }
}

pub struct BoxStyle {
    pub border: Border,
    pub color: Color32,
    /// Fill inside the frame (floating panels); transparent for flat boxes.
    pub fill: Color32,
    /// 0..=1 of the frame drawn; 1 when not revealing.
    pub reveal: f32,
    /// Round together with a one-cell hard shadow (Dialog, Window, Palette).
    pub elevated: Option<Color32>,
}

impl BoxStyle {
    pub fn new(border: Border, color: Color32) -> Self {
        Self {
            border,
            color,
            fill: Color32::TRANSPARENT,
            reveal: 1.0,
            elevated: None,
        }
    }
}

/// Draws a box frame filling `rect` (whole cells).
pub fn draw(term: &Term, rect: Rect, style: &BoxStyle) {
    let l = lines(rect);
    if let Some(shadow) = style.elevated {
        let r = CornerRadius::same(RADIUS_OVERLAY as u8);
        term.painter
            .rect_filled(l.translate(Vec2::new(CW, CH)).expand(CW / 2.0), r, shadow);
        term.painter.rect_filled(l.expand(CW / 2.0), r, style.fill);
    } else if style.fill != Color32::TRANSPARENT {
        term.painter.rect_filled(l, CornerRadius::ZERO, style.fill);
    }

    let radius = match (style.border, style.elevated) {
        (_, Some(_)) => RADIUS_OVERLAY - CW / 2.0,
        (Border::Rounded | Border::Dashed, _) => RADIUS_ROUND,
        _ => 0.0,
    };
    let width = match style.border {
        Border::Thick => STROKE_HEAVY,
        _ => STROKE_LIGHT,
    };
    let stroke = Stroke::new(width, style.color);

    let rings: &[f32] = if style.border == Border::Double {
        &[-1.5, 1.5]
    } else {
        &[0.0]
    };
    for &off in rings {
        let path = outline_path(l.shrink(off), (radius - off).max(0.0));
        if style.border == Border::Dashed {
            dashed(term, &path, stroke);
            continue;
        }
        if style.reveal >= 1.0 {
            term.painter.add(Shape::line(
                path,
                PathStroke::new(stroke.width, stroke.color),
            ));
            continue;
        }
        // Draw in from the top-left: one stroke clockwise, one anticlockwise.
        let half = path_len(&path) / 2.0 * style.reveal.max(0.0);
        let cw = take_len(&path, half);
        let mut rev = path.clone();
        rev.reverse();
        let ccw = take_len(&rev, half);
        for p in [cw, ccw] {
            if p.len() >= 2 {
                term.painter
                    .add(Shape::line(p, PathStroke::new(stroke.width, stroke.color)));
            }
        }
    }
}

/// Text in the top border, two columns in from the corner: `╭─ title ──`.
/// `bg` must match whatever is behind the frame. Returns the end x of the title.
pub fn title(term: &Term, rect: Rect, text: &str, ink: Ink, bg: Color32) -> f32 {
    let x = rect.min.x + 2.0 * CW;
    let w = (width(text) + 2) as f32 * CW;
    let max = rect.max.x - 2.0 * CW;
    let w = w.min(max - x).max(0.0);
    term.fill(
        Rect::from_min_size(Pos2::new(x, rect.min.y), Vec2::new(w, CH)),
        bg,
    );
    let clip = term.painter.with_clip_rect(Rect::from_min_size(
        Pos2::new(x, rect.min.y),
        Vec2::new(w, CH),
    ));
    Term::new(clip).text(Pos2::new(x + CW, rect.min.y), text, ink);
    x + w
}

/// Text in the bottom border, right-aligned two columns in: `── fact ─╯`.
pub fn subtitle(term: &Term, rect: Rect, text: &str, ink: Ink, bg: Color32) {
    let w = (width(text) + 2) as f32 * CW;
    let x = rect.max.x - 2.0 * CW - w;
    if x < rect.min.x + 2.0 * CW {
        return;
    }
    let y = rect.max.y - CH;
    term.fill(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, CH)), bg);
    term.text(Pos2::new(x + CW, y), text, ink);
}

/// A heavy thumb on the right frame line. `start` and `len` are fractions of the content.
pub fn scroll_thumb(term: &Term, rect: Rect, start: f32, len: f32, color: Color32) {
    if len >= 1.0 {
        return;
    }
    let l = lines(rect);
    let track = Rect::from_min_max(
        Pos2::new(l.max.x, rect.min.y + CH),
        Pos2::new(l.max.x, rect.max.y - CH),
    );
    let h = (track.height() * len).max(CH);
    let y = track.min.y + (track.height() - h) * (start / (1.0 - len)).clamp(0.0, 1.0);
    term.painter
        .vline(l.max.x, y..=y + h, Stroke::new(STROKE_HEAVY, color));
}
