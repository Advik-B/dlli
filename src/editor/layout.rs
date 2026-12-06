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

/// Positions are relative to the text's top left. Line `l` is at row
/// `l`, moved down a row for each code lens above it (`lens`: the lines
/// that have one, in order).
pub struct Laid {
    ctx: Context,
    lines: Lines,
    spans: Spans,
    lens: Arc<Vec<usize>>,
    p: Palette,
    pub row_h: f32,
    cols: usize,
    made: RefCell<HashMap<usize, Arc<Galley>>>,
}

impl Laid {
    /// `cols`: the widest line, in cells.
    pub fn new(
        ctx: &Context,
        lines: &Lines,
        spans: Spans,
        lens: Arc<Vec<usize>>,
        p: &Palette,
        cols: usize,
    ) -> Self {
        let blank = ctx.fonts_mut(|f| f.layout_job(job(" ", &[], p)));
        Self {
            ctx: ctx.clone(),
            lines: lines.clone(),
            spans,
            lens,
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
        let rows = self.count() + self.lens.len();
        Vec2::new(self.cols as f32 * CW, rows as f32 * self.row_h)
    }

    /// The row line `l` is drawn on: its own number, and one more for each
    /// lens at or above it.
    pub fn row(&self, l: usize) -> usize {
        l + self.lens.partition_point(|&x| x <= l)
    }

    /// The top of line `l`.
    pub fn y(&self, l: usize) -> f32 {
        self.row(l) as f32 * self.row_h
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
            .translate(Vec2::new(0.0, self.y(l)))
    }

    /// A caret before char `idx`.
    pub fn caret(&self, idx: usize) -> Rect {
        let l = self.lines.line_of(idx);
        let col = idx.saturating_sub(self.lines.line_range(l).start);
        cursor_rect(&self.line(l), &CCursor::new(col), self.row_h)
            .translate(Vec2::new(0.0, self.y(l)))
    }

    /// The line at `y`, kept to the text. A lens row counts as the line
    /// before it.
    pub fn line_at(&self, y: f32) -> usize {
        let r = (y / self.row_h).floor().max(0.0) as usize;
        // The last line whose row is at or above r.
        let (mut lo, mut hi) = (0, self.count());
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if self.row(mid) <= r {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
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
            let at = origin + Vec2::new(0.0, self.y(l));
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

/// `spans` over `old`, moved to where their text is in `new`: the
/// same before the part that changed, shifted after it, and dropped where
/// they cross it.
pub fn shift(spans: &[(Range<usize>, Kind)], old: &str, new: &str) -> SpanList {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let n = a.len().min(b.len());
    // Compared a block at a time: one memcmp each.
    const BLOCK: usize = 256;
    let mut p = 0;
    while p + BLOCK <= n && a[p..p + BLOCK] == b[p..p + BLOCK] {
        p += BLOCK;
    }
    while p < n && a[p] == b[p] {
        p += 1;
    }
    while !new.is_char_boundary(p) {
        p -= 1;
    }
    let most = n - p;
    let mut s = 0;
    while s + BLOCK <= most
        && a[a.len() - s - BLOCK..a.len() - s] == b[b.len() - s - BLOCK..b.len() - s]
    {
        s += BLOCK;
    }
    while s < most && a[a.len() - s - 1] == b[b.len() - s - 1] {
        s += 1;
    }
    while !new.is_char_boundary(b.len() - s) || !old.is_char_boundary(a.len() - s) {
        s -= 1;
    }
    // In chars: the change is old[from..old_end], now new[from..new_end].
    let from = new[..p].chars().count();
    let old_end = from + old[p..a.len() - s].chars().count();
    let new_end = from + new[p..b.len() - s].chars().count();
    spans
        .iter()
        .filter_map(|(r, k)| {
            if r.end <= from {
                Some((r.clone(), *k))
            } else if r.start >= old_end {
                Some((r.start - old_end + new_end..r.end - old_end + new_end, *k))
            } else {
                None
            }
        })
        .collect()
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
            let laid = Laid::new(
                ui.ctx(),
                &lines,
                spans.clone(),
                Arc::default(),
                &tokens::DARK,
                widest(text),
            );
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

    #[test]
    fn colours_follow_an_edit() {
        let old = "int a; // é\nint b;";
        let spans = vec![
            (0..3, Kind::Keyword),
            (7..11, Kind::Comment),
            (12..15, Kind::Keyword),
        ];
        // Typed into the first line: what's after it moves along.
        let new = "int ab; // é\nint b;";
        assert_eq!(
            shift(&spans, old, new),
            [
                (0..3, Kind::Keyword),
                (8..12, Kind::Comment),
                (13..16, Kind::Keyword)
            ]
        );
        // A span the edit falls in is dropped until it's coloured again.
        let new = "int a; /x/ é\nint b;";
        assert_eq!(
            shift(&spans, old, new),
            [(0..3, Kind::Keyword), (13..16, Kind::Keyword)]
        );
        assert_eq!(shift(&spans, old, old), spans);
    }

    #[test]
    fn lenses_push_their_lines_down() {
        let text = "a\nb\nc\nd\n";
        let lines = Lines::new(text);
        let ctx = Context::default();
        ctx.run_ui(Default::default(), |ui| {
            // Lenses over lines 1 and 3.
            let lens = Arc::new(vec![1, 3]);
            let laid = Laid::new(ui.ctx(), &lines, Spans::default(), lens, &tokens::DARK, 1);
            let h = laid.row_h;
            assert_eq!(
                (0..5).map(|l| laid.row(l)).collect::<Vec<_>>(),
                [0, 2, 3, 5, 6]
            );
            assert_eq!(laid.size().y, 7.0 * h);
            // Each line's own row finds it; a lens row, the line before.
            for l in 0..5 {
                assert_eq!(laid.line_at(laid.y(l) + 1.0), l);
            }
            assert_eq!(laid.line_at(1.5 * h), 0);
            assert_eq!(laid.line_at(4.5 * h), 2);
            assert_eq!(laid.index_at(Vec2::new(1.0, laid.y(3) + 1.0)), 6);
        })
        .textures_delta
        .clear();
    }
}
