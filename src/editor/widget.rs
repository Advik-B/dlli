//! The editor's text and its selections, apart from any drawing: the text
//! in a rope (with the same text in a `String` beside it, for what reads
//! it whole), any number of selections with one of them primary, and undo
//! that puts every selection back. The view turns keys and the mouse into
//! calls here and paints what comes out. Positions are char indices.

use std::ops::Range;
use std::time::{Duration, Instant};

use unicode_segmentation::UnicodeSegmentation;

use super::edit::{self, Change, FindOpts, TAB};
use super::highlight::Lang;
use super::text::{Lines, is_ident};

/// Edits of one kind this close together undo as one.
const GROUP: Duration = Duration::from_millis(1000);
/// Undo steps kept.
const UNDO_MAX: usize = 1000;

/// A selection: from `anchor` to `head`, where the caret is. Empty, it's a
/// caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sel {
    pub anchor: usize,
    pub head: usize,
    /// The column up and down aim for, kept across shorter lines.
    goal: Option<usize>,
}

impl Sel {
    pub fn new(anchor: usize, head: usize) -> Self {
        Self {
            anchor,
            head,
            goal: None,
        }
    }

    pub fn caret(at: usize) -> Self {
        Self::new(at, at)
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

/// What an edit was, for grouping undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Insert,
    Delete,
    Other,
}

/// One replacement, as made: at `at`, `old` became `new`.
#[derive(Clone, Debug)]
struct Step {
    at: usize,
    old: String,
    new: String,
}

#[derive(Clone, Debug)]
struct Revision {
    /// In the order they were made.
    steps: Vec<Step>,
    before: (Vec<Sel>, usize),
    after: (Vec<Sel>, usize),
    kind: Kind,
    when: Instant,
}

/// Where a caret can go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    /// The line's first non-space, then its start.
    Home,
    End,
    Top,
    Bottom,
    Up(usize),
    Down(usize),
}

pub struct Buffer {
    lines: Lines,
    text: String,
    /// Sorted, none overlapping.
    sels: Vec<Sel>,
    primary: usize,
    undo: Vec<Revision>,
    redo: Vec<Revision>,
    version: u64,
    /// ctrl+d began on a caret, taking its word: the matches it adds are
    /// whole words too.
    whole_word: bool,
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// Words, spaces and the rest, for moving by word.
fn class(c: char) -> u8 {
    if is_space(c) {
        0
    } else if is_ident(c) {
        1
    } else {
        2
    }
}

/// Where `pos` ends up once `changes` (sorted, in the text as it was) are
/// made. Text put in right where it is goes before it.
fn map(pos: usize, changes: &[&Change]) -> usize {
    let mut d: isize = 0;
    for c in changes {
        let new = c.text.chars().count() as isize;
        if c.range.end <= pos {
            d += new - c.range.len() as isize;
        } else if c.range.start < pos {
            return (c.range.start as isize + d + new) as usize;
        } else {
            break;
        }
    }
    (pos as isize + d) as usize
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        Self {
            lines: Lines::new(text),
            text: text.to_owned(),
            sels: vec![Sel::caret(0)],
            primary: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            version: 0,
            whole_word: false,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn lines(&self) -> &Lines {
        &self.lines
    }

    /// Goes up whenever the text changes.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn len(&self) -> usize {
        self.lines.len_chars()
    }

    pub fn sels(&self) -> &[Sel] {
        &self.sels
    }

    pub fn primary(&self) -> Sel {
        self.sels[self.primary]
    }

    pub fn slice(&self, r: Range<usize>) -> String {
        self.lines.text(r)
    }

    /// Starts again with `text`, with nothing to undo; the primary caret
    /// stays where it can.
    pub fn set_text(&mut self, text: &str) {
        self.lines = Lines::new(text);
        self.text = text.to_owned();
        self.undo.clear();
        self.redo.clear();
        self.version += 1;
        let p = self.primary();
        self.set(vec![p], 0);
    }

    /// One selection, from `r.start` to `r.end` (the caret).
    pub fn select(&mut self, r: Range<usize>) {
        self.set(vec![Sel::new(r.start, r.end)], 0);
    }

    /// Back to the primary selection alone. False when it was alone.
    pub fn single(&mut self) -> bool {
        if self.sels.len() == 1 {
            return false;
        }
        let p = self.primary();
        self.set(vec![p], 0);
        true
    }

    fn set(&mut self, sels: Vec<Sel>, primary: usize) {
        self.sels = sels;
        self.primary = primary;
        self.whole_word = false;
        self.normalize();
    }

    /// Sorts the selections and merges those that overlap (or a caret
    /// touching another selection), keeping track of the primary.
    fn normalize(&mut self) {
        let n = self.len();
        if self.sels.is_empty() {
            self.sels.push(Sel::caret(0));
        }
        self.primary = self.primary.min(self.sels.len() - 1);
        let mut tagged: Vec<(Sel, bool)> = self
            .sels
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let mut s = *s;
                s.anchor = s.anchor.min(n);
                s.head = s.head.min(n);
                (s, i == self.primary)
            })
            .collect();
        tagged.sort_by_key(|(s, _)| (s.range().start, s.range().end));
        let mut out: Vec<(Sel, bool)> = Vec::with_capacity(tagged.len());
        for (s, p) in tagged {
            if let Some((last, lp)) = out.last_mut() {
                let (a, b) = (last.range(), s.range());
                let touch = b.start < a.end || (b.start == a.end && (a.is_empty() || b.is_empty()));
                if touch {
                    let r = a.start.min(b.start)..a.end.max(b.end);
                    let keep = if p { s } else { *last };
                    *last = if keep.head < keep.anchor {
                        Sel::new(r.end, r.start)
                    } else {
                        Sel::new(r.start, r.end)
                    };
                    last.goal = keep.goal;
                    *lp |= p;
                    continue;
                }
            }
            out.push((s, p));
        }
        self.primary = out.iter().position(|(_, p)| *p).unwrap_or(0);
        self.sels = out.into_iter().map(|(s, _)| s).collect();
    }

    /// Replaces chars `r` with `s` in the rope and the string alike.
    fn raw_replace(&mut self, r: Range<usize>, s: &str) {
        let (a, b) = (self.lines.byte_of(r.start), self.lines.byte_of(r.end));
        self.text.replace_range(a..b, s);
        self.lines.replace_bytes(a..b, s);
    }

    /// Makes `changes`, at places in the text as it is. With `each`,
    /// there's one change per selection, in order, and selection i ends up
    /// at change i's `select` (in the text that change leaves); otherwise
    /// the selections move with the text. Overlapping changes can't all be
    /// made: the later ones go.
    fn transact(&mut self, changes: Vec<Change>, each: bool, kind: Kind) {
        let before = (self.sels.clone(), self.primary);
        let len = self.len();
        let mut order: Vec<usize> = (0..changes.len()).collect();
        order.sort_by_key(|&i| (changes[i].range.start, changes[i].range.end));
        let mut kept: Vec<usize> = Vec::new();
        let mut end = 0;
        for i in order {
            let r = &changes[i].range;
            if r.end > len || r.start > r.end || (!kept.is_empty() && r.start < end) {
                continue;
            }
            end = r.end;
            kept.push(i);
        }
        // Where each change's selection lands, once those before it are made.
        let mut lands: Vec<Option<Range<usize>>> = vec![None; changes.len()];
        let mut d: isize = 0;
        for &i in &kept {
            let c = &changes[i];
            let at = |x: usize| (x as isize + d).max(0) as usize;
            lands[i] = Some(at(c.select.start)..at(c.select.end));
            d += c.text.chars().count() as isize - c.range.len() as isize;
        }
        // Last first, so the places of those before stay put.
        let mut steps = Vec::new();
        for &i in kept.iter().rev() {
            let c = &changes[i];
            let old = self.slice(c.range.clone());
            if old == c.text {
                continue;
            }
            self.raw_replace(c.range.clone(), &c.text);
            steps.push(Step {
                at: c.range.start,
                old,
                new: c.text.clone(),
            });
        }
        let made: Vec<&Change> = kept.iter().map(|&i| &changes[i]).collect();
        let sels = before
            .0
            .iter()
            .enumerate()
            .map(|(k, s)| match lands.get(k) {
                Some(Some(r)) if each => Sel::new(r.start, r.end),
                _ => Sel::new(map(s.anchor, &made), map(s.head, &made)),
            })
            .collect();
        self.set(sels, before.1);
        if !steps.is_empty() {
            self.version += 1;
            self.record(steps, before, kind);
        }
    }

    fn record(&mut self, steps: Vec<Step>, before: (Vec<Sel>, usize), kind: Kind) {
        let after = (self.sels.clone(), self.primary);
        let now = Instant::now();
        self.redo.clear();
        if kind != Kind::Other
            && let Some(last) = self.undo.last_mut()
            && last.kind == kind
            && now.duration_since(last.when) < GROUP
            && last.after == before
        {
            last.steps.extend(steps);
            last.after = after;
            last.when = now;
            return;
        }
        self.undo.push(Revision {
            steps,
            before,
            after,
            kind,
            when: now,
        });
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
    }

    /// Takes back the last edit, selections and all. False with nothing to
    /// undo.
    pub fn undo(&mut self) -> bool {
        let Some(r) = self.undo.pop() else {
            return false;
        };
        for s in r.steps.iter().rev() {
            let n = s.new.chars().count();
            self.raw_replace(s.at..s.at + n, &s.old);
        }
        self.version += 1;
        self.set(r.before.0.clone(), r.before.1);
        self.redo.push(r);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(r) = self.redo.pop() else {
            return false;
        };
        for s in &r.steps {
            let n = s.old.chars().count();
            self.raw_replace(s.at..s.at + n, &s.new);
        }
        self.version += 1;
        self.set(r.after.0.clone(), r.after.1);
        self.undo.push(r);
        true
    }

    /// Makes `changes` (anywhere, not overlapping) as one undo step; the
    /// selections move with the text.
    pub fn apply(&mut self, changes: Vec<Change>) {
        self.transact(changes, false, Kind::Other);
    }

    /// One change per selection, in order: each selection ends up at its
    /// change's `select`. One undo step.
    pub fn apply_each(&mut self, changes: Vec<Change>) {
        self.transact(changes, true, Kind::Other);
    }

    /// `s` at every selection, in place of what's selected.
    fn put(&mut self, s: &str, kind: Kind) {
        let n = s.chars().count();
        let changes = self
            .sels
            .iter()
            .map(|sel| {
                let r = sel.range();
                Change {
                    select: r.start + n..r.start + n,
                    range: r,
                    text: s.to_owned(),
                }
            })
            .collect();
        self.transact(changes, true, kind);
    }

    /// Typing.
    pub fn insert(&mut self, s: &str) {
        self.put(s, Kind::Insert);
    }

    /// Pasting: a line at each selection when there are as many lines as
    /// selections, else all of it at each.
    pub fn paste(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n");
        let parts: Vec<&str> = s.strip_suffix('\n').unwrap_or(&s).split('\n').collect();
        if self.sels.len() > 1 && parts.len() == self.sels.len() {
            let changes = self
                .sels
                .iter()
                .zip(parts)
                .map(|(sel, p)| {
                    let r = sel.range();
                    let n = p.chars().count();
                    Change {
                        select: r.start + n..r.start + n,
                        range: r,
                        text: p.to_owned(),
                    }
                })
                .collect();
            self.transact(changes, true, Kind::Other);
        } else {
            self.put(&s, Kind::Other);
        }
    }

    /// Typing `ch`, with the pairs' rules (see [`edit::typed`]).
    pub fn type_char(&mut self, ch: char) {
        let changes = self
            .sels
            .iter()
            .map(|sel| {
                let r = sel.range();
                edit::typed(&self.text, r.clone(), ch).unwrap_or(Change {
                    select: r.start + 1..r.start + 1,
                    range: r,
                    text: ch.to_string(),
                })
            })
            .collect();
        self.transact(changes, true, Kind::Insert);
    }

    /// Enter, indenting (see [`edit::newline`]).
    pub fn newline(&mut self, lang: Lang) {
        let changes = self
            .sels
            .iter()
            .map(|sel| edit::newline(lang, &self.text, sel.range()))
            .collect();
        self.transact(changes, true, Kind::Insert);
    }

    /// Tab: spaces to the next stop, or the lines indented when a
    /// selection spans lines.
    pub fn tab(&mut self) {
        let multi = self.sels.iter().any(|s| {
            let r = s.range();
            self.lines.line_of(r.start) != self.lines.line_of(r.end)
        });
        if multi {
            return self.shift(false);
        }
        let changes = self
            .sels
            .iter()
            .map(|sel| edit::tab(&self.text, sel.range().start))
            .collect();
        self.transact(changes, true, Kind::Insert);
    }

    /// The lines the selections are on. A selection ending at a line's
    /// start leaves that line out.
    fn touched_lines(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for s in &self.sels {
            let r = s.range();
            let last = if !r.is_empty() && self.lines.char(r.end - 1) == Some('\n') {
                r.end - 1
            } else {
                r.end
            };
            let (a, b) = (
                self.lines.line_of(r.start),
                self.lines.line_of(last.max(r.start)),
            );
            out.extend(a..=b);
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Makes whole-line changes, keeping a selection that began at a
    /// line's start beginning there.
    fn line_edit(&mut self, changes: Vec<Change>) {
        let starts: Vec<Option<usize>> = self
            .sels
            .iter()
            .map(|s| {
                let r = s.range();
                let l = self.lines.line_of(r.start);
                (!r.is_empty() && self.lines.line_range(l).start == r.start).then_some(l)
            })
            .collect();
        self.transact(changes, false, Kind::Other);
        if self.sels.len() != starts.len() {
            return;
        }
        for (s, l) in self.sels.iter_mut().zip(starts) {
            if let Some(l) = l {
                let at = self.lines.line_range(l).start;
                if s.anchor <= s.head {
                    s.anchor = at;
                } else {
                    s.head = at;
                }
            }
        }
    }

    /// Indents (or outdents) every line a selection is on.
    pub fn shift(&mut self, out: bool) {
        let mut changes = Vec::new();
        for l in self.touched_lines() {
            let r = self.lines.line_range(l);
            let t = self.lines.line_text(l);
            if out {
                let n = t.chars().take(TAB).take_while(|c| *c == ' ').count();
                let n = if n == 0 && t.starts_with('\t') { 1 } else { n };
                if n > 0 {
                    changes.push(Change {
                        range: r.start..r.start + n,
                        text: String::new(),
                        select: 0..0,
                    });
                }
            } else if !t.is_empty() {
                changes.push(Change {
                    range: r.start..r.start,
                    text: " ".repeat(TAB),
                    select: 0..0,
                });
            }
        }
        self.line_edit(changes);
    }

    /// ctrl+/: comments out the lines the selections are on, or
    /// uncomments them when they all already are.
    pub fn comment(&mut self, prefix: &str) {
        let lines = self.touched_lines();
        let text = |l: usize| self.lines.line_text(l);
        let code = |l: usize| !text(l).trim().is_empty();
        let all = lines
            .iter()
            .filter(|l| code(**l))
            .all(|l| text(*l).trim_start().starts_with(prefix));
        let lead = |l: usize| text(l).chars().take_while(|c| is_space(*c)).count();
        let pn = prefix.chars().count();
        let mut changes = Vec::new();
        // Each run of lines comments at the run's least indent.
        let mut k = 0;
        while k < lines.len() {
            let mut e = k + 1;
            while e < lines.len() && lines[e] == lines[e - 1] + 1 {
                e += 1;
            }
            let run = &lines[k..e];
            let indent = run
                .iter()
                .filter(|l| code(**l))
                .map(|l| lead(*l))
                .min()
                .unwrap_or(0);
            for &l in run.iter().filter(|l| code(**l)) {
                let start = self.lines.line_range(l).start;
                if all {
                    let at = start + lead(l);
                    let n = if self.lines.char(at + pn) == Some(' ') {
                        pn + 1
                    } else {
                        pn
                    };
                    changes.push(Change {
                        range: at..at + n,
                        text: String::new(),
                        select: 0..0,
                    });
                } else {
                    let at = start + indent;
                    changes.push(Change {
                        range: at..at,
                        text: format!("{prefix} "),
                        select: 0..0,
                    });
                }
            }
            k = e;
        }
        self.line_edit(changes);
    }

    fn delete_with(&mut self, back: bool, word: bool) {
        let changes = self
            .sels
            .iter()
            .map(|sel| {
                let r = sel.range();
                let gone = |r: Range<usize>| Change {
                    select: r.start..r.start,
                    range: r,
                    text: String::new(),
                };
                if !r.is_empty() {
                    return gone(r);
                }
                let at = r.start;
                if back {
                    if !word && let Some(c) = edit::unpair(&self.text, at) {
                        return c;
                    }
                    let a = if word {
                        self.word_left(at)
                    } else {
                        self.prev_boundary(at)
                    };
                    gone(a..at)
                } else {
                    let b = if word {
                        self.word_right(at)
                    } else {
                        self.next_boundary(at)
                    };
                    gone(at..b)
                }
            })
            .collect();
        self.transact(changes, true, Kind::Delete);
    }

    /// Backspace: the selection, else the grapheme before (both halves of
    /// a pair typing made, the caret between them).
    pub fn backspace(&mut self) {
        self.delete_with(true, false);
    }

    /// Delete: the selection, else the grapheme after.
    pub fn delete(&mut self) {
        self.delete_with(false, false);
    }

    /// ctrl+Backspace, ctrl+Delete.
    pub fn delete_word(&mut self, back: bool) {
        self.delete_with(back, true);
    }

    /// The selected text, a selection a line; None when nothing is
    /// selected.
    pub fn copy_text(&self) -> Option<String> {
        let parts: Vec<String> = self
            .sels
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| self.slice(s.range()))
            .collect();
        (!parts.is_empty()).then(|| parts.join("\n"))
    }

    /// Copies and deletes what's selected.
    pub fn cut(&mut self) -> Option<String> {
        let text = self.copy_text()?;
        let changes = self
            .sels
            .iter()
            .map(|s| {
                let r = s.range();
                Change {
                    select: r.start..r.start,
                    range: r,
                    text: String::new(),
                }
            })
            .collect();
        self.transact(changes, true, Kind::Other);
        Some(text)
    }

    // --- where things are ---------------------------------------------------

    /// The column `idx` is at, in chars from its line's start.
    pub fn col(&self, idx: usize) -> usize {
        idx - self.lines.line_range(self.lines.line_of(idx)).start
    }

    /// The start of the grapheme after the one at `idx`.
    pub fn next_boundary(&self, idx: usize) -> usize {
        let n = self.len();
        if idx >= n {
            return n;
        }
        let r = self.lines.line_range(self.lines.line_of(idx));
        if idx >= r.end {
            return idx + 1;
        }
        let rest = self.slice(idx..r.end);
        idx + rest.graphemes(true).next().map_or(1, |g| g.chars().count())
    }

    /// The start of the grapheme before `idx`.
    pub fn prev_boundary(&self, idx: usize) -> usize {
        let idx = idx.min(self.len());
        if idx == 0 {
            return 0;
        }
        let r = self.lines.line_range(self.lines.line_of(idx));
        if idx <= r.start {
            return idx - 1;
        }
        let before = self.slice(r.start..idx);
        idx - before
            .graphemes(true)
            .next_back()
            .map_or(1, |g| g.chars().count())
    }

    /// Past the next word (or run of punctuation), across spaces before
    /// it; at a line's end, to the next line.
    pub fn word_right(&self, idx: usize) -> usize {
        let n = self.len();
        if idx >= n {
            return n;
        }
        let r = self.lines.line_range(self.lines.line_of(idx));
        if idx >= r.end {
            return idx + 1;
        }
        let ch = |i: usize| self.lines.char(i).unwrap_or(' ');
        let mut i = idx;
        while i < r.end && is_space(ch(i)) {
            i += 1;
        }
        if i < r.end {
            let k = class(ch(i));
            while i < r.end && class(ch(i)) == k {
                i += 1;
            }
        }
        i
    }

    /// To the start of the word before.
    pub fn word_left(&self, idx: usize) -> usize {
        let idx = idx.min(self.len());
        if idx == 0 {
            return 0;
        }
        let r = self.lines.line_range(self.lines.line_of(idx));
        if idx <= r.start {
            return idx - 1;
        }
        let ch = |i: usize| self.lines.char(i).unwrap_or(' ');
        let mut i = idx;
        while i > r.start && is_space(ch(i - 1)) {
            i -= 1;
        }
        if i > r.start {
            let k = class(ch(i - 1));
            while i > r.start && class(ch(i - 1)) == k {
                i -= 1;
            }
        }
        i
    }

    /// What a double click at `idx` selects: the word, else what's there.
    pub fn word_range(&self, idx: usize) -> Range<usize> {
        let w = self.lines.word_at(idx);
        if !w.is_empty() {
            return w;
        }
        idx..self.next_boundary(idx)
    }

    /// What a triple click selects: the line and its break.
    pub fn line_full(&self, idx: usize) -> Range<usize> {
        let r = self.lines.line_range(self.lines.line_of(idx));
        r.start..(r.end + 1).min(self.len())
    }

    /// Where `how` takes a caret at `head` (not up or down).
    fn step(&self, head: usize, how: Move) -> usize {
        match how {
            Move::Left => self.prev_boundary(head),
            Move::Right => self.next_boundary(head),
            Move::WordLeft => self.word_left(head),
            Move::WordRight => self.word_right(head),
            Move::Home => {
                let l = self.lines.line_of(head);
                let r = self.lines.line_range(l);
                let first = r.start
                    + self
                        .lines
                        .line_text(l)
                        .chars()
                        .take_while(|c| is_space(*c))
                        .count();
                if head == first { r.start } else { first }
            }
            Move::End => self.lines.line_range(self.lines.line_of(head)).end,
            Move::Top => 0,
            Move::Bottom => self.len(),
            Move::Up(_) | Move::Down(_) => head,
        }
    }

    /// `n` lines up or down from `head`, at column `goal` (or the line's
    /// end, if it's shorter). Past the first line: the start; the last:
    /// the end.
    fn vertical(&self, head: usize, goal: usize, n: usize, down: bool) -> usize {
        let l = self.lines.line_of(head);
        let last = self.lines.count().saturating_sub(1);
        let target = if down {
            if l >= last {
                return self.len();
            }
            (l + n).min(last)
        } else {
            if l == 0 {
                return 0;
            }
            l.saturating_sub(n)
        };
        let r = self.lines.line_range(target);
        r.start + goal.min(r.len())
    }

    /// Moves every caret; with `extend`, each selection's head instead. A
    /// selection left or right without `extend` collapses to that side.
    pub fn move_to(&mut self, how: Move, extend: bool) {
        let sels = self
            .sels
            .iter()
            .map(|s| {
                let r = s.range();
                if !extend && !s.is_empty() {
                    match how {
                        Move::Left => return Sel::caret(r.start),
                        Move::Right => return Sel::caret(r.end),
                        _ => {}
                    }
                }
                let (head, goal) = match how {
                    Move::Up(n) | Move::Down(n) => {
                        let goal = s.goal.unwrap_or_else(|| self.col(s.head));
                        let down = matches!(how, Move::Down(_));
                        (self.vertical(s.head, goal, n, down), Some(goal))
                    }
                    _ => (self.step(s.head, how), None),
                };
                let anchor = if extend { s.anchor } else { head };
                Sel { anchor, head, goal }
            })
            .collect();
        let p = self.primary;
        self.set(sels, p);
    }

    /// The primary selection's head to `at` (a drag, a shift+click).
    pub fn extend_to(&mut self, at: usize) {
        let mut sels = self.sels.clone();
        sels[self.primary].head = at;
        sels[self.primary].goal = None;
        let p = self.primary;
        self.set(sels, p);
    }

    pub fn select_all(&mut self) {
        self.select(0..self.len());
    }

    // --- more than one caret ------------------------------------------------

    /// alt+click: a caret at `at` too, the primary one; on a caret or
    /// selection there already (not the only one), takes it away.
    pub fn add_caret(&mut self, at: usize) {
        let mut sels = self.sels.clone();
        if sels.len() > 1
            && let Some(k) = sels.iter().position(|s| {
                let r = s.range();
                if r.is_empty() {
                    r.start == at
                } else {
                    r.contains(&at)
                }
            })
        {
            sels.remove(k);
            let p = sels.len() - 1;
            return self.set(sels, p);
        }
        sels.push(Sel::caret(at));
        let p = sels.len() - 1;
        self.set(sels, p);
    }

    /// ctrl+alt+↑↓: a caret on the line above the top one (or below the
    /// bottom one), at the column the primary aims for.
    pub fn add_caret_vertical(&mut self, down: bool) {
        let from = if down {
            self.sels.iter().max_by_key(|s| s.head)
        } else {
            self.sels.iter().min_by_key(|s| s.head)
        };
        let Some(from) = from.copied() else { return };
        let p = self.primary();
        let goal = p.goal.unwrap_or_else(|| self.col(p.head));
        let l = self.lines.line_of(from.head);
        let target = if down {
            if l + 1 >= self.lines.count() {
                return;
            }
            l + 1
        } else {
            if l == 0 {
                return;
            }
            l - 1
        };
        let r = self.lines.line_range(target);
        let at = r.start + goal.min(r.len());
        let mut sels = self.sels.clone();
        sels.push(Sel {
            anchor: at,
            head: at,
            goal: Some(goal),
        });
        let k = sels.len() - 1;
        self.set(sels, k);
    }

    /// alt+shift+drag: a selection on each line from `from` to `to` (line,
    /// column), between the two columns. Lines too short to reach the
    /// block are left out (but for the one the drag is on).
    pub fn column(&mut self, from: (usize, usize), to: (usize, usize)) {
        let (l0, l1) = (from.0.min(to.0), from.0.max(to.0));
        let (c0, c1) = (from.1, to.1);
        let lo = c0.min(c1);
        let mut sels = Vec::new();
        let mut primary = 0;
        for l in l0..=l1.min(self.lines.count().saturating_sub(1)) {
            let r = self.lines.line_range(l);
            if c0 != c1 && r.len() < lo && l != to.0 {
                continue;
            }
            if l == to.0 {
                primary = sels.len();
            }
            sels.push(Sel {
                anchor: r.start + c0.min(r.len()),
                head: r.start + c1.min(r.len()),
                goal: Some(c1),
            });
        }
        if !sels.is_empty() {
            self.set(sels, primary);
        }
    }

    /// ctrl+d: on a caret, selects the word there (at every caret); with a
    /// selection, adds the next place its text is, after it and round the
    /// end, as the primary. False when there was nothing to add.
    pub fn next_match(&mut self) -> bool {
        if self.primary().is_empty() {
            let sels = self
                .sels
                .iter()
                .map(|s| {
                    let w = self.lines.word_at(s.head);
                    if s.is_empty() && !w.is_empty() {
                        Sel::new(w.start, w.end)
                    } else {
                        *s
                    }
                })
                .collect();
            let p = self.primary;
            self.set(sels, p);
            self.whole_word = !self.primary().is_empty();
            return self.whole_word;
        }
        let r = self.primary().range();
        let opts = FindOpts {
            case: true,
            word: self.whole_word,
        };
        let hits = edit::find_all(&self.text, &self.slice(r.clone()), opts);
        let taken = |h: &&Range<usize>| self.sels.iter().any(|s| s.range() == **h);
        let next = hits
            .iter()
            .filter(|h| !taken(h))
            .find(|h| h.start >= r.end)
            .or_else(|| hits.iter().find(|h| !taken(h)))
            .cloned();
        let Some(h) = next else { return false };
        let ww = self.whole_word;
        let mut sels = self.sels.clone();
        sels.push(Sel::new(h.start, h.end));
        let k = sels.len() - 1;
        self.set(sels, k);
        self.whole_word = ww;
        true
    }

    /// ctrl+shift+l: every place the primary selection's text is (the word
    /// at the caret, when nothing is selected).
    pub fn all_matches(&mut self) {
        let mut word = self.whole_word;
        if self.primary().is_empty() {
            let w = self.lines.word_at(self.primary().head);
            if w.is_empty() {
                return;
            }
            self.select(w);
            word = true;
        }
        let r = self.primary().range();
        let opts = FindOpts { case: true, word };
        let hits = edit::find_all(&self.text, &self.slice(r.clone()), opts);
        if hits.is_empty() {
            return;
        }
        let p = hits.iter().position(|h| *h == r).unwrap_or(0);
        self.set(
            hits.into_iter().map(|h| Sel::new(h.start, h.end)).collect(),
            p,
        );
        self.whole_word = word;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A buffer with carets where `|` is in `marked` (taken out).
    fn carets(marked: &str) -> Buffer {
        let mut at = Vec::new();
        let mut text = String::new();
        for c in marked.chars() {
            if c == '|' {
                at.push(text.chars().count());
            } else {
                text.push(c);
            }
        }
        let mut b = Buffer::new(&text);
        let sels = at.into_iter().map(Sel::caret).collect();
        b.set(sels, 0);
        b
    }

    fn heads(b: &Buffer) -> Vec<usize> {
        b.sels().iter().map(|s| s.head).collect()
    }

    #[test]
    fn typing_at_every_caret_and_undo() {
        let mut b = carets("a|\nb|\nc|");
        b.insert("x");
        b.insert("y");
        assert_eq!(b.text(), "axy\nbxy\ncxy");
        assert_eq!(heads(&b), vec![3, 7, 11]);
        b.backspace();
        assert_eq!(b.text(), "ax\nbx\ncx");
        // The typing undoes as one, the backspace as another.
        b.undo();
        assert_eq!(b.text(), "axy\nbxy\ncxy");
        b.undo();
        assert_eq!(b.text(), "a\nb\nc");
        assert_eq!(heads(&b), vec![1, 3, 5], "every caret back");
        b.redo();
        assert_eq!(b.text(), "axy\nbxy\ncxy");
        assert!(!b.redo() || b.text() == "ax\nbx\ncx");
    }

    #[test]
    fn edits_of_other_kinds_undo_apart() {
        let mut b = carets("|");
        b.insert("a");
        b.paste("bc");
        b.insert("d");
        assert_eq!(b.text(), "abcd");
        b.undo();
        assert_eq!(b.text(), "abc");
        b.undo();
        assert_eq!(b.text(), "a");
    }

    #[test]
    fn graphemes_move_and_go_whole() {
        // An e with a combining accent, then a family emoji (joined).
        let t = "e\u{301}👨\u{200d}👩\u{200d}👧x";
        let mut b = Buffer::new(t);
        b.move_to(Move::Right, false);
        assert_eq!(b.primary().head, 2);
        b.move_to(Move::Right, false);
        assert_eq!(b.primary().head, 7);
        b.backspace();
        assert_eq!(b.text(), "e\u{301}x");
        b.move_to(Move::Left, false);
        assert_eq!(b.primary().head, 0);
    }

    #[test]
    fn words_home_and_columns() {
        let mut b = Buffer::new("  foo(bar, baz);\nx");
        b.move_to(Move::End, false);
        b.move_to(Move::WordLeft, false);
        assert_eq!(b.slice(b.primary().head..b.primary().head + 2), ");");
        b.move_to(Move::WordLeft, false);
        assert_eq!(b.slice(b.primary().head..b.primary().head + 3), "baz");
        b.move_to(Move::WordRight, false);
        assert_eq!(b.primary().head, 14);
        b.move_to(Move::Home, false);
        assert_eq!(b.primary().head, 2, "the first non-space");
        b.move_to(Move::Home, false);
        assert_eq!(b.primary().head, 0, "then the line's start");
        b.move_to(Move::End, false);
        b.delete_word(true);
        assert_eq!(b.text(), "  foo(bar, baz\nx");

        // Up and down keep the column they aimed for.
        let mut b = Buffer::new("abcdef\nab\nabcdef");
        b.select(5..5);
        b.move_to(Move::Down(1), false);
        assert_eq!(b.primary().head, 9);
        b.move_to(Move::Down(1), false);
        assert_eq!(b.primary().head, 15);
        b.move_to(Move::Down(1), false);
        assert_eq!(b.primary().head, b.len(), "past the last line: its end");
        b.move_to(Move::Up(1), true);
        assert_eq!(b.primary().range(), 9..16, "aiming at column 5 still");
    }

    #[test]
    fn next_match_and_all_matches() {
        let mut b = Buffer::new("ab abc ab xab ab");
        b.select(1..1);
        assert!(b.next_match());
        assert_eq!(b.primary().range(), 0..2, "the word at the caret");
        assert!(b.next_match());
        assert_eq!(b.primary().range(), 7..9, "whole words: not abc");
        assert!(b.next_match());
        assert_eq!(b.primary().range(), 14..16);
        assert!(!b.next_match(), "all taken");
        b.insert("Q");
        assert_eq!(b.text(), "Q abc Q xab Q");

        // A selection made by hand matches anywhere.
        let mut b = Buffer::new("ab abc ab");
        b.select(0..2);
        b.all_matches();
        assert_eq!(b.sels().len(), 3);
        b.insert("-");
        assert_eq!(b.text(), "- -c -");
        assert_eq!(b.primary().head, 1);
    }

    #[test]
    fn column_selection_and_paste() {
        let mut b = Buffer::new("abcd\nab\nabcdef\n");
        b.column((0, 1), (2, 3));
        assert_eq!(
            b.sels().iter().map(Sel::range).collect::<Vec<_>>(),
            vec![1..3, 6..7, 9..11],
            "the short line gets what it has"
        );
        b.insert("_");
        assert_eq!(b.text(), "a_d\na_\na_def\n");
        // A line each when the counts match.
        b.paste("1\n2\n3\n");
        assert_eq!(b.text(), "a_1d\na_2\na_3def\n");
        b.paste("xy");
        assert_eq!(b.text(), "a_1xyd\na_2xy\na_3xydef\n");

        let mut b = Buffer::new("abcdef\nab\nabcdef");
        b.column((0, 4), (2, 5));
        assert_eq!(b.sels().len(), 2, "the short line left out");
    }

    #[test]
    fn carets_added_merge_and_go() {
        let mut b = Buffer::new("one\ntwo\nthree");
        b.select(1..1);
        b.add_caret_vertical(true);
        b.add_caret_vertical(true);
        assert_eq!(heads(&b), vec![1, 5, 9]);
        b.add_caret(5);
        assert_eq!(heads(&b), vec![1, 9], "alt+click on a caret takes it away");
        b.add_caret(12);
        assert_eq!(b.primary().head, 12);
        // Carets meeting become one.
        b.move_to(Move::Top, false);
        assert_eq!(b.sels().len(), 1);
        b.add_caret(4);
        assert!(b.single());
        assert_eq!(heads(&b), vec![4], "the primary stays");
        b.select(0..3);
        b.add_caret(9);
        assert_eq!(b.copy_text().as_deref(), Some("one"));
        assert_eq!(b.cut().as_deref(), Some("one"));
        assert_eq!(b.text(), "\ntwo\nthree");
    }

    #[test]
    fn comments_and_indents() {
        let mut b = Buffer::new("a = 1\n  b = 2\n\nc");
        b.select(0..9);
        b.comment("--");
        assert_eq!(b.text(), "-- a = 1\n--   b = 2\n\nc");
        assert_eq!(b.primary().range().start, 0, "still from the line's start");
        b.comment("--");
        assert_eq!(b.text(), "a = 1\n  b = 2\n\nc");

        // Carets on lines apart comment each.
        let mut b = carets("|x\ny\n  |z");
        b.comment("//");
        assert_eq!(b.text(), "// x\ny\n  // z");
        assert_eq!(heads(&b), vec![3, 12], "carets move with their text");

        let mut b = Buffer::new("ab\ncd");
        b.select(0..4);
        b.tab();
        assert_eq!(b.text(), "    ab\n    cd");
        b.shift(true);
        assert_eq!(b.text(), "ab\ncd");
        let mut b = Buffer::new("ab");
        b.select(2..2);
        b.tab();
        assert_eq!(b.text(), "ab  ");
    }

    #[test]
    fn pairs_and_newlines_at_every_caret() {
        let mut b = carets("f|\ng|");
        b.type_char('(');
        assert_eq!(b.text(), "f()\ng()");
        b.backspace();
        assert_eq!(b.text(), "f\ng", "both halves of each pair");
        let mut b = carets("struct S {|}");
        b.newline(Lang::C);
        assert_eq!(b.text(), "struct S {\n    \n}");
        assert_eq!(b.primary().head, 15);
    }

    #[test]
    fn moving_with_the_text() {
        let mut b = Buffer::new("aaa bbb ccc");
        b.select(8..11);
        b.apply(vec![Change {
            range: 0..3,
            text: "x".into(),
            select: 0..0,
        }]);
        assert_eq!(b.text(), "x bbb ccc");
        assert_eq!(b.primary().range(), 6..9);
        b.undo();
        assert_eq!(b.primary().range(), 8..11);
    }
}
