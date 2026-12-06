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
        // Half a column round the frame line, but the whole top row: a title
        // in the top border sits on the fill, not on what's under the box.
        let body = Rect::from_min_max(
            Pos2::new(l.min.x - CW / 2.0, rect.min.y),
            l.max + Vec2::splat(CW / 2.0),
        );
        term.painter
            .rect_filled(body.translate(Vec2::new(CW, CH)), r, shadow);
        term.painter.rect_filled(body, r, style.fill);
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

/// Where a scroll bar asks its view to go.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seek {
    /// The first row shown, as a fraction of the content (as a thumb's `start`).
    pub to: f32,
    /// The thumb is being dragged: the view follows at once instead of gliding.
    pub snap: bool,
}

impl Seek {
    /// The first row to show of `n`, with `visible` showing.
    pub fn row(self, n: usize, visible: usize) -> usize {
        ((self.to * n as f32).round().max(0.0) as usize).min(n.saturating_sub(visible))
    }
}

/// The thumb on `track` (only its y span counts) for content shown from
/// `start` for `len`, both fractions, at least `min_h` tall.
pub fn thumb_rect(track: Rect, start: f32, len: f32, min_h: f32) -> Rect {
    let h = (track.height() * len).max(min_h).min(track.height());
    let k = if len < 1.0 {
        (start / (1.0 - len)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let y = track.min.y + (track.height() - h) * k;
    Rect::from_min_max(Pos2::new(track.min.x, y), Pos2::new(track.max.x, y + h))
}

/// The `start` that puts the thumb's top at `top`: the inverse of [`thumb_rect`].
fn start_at(track: Rect, len: f32, min_h: f32, top: f32) -> f32 {
    let h = (track.height() * len).max(min_h).min(track.height());
    let travel = track.height() - h;
    if travel <= 0.0 || len >= 1.0 {
        return 0.0;
    }
    ((top - track.min.y) / travel).clamp(0.0, 1.0) * (1.0 - len)
}

/// What a scroll bar did with the pointer this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollBar {
    pub seek: Option<Seek>,
    /// Pressed this frame: the panel it belongs to takes focus.
    pub pressed: bool,
    /// 0 at rest, 1 under the pointer or dragged, animated between.
    pub hot: f32,
    /// 0, or towards 1 while dragged: the thumb goes `highlight`.
    pub held: f32,
}

/// The pointer on a scroll bar. `hit` takes it; the thumb runs along
/// `track`. A press on the thumb grabs it where it was pressed; a press on
/// the track jumps the view there (gliding) with the thumb centred under the
/// pointer, and dragging from either follows the pointer.
pub fn scroll_bar(
    ui: &egui::Ui,
    id: egui::Id,
    track: Rect,
    hit: Rect,
    start: f32,
    len: f32,
    min_h: f32,
) -> ScrollBar {
    let ctx = ui.ctx();
    let mut out = ScrollBar::default();
    let live = len < 1.0 && track.height() > 0.0;
    let grab_id = id.with("grab");
    let resp = live.then(|| ui.interact(hit, id, egui::Sense::click_and_drag()));
    let down = resp.as_ref().is_some_and(|r| r.is_pointer_button_down_on());
    let pos = resp.as_ref().and_then(|r| r.interact_pointer_pos());
    if let (true, Some(pos)) = (down, pos) {
        let thumb = thumb_rect(track, start, len, min_h);
        let grab: Option<f32> = ctx.data(|d| d.get_temp(grab_id));
        let first = grab.is_none();
        let off = grab.unwrap_or_else(|| {
            if (thumb.min.y..=thumb.max.y).contains(&pos.y) {
                pos.y - thumb.min.y
            } else {
                thumb.height() / 2.0
            }
        });
        if first {
            ctx.data_mut(|d| d.insert_temp(grab_id, off));
            out.pressed = true;
        }
        let moved = ctx.input(|i| i.pointer.delta().y != 0.0);
        if first || moved {
            let to = start_at(track, len, min_h, pos.y - off);
            // A press on the thumb itself goes nowhere until it moves.
            if !first || (to - start).abs() > 1e-4 {
                out.seek = Some(Seek { to, snap: !first });
                ctx.request_repaint();
            }
        }
    } else {
        ctx.data_mut(|d| d.remove::<f32>(grab_id));
    }
    let hover = resp.as_ref().is_some_and(|r| r.hovered()) || down;
    let dur = super::tokens::DURATION_FAST;
    let ease = super::motion::Ease::Glide;
    out.hot = super::motion::tween(ctx, id.with("hot"), f32::from(u8::from(hover)), dur, ease);
    out.held = super::motion::tween(ctx, id.with("held"), f32::from(u8::from(down)), dur, ease);
    out
}

/// Paints `thumb` (from [`thumb_rect`]) as a slim rounded pill centred on
/// its track: as wide as a heavy line at rest, swelling under the pointer
/// and lighting up towards `highlight` while held.
pub fn paint_thumb(
    painter: &egui::Painter,
    thumb: Rect,
    bar: ScrollBar,
    color: Color32,
    highlight: Color32,
) {
    let w = STROKE_HEAVY + (THUMB_HOT_W - STROKE_HEAVY) * bar.hot;
    let cx = thumb.center().x;
    let r = Rect::from_min_max(
        Pos2::new(cx - w / 2.0, thumb.min.y),
        Pos2::new(cx + w / 2.0, thumb.max.y),
    );
    let c = super::theme::mix(color, highlight, (bar.hot * 0.35).max(bar.held));
    painter.rect_filled(r, CornerRadius::same((w / 2.0).round() as u8), c);
}

/// How wide a thumb grows under the pointer.
const THUMB_HOT_W: f32 = 6.0;

/// The track of the scroll bar on a box's right line.
pub fn scroll_track(rect: Rect) -> Rect {
    let x = lines(rect).max.x;
    Rect::from_min_max(Pos2::new(x, rect.min.y + CH), Pos2::new(x, rect.max.y - CH))
}

/// The scroll bar on a box's right line: takes the pointer on that column
/// and draws the thumb. `thumb` is `(start, len)`, fractions of the content.
pub fn scroll_thumb(
    ui: &egui::Ui,
    term: &Term,
    id: egui::Id,
    rect: Rect,
    (start, len): (f32, f32),
    color: Color32,
    highlight: Color32,
) -> ScrollBar {
    let track = scroll_track(rect);
    let hit = Rect::from_min_max(
        Pos2::new(track.min.x - CW / 2.0, track.min.y),
        Pos2::new(track.min.x + CW / 2.0, track.max.y),
    );
    let bar = scroll_bar(ui, id, track, hit, start, len, CH);
    if len < 1.0 {
        let t = thumb_rect(track, start, len, CH);
        paint_thumb(&term.painter, t, bar, color, highlight);
    }
    bar
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Rect {
        Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(0.0, 500.0))
    }

    #[test]
    fn thumb_and_seek_invert() {
        let (len, min_h) = (0.25, CH);
        for start in [0.0, 0.1, 0.4, 0.75] {
            let t = thumb_rect(track(), start, len, min_h);
            assert!((start_at(track(), len, min_h, t.min.y) - start).abs() < 1e-5);
        }
        // Dragged past either end, it stops there.
        assert_eq!(start_at(track(), len, min_h, 0.0), 0.0);
        assert!((start_at(track(), len, min_h, 1e4) - (1.0 - len)).abs() < 1e-6);
        // A tiny thumb keeps its least height and still reaches both ends.
        let t = thumb_rect(track(), 1.0 - 0.001, 0.001, min_h);
        assert_eq!(t.height(), min_h);
        assert!((t.max.y - track().max.y).abs() < 1e-3);
    }

    #[test]
    fn seek_rows() {
        let s = Seek {
            to: 0.5,
            snap: true,
        };
        assert_eq!(s.row(100, 10), 50);
        assert_eq!(
            Seek {
                to: 0.99,
                snap: true
            }
            .row(100, 10),
            90
        );
        assert_eq!(
            Seek {
                to: 0.5,
                snap: true
            }
            .row(5, 10),
            0
        );
    }
}
