//! Positions in the editor's text, on a `ropey` rope. The editor counts in
//! chars (as egui's cursor does); language servers count lines and UTF-16
//! units.

use std::ops::Range;

use ropey::{LineType, Rope};

/// `\n` ends a line (a `\r` before it stays part of the line's text).
const LT: LineType = LineType::LF;

/// A position as LSP gives it: line, and UTF-16 units into the line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Lines {
    rope: Rope,
}

impl Lines {
    pub fn new(text: &str) -> Self {
        Self {
            rope: Rope::from_str(text),
        }
    }

    pub fn count(&self) -> usize {
        self.rope.len_lines(LT)
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    fn byte(&self, idx: usize) -> usize {
        self.rope.char_to_byte_idx(idx.min(self.len_chars()))
    }

    /// The byte a char index starts at (the end, past the last char).
    pub fn byte_of(&self, idx: usize) -> usize {
        self.byte(idx)
    }

    /// Replaces a byte range (on char boundaries) with `s`.
    pub fn replace_bytes(&mut self, r: Range<usize>, s: &str) {
        if r.end > r.start {
            self.rope.remove(r.clone());
        }
        if !s.is_empty() {
            self.rope.insert(r.start, s);
        }
    }

    /// The char at `idx`, if there is one.
    pub fn char(&self, idx: usize) -> Option<char> {
        (idx < self.len_chars()).then(|| self.rope.char(self.byte(idx)))
    }

    /// The text of a char range.
    pub fn text(&self, r: Range<usize>) -> String {
        let (a, b) = (self.byte(r.start), self.byte(r.end.max(r.start)));
        self.rope.slice(a..b).to_string()
    }

    /// The line a char index is on.
    pub fn line_of(&self, idx: usize) -> usize {
        self.rope.byte_to_line_idx(self.byte(idx), LT)
    }

    /// The chars of line `l`, without its line break.
    pub fn line_range(&self, l: usize) -> Range<usize> {
        let n = self.count();
        if l >= n {
            return self.len_chars()..self.len_chars();
        }
        let start = self.rope.line_to_byte_idx(l, LT);
        let mut end = self.rope.line_to_byte_idx(l + 1, LT);
        if end > start && self.rope.byte(end - 1) == b'\n' {
            end -= 1;
        }
        let (a, b) = (
            self.rope.byte_to_char_idx(start),
            self.rope.byte_to_char_idx(end),
        );
        a..b
    }

    pub fn line_text(&self, l: usize) -> String {
        self.text(self.line_range(l))
    }

    /// Char index -> LSP position.
    pub fn pos(&self, idx: usize) -> Pos {
        let b = self.byte(idx);
        let l = self.rope.byte_to_line_idx(b, LT);
        let start = self.rope.line_to_byte_idx(l, LT);
        let col = self.rope.byte_to_utf16_idx(b) - self.rope.byte_to_utf16_idx(start);
        Pos {
            line: l as u32,
            col: col as u32,
        }
    }

    /// LSP position -> char index (clamped to the line).
    pub fn index(&self, p: Pos) -> usize {
        let r = self.line_range(p.line as usize);
        if p.line as usize >= self.count() {
            return r.end;
        }
        let (start, end) = (self.byte(r.start), self.byte(r.end));
        let u = (self.rope.byte_to_utf16_idx(start) + p.col as usize)
            .min(self.rope.byte_to_utf16_idx(end));
        // Inside a surrogate pair rounds down to the char's start.
        let b = self
            .rope
            .floor_char_boundary(self.rope.utf16_to_byte_idx(u));
        self.rope.byte_to_char_idx(b)
    }

    fn ident_at(&self, idx: usize) -> bool {
        self.char(idx).is_some_and(is_ident)
    }

    /// The identifier around `idx` (touching it from either side).
    pub fn word_at(&self, idx: usize) -> Range<usize> {
        let a = self.word_start(idx);
        let mut b = idx.min(self.len_chars());
        while self.ident_at(b) {
            b += 1;
        }
        a..b
    }

    /// The start of the identifier that ends at `idx`.
    pub fn word_start(&self, idx: usize) -> usize {
        let mut a = idx.min(self.len_chars());
        while a > 0 && self.ident_at(a - 1) {
            a -= 1;
        }
        a
    }

    /// The leading spaces and tabs of line `l`.
    pub fn indent(&self, l: usize) -> String {
        self.line_text(l)
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect()
    }
}

pub fn is_ident(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_round_trip() {
        let t = "ab\nc😀d\r\n\nend";
        let l = Lines::new(t);
        assert_eq!(l.count(), 4);
        // '😀' is two UTF-16 units: 'd' sits at col 3.
        let d = t.chars().position(|c| c == 'd').unwrap();
        assert_eq!(l.pos(d), Pos { line: 1, col: 3 });
        assert_eq!(l.index(Pos { line: 1, col: 3 }), d);
        assert_eq!(
            l.index(Pos { line: 1, col: 2 }),
            d - 1,
            "mid-pair rounds down"
        );
        assert_eq!(l.index(Pos { line: 2, col: 9 }), l.line_range(2).end);
        assert_eq!(l.line_text(1), "c😀d\r");
        assert_eq!(l.line_text(3), "end");
        assert_eq!(l.word_at(1), 0..2);
        assert_eq!(l.word_start(2), 0);
        assert_eq!(l.text(0..2), "ab");
    }
}
