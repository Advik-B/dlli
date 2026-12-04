//! The cell grid: every character sits in a 9 × 18 px cell.

use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2,
    text::{LayoutJob, TextFormat},
};

use super::fonts::Face;

/// One column.
pub const CW: f32 = 9.0;
/// One row.
pub const CH: f32 = 18.0;
pub const FONT_SIZE: f32 = 15.0;
pub const FINE_SIZE: f32 = 12.0;

pub const STROKE_LIGHT: f32 = 1.5;
pub const STROKE_HEAVY: f32 = 3.0;
pub const RADIUS_ROUND: f32 = 4.5;
pub const RADIUS_OVERLAY: f32 = 9.0;

pub fn cols(n: f32) -> f32 {
    n * CW
}
pub fn rows(n: f32) -> f32 {
    n * CH
}

/// Whole columns that fit in a width.
pub fn fit_cols(w: f32) -> usize {
    (w / CW).floor().max(0.0) as usize
}
/// Whole rows that fit in a height.
pub fn fit_rows(h: f32) -> usize {
    (h / CH).floor().max(0.0) as usize
}

/// Rounds a point to the nearest cell corner.
pub fn snap(p: Pos2) -> Pos2 {
    Pos2::new((p.x / CW).round() * CW, (p.y / CH).round() * CH)
}

/// Shrinks a rect to whole cells, keeping its top-left corner.
pub fn whole_cells(r: Rect) -> Rect {
    Rect::from_min_size(
        r.min,
        Vec2::new(
            fit_cols(r.width()) as f32 * CW,
            fit_rows(r.height()) as f32 * CH,
        ),
    )
}

/// Width of a string in columns. Every char is one cell in this system.
pub fn width(s: &str) -> usize {
    s.chars().count()
}

/// Cuts a string to `max` columns, ending in `…` when it had to cut.
pub fn truncate(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// Pads or cuts a string to exactly `n` columns.
pub fn fit(s: &str, n: usize, right: bool) -> String {
    let s = truncate(s, n);
    let pad = n - width(&s);
    if right {
        format!("{}{s}", " ".repeat(pad))
    } else {
        format!("{s}{}", " ".repeat(pad))
    }
}

/// How a run of text looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub color: Color32,
    pub face: Face,
    pub bg: Color32,
    pub underline: bool,
    pub fine: bool,
}

impl Ink {
    pub fn new(color: Color32) -> Self {
        Self {
            color,
            face: Face::Body,
            bg: Color32::TRANSPARENT,
            underline: false,
            fine: false,
        }
    }
    pub fn bold(mut self) -> Self {
        self.face = match self.face {
            Face::Plain | Face::PlainBold => Face::PlainBold,
            Face::Italic | Face::BoldItalic => Face::BoldItalic,
            _ => Face::Bold,
        };
        self
    }
    pub fn italic(mut self) -> Self {
        self.face = if self.face == Face::Bold {
            Face::BoldItalic
        } else {
            Face::Italic
        };
        self
    }
    pub fn plain(mut self) -> Self {
        self.face = if self.face == Face::Bold {
            Face::PlainBold
        } else {
            Face::Plain
        };
        self
    }
    pub fn bg(mut self, bg: Color32) -> Self {
        self.bg = bg;
        self
    }
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }
    pub fn fine(mut self) -> Self {
        self.fine = true;
        self
    }
    pub fn with_color(mut self, color: Color32) -> Self {
        self.color = color;
        self
    }

    pub fn format(&self, scale: f32) -> TextFormat {
        let size = if self.fine {
            FINE_SIZE
        } else {
            FONT_SIZE * scale
        };
        TextFormat {
            font_id: FontId::new(size, self.face.family()),
            line_height: Some(CH * scale),
            color: self.color,
            underline: if self.underline {
                Stroke::new(1.0, self.color)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        }
    }
}

/// A piece of a line of text with its own ink.
pub type Span<'a> = (&'a str, Ink);

/// Draws text and box lines at cell positions on top of an egui painter.
#[derive(Clone)]
pub struct Term {
    pub painter: Painter,
}

impl Term {
    pub fn new(painter: Painter) -> Self {
        Self { painter }
    }

    fn job(&self, spans: &[Span], scale: f32) -> LayoutJob {
        let mut job = LayoutJob::default();
        for (text, ink) in spans {
            job.append(text, 0.0, ink.format(scale));
        }
        job
    }

    fn fills(&self, pos: Pos2, spans: &[Span], scale: f32) {
        let mut x = pos.x;
        for (text, ink) in spans {
            let w = width(text) as f32 * CW * scale;
            if ink.bg != Color32::TRANSPARENT {
                let r = Rect::from_min_size(Pos2::new(x, pos.y), Vec2::new(w, CH * scale));
                self.painter.rect_filled(r, CornerRadius::ZERO, ink.bg);
            }
            x += w;
        }
    }

    /// Prints spans starting at the top-left of a cell. Returns the end x.
    pub fn spans(&self, pos: Pos2, spans: &[Span]) -> f32 {
        self.spans_scaled(pos, spans, 1.0)
    }

    /// Big text (`scale-2` .. `scale-4`): every character fills scale × scale cells.
    pub fn spans_scaled(&self, pos: Pos2, spans: &[Span], scale: f32) -> f32 {
        self.fills(pos, spans, scale);
        let galley = self.painter.layout_job(self.job(spans, scale));
        self.painter.galley(pos, galley, Color32::WHITE);
        pos.x + spans.iter().map(|(t, _)| width(t)).sum::<usize>() as f32 * CW * scale
    }

    pub fn text(&self, pos: Pos2, text: &str, ink: Ink) -> f32 {
        self.spans(pos, &[(text, ink)])
    }

    /// Prints text so that it ends at `right`.
    pub fn text_right(&self, right: Pos2, text: &str, ink: Ink) -> f32 {
        let x = right.x - width(text) as f32 * CW;
        self.text(Pos2::new(x, right.y), text, ink);
        x
    }

    /// Prints text centred on a column run.
    pub fn text_center(&self, rect: Rect, text: &str, ink: Ink) {
        let cols = width(text) as f32;
        let x = rect.center().x - (cols * CW / 2.0);
        let x = rect.min.x + ((x - rect.min.x) / CW).round() * CW;
        let y = rect.min.y + (((rect.height() - CH) / 2.0) / CH).round() * CH;
        self.text(Pos2::new(x, y), text, ink);
    }

    /// A filled run of cells.
    pub fn fill(&self, rect: Rect, color: Color32) {
        self.painter.rect_filled(rect, CornerRadius::ZERO, color);
    }

    /// A horizontal box line through the middle of row `y` (top of the row).
    pub fn hline(&self, x0: f32, x1: f32, row_top: f32, stroke: Stroke) {
        let y = row_top + CH / 2.0;
        self.painter.hline(x0..=x1, y, stroke);
    }

    /// A vertical box line through the middle of column `x` (left of the column).
    pub fn vline(&self, col_left: f32, y0: f32, y1: f32, stroke: Stroke) {
        let x = col_left + CW / 2.0;
        self.painter.vline(x, y0..=y1, stroke);
    }

    pub fn outline(&self, rect: Rect, radius: f32, stroke: Stroke) {
        self.painter.rect_stroke(
            rect,
            CornerRadius::same(radius.round() as u8),
            stroke,
            StrokeKind::Middle,
        );
    }

    pub fn label_anchor(&self, pos: Pos2, anchor: Align2, text: &str, ink: Ink) {
        let w = width(text) as f32 * CW;
        let p = anchor
            .align_size_within_rect(Vec2::new(w, CH), Rect::from_min_size(pos, Vec2::ZERO))
            .min;
        self.text(p, text, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_and_fit() {
        assert_eq!(truncate("kernel32.dll", 20), "kernel32.dll");
        assert_eq!(truncate("kernel32.dll", 6), "kerne…");
        assert_eq!(fit("12", 5, true), "   12");
        assert_eq!(fit("ab", 4, false), "ab  ");
    }

    #[test]
    fn snapping() {
        assert_eq!(snap(Pos2::new(13.0, 10.0)), Pos2::new(9.0, 18.0));
        assert_eq!(fit_cols(100.0), 11);
        assert_eq!(fit_rows(35.9), 1);
    }
}
