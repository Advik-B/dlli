//! The editor's text laid out a line at a time, and only the lines asked
//! for. One galley for a whole file costs seconds and a big hash every
//! frame once a header runs to thousands of lines; a line's galley is
//! small, and egui keeps it while it's on screen.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use egui::text::{CCursor, CCursorRange, LayoutJob};
use egui::text_selection::text_cursor_state::cursor_rect;
use egui::text_selection::visuals::paint_text_selection;
use egui::{Context, Galley, Painter, Pos2, Rect, Vec2, Visuals};

use super::highlight::Kind;
use super::text::Lines;
use crate::tui::grid::{CW, Ink};
use crate::tui::tokens::Palette;

/// Highlighting: char ranges and what they are, in order.
pub type SpanList = Vec<(Range<usize>, Kind)>;
pub type Spans = Arc<SpanList>;

/// Positions are relative to the text's top left; line `l` is at
/// `l * row_h`.
pub struct Laid {
    ctx: Context,
    lines: Lines,
    spans: Spans,
    p: Palette,
    pub row_h: f32,
    cols: usize,
    made: RefCell<HashMap<usize, Arc<Galley>>>,
}

impl Laid {
    /// `cols`: the widest line, in cells.
    pub fn new(ctx: &Context, lines: &Lines, spans: Spans, p: &Palette, cols: usize) -> Self {
        let blank = ctx.fonts_mut(|f| f.layout_job(job(" ", &[], p)));
        Self {
            ctx: ctx.clone(),
            lines: lines.clone(),
            spans,
            p: *p,
            row_h: blank.size().y,
            cols,
            made: RefCell::default(),
        }
    }

    pub fn count(&self) -> usize {
        self.lines.count().max(1)
    }

    pub fn size(&self) -> Vec2 {
        Vec2::new(self.cols as f32 * CW, self.count() as f32 * self.row_h)
    }

    /// Line `l` on its own.
    pub fn line(&self, l: usize) -> Arc<Galley> {
        if let Some(g) = self.made.borrow().get(&l) {
            return g.clone();
        }
        let r = self.lines.line_range(l);
        let text = self.lines.text(r.clone());
        // The spans over this line, from its start.
        let from = self.spans.partition_point(|(s, _)| s.end <= r.start);
        let spans: Vec<(Range<usize>, Kind)> = self.spans[from..]
            .iter()
            .take_while(|(s, _)| s.start < r.end)
            .map(|(s, k)| {
                (
                    s.start.max(r.start) - r.start..s.end.min(r.end) - r.start,
                    *k,
                )
            })
            .filter(|(s, _)| s.start < s.end)
            .collect();
        let g = self
            .ctx
            .fonts_mut(|f| f.layout_job(job(&text, &spans, &self.p)));
        self.made.borrow_mut().insert(l, g.clone());
        g
    }

    /// Where char `idx` is drawn: the rect of the char cell, a row high.
    pub fn pos(&self, idx: usize) -> Rect {
        let l = self.lines.line_of(idx);
        let col = idx.saturating_sub(self.lines.line_range(l).start);
        self.line(l)
            .pos_from_cursor(CCursor::new(col))
            .translate(Vec2::new(0.0, l as f32 * self.row_h))
    }

    /// A caret before char `idx`.
    pub fn caret(&self, idx: usize) -> Rect {
        let l = self.lines.line_of(idx);
        let col = idx.saturating_sub(self.lines.line_range(l).start);
        cursor_rect(&self.line(l), &CCursor::new(col), self.row_h)
            .translate(Vec2::new(0.0, l as f32 * self.row_h))
    }

    /// The line at `y`, kept to the text.
    pub fn line_at(&self, y: f32) -> usize {
        ((y / self.row_h).floor().max(0.0) as usize).min(self.count() - 1)
    }

    /// The char nearest `rel`.
    pub fn index_at(&self, rel: Vec2) -> usize {
        let l = self.line_at(rel.y);
        let r = self.lines.line_range(l);
        let col = self
            .line(l)
            .cursor_from_pos(Vec2::new(rel.x, self.row_h * 0.5))
            .index
            .0;
        r.start + col.min(r.end - r.start)
    }

    /// Lines `rows` at `origin`, with `sels` painted in.
    pub fn paint(
        &self,
        painter: &Painter,
        origin: Pos2,
        rows: Range<usize>,
        sels: &[Range<usize>],
        visuals: &Visuals,
    ) {
        for l in rows.start..rows.end.min(self.count()) {
            let at = origin + Vec2::new(0.0, l as f32 * self.row_h);
            let r = self.lines.line_range(l);
            let mut g = self.line(l);
            for s in sels.iter().filter(|s| !s.is_empty()) {
                if s.end < r.start || s.start > r.end {
                    continue;
                }
                let (a, b) = (s.start.max(r.start) - r.start, s.end.min(r.end) - r.start);
                if a < b {
                    let range = CCursorRange::two(CCursor::new(a), CCursor::new(b));
                    paint_text_selection(&mut g, visuals, &range, None);
                }
                // Selected on past the line's end: its line break shows too.
                if s.end > r.end && s.start <= r.end {
                    let x = g.pos_from_cursor(CCursor::new(r.end - r.start)).min.x;
                    painter.rect_filled(
                        Rect::from_min_size(
                            at + Vec2::new(x, 0.0),
                            Vec2::new(CW * 0.5, self.row_h),
                        ),
                        0.0,
                        visuals.selection.bg_fill,
                    );
                }
            }
            painter.galley(at, g, self.p.fg);
        }
    }
}

/// Text as a layout job, coloured by `spans` (char ranges into it).
pub fn job(text: &str, spans: &[(Range<usize>, Kind)], p: &Palette) -> LayoutJob {
    let mut job = LayoutJob::default();
    let plain = Ink::new(p.fg).format(1.0);
    let mut byte_at: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
    byte_at.push(text.len());
    let b = |i: usize| byte_at[i.min(byte_at.len() - 1)];
    let mut done = 0;
    for (r, k) in spans {
        if r.start < done {
            continue;
        }
        if r.start > done {
            job.append(&text[b(done)..b(r.start)], 0.0, plain.clone());
        }
        let mut ink = Ink::new(k.color(p));
        if k.italic() {
            ink = ink.italic();
        }
        job.append(&text[b(r.start)..b(r.end)], 0.0, ink.format(1.0));
        done = r.end;
    }
    if b(done) < text.len() {
        job.append(&text[b(done)..], 0.0, plain);
    }
    job.wrap.max_width = f32::INFINITY;
    job
}

/// The widest line in `text`, in cells.
pub fn widest(text: &str) -> usize {
    text.split('\n')
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::tokens;

    #[test]
    fn a_line_at_a_time_finds_its_chars() {
        let text = "/* a\n   b */ int x;\n\nünï;\n";
        let lines = Lines::new(text);
        // A comment over two lines: each line gets its part.
        let spans: Spans = Arc::new(vec![(0..12, Kind::Comment), (13..16, Kind::Keyword)]);
        let ctx = Context::default();
        ctx.run_ui(Default::default(), |ui| {
            let laid = Laid::new(ui.ctx(), &lines, spans.clone(), &tokens::DARK, widest(text));
            assert_eq!(laid.count(), 5);
            assert_eq!(laid.size().x, 14.0 * CW);
            for i in 0..=text.chars().count() {
                let r = laid.pos(i);
                let l = lines.line_of(i);
                assert_eq!(laid.line_at(r.center().y), l, "char {i}");
                let back = laid.index_at(r.min.to_vec2() + Vec2::new(1.0, laid.row_h * 0.5));
                assert_eq!(back, i, "char {i}");
            }
            // Past the end of a line: its end. Below the text: the last line.
            assert_eq!(laid.index_at(Vec2::new(900.0, 0.5 * laid.row_h)), 4);
            assert_eq!(laid.line_at(1e6), 4);
            assert_eq!(laid.line(1).text(), "   b */ int x;");
        })
        .textures_delta
        .clear();
    }
}
