//! Positions in the editor's text. The editor counts in chars (as egui's
//! cursor does); language servers count lines and UTF-16 units.

use std::ops::Range;

/// A position as LSP gives it: line, and UTF-16 units into the line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

/// Where each line starts, in chars.
#[derive(Clone, Debug, Default)]
pub struct Lines {
    starts: Vec<usize>,
    chars: Vec<char>,
}

impl Lines {
    pub fn new(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let mut starts = vec![0];
        for (i, c) in chars.iter().enumerate() {
            if *c == '\n' {
                starts.push(i + 1);
            }
        }
        Self { starts, chars }
    }

    pub fn count(&self) -> usize {
        self.starts.len()
    }

    pub fn len_chars(&self) -> usize {
        self.chars.len()
    }

    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    /// The line a char index is on.
    pub fn line_of(&self, idx: usize) -> usize {
        match self.starts.binary_search(&idx) {
            Ok(l) => l,
            Err(l) => l - 1,
        }
    }

    /// The chars of line `l`, without its newline.
    pub fn line_range(&self, l: usize) -> Range<usize> {
        let start = self.starts.get(l).copied().unwrap_or(self.chars.len());
        let end = self.starts.get(l + 1).map(|s| s - 1).unwrap_or(self.chars.len());
        start..end.max(start)
    }

    pub fn line_text(&self, l: usize) -> String {
        self.chars[self.line_range(l)].iter().collect()
    }

    /// Char index -> LSP position.
    pub fn pos(&self, idx: usize) -> Pos {
        let idx = idx.min(self.chars.len());
        let l = self.line_of(idx);
        let col: usize = self.chars[self.starts[l]..idx].iter().map(|c| c.len_utf16()).sum();
        Pos { line: l as u32, col: col as u32 }
    }

    /// LSP position -> char index (clamped to the line).
    pub fn index(&self, p: Pos) -> usize {
        let Some(&start) = self.starts.get(p.line as usize) else {
            return self.chars.len();
        };
        let r = self.line_range(p.line as usize);
        let mut units = 0u32;
        for i in r.clone() {
            if units >= p.col {
                return i;
            }
            units += self.chars[i].len_utf16() as u32;
        }
        r.end.max(start)
    }

    /// The identifier around `idx` (touching it from either side).
    pub fn word_at(&self, idx: usize) -> Range<usize> {
        let mut a = idx.min(self.chars.len());
        let mut b = a;
        while a > 0 && is_ident(self.chars[a - 1]) {
            a -= 1;
        }
        while b < self.chars.len() && is_ident(self.chars[b]) {
            b += 1;
        }
        a..b
    }

    /// The start of the identifier that ends at `idx`.
    pub fn word_start(&self, idx: usize) -> usize {
        let mut a = idx.min(self.chars.len());
        while a > 0 && is_ident(self.chars[a - 1]) {
            a -= 1;
        }
        a
    }

    /// The leading spaces and tabs of line `l`.
    pub fn indent(&self, l: usize) -> String {
        self.chars[self.line_range(l)].iter().take_while(|c| **c == ' ' || **c == '\t').collect()
    }
}

pub fn is_ident(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// A char index -> byte index in `s`.
pub fn byte_of(s: &str, idx: usize) -> usize {
    s.char_indices().nth(idx).map(|(b, _)| b).unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_round_trip() {
        let t = "ab\nc😀d\n\nend";
        let l = Lines::new(t);
        assert_eq!(l.count(), 4);
        // '😀' is two UTF-16 units: 'd' sits at col 3.
        let d = t.chars().position(|c| c == 'd').unwrap();
        assert_eq!(l.pos(d), Pos { line: 1, col: 3 });
        assert_eq!(l.index(Pos { line: 1, col: 3 }), d);
        assert_eq!(l.index(Pos { line: 2, col: 9 }), l.line_range(2).end);
        assert_eq!(l.line_text(3), "end");
        assert_eq!(l.word_at(1), 0..2);
        assert_eq!(l.word_start(2), 0);
    }
}
