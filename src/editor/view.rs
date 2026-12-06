//! The editor: one file in dlli's own text widget (the text and its
//! selections are a [`Buffer`]; this lays it out, paints it and feeds it
//! keys and the mouse), with highlighting, a gutter, the language
//! service's diagnostics, completion as you type with a docs panel, hover
//! cards, signature help, go to definition, rename, find/replace and go
//! to line.
//!
//! Keys: ctrl+s save, ctrl+space complete, ctrl+/ comment, F12 or
//! ctrl+click definition, F2 rename, ctrl+f find, ctrl+h replace, ctrl+g
//! go to line, Tab / shift+Tab indent, ctrl+z / ctrl+y undo and redo, Esc
//! closes whatever's open. More than one caret: ctrl+d adds the next
//! match, ctrl+shift+l selects every match, alt+click adds a caret,
//! alt+shift+drag selects a column, ctrl+alt+↑↓ adds a caret above or
//! below, Esc goes back to one.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

use egui::text::{CCursor, CCursorRange};
use egui::text_selection::visuals::paint_cursor_end;
use egui::{
    Align, Color32, Context, Event, EventFilter, Id, ImeEvent, Key, Order, Pos2, Rect, Sense,
    Shape, Stroke, Ui, UiBuilder, Vec2,
};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use super::card;
use super::edit::{self, Change};
use super::highlight::{self, Kind, Lang};
use super::layout::{self, Laid, SpanList, Spans};
use super::service::{Answer, Diag, Item, ItemKind, Replace, Service, Severity, Signature, Target};
use super::text::{Lines, Pos, is_ident};
use super::widget::{Buffer, Move};
use crate::tui::grid::{CH, CW, Ink, Term, truncate, width};
use crate::tui::input::input;
use crate::tui::motion::{self, Ease};
use crate::tui::presence::{self, Exit, Look};
use crate::tui::theme::pal;
use crate::tui::tokens;
use crate::tui::tokens::Palette;

/// Rows of completion shown at once.
const ROWS: usize = 10;
/// Room left of the text, inside the gutter's edge.
const PAD: f32 = 4.0;
/// How long after the last edit the file is saved.
const AUTOSAVE: Duration = Duration::from_secs(1);
/// Text up to this many bytes is highlighted as it changes; more, on a thread.
const HIGHLIGHT_INLINE: usize = 64 * 1024;

struct Popup {
    req: u64,
    /// Where the word being completed starts.
    start: usize,
    items: Vec<Item>,
    /// Items that match what's typed, best first, with the matched chars.
    shown: Vec<(usize, Vec<u32>)>,
    sel: usize,
    top: usize,
    query: Option<String>,
    incomplete: bool,
    asked: Vec<usize>,
}

struct HoverCard {
    req: u64,
    word: Range<usize>,
    /// Where in the text it was asked about.
    at: usize,
    markdown: Option<String>,
    /// F1 asked for it: it stays while the cursor is on its word.
    pinned: bool,
    /// Clicked on, or some of it selected: it has the focus, as a clicked
    /// VS Code hover does, and stays until Esc or a click elsewhere.
    stuck: bool,
    /// Where it was drawn last frame.
    rect: Option<Rect>,
    /// Where the pointer was when it was asked for: the tip of its safe
    /// triangle.
    origin: Option<Pos2>,
    /// When the pointer left the word and the card.
    left: Option<f64>,
    /// What's selected on it.
    selection: Option<String>,
}

impl HoverCard {
    fn new(req: u64, word: Range<usize>, pinned: bool, origin: Option<Pos2>) -> Self {
        Self {
            req,
            at: word.start,
            word,
            markdown: None,
            pinned,
            stuck: false,
            rect: None,
            origin,
            left: None,
            selection: None,
        }
    }
}

/// How long a hover card waits, once the pointer has left its word and
/// it, before it goes (VS Code's `editor.hover.hidingDelay`).
const HOVER_HIDE: f64 = 0.3;

/// How long a caret takes to glide to where it goes: shorter than
/// `DURATION_FAST`, the one place a time under the tokens is allowed, so
/// a caret doesn't trail the text as you type.
const CARET_GLIDE: f32 = 0.08;
/// How long the pointer rests on a word before its card is asked for
/// (VS Code's `editor.hover.delay`).
const HOVER_SHOW: f32 = 0.3;

/// Whether `q` is in the triangle `a b c` (either winding).
fn in_triangle(q: Pos2, a: Pos2, b: Pos2, c: Pos2) -> bool {
    let side = |p1: Pos2, p2: Pos2| (p2.x - p1.x) * (q.y - p1.y) - (p2.y - p1.y) * (q.x - p1.x);
    let (d1, d2, d3) = (side(a, b), side(b, c), side(c, a));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// VS Code's `SafeTriangle` (its debug hover's): whether `q` is between
/// `origin`, where the pointer was when the card was asked for, and the
/// card, so the pointer is on its way there.
fn in_safe_triangle(q: Pos2, origin: Pos2, card: Rect) -> bool {
    let c = [
        card.left_top(),
        card.right_top(),
        card.right_bottom(),
        card.left_bottom(),
    ];
    (0..4).any(|i| in_triangle(q, origin, c[i], c[(i + 1) % 4]))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BarMode {
    Find,
    Replace,
    Line,
}

struct Bar {
    mode: BarMode,
    query: String,
    with: String,
    opts: edit::FindOpts,
    /// The match Find is on. The editor can't hold it as its selection while
    /// the bar has the keys: egui shrinks an unfocused selection to a caret.
    current: Option<Range<usize>>,
    /// Go to line couldn't: why.
    error: Option<String>,
    /// Focus goes to a field the frame after it opens.
    focus: Option<bool>,
}

/// What a frame of the editor did that its owner may act on.
#[derive(Default)]
pub struct EditorOut {
    pub saved: bool,
    /// Go to definition landed in another file.
    pub open: Option<Target>,
    /// A glyph's act was picked: (its line, which of its items).
    pub glyph: Option<(usize, usize)>,
}

/// A `▷` in the gutter by a line, as VS Code's run buttons are: it shows
/// on the cursor's line and the one under the pointer, says `tip` under
/// the pointer, and a click on it picks the first of `items`. The
/// right-click menu on its line has them all. The owner sets them
/// (`Editor::set_glyphs`) and hears of picks in `EditorOut::glyph`.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub line: usize,
    pub tip: String,
    pub items: Vec<String>,
}

/// What the right-click menu offers.
#[derive(Clone, Copy)]
enum MenuAct {
    Cut,
    Copy,
    Paste,
    Comment,
    Indent,
    Outdent,
    Definition,
    Find,
    /// Item `.1` of the glyph on line `.0`.
    Glyph(usize, usize),
}

/// What the keys pressed this frame ask for.
enum Act {
    /// A pair's opener or closer, typed (see [`edit::typed`]).
    Type(char),
    /// Other typing, and what an input method settles on.
    Insert(String),
    /// What an input method is putting together, shown at the caret.
    Preedit(String),
    /// A caret move; true: extending the selection.
    Move(Move, bool),
    Backspace,
    Delete,
    /// ctrl+Backspace (true) or ctrl+Delete.
    DeleteWord(bool),
    Undo,
    Redo,
    SelectAll,
    /// ctrl+d.
    NextMatch,
    /// ctrl+shift+l.
    AllMatches,
    /// ctrl+alt+↓ (true) or ↑.
    CaretVertical(bool),
    /// Pasted text from the system (ctrl+v).
    PasteText(String),
    /// F2.
    Rename,
    Newline,
    Tab,
    Untab,
    Up,
    Down,
    PageUp,
    PageDown,
    Accept,
    Complete,
    Signature,
    /// To the next problem (true) or the one before.
    Problem(bool),
    Save,
    Comment,
    Definition,
    /// F1: the hover card for what the cursor is on.
    Hover,
    Cut,
    Copy,
    Paste,
    /// Indent the lines (false) or outdent them (true).
    Shift(bool),
    Bar(BarMode),
}

pub struct Editor {
    id: Id,
    path: PathBuf,
    lang: Lang,
    buf: Buffer,
    saved: String,
    stamp: Option<SystemTime>,
    checked: f64,
    /// The file changed on disk while there were edits here.
    pub disk_changed: bool,
    /// The file had `\r\n` line breaks.
    crlf: bool,
    /// When the text last changed and wasn't saved yet: autosave waits a
    /// moment after the last edit.
    edited: Option<Instant>,
    service: Box<dyn Service>,
    diags: Vec<Diag>,
    version: u64,
    /// The buffer's version `version` last caught up with.
    seen: u64,
    spans: (u64, Spans),
    /// Highlighting on a thread: (for version, answer).
    hl: Option<(u64, Arc<str>, Receiver<SpanList>)>,
    /// The text `spans` colours (moved along with the edits since).
    spans_text: Arc<str>,
    /// The widest line, in cells, at a version.
    widest: (u64, usize),
    /// By line, one per line at most.
    glyphs: Vec<Glyph>,
    /// The gutter has a column for them (kept while they're worked out,
    /// so the text doesn't move when they come).
    glyph_column: bool,
    /// One of their items the right-click menu picked.
    glyph_picked: Option<(usize, usize)>,
    /// When the text last changed without the service hearing of it.
    unsent: Option<f64>,
    popup: Option<Popup>,
    hover: Option<HoverCard>,
    /// When a hover card was last shut by Esc or a click.
    hover_shut: f64,
    sig: Option<(u64, Option<Signature>)>,
    /// Where the cursor was when signature help was last asked for.
    sig_at: usize,
    def: Option<u64>,
    bar: Option<Bar>,
    /// What the right-click menu picked, done next frame with the keys.
    queued: Option<Act>,
    /// The right-click menu is open: it has the keys, and they come back here
    /// when it closes.
    menu_open: bool,
    /// A line to point out (a script's error), and why.
    mark: Option<(u32, String)>,
    /// Select this and bring it into view next frame.
    jump: Option<Range<usize>>,
    /// The jump leaves the keys where they are (Find shows a match as it's typed).
    jump_quiet: bool,
    /// An edit made here moved the cursor: keep it in view, scrolling no more
    /// than that takes.
    follow: Option<usize>,
    matcher: Matcher,
    /// The text had the keys last frame.
    had_focus: bool,
    pub problem: Option<String>,
    /// A definition in another file came back: `show` hands it on.
    open_target: Option<Target>,
    /// What a drag that began on the text does.
    drag: Option<Drag>,
    /// An input method's text in the making, drawn at the caret.
    preedit: Option<String>,
    /// When the caret last moved or the text changed: it shows steadily
    /// for a moment before blinking.
    moved_at: f64,
    rename: Option<Rename>,
    /// Take the keys back next frame (a rename was made).
    refocus: bool,
}

#[derive(Clone, Copy)]
enum Drag {
    /// The primary selection's head follows the pointer.
    Extend,
    /// alt+shift: a column, from this line and column.
    Column(usize, usize),
}

/// F2: the new name being typed, for the word at `at`.
struct Rename {
    at: usize,
    word: Range<usize>,
    name: String,
    /// Asked the service; waiting for its answer.
    req: Option<u64>,
    /// Why the last try didn't work.
    error: Option<String>,
    /// Focus and select the field this frame.
    focus: bool,
}

/// The file's text with `\n` line breaks, when it was last changed, and
/// whether it had `\r\n` ones (saving writes those back).
fn read(path: &Path) -> (String, Option<SystemTime>, bool) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let crlf = text.contains("\r\n");
    // One kind of line break in the editor.
    let text = text.replace("\r\n", "\n");
    (
        text,
        std::fs::metadata(path).and_then(|m| m.modified()).ok(),
        crlf,
    )
}

impl Editor {
    /// Opens `path` (which may not exist yet) with `service` answering for it.
    pub fn open(path: &Path, mut service: Box<dyn Service>) -> Self {
        let (text, stamp, crlf) = read(path);
        service.open(path, &text);
        Self {
            id: Id::unique(("editor", path)),
            path: path.to_path_buf(),
            lang: Lang::from_path(path),
            saved: text.clone(),
            buf: Buffer::new(&text),
            stamp,
            checked: 0.0,
            disk_changed: false,
            crlf,
            edited: None,
            service,
            diags: Vec::new(),
            version: 1,
            seen: 0,
            spans: (0, Spans::default()),
            hl: None,
            spans_text: Arc::from(""),
            glyphs: Vec::new(),
            glyph_column: false,
            glyph_picked: None,
            widest: (0, 0),
            unsent: None,
            popup: None,
            hover: None,
            hover_shut: 0.0,
            sig: None,
            sig_at: 0,
            def: None,
            bar: None,
            mark: None,
            jump: None,
            jump_quiet: false,
            queued: None,
            menu_open: false,
            follow: None,
            matcher: Matcher::new(Config::DEFAULT),
            had_focus: false,
            problem: None,
            open_target: None,
            drag: None,
            preedit: None,
            moved_at: 0.0,
            rename: None,
            refocus: false,
        }
    }

    /// Shows another file, keeping the service (and its server).
    pub fn retarget(&mut self, path: &Path) {
        let (text, stamp, crlf) = read(path);
        self.crlf = crlf;
        self.edited = None;
        self.service.open(path, &text);
        self.id = Id::unique(("editor", path));
        self.path = path.to_path_buf();
        self.lang = Lang::from_path(path);
        self.saved = text.clone();
        self.buf = Buffer::new(&text);
        self.seen = 0;
        self.stamp = stamp;
        self.disk_changed = false;
        self.diags.clear();
        self.unsent = None;
        (
            self.popup, self.hover, self.sig, self.def, self.bar, self.mark,
        ) = (None, None, None, None, None, None);
        self.rename = None;
        self.version += 1;
    }

    /// Answers from `service` from now on.
    pub fn set_service(&mut self, mut service: Box<dyn Service>) {
        service.open(&self.path, self.buf.text());
        self.service = service;
        self.diags.clear();
        self.unsent = None;
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn text(&self) -> &str {
        self.buf.text()
    }

    pub fn dirty(&self) -> bool {
        self.buf.text() != self.saved
    }

    pub fn service(&mut self) -> &mut dyn Service {
        &mut *self.service
    }

    pub fn status(&self) -> Option<String> {
        self.service.status()
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = self.buf.text();
        if self.crlf {
            std::fs::write(&self.path, text.replace('\n', "\r\n"))?;
        } else {
            std::fs::write(&self.path, text)?;
        }
        self.saved = text.to_owned();
        self.edited = None;
        self.problem = None;
        self.stamp = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok();
        self.disk_changed = false;
        self.sync();
        self.service.saved(self.buf.text());
        Ok(())
    }

    /// Takes the file as it is on disk, dropping edits here.
    pub fn reload(&mut self) {
        let (text, stamp, crlf) = read(&self.path);
        self.crlf = crlf;
        self.edited = None;
        self.saved = text.clone();
        self.stamp = stamp;
        self.disk_changed = false;
        self.set_text(text);
    }

    /// For a file that isn't on disk yet: starts it with `text`, which
    /// counts as saved until it's edited.
    pub fn start_with(&mut self, text: String) {
        self.saved = text.clone();
        self.set_text(text);
    }

    /// Starts the text again (nothing to undo past this).
    pub fn set_text(&mut self, text: String) {
        self.buf.set_text(&text);
        self.catch_up();
    }

    /// Adds `s` at the end (which can be undone), selects it and shows it.
    pub fn append(&mut self, s: &str) {
        let t = self.buf.text();
        let mut gap = String::new();
        if !t.is_empty() && !t.ends_with('\n') {
            gap.push('\n');
        }
        if !t.is_empty() {
            gap.push('\n');
        }
        let end = self.buf.len();
        let start = end + gap.chars().count();
        let added = s.chars().count();
        self.buf.apply(vec![Change {
            range: end..end,
            text: format!("{gap}{s}"),
            select: 0..0,
        }]);
        self.catch_up();
        self.jump = Some(start..start + added);
    }

    /// What the language service says is wrong, for a problems list.
    pub fn diagnostics(&self) -> &[Diag] {
        &self.diags
    }

    /// Goes up by one with every change to the text.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The glyphs to show, replacing any before. Lines past the end are
    /// dropped, and only the first glyph on a line is kept.
    pub fn set_glyphs(&mut self, mut glyphs: Vec<Glyph>) {
        let count = self.lines().count();
        glyphs.retain(|g| g.line < count && !g.items.is_empty());
        glyphs.sort_by_key(|g| g.line);
        glyphs.dedup_by_key(|g| g.line);
        self.glyphs = glyphs;
    }

    /// Keeps a column of the gutter for glyphs, whether there are any yet
    /// or not.
    pub fn set_glyph_column(&mut self, on: bool) {
        self.glyph_column = on;
    }

    fn glyph_at(&self, line: usize) -> Option<&Glyph> {
        let i = self.glyphs.binary_search_by_key(&line, |g| g.line).ok()?;
        Some(&self.glyphs[i])
    }

    /// Puts `s` (whole lines) above line `line`, which can be undone, with
    /// the cursor `caret` chars into it.
    pub fn insert_above(&mut self, line: usize, s: &str, caret: usize) {
        let l = self.lines();
        let at = l.index(Pos {
            line: line.min(l.count()) as u32,
            col: 0,
        });
        let c = at + caret;
        self.buf.apply(vec![Change {
            range: at..at,
            text: s.to_owned(),
            select: c..c,
        }]);
        self.catch_up();
        self.jump = Some(c..c);
    }

    /// Puts the cursor on `line` (from 0) and shows it.
    pub fn goto(&mut self, line: u32, col: u32) {
        let l = self.lines();
        let at = l.index(Pos { line, col });
        self.jump = Some(at..at);
    }

    /// Goes to the next problem after `from` (or the one before), round
    /// the end of the file.
    fn next_problem(&mut self, from: Pos, forward: bool) {
        let mut at: Vec<Pos> = self.diags.iter().map(|d| d.start).collect();
        at.sort_by_key(|p| (p.line, p.col));
        at.dedup();
        let key = |p: &Pos| (p.line, p.col);
        let pick = if forward {
            at.iter().find(|p| key(p) > key(&from)).or(at.first())
        } else {
            at.iter().rev().find(|p| key(p) < key(&from)).or(at.last())
        };
        if let Some(p) = pick.copied() {
            self.goto(p.line, p.col);
        }
    }

    /// How many problems, in words, right-aligned to `right` on one row:
    /// "* 2 errors  ! 1 warning". Clicking it lists them; picking one goes
    /// there. Returns where it starts, or None when there are none.
    pub fn problems_badge(&mut self, ui: &Ui, right: Pos2) -> Option<f32> {
        if self.diags.is_empty() {
            return None;
        }
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let count = |s: Severity| self.diags.iter().filter(|d| d.severity == s).count();
        let plural = |n: usize, one: &str| {
            if n == 1 {
                format!("1 {one}")
            } else {
                format!("{n} {one}s")
            }
        };
        let mut parts: Vec<(String, Color32)> = Vec::new();
        for (s, word) in [
            (Severity::Error, "error"),
            (Severity::Warning, "warning"),
            (Severity::Info, "note"),
            (Severity::Hint, "hint"),
        ] {
            let n = count(s);
            if n > 0 {
                parts.push((
                    format!("{} {}", severity_glyph(s), plural(n, word)),
                    severity_color(s, &p),
                ));
            }
        }
        let text_w: usize =
            parts.iter().map(|(t, _)| width(t)).sum::<usize>() + 2 * parts.len().saturating_sub(1);
        let rect = Rect::from_min_size(
            Pos2::new(right.x - text_w as f32 * CW, right.y),
            Vec2::new(text_w as f32 * CW, CH),
        );
        let resp = ui.interact(rect, self.id.with("problems"), Sense::click());
        let term = Term::new(ui.painter().clone());
        let mut x = rect.min.x;
        for (i, (t, c)) in parts.iter().enumerate() {
            if i > 0 {
                x += 2.0 * CW;
            }
            let ink = if resp.hovered() {
                Ink::new(*c).underline()
            } else {
                Ink::new(*c)
            };
            x = term.text(Pos2::new(x, rect.min.y), t, ink);
        }
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let list_id = self.id.with("problem list");
        if !crate::tui::menubar::context_menu_open::<(u32, u32)>(&ctx, list_id) {
            crate::tui::widgets::tooltip(&ctx, &resp, "list them (F8 goes to the next)");
        }
        let open = resp.clicked().then(|| {
            let mut ds: Vec<&Diag> = self.diags.iter().collect();
            ds.sort_by_key(|d| (d.start.line, d.start.col));
            let items = ds
                .iter()
                .map(|d| {
                    let msg = d.message.lines().next().unwrap_or("");
                    let label = format!(
                        "{:>4}  {} {}",
                        d.start.line + 1,
                        severity_glyph(d.severity),
                        crate::tui::grid::truncate(msg, 70)
                    );
                    crate::tui::menubar::Item::new(label, (d.start.line, d.start.col))
                })
                .collect();
            (Pos2::new(rect.min.x, rect.max.y), items)
        });
        if let Some((line, col)) = crate::tui::menubar::context_menu(&ctx, list_id, open) {
            self.goto(line, col);
        }
        Some(rect.min.x)
    }

    /// Selects a char range and shows it.
    pub fn select(&mut self, r: Range<usize>) {
        self.jump = Some(r);
    }

    /// Points out a line (a run's error) until `clear_mark`.
    pub fn mark(&mut self, line: u32, why: String) {
        self.mark = Some((line, why));
    }

    pub fn clear_mark(&mut self) {
        self.mark = None;
    }

    /// The primary selection's text, if any.
    fn selection(&self) -> Option<String> {
        let r = self.cursor();
        (!r.is_empty()).then(|| self.buf.slice(r))
    }

    /// Where the caret is, as line and column from 1 (for another editor).
    pub fn cursor_line_col(&self) -> (u32, u32) {
        let p = self.buf.lines().pos(self.buf.primary().head);
        (p.line + 1, p.col + 1)
    }

    pub fn focus(&self, ctx: &Context) {
        ctx.memory_mut(|m| m.request_focus(self.id));
    }

    /// The keys come here.
    pub fn has_focus(&self, ctx: &Context) -> bool {
        ctx.memory(|m| m.has_focus(self.id))
    }

    fn changed(&mut self) {
        self.version += 1;
        self.unsent.get_or_insert(0.0);
        self.edited = Some(Instant::now());
    }

    /// Takes note of the buffer's edits since last time.
    fn catch_up(&mut self) {
        if self.buf.version() != self.seen {
            self.seen = self.buf.version();
            self.changed();
        }
    }

    /// Keeps the edits here over the file that changed on disk: the next
    /// save writes them.
    pub fn keep_mine(&mut self) {
        self.stamp = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok();
        self.disk_changed = false;
        self.edited = Some(Instant::now());
    }

    /// Edits wait to be saved.
    pub fn save_pending(&self) -> bool {
        self.edited.is_some() && self.dirty()
    }

    /// Saves a moment after the last edit, unless the file changed on disk
    /// meanwhile (then Reload or Keep mine decides). True when it saved.
    fn autosave(&mut self) -> bool {
        let due = self.edited.is_some_and(|t| t.elapsed() >= AUTOSAVE);
        if !due || self.disk_changed {
            return false;
        }
        if !self.dirty() {
            self.edited = None;
            return false;
        }
        match self.save() {
            Ok(()) => true,
            Err(e) => {
                // Tried again after the next edit.
                self.edited = None;
                self.problem = Some(format!("can't save {}: {e}", self.path.display()));
                false
            }
        }
    }

    /// Tells the service the text, if it doesn't have it yet.
    fn sync(&mut self) {
        if self.unsent.take().is_some() {
            self.service.change(self.buf.text());
        }
    }

    fn lines(&self) -> &Lines {
        self.buf.lines()
    }

    /// The primary selection.
    fn cursor(&self) -> Range<usize> {
        self.buf.primary().range()
    }

    /// One selection, `sel` (clamped to the text).
    fn set_cursor(&mut self, sel: Range<usize>) {
        let n = self.buf.len();
        self.buf.select(sel.start.min(n)..sel.end.min(n));
    }

    fn pos_of(&self, idx: usize) -> Pos {
        self.lines().pos(idx)
    }

    /// Takes what the service has said. `show` does this too; call it
    /// every frame while the editor isn't shown, so answers don't pile up
    /// and the service can look after itself (restart its server).
    /// True when it saved the file (a moment after the last edit).
    pub fn poll(&mut self) -> bool {
        if let Some(t) = self.take_answers() {
            self.open_target = Some(t);
        }
        self.autosave()
    }

    /// Answers from the service.
    fn take_answers(&mut self) -> Option<Target> {
        let mut open = None;
        for a in self.service.poll() {
            match a {
                Answer::Diagnostics(d) => self.diags = d,
                Answer::Completion {
                    req,
                    items,
                    incomplete,
                } => {
                    if let Some(p) = &mut self.popup
                        && p.req == req
                    {
                        p.items = items;
                        p.incomplete = incomplete;
                        p.query = None; // filter again
                        p.asked.clear();
                    }
                }
                Answer::Resolved {
                    req,
                    index,
                    doc,
                    detail,
                } => {
                    if let Some(p) = &mut self.popup
                        && p.req == req
                        && let Some(it) = p.items.get_mut(index)
                    {
                        if doc.is_some() {
                            it.doc = doc;
                        }
                        if detail.is_some() {
                            it.detail = detail;
                        }
                    }
                }
                Answer::Hover { req, markdown } => {
                    if let Some(h) = &mut self.hover
                        && h.req == req
                    {
                        h.markdown = markdown;
                    }
                }
                Answer::Signature { req, sig } => {
                    if self.sig.as_ref().is_some_and(|s| s.0 == req) {
                        self.sig = sig.map(|s| (req, Some(s)));
                    }
                }
                Answer::Rename {
                    req,
                    edits,
                    elsewhere,
                } => {
                    if let Some(r) = &mut self.rename
                        && r.req == Some(req)
                    {
                        r.req = None;
                        match edits {
                            Ok(_) if elsewhere > 0 => {
                                r.error = Some(format!(
                                    "it's in {elsewhere} other place{} outside this file: \
                                     rename it there by hand",
                                    if elsewhere == 1 { "" } else { "s" }
                                ));
                            }
                            Ok(e) => {
                                self.rename = None;
                                self.refocus = true;
                                self.apply_replaces(&e);
                            }
                            Err(e) => r.error = Some(e),
                        }
                    }
                }
                Answer::Definition { req, target } => {
                    if self.def == Some(req) {
                        self.def = None;
                        match target {
                            Some(t) if t.path == self.path => self.goto(t.pos.line, t.pos.col),
                            Some(t) => open = Some(t),
                            None => {}
                        }
                    }
                }
            }
        }
        open
    }

    /// A language service's edits to this file, as one undo step.
    fn apply_replaces(&mut self, edits: &[Replace]) {
        let l = self.lines();
        let changes = edits
            .iter()
            .map(|e| Change {
                range: l.index(e.start)..l.index(e.end),
                text: e.text.clone(),
                select: 0..0,
            })
            .collect();
        self.buf.apply(changes);
        self.catch_up();
        self.follow = Some(self.buf.primary().head);
    }

    /// F2: asks for the new name of what the caret is on.
    fn start_rename(&mut self) {
        let at = self.buf.primary().head;
        let word = self.lines().word_at(at);
        if word.is_empty() {
            return;
        }
        self.popup = None;
        self.sig = None;
        self.hover = None;
        self.rename = Some(Rename {
            at,
            name: self.buf.slice(word.clone()),
            word,
            req: None,
            error: None,
            focus: true,
        });
    }

    /// The field F2 opens, under the name: Enter renames, Esc doesn't.
    fn rename_box(&mut self, ctx: &Context, p: &Palette, laid: &Laid, origin: Pos2) {
        let Some(r) = &mut self.rename else { return };
        let id = self.id.with("rename");
        let word = laid.pos(r.word.start).translate(origin.to_vec2());
        let cols = (r.name.chars().count() + 12)
            .max(r.error.as_deref().map_or(0, width) + 2)
            .clamp(28, 72);
        let rows = if r.error.is_some() { 2.0 } else { 1.0 };
        let size = Vec2::new(cols as f32 * CW, rows * CH + 6.0);
        let screen = ctx.content_rect();
        let min = Pos2::new(
            (word.min.x - CW).min(screen.max.x - size.x - 1.0),
            word.max.y + 2.0,
        );
        // Some(false): Esc, back to the text. None inside: clicked away.
        let mut done: Option<Option<bool>> = None;
        presence::keep(
            ctx,
            egui::LayerId::new(Order::Foreground, id.with("area")),
            Look::slide(Vec2::new(0.0, -3.0), Exit::Fade).fast(),
        );
        egui::Area::new(id.with("area"))
            .order(Order::Foreground)
            .fixed_pos(min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                ui.painter().rect(
                    rect,
                    3.0,
                    p.bg_raised,
                    Stroke::new(1.0, p.accent),
                    egui::StrokeKind::Inside,
                );
                let field = Rect::from_min_size(
                    rect.min + Vec2::new(CW, 3.0),
                    Vec2::new(rect.width() - 2.0 * CW, CH),
                );
                if r.focus {
                    crate::tui::input::select_all(ctx, id, &r.name);
                }
                let waiting = r.req.is_some();
                let prompt = if waiting {
                    "renaming… "
                } else {
                    "rename to "
                };
                let o = input(ui, field, id, &mut r.name, "new name", prompt, r.focus);
                // An area's first frame only sizes it, disabled, and the
                // field lets go of focus there: ask until it has it.
                r.focus = !o.response.has_focus();
                if o.changed {
                    r.error = None;
                }
                if let Some(e) = &r.error {
                    Term::new(ui.painter().clone()).text(
                        field.min + Vec2::new(0.0, CH),
                        &truncate(e, cols - 2),
                        Ink::new(p.error),
                    );
                }
                if o.cancelled {
                    done = Some(Some(false));
                } else if o.submitted && !waiting {
                    done = Some(Some(true));
                } else if o.response.lost_focus() && !o.submitted {
                    done = Some(None);
                }
            });
        match done {
            Some(None) => self.rename = None,
            Some(Some(false)) => {
                self.rename = None;
                self.focus(ctx);
            }
            Some(Some(true)) => {
                let (at, name) = (r.at, r.name.trim().to_owned());
                if name.is_empty() {
                    r.focus = true;
                    return;
                }
                // Enter takes the keys from the field: it keeps them.
                r.focus = true;
                self.sync();
                let pos = self.pos_of(at);
                let req = self.service.rename(pos, &name);
                if let Some(r) = &mut self.rename {
                    r.req = Some(req);
                }
            }
            None => {}
        }
    }

    fn open_popup(&mut self, start: usize, at: usize) {
        self.sync();
        let pos = self.pos_of(at);
        let req = self.service.complete(pos);
        self.popup = Some(Popup {
            req,
            start,
            items: Vec::new(),
            shown: Vec::new(),
            sel: 0,
            top: 0,
            query: None,
            incomplete: false,
            asked: Vec::new(),
        });
    }

    fn ask_signature(&mut self, at: usize) {
        self.sync();
        let pos = self.pos_of(at);
        let req = self.service.signature(pos);
        self.sig_at = at;
        let shown = self.sig.take().and_then(|s| s.1);
        self.sig = Some((req, shown));
    }

    /// Filters the popup's items by what's typed since it opened; closes
    /// it when the cursor has left the word.
    fn refilter(&mut self, cursor: usize) {
        let Some(p) = &mut self.popup else { return };
        let chars: Vec<char> = self.buf.text().chars().collect();
        if cursor < p.start
            || chars[p.start..cursor.min(chars.len())]
                .iter()
                .any(|c| !is_ident(*c))
        {
            self.popup = None;
            return;
        }
        let query: String = chars[p.start..cursor].iter().collect();
        if p.query.as_deref() == Some(query.as_str()) {
            return;
        }
        let first = p.query.is_none();
        p.query = Some(query.clone());
        if p.incomplete && !first {
            // The server wants asking again as the word grows.
            let start = p.start;
            self.open_popup(start, cursor);
            return;
        }
        let mut shown: Vec<(usize, u32, Vec<u32>)> = Vec::new();
        let pattern = Pattern::parse(&query, CaseMatching::Smart, Normalization::Smart);
        let mut buf = Vec::new();
        for (i, it) in p.items.iter().enumerate() {
            let mut idx = Vec::new();
            if query.is_empty() {
                shown.push((i, 0, idx));
            } else if let Some(score) = pattern.indices(
                Utf32Str::new(&it.filter, &mut buf),
                &mut self.matcher,
                &mut idx,
            ) {
                shown.push((i, score, idx));
            }
        }
        let items = &p.items;
        shown.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| items[a.0].sort.cmp(&items[b.0].sort))
        });
        // Matches against the label, for drawing.
        p.shown = shown
            .into_iter()
            .map(|(i, _, idx)| {
                let it = &items[i];
                let idx = if it.filter == it.label {
                    idx
                } else {
                    let mut v = Vec::new();
                    pattern.indices(
                        Utf32Str::new(&it.label, &mut buf),
                        &mut self.matcher,
                        &mut v,
                    );
                    v
                };
                (i, idx)
            })
            .collect();
        p.sel = 0;
        p.top = 0;
        // Nothing left that isn't the word itself: no point showing it.
        if p.shown.len() == 1 && items[p.shown[0].0].insert == query {
            p.shown.clear();
        }
    }

    /// Writes the picked item over the word being completed, and over the
    /// same word at any other caret.
    fn accept(&mut self, cursor: usize) {
        let Some(p) = self.popup.take() else { return };
        let Some(&(i, _)) = p.shown.get(p.sel) else {
            return;
        };
        let it = &p.items[i];
        let start = match it.replace {
            Some((a, _)) => self.lines().index(a).min(cursor),
            None => p.start,
        };
        // A function gets its parentheses, the cursor between them, unless
        // they're there already.
        let call = it.kind == ItemKind::Function
            && !it.snippet
            && self.buf.lines().char(cursor) != Some('(');
        let (text, select) = if it.snippet {
            edit::expand_snippet(&it.insert)
        } else if call {
            let n = it.insert.chars().count();
            (format!("{}()", it.insert), n + 1..n + 1)
        } else {
            let n = it.insert.chars().count();
            (it.insert.clone(), n..n)
        };
        // Each caret: where the same word ends there, it's replaced too.
        let typed = self.buf.slice(start..cursor);
        let n = typed.chars().count();
        let changes = self
            .buf
            .sels()
            .iter()
            .map(|s| {
                let h = s.head;
                let here =
                    h == cursor || (s.is_empty() && h >= n && self.buf.slice(h - n..h) == typed);
                let a = if here { h - n } else { h };
                Change {
                    range: a..h,
                    text: if here { text.clone() } else { String::new() },
                    select: if here {
                        a + select.start..a + select.end
                    } else {
                        h..h
                    },
                }
            })
            .collect();
        self.buf.apply_each(changes);
        self.catch_up();
        let at = self.buf.primary().head;
        self.follow = Some(at);
        self.sig = None;
        if call {
            self.ask_signature(at);
        }
    }

    /// The keys this frame, taken out of egui's input where they mean
    /// something here. `rows`: how far Page Up and Page Down go.
    fn keys(&self, ui: &Ui, focused: bool, bar_focused: bool, rows: usize) -> Vec<Act> {
        let popup = self.popup.as_ref().is_some_and(|p| !p.shown.is_empty());
        let mine = focused && !bar_focused;
        let mut acts = Vec::new();
        ui.input_mut(|i| {
            i.events.retain(|e| {
                let act = match e {
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers: m,
                        ..
                    } => {
                        let ctrl = m.command && !m.alt;
                        let shift = m.shift;
                        match key {
                            Key::S if ctrl => Some(Act::Save),
                            Key::F if ctrl => Some(Act::Bar(BarMode::Find)),
                            Key::H if ctrl => Some(Act::Bar(BarMode::Replace)),
                            Key::G if ctrl => Some(Act::Bar(BarMode::Line)),
                            _ if !mine => None,
                            Key::Space if ctrl && shift => Some(Act::Signature),
                            Key::Space if ctrl => Some(Act::Complete),
                            Key::Slash if ctrl => Some(Act::Comment),
                            Key::F12 => Some(Act::Definition),
                            Key::F1 => Some(Act::Hover),
                            Key::F2 if m.is_none() => Some(Act::Rename),
                            Key::F8 => Some(Act::Problem(!shift)),
                            Key::ArrowUp if popup && m.is_none() => Some(Act::Up),
                            Key::ArrowDown if popup && m.is_none() => Some(Act::Down),
                            Key::PageUp if popup => Some(Act::PageUp),
                            Key::PageDown if popup => Some(Act::PageDown),
                            Key::Enter | Key::Tab if popup && m.is_none() => Some(Act::Accept),
                            Key::Enter if !m.command && !m.alt => Some(Act::Newline),
                            Key::Tab if shift => Some(Act::Untab),
                            Key::Tab if m.is_none() => Some(Act::Tab),
                            Key::Z if ctrl && shift => Some(Act::Redo),
                            Key::Z if ctrl => Some(Act::Undo),
                            Key::Y if ctrl => Some(Act::Redo),
                            Key::A if ctrl => Some(Act::SelectAll),
                            Key::D if ctrl && !shift => Some(Act::NextMatch),
                            Key::L if ctrl && shift => Some(Act::AllMatches),
                            Key::ArrowUp | Key::ArrowDown if m.command && m.alt => {
                                Some(Act::CaretVertical(*key == Key::ArrowDown))
                            }
                            Key::Backspace if ctrl => Some(Act::DeleteWord(true)),
                            Key::Delete if ctrl => Some(Act::DeleteWord(false)),
                            Key::Backspace if !m.alt => Some(Act::Backspace),
                            Key::Delete if !m.alt => Some(Act::Delete),
                            _ if m.alt => None,
                            _ => {
                                let to = match key {
                                    Key::ArrowLeft if m.command => Some(Move::WordLeft),
                                    Key::ArrowRight if m.command => Some(Move::WordRight),
                                    Key::ArrowLeft => Some(Move::Left),
                                    Key::ArrowRight => Some(Move::Right),
                                    Key::ArrowUp if !m.command => Some(Move::Up(1)),
                                    Key::ArrowDown if !m.command => Some(Move::Down(1)),
                                    Key::Home if m.command => Some(Move::Top),
                                    Key::End if m.command => Some(Move::Bottom),
                                    Key::Home => Some(Move::Home),
                                    Key::End => Some(Move::End),
                                    Key::PageUp => Some(Move::Up(rows)),
                                    Key::PageDown => Some(Move::Down(rows)),
                                    _ => None,
                                };
                                to.map(|to| Act::Move(to, shift))
                            }
                        }
                    }
                    // Pairs and closers have rules of their own.
                    Event::Text(t) if mine => {
                        let mut cs = t.chars();
                        match (cs.next(), cs.next()) {
                            (Some(c), None) if "([{\"')]}".contains(c) => Some(Act::Type(c)),
                            _ => {
                                let t: String = t.chars().filter(|c| !c.is_control()).collect();
                                (!t.is_empty()).then_some(Act::Insert(t))
                            }
                        }
                    }
                    Event::Copy if mine => Some(Act::Copy),
                    Event::Cut if mine => Some(Act::Cut),
                    Event::Paste(t) if mine => Some(Act::PasteText(t.clone())),
                    Event::Ime(ev) if mine => match ev {
                        ImeEvent::Preedit { text, .. } => Some(Act::Preedit(text.clone())),
                        ImeEvent::Commit(t) => Some(Act::Insert(t.clone())),
                        _ => None,
                    },
                    _ => None,
                };
                match act {
                    Some(a) => {
                        acts.push(a);
                        false
                    }
                    None => true,
                }
            })
        });
        acts
    }

    /// Brings the highlighting up to the text: at once for a small file,
    /// on a thread for a big one (seconds of work in a debug build), with
    /// the last colours up until it's done.
    fn highlight(&mut self, ctx: &Context) {
        if let Some((v, text, rx)) = &self.hl {
            match rx.try_recv() {
                Ok(spans) => {
                    self.spans = (*v, Arc::new(spans));
                    self.spans_text = text.clone();
                    self.hl = None;
                }
                Err(TryRecvError::Empty) => {
                    // The colours there are follow the typing meanwhile.
                    self.shift_spans();
                    ctx.request_repaint_after_secs(0.05);
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    // It panicked: not again for this version.
                    self.spans.0 = *v;
                    self.hl = None;
                }
            }
        }
        if self.spans.0 == self.version {
            return;
        }
        if self.buf.text().len() <= HIGHLIGHT_INLINE {
            let spans = highlight::spans(self.lang, self.buf.text());
            self.spans = (self.version, Arc::new(spans));
            self.spans_text = Arc::from(self.buf.text());
            return;
        }
        self.shift_spans();
        let (tx, rx) = mpsc::channel();
        let (lang, text) = (self.lang, self.spans_text.clone());
        let theirs = text.clone();
        std::thread::Builder::new()
            .name("dlli-highlight".into())
            .spawn(move || {
                let _ = tx.send(highlight::spans(lang, &theirs));
            })
            .expect("a thread starts");
        self.hl = Some((self.version, text, rx));
        ctx.request_repaint_after_secs(0.05);
    }

    /// Moves the colours over the text's edits since they were made, so
    /// that until new ones come, the text keeps its own.
    fn shift_spans(&mut self) {
        let new = self.buf.text();
        if *self.spans_text == *new {
            return;
        }
        let spans = layout::shift(&self.spans.1, &self.spans_text, new);
        self.spans.1 = Arc::new(spans);
        self.spans_text = Arc::from(new);
    }

    /// Draws the editor in `rect`.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect) -> EditorOut {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let now = ctx.input(|i| i.time);
        let saved = self.poll();
        let mut out = EditorOut {
            open: self.open_target.take(),
            saved,
            glyph: None,
        };
        if self.save_pending() {
            ctx.request_repaint_after(AUTOSAVE);
        }
        if self.service.waiting() {
            // Its answer comes from another thread.
            ctx.request_repaint_after_secs(0.05);
        }

        // The service hears of edits once typing pauses.
        if let Some(at) = &mut self.unsent {
            if *at == 0.0 {
                *at = now;
            }
            if now - *at > 0.15 {
                self.sync();
            } else {
                ctx.request_repaint_after_secs(0.16);
            }
        }
        // Changes on disk: taken when there's nothing here to lose.
        if now - self.checked > 1.0 {
            self.checked = now;
            let stamp = std::fs::metadata(&self.path)
                .and_then(|m| m.modified())
                .ok();
            if stamp.is_some() && stamp != self.stamp {
                if self.dirty() {
                    self.disk_changed = true;
                } else {
                    let keep = self.cursor();
                    self.reload();
                    self.set_cursor(keep);
                }
            }
            ctx.request_repaint_after_secs(1.0);
        }

        // The find / replace / go to line strip.
        let mut area = rect;
        let mut bar_focused = false;
        let mut bar_act: Option<(bool, bool, bool)> = None; // (submitted, shift, alt)
        let cur = self.cursor();
        // The match to show while the query is typed: the first at or after the cursor.
        let mut peek: Option<Range<usize>> = None;
        if let Some(bar) = &mut self.bar {
            let row = Rect::from_min_size(rect.min, Vec2::new(rect.width(), CH));
            area.min.y += CH + 2.0;
            let term = Term::new(ui.painter_at(row));
            term.fill(row, p.bg_raised);
            let q_id = self.id.with("find");
            let w_id = self.id.with("with");
            let finding = bar.mode != BarMode::Line;
            let opts_before = bar.opts;
            let hits = if finding {
                edit::find_all(self.buf.text(), &bar.query, bar.opts)
            } else {
                Vec::new()
            };
            // Right to left: ×, ↓ ↑, the count, W Aa, then all and replace.
            let mut x = row.max.x;
            let chip =
                |x: &mut f32, label: &str, on: Option<bool>, tip: &str, salt: &str| -> bool {
                    let w = (width(label) + 2) as f32 * CW;
                    *x -= w;
                    let r = Rect::from_min_size(Pos2::new(*x, row.min.y), Vec2::new(w, CH));
                    let resp = ui.interact(r, self.id.with(("bar", salt)), Sense::click());
                    let lit = on == Some(true);
                    if lit {
                        term.fill(r, p.bg_control);
                    }
                    let c = if resp.hovered() {
                        p.accent
                    } else if lit || on.is_none() {
                        p.fg
                    } else {
                        p.fg_faint
                    };
                    term.text(Pos2::new(r.min.x + CW, r.min.y), label, Ink::new(c));
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    crate::tui::widgets::tooltip(&ctx, &resp, tip);
                    resp.clicked()
                };
            if chip(&mut x, "×", None, "close (esc)", "close") {
                bar_act = Some((false, false, false));
            }
            if finding {
                if chip(&mut x, "↓", None, "next match (enter)", "next") {
                    bar_act = Some((true, false, false));
                }
                if chip(&mut x, "↑", None, "previous match (shift+enter)", "prev") {
                    bar_act = Some((true, true, false));
                }
                let k = hits
                    .iter()
                    .position(|h| Some(h) == bar.current.as_ref())
                    .map(|k| k + 1)
                    .unwrap_or(0);
                let note = if bar.query.is_empty() {
                    String::new()
                } else if hits.is_empty() {
                    "no matches".into()
                } else {
                    format!("{k}/{}", hits.len())
                };
                x -= (width(&note) + 1) as f32 * CW;
                term.text(
                    Pos2::new(x, row.min.y),
                    &note,
                    Ink::new(if hits.is_empty() && !bar.query.is_empty() {
                        p.error
                    } else {
                        p.fg_muted
                    }),
                );
                if chip(
                    &mut x,
                    "W",
                    Some(bar.opts.word),
                    "whole words only (alt+w)",
                    "word",
                ) {
                    bar.opts.word = !bar.opts.word;
                }
                if chip(
                    &mut x,
                    "Aa",
                    Some(bar.opts.case),
                    "match case (alt+c)",
                    "case",
                ) {
                    bar.opts.case = !bar.opts.case;
                }
                if bar.mode == BarMode::Replace {
                    if chip(
                        &mut x,
                        "All",
                        None,
                        "replace every match (alt+enter)",
                        "all",
                    ) {
                        bar_act = Some((true, false, true));
                    }
                    if chip(
                        &mut x,
                        "Replace",
                        None,
                        "replace this match and go to the next (enter)",
                        "one",
                    ) {
                        bar_act = Some((true, false, false));
                    }
                }
            } else if let Some(e) = &bar.error {
                x -= (width(e) + 1) as f32 * CW;
                term.text(Pos2::new(x, row.min.y), e, Ink::new(p.error));
            }
            let end = x - CW;
            let (prompt, place) = match bar.mode {
                BarMode::Line => (" line ", "number"),
                _ => (" find ", "text"),
            };
            let half = ((end - row.min.x) / 2.0).floor();
            let q_rect = Rect::from_min_max(
                row.min,
                Pos2::new(
                    if bar.mode == BarMode::Replace {
                        row.min.x + half
                    } else {
                        end
                    },
                    row.max.y,
                ),
            );
            // alt+c and alt+w flip the toggles while the bar has the keys. They go
            // before the fields see the keys, or the letter would be typed too.
            if finding && ui.memory(|m| m.has_focus(q_id) || m.has_focus(w_id)) {
                let (c, w) = ui.input_mut(|i| {
                    let c = i.consume_key(egui::Modifiers::ALT, Key::C);
                    let w = i.consume_key(egui::Modifiers::ALT, Key::W);
                    if c || w {
                        i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t.eq_ignore_ascii_case("c") || t.eq_ignore_ascii_case("w")));
                    }
                    (c, w)
                });
                bar.opts.case ^= c;
                bar.opts.word ^= w;
            }
            let focus_q = bar.focus == Some(false);
            let q = input(ui, q_rect, q_id, &mut bar.query, place, prompt, focus_q);
            let mut submitted = q.submitted;
            let cancelled = q.cancelled;
            bar_focused |= q.response.has_focus();
            if q.changed {
                bar.error = None;
            }
            if bar.mode == BarMode::Replace {
                let w_rect = Rect::from_min_max(
                    Pos2::new(row.min.x + half, row.min.y),
                    Pos2::new(end, row.max.y),
                );
                let w = input(
                    ui,
                    w_rect,
                    w_id,
                    &mut bar.with,
                    "replacement",
                    " with ",
                    bar.focus == Some(true),
                );
                bar_focused |= w.response.has_focus();
                if w.submitted {
                    submitted = true;
                }
                if w.cancelled {
                    bar_act = Some((false, false, false));
                }
            }
            bar.focus = None;
            // Typing in Find goes to the first match from where the cursor was.
            if finding && (q.changed || bar.opts != opts_before) {
                let hits = edit::find_all(self.buf.text(), &bar.query, bar.opts);
                peek = hits
                    .iter()
                    .find(|h| h.start >= bar.current.as_ref().unwrap_or(&cur).start)
                    .or(hits.first())
                    .cloned();
                bar.current = peek.clone();
            }
            if cancelled {
                bar_act = Some((false, false, false));
            } else if submitted {
                let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
                // The bar used this Enter: the editor, which may get the keys later
                // this frame, mustn't type it too.
                ui.input_mut(|i| {
                    i.events.retain(|e| {
                        !matches!(
                            e,
                            egui::Event::Key {
                                key: Key::Enter,
                                ..
                            }
                        )
                    })
                });
                bar_act = Some((true, shift, alt));
            }
        }
        if let Some(h) = peek {
            self.set_cursor(h.clone());
            self.jump = Some(h);
            self.jump_quiet = true;
            // The count and the lit match read the cursor: show them again.
            ctx.request_repaint();
        }
        match bar_act {
            Some((false, ..)) => {
                // The editor picks up where Find was.
                if let Some(h) = self.bar.take().and_then(|b| b.current) {
                    self.set_cursor(h);
                }
                self.focus(&ctx);
            }
            Some((true, back, all)) => self.bar_submit(&ctx, back, all),
            None => {}
        }

        // egui lets go of focus on Escape before anything here runs: Escape
        // closes what's open (then goes back to one caret) and the editor
        // keeps the keys.
        let escaped = self.had_focus && !bar_focused && ctx.input(|i| i.key_pressed(Key::Escape));
        if escaped {
            self.focus(&ctx);
            if self.popup.take().is_none()
                && self.sig.take().is_none()
                && self.hover.take().is_none()
                && !self.buf.single()
            {
                self.bar = None;
            }
        }
        if std::mem::take(&mut self.refocus) {
            self.focus(&ctx);
        }
        let focused = escaped || ctx.memory(|m| m.has_focus(self.id));
        if focused {
            // Tab and the arrows are the text's, not for moving focus.
            let keep = EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: false,
            };
            ctx.memory_mut(|m| m.set_focus_lock_filter(self.id, keep));
        }
        let before = self.version;
        let sels_before = self.buf.sels().to_vec();
        let rows = ((area.height() / CH).floor() as usize)
            .saturating_sub(1)
            .max(1);
        let mut acts = self.keys(ui, focused, bar_focused, rows);
        if let Some(a) = self.queued.take() {
            acts.insert(0, a);
            self.focus(&ctx);
        }
        // What was typed, for completion and signature help.
        let mut typed: Vec<char> = Vec::new();
        for act in acts {
            let sel = self.cursor();
            match act {
                Act::Save => match self.save() {
                    Ok(()) => {
                        out.saved = true;
                        self.problem = None;
                    }
                    Err(e) => {
                        self.problem = Some(format!("can't save {}: {e}", self.path.display()))
                    }
                },
                Act::Bar(mode) => {
                    let pick = self.selection().filter(|s| !s.contains('\n'));
                    let bar = self.bar.get_or_insert(Bar {
                        mode,
                        query: String::new(),
                        with: String::new(),
                        opts: edit::FindOpts::default(),
                        current: None,
                        error: None,
                        focus: None,
                    });
                    bar.mode = mode;
                    bar.error = None;
                    if let Some(s) = pick
                        && mode != BarMode::Line
                    {
                        bar.query = s;
                    }
                    if mode == BarMode::Line {
                        bar.query.clear();
                    }
                    bar.focus = Some(false);
                    crate::tui::input::select_all(&ctx, self.id.with("find"), &bar.query);
                }
                Act::Complete => {
                    let at = sel.end;
                    let start = self.lines().word_start(at);
                    self.open_popup(start, at);
                }
                Act::Signature => self.ask_signature(sel.end),
                Act::Problem(forward) => {
                    let at = self.pos_of(sel.end);
                    self.next_problem(at, forward);
                }
                Act::Comment => self.buf.comment(self.lang.line_comment()),
                Act::Copy => {
                    // What's selected on the hover card, if anything is.
                    if let Some(t) = self.hover.as_ref().and_then(|h| h.selection.clone()) {
                        ctx.copy_text(t);
                    } else if let Some(t) = self.buf.copy_text() {
                        ctx.copy_text(t);
                    }
                }
                Act::Cut => {
                    if let Some(t) = self.buf.cut() {
                        ctx.copy_text(t);
                    }
                }
                Act::Paste => match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                    Ok(t) => self.buf.paste(&t),
                    Err(e) => self.problem = Some(format!("can't paste: {e}")),
                },
                Act::PasteText(t) => self.buf.paste(&t),
                Act::Shift(out) => self.buf.shift(out),
                Act::Hover => {
                    self.sync();
                    let at = sel.end;
                    let l = self.lines();
                    let (word, pos) = (l.word_at(at), l.pos(at));
                    let req = if word.is_empty() {
                        0
                    } else {
                        self.service.hover(pos)
                    };
                    self.hover = Some(HoverCard::new(req, word, true, None));
                }
                Act::Definition => {
                    self.sync();
                    let pos = self.pos_of(sel.end);
                    self.def = Some(self.service.definition(pos));
                }
                Act::Up | Act::Down | Act::PageUp | Act::PageDown => {
                    if let Some(p) = &mut self.popup {
                        let n = p.shown.len();
                        if n > 0 {
                            p.sel = match act {
                                Act::Up => (p.sel + n - 1) % n,
                                Act::Down => (p.sel + 1) % n,
                                Act::PageUp => p.sel.saturating_sub(ROWS),
                                _ => (p.sel + ROWS).min(n - 1),
                            };
                        }
                    }
                }
                Act::Accept => self.accept(self.buf.primary().head),
                Act::Newline => {
                    self.buf.newline(self.lang);
                    self.popup = None;
                }
                Act::Tab => self.buf.tab(),
                Act::Untab => self.buf.shift(true),
                Act::Type(ch) => {
                    self.buf.type_char(ch);
                    typed.push(ch);
                }
                Act::Insert(t) => {
                    self.preedit = None;
                    if !t.is_empty() {
                        self.buf.insert(&t);
                        typed.extend(t.chars());
                    }
                }
                Act::Preedit(t) => self.preedit = (!t.is_empty()).then_some(t),
                Act::Move(to, extend) => self.buf.move_to(to, extend),
                Act::Backspace => self.buf.backspace(),
                Act::Delete => self.buf.delete(),
                Act::DeleteWord(back) => self.buf.delete_word(back),
                Act::Undo => {
                    self.buf.undo();
                }
                Act::Redo => {
                    self.buf.redo();
                }
                Act::SelectAll => self.buf.select_all(),
                Act::NextMatch => {
                    self.buf.next_match();
                }
                Act::AllMatches => self.buf.all_matches(),
                Act::CaretVertical(down) => self.buf.add_caret_vertical(down),
                Act::Rename => self.start_rename(),
            }
            self.catch_up();
        }
        if self.buf.sels() != sels_before.as_slice() {
            self.follow = Some(self.buf.primary().head);
            self.moved_at = now;
        }

        // Highlighting, kept until the text changes.
        self.highlight(&ctx);
        if self.widest.0 != self.version {
            self.widest = (self.version, layout::widest(self.buf.text()));
        }
        let lines = self.lines().clone();
        let digits = lines.count().to_string().len().max(3);
        // Glyphs go in a column of their own, left of the numbers.
        let lead = if self.glyph_column { 2 } else { 0 };
        let gutter_cols = lead + digits + 3;
        let gutter = Rect::from_min_max(
            area.min,
            Pos2::new(area.min.x + gutter_cols as f32 * CW, area.max.y),
        );
        let body = Rect::from_min_max(Pos2::new(gutter.max.x, area.min.y), area.max);
        ui.painter().rect_filled(area, 0.0, p.bg);
        // Laid out a line at a time, as the lines are wanted.
        let laid = Laid::new(&ctx, &lines, self.spans.1.clone(), &p, self.widest.1);

        let jump = self.jump.take();
        let quiet = std::mem::take(&mut self.jump_quiet);
        let follow = self.follow.take();
        if let Some(j) = &jump {
            self.set_cursor(j.clone());
            self.moved_at = now;
            if !quiet {
                self.focus(&ctx);
            }
        }
        // The wheel over a card that scrolls is the card's, not the text's.
        card::grab_wheel(&ctx);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(body)
                .id_salt(self.id.with("body")),
        );
        let mut placed = None;
        egui::ScrollArea::both()
            .id_salt(self.id.with("scroll"))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let size = Vec2::new(
                    (laid.size().x + 2.0 * PAD + 2.0 * CW).max(ui.available_width()),
                    laid.size().y.max(ui.available_height()),
                );
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let resp = ui.interact(rect, self.id, Sense::click_and_drag());
                let origin = rect.min + Vec2::new(PAD, 0.0);
                self.pointer(ui, &resp, &laid, origin);
                let at = |i: usize| laid.pos(i).translate(origin.to_vec2());
                // Scrolls glide on the tokens: a jump over BASE, following the
                // caret over FAST. Under reduced motion they don't.
                let glide = |t: f32| {
                    if motion::reduced(ui.ctx()) {
                        egui::style::ScrollAnimation::none()
                    } else {
                        egui::style::ScrollAnimation::duration(t * motion::slow())
                    }
                };
                if let Some(j) = &jump {
                    ui.scroll_to_rect_animation(
                        at(j.start).expand2(Vec2::new(4.0 * CW, 2.0 * CH)),
                        Some(Align::Center),
                        glide(tokens::DURATION_BASE),
                    );
                }
                if let Some(i) = follow {
                    ui.scroll_to_rect_animation(
                        at(i).expand2(Vec2::new(2.0 * CW, 0.0)),
                        None,
                        glide(tokens::DURATION_FAST),
                    );
                }
                // Dragging past the edge scrolls along.
                if self.drag.is_some() && resp.dragged() {
                    ui.scroll_to_rect(at(self.buf.primary().head), None);
                }
                placed = Some((resp, origin, ui.painter().clone()));
            });
        let Some((resp, origin, text_painter)) = placed else {
            return out;
        };
        self.had_focus = resp.has_focus();
        let edited = self.version != before;
        if edited {
            self.mark = None;
        }
        let cursor = self.buf.primary().head;
        let clip = body;
        let at = |idx: usize| laid.pos(idx).translate(origin.to_vec2());
        let cursor_line = lines.line_of(cursor.min(lines.len_chars()));
        // A row is CH rounded to whole pixels, so not quite CH: going by CH,
        // the numbers drift from their lines further down a long file.
        let row_h = laid.row_h;
        let first = laid.line_at(clip.min.y - origin.y);
        let last = (laid.line_at(clip.max.y - origin.y) + 1).min(lines.count());
        let line_y = |l: usize| origin.y + laid.y(l);

        // Behind the text: the caret's line, the marked line, find hits.
        let mut bg: Vec<Shape> = Vec::new();
        let full = |l: usize, c: Color32| {
            Shape::rect_filled(
                Rect::from_min_size(
                    Pos2::new(clip.min.x, line_y(l)),
                    Vec2::new(clip.width().max(laid.size().x + 8.0), row_h),
                ),
                0.0,
                c,
            )
        };
        if focused {
            bg.push(full(cursor_line, p.bg_raised));
        }
        if let Some((l, _)) = &self.mark {
            bg.push(full(*l as usize, p.error.gamma_multiply(0.18)));
        }
        if let Some(bar) = &self.bar
            && bar.mode != BarMode::Line
        {
            for h in edit::find_all(self.buf.text(), &bar.query, bar.opts) {
                let l = lines.line_of(h.start);
                if l >= first && l <= last {
                    let r = at(h.start).union(at(h.end));
                    // The match the cursor is on stands out from the rest.
                    // A tint, so the text on it keeps its colours in every theme.
                    bg.push(Shape::rect_filled(r, 2.0, p.highlight.gamma_multiply(0.22)));
                    if Some(&h) == bar.current.as_ref() {
                        bg.push(Shape::rect_stroke(
                            r,
                            2.0,
                            egui::Stroke::new(1.5, p.highlight),
                            egui::StrokeKind::Inside,
                        ));
                    }
                }
            }
        }
        text_painter.extend(bg);

        // The text, with the selections painted into a copy of it.
        let visuals = ui.visuals().clone();
        let sels: Vec<Range<usize>> = self.buf.sels().iter().map(|s| s.range()).collect();
        laid.paint(&text_painter, origin, first..last + 1, &sels, &visuals);

        // The carets, blinking together, steady for a moment after a move.
        let caret_rect = |i: usize| laid.caret(i).translate(origin.to_vec2());
        let primary_rect = caret_rect(cursor);
        // Each glides to where it goes, typing included: quicker than the
        // tokens, so it keeps up with the text. When carets come or go they
        // jump, since none of them has anywhere to glide from.
        let glide = self.id.with("caret");
        let heads: Vec<usize> = self.buf.sels().iter().map(|s| s.head).collect();
        let count_id = glide.with("count");
        let fresh = ctx.data(|d| d.get_temp::<usize>(count_id)) != Some(heads.len());
        if fresh {
            ctx.data_mut(|d| d.insert_temp(count_id, heads.len()));
        }
        let carets: Vec<Rect> = heads
            .iter()
            .enumerate()
            .map(|(k, &h)| {
                let r = laid.caret(h);
                let id = glide.with(k);
                let r = if fresh {
                    motion::jump(&ctx, id, r);
                    r
                } else {
                    motion::tween(&ctx, id, r, CARET_GLIDE, Ease::Glide)
                };
                r.translate(origin.to_vec2())
            })
            .collect();
        if focused && self.preedit.is_none() {
            let c = &visuals.text_cursor;
            let on = if c.blink {
                let total = (c.on_duration + c.off_duration) as f64;
                let t = (now - self.moved_at) % total;
                let wake = if t < c.on_duration as f64 {
                    c.on_duration as f64 - t
                } else {
                    total - t
                };
                ctx.request_repaint_after_secs(wake as f32);
                t < c.on_duration as f64
            } else {
                true
            };
            if on {
                for r in &carets {
                    paint_cursor_end(&text_painter, &visuals, *r);
                }
            }
        }
        // An input method's text in the making, over the text at the caret.
        if let Some(pre) = &self.preedit {
            let r = Rect::from_min_size(
                primary_rect.min + Vec2::new(1.5, 1.5),
                Vec2::new(width(pre) as f32 * CW, row_h),
            );
            let term = Term::new(text_painter.clone());
            term.fill(r, p.bg_raised);
            term.text(r.min, pre, Ink::new(p.fg).underline());
        }
        if focused {
            let to_global = ctx
                .layer_transform_to_global(text_painter.layer_id())
                .unwrap_or_default();
            ctx.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: to_global * clip,
                    cursor_rect: to_global * primary_rect,
                    should_interrupt_composition: false,
                });
            });
        }
        self.accessibility(&ctx, &resp, &laid, origin);

        let painter = ui.painter_at(clip);
        // The bracket matching the one by the cursor.
        if focused && let Some((a, b)) = edit::matching_bracket(self.buf.text(), cursor) {
            for i in [a, b] {
                let r = at(i);
                let r = Rect::from_min_size(r.min, Vec2::new(CW, CH));
                painter.rect_stroke(
                    r,
                    2.0,
                    Stroke::new(1.0, p.fg_muted),
                    egui::StrokeKind::Inside,
                );
            }
        }
        // Squiggles under what the service complains of.
        for d in &self.diags {
            let (s, e) = (lines.index(d.start), lines.index(d.end));
            let l = lines.line_of(s);
            if l < first || l > last {
                continue;
            }
            let e = e.max(s + 1).min(lines.line_range(l).end.max(s + 1));
            let (ra, rb) = (at(s), at(e));
            let x1 = if lines.line_of(e) == l {
                rb.min.x
            } else {
                ra.min.x + CW
            };
            let color = severity_color(d.severity, &p);
            squiggle(
                &painter,
                ra.min.x,
                x1.max(ra.min.x + CW * 0.5),
                ra.max.y - 1.5,
                color,
            );
        }

        // The gutter: glyphs, numbers, and a mark on lines with something
        // to say.
        let gp = ui.painter_at(gutter);
        let term = Term::new(gp.clone());
        term.fill(gutter, p.bg);
        let pointed = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|at| area.contains(*at))
            .map(|at| laid.line_at(at.y - origin.y));
        let from = self.glyphs.partition_point(|g| g.line < first);
        for g in self.glyphs[from..].iter().take_while(|g| g.line < last) {
            let r = Rect::from_min_size(
                Pos2::new(gutter.min.x, line_y(g.line)),
                Vec2::new(3.0 * CW, laid.row_h),
            );
            let resp = ui.interact(r, self.id.with(("glyph", g.line)), Sense::click());
            if !(resp.hovered() || pointed == Some(g.line) || cursor_line == g.line) {
                continue;
            }
            let c = if resp.hovered() { p.accent } else { p.fg_faint };
            term.text(Pos2::new(r.min.x + CW, r.min.y), "▷", Ink::new(c));
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                crate::tui::widgets::tooltip(&ctx, &resp, &g.tip);
            }
            if resp.clicked() {
                out.glyph = Some((g.line, 0));
            }
        }
        for l in first..last {
            let y = line_y(l);
            let num = format!("{:>digits$}", l + 1);
            let ink = Ink::new(if l == cursor_line { p.fg } else { p.fg_faint });
            term.text(
                Pos2::new(gutter.min.x + (lead + 1) as f32 * CW, y),
                &num,
                ink,
            );
            let worst = self
                .diags
                .iter()
                .filter(|d| d.start.line as usize == l)
                .map(|d| d.severity)
                .min();
            let marked = self.mark.as_ref().is_some_and(|(m, _)| *m as usize == l);
            let sign = if marked {
                Some(("▶", p.error))
            } else {
                worst.map(|s| (severity_glyph(s), severity_color(s, &p)))
            };
            if let Some((s, c)) = sign {
                term.text(
                    Pos2::new(gutter.min.x + (lead + digits + 1) as f32 * CW, y),
                    s,
                    Ink::new(c),
                );
            }
        }

        // ctrl+click: go to definition.
        if resp.clicked() && ui.input(|i| i.modifiers.command && !i.modifiers.alt) {
            self.sync();
            let pos = self.pos_of(cursor);
            self.def = Some(self.service.definition(pos));
        }

        // Typing opens completion and signature help.
        if edited && !typed.is_empty() {
            let last_ch = *typed.last().unwrap_or(&' ');
            let in_text = self.spans.1.iter().any(|(r, k)| {
                matches!(k, Kind::Comment | Kind::String) && r.start < cursor && cursor <= r.end
            });
            if !in_text {
                if self.popup.is_none() {
                    if self.service.triggers().contains(&last_ch) {
                        self.open_popup(cursor, cursor);
                    } else if is_ident(last_ch) && !last_ch.is_ascii_digit() {
                        let start = self.lines().word_start(cursor);
                        self.open_popup(start, cursor);
                    }
                } else if self.service.triggers().contains(&last_ch) {
                    self.open_popup(cursor, cursor);
                }
                if matches!(last_ch, '(' | ',') {
                    self.ask_signature(cursor);
                }
            }
            if last_ch == ')' {
                self.sig = None;
            } else if self.sig.is_some() && !matches!(last_ch, '(' | ',') {
                self.ask_signature(cursor);
            }
        }
        // The cursor moved (arrows, a click, Backspace): the card follows,
        // and closes once it's outside the parentheses.
        if self.sig.is_some() && self.sig_at != cursor {
            self.ask_signature(cursor);
        }
        if !focused && !resp.has_focus() {
            self.popup = None;
            self.sig = None;
        }
        self.refilter(cursor);

        let screen = ctx.content_rect();
        let cur_rect = at(cursor);
        // Completion: the list under the word, the docs of the pick beside it.
        if let Some(start) = self.popup.as_ref().map(|p| p.start) {
            let anchor = at(start);
            self.draw_popup(&ctx, &p, anchor, screen, cursor);
        }
        // Signature help above the line.
        if let Some((_, Some(sig))) = &self.sig {
            let lines = sig_card(sig, &p, ((screen.width() / CW) as usize).saturating_sub(4));
            let h = lines.len() as f32 * CH + 8.0;
            let mut top = cur_rect.min.y - h - 2.0;
            if top < screen.min.y {
                top = cur_rect.max.y + 2.0;
            }
            let x = (cur_rect.min.x - 4.0 * CW).max(clip.min.x);
            card::paint(
                &ctx,
                "sig",
                Pos2::new(x, top),
                cur_rect.min.y,
                &lines,
                screen,
            );
        }
        self.hover_card(&ctx, &p, &resp, &laid, origin, &lines, screen);
        self.context_menu(&ctx, &resp, &laid, origin);
        self.rename_box(&ctx, &p, &laid, origin);
        if let Some(g) = self.glyph_picked.take() {
            out.glyph = Some(g);
        }
        out
    }

    /// The mouse on the text: a press places the caret (alt adds one,
    /// shift extends the selection), double and triple clicks take a word
    /// and a line, and a drag selects (with alt+shift, a column).
    fn pointer(&mut self, ui: &Ui, resp: &egui::Response, laid: &Laid, origin: Pos2) {
        if resp.hovered() || self.drag.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        let (pressed, down, m, now) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.modifiers,
                i.time,
            )
        });
        if !down {
            self.drag = None;
        }
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let idx = laid.index_at(pos - origin).min(self.buf.len());
        let line = self.lines().line_of(idx);
        let col = ((pos.x - origin.x) / CW).round().max(0.0) as usize;
        if resp.double_clicked() && !m.alt {
            let w = self.buf.word_range(idx);
            self.buf.select(w);
            self.drag = None;
        } else if resp.triple_clicked() && !m.alt {
            let r = self.buf.line_full(idx);
            self.buf.select(r);
            self.drag = None;
        } else if pressed && resp.hovered() {
            resp.request_focus();
            if m.alt && m.shift {
                self.buf.column((line, col), (line, col));
                self.drag = Some(Drag::Column(line, col));
            } else {
                if m.alt {
                    self.buf.add_caret(idx);
                } else if m.shift {
                    self.buf.extend_to(idx);
                } else {
                    self.buf.select(idx..idx);
                }
                self.drag = Some(Drag::Extend);
            }
        } else if down && resp.dragged() {
            match self.drag {
                Some(Drag::Extend) => self.buf.extend_to(idx),
                Some(Drag::Column(l, c)) => self.buf.column((l, c), (line, col)),
                None => return,
            }
        } else {
            return;
        }
        self.moved_at = now;
    }

    /// What a screen reader is told: a text field, its text and where the
    /// caret is.
    fn accessibility(&self, ctx: &Context, resp: &egui::Response, laid: &Laid, origin: Pos2) {
        resp.widget_info(|| egui::WidgetInfo::text_edit(true, "", self.buf.text(), ""));
        ctx.accesskit_node_builder(self.id, |b| {
            b.set_role(egui::accesskit::Role::MultilineTextInput);
        });
        // The caret's line, where it is: a whole file's runs would be
        // thousands of nodes a frame.
        let s = self.buf.primary();
        let lines = self.lines();
        let l = lines.line_of(s.head);
        let r = lines.line_range(l);
        let col = |i: usize| CCursor::new(i.clamp(r.start, r.end) - r.start);
        egui::text_selection::accesskit_text::update_accesskit_for_text_widget(
            ctx,
            self.id,
            Some(CCursorRange::two(col(s.anchor), col(s.head))),
            egui::emath::TSTransform::from_translation(
                origin.to_vec2() + Vec2::new(0.0, laid.y(l)),
            ),
            &laid.line(l),
        );
    }

    fn bar_submit(&mut self, ctx: &Context, back: bool, all: bool) {
        let Some(bar) = &self.bar else { return };
        let (mode, query, with, opts) = (bar.mode, bar.query.clone(), bar.with.clone(), bar.opts);
        let sel = bar.current.clone().unwrap_or(self.cursor());
        // Enter takes focus from a one-line field: give it back, whatever happens.
        if let Some(b) = &mut self.bar {
            b.focus = Some(mode == BarMode::Replace);
        }
        match mode {
            BarMode::Line => {
                let count = self.lines().count();
                let error = match query.trim().parse::<usize>() {
                    Ok(n) if (1..=count).contains(&n) => {
                        self.goto(n as u32 - 1, 0);
                        self.bar = None;
                        return;
                    }
                    Ok(n) => format!("error: no line {n} (1–{count})"),
                    Err(_) => "error: not a line number".to_owned(),
                };
                if let Some(b) = &mut self.bar {
                    b.error = Some(error);
                }
            }
            BarMode::Find | BarMode::Replace => {
                let hits = edit::find_all(self.buf.text(), &query, opts);
                if hits.is_empty() {
                    return;
                }
                if mode == BarMode::Replace && all {
                    self.buf.select(sel.start..sel.start);
                    let changes = hits
                        .iter()
                        .map(|h| Change {
                            range: h.clone(),
                            text: with.clone(),
                            select: 0..0,
                        })
                        .collect();
                    // One undo step; the caret stays near where it was.
                    self.buf.apply(changes);
                    self.catch_up();
                    if let Some(b) = &mut self.bar {
                        b.current = None;
                    }
                    return;
                }
                let mut from = sel.clone();
                if mode == BarMode::Replace && hits.contains(&sel) {
                    let c = Change {
                        range: sel.clone(),
                        text: with.clone(),
                        select: 0..0,
                    };
                    self.buf.apply(vec![c]);
                    self.catch_up();
                    let n = with.chars().count();
                    from = sel.start + n..sel.start + n;
                }
                let hits = edit::find_all(self.buf.text(), &query, opts);
                let next = if back {
                    hits.iter()
                        .rev()
                        .find(|h| h.start < from.start)
                        .or(hits.last())
                } else {
                    hits.iter().find(|h| h.start >= from.end).or(hits.first())
                };
                if let Some(h) = next {
                    let h = h.clone();
                    self.set_cursor(h.clone());
                    self.jump = Some(h.clone());
                    // Quietly: the Enter that got here is still in this frame's input,
                    // and a focused editor would type it over the match.
                    self.jump_quiet = true;
                    ctx.request_repaint();
                    // The field keeps the keys.
                    if let Some(b) = &mut self.bar {
                        b.focus = Some(mode == BarMode::Replace);
                        b.current = Some(h);
                    }
                }
            }
        }
    }

    fn draw_popup(
        &mut self,
        ctx: &Context,
        p: &Palette,
        anchor: Rect,
        screen: Rect,
        cursor: usize,
    ) {
        let Some(pop) = &mut self.popup else { return };
        if pop.shown.is_empty() {
            return;
        }
        if pop.sel < pop.top {
            pop.top = pop.sel;
        } else if pop.sel >= pop.top + ROWS {
            pop.top = pop.sel + 1 - ROWS;
        }
        let rows: Vec<(usize, &Vec<u32>)> = pop
            .shown
            .iter()
            .skip(pop.top)
            .take(ROWS)
            .map(|(i, m)| (*i, m))
            .collect();
        let label_w = rows
            .iter()
            .map(|(i, _)| width(&pop.items[*i].label))
            .max()
            .unwrap_or(4);
        let detail_w = rows
            .iter()
            .map(|(i, _)| {
                pop.items[*i]
                    .detail
                    .as_deref()
                    .map_or(0, |d| width(d.lines().next().unwrap_or("")))
            })
            .max()
            .unwrap_or(0);
        let cols = (2 + label_w + 2 + detail_w.min(24)).clamp(20, 52);
        let size = Vec2::new((cols + 2) as f32 * CW, rows.len() as f32 * CH + 4.0);
        let mut min = Pos2::new(anchor.min.x - 3.0 * CW, anchor.max.y + 2.0);
        if min.y + size.y > screen.max.y {
            min.y = anchor.min.y - size.y - 2.0;
        }
        min.x = min
            .x
            .min(screen.max.x - size.x - 1.0)
            .max(screen.min.x + 1.0);
        let rect = Rect::from_min_size(min, size);
        let mut clicked = None;
        // Unfolds from the caret line; fades as it goes.
        presence::keep(
            ctx,
            egui::LayerId::new(Order::Foreground, self.id.with("popup")),
            Look::slide(Vec2::new(0.0, -3.0), Exit::Fade).fast(),
        );
        egui::Area::new(self.id.with("popup"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .interactable(true)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                let term = Term::new(ui.painter().clone());
                term.painter.rect(
                    r,
                    3.0,
                    p.bg_raised,
                    Stroke::new(1.0, p.border),
                    egui::StrokeKind::Inside,
                );
                for (k, (i, matched)) in rows.iter().enumerate() {
                    let it = &pop.items[*i];
                    let y = r.min.y + 2.0 + k as f32 * CH;
                    let row = Rect::from_min_size(
                        Pos2::new(r.min.x + 1.0, y),
                        Vec2::new(r.width() - 2.0, CH),
                    );
                    let picked = pop.top + k == pop.sel;
                    if picked {
                        term.fill(row, p.selection_bg);
                    }
                    let fg = if picked { p.selection_fg } else { p.fg };
                    let mut x = term.text(
                        Pos2::new(r.min.x + CW, y),
                        it.kind.badge(),
                        Ink::new(kind_color(it.kind, p)),
                    );
                    for (n, ch) in it.label.chars().enumerate() {
                        let hit = matched.contains(&(n as u32));
                        let ink = if hit {
                            Ink::new(if picked { fg } else { p.accent }).bold()
                        } else {
                            Ink::new(fg)
                        };
                        x = term.text(Pos2::new(x, y), &ch.to_string(), ink);
                    }
                    if let Some(d) = &it.detail {
                        let room = cols.saturating_sub(2 + width(&it.label) + 2);
                        if room > 3 {
                            let d = truncate(d.lines().next().unwrap_or(""), room);
                            term.text_right(
                                Pos2::new(r.max.x - CW, y),
                                &d,
                                Ink::new(if picked { fg } else { p.fg_faint }),
                            );
                        }
                    }
                }
                if resp.clicked()
                    && let Some(ptr) = resp.interact_pointer_pos()
                {
                    let k = ((ptr.y - r.min.y - 2.0) / CH).floor().max(0.0) as usize;
                    clicked = Some(pop.top + k.min(rows.len().saturating_sub(1)));
                }
                if resp.hovered() {
                    let dy = ui.input(|i| i.smooth_scroll_delta.y);
                    if dy.abs() > 0.5 {
                        let n = pop.shown.len();
                        pop.sel = if dy < 0.0 {
                            (pop.sel + 1).min(n - 1)
                        } else {
                            pop.sel.saturating_sub(1)
                        };
                    }
                }
            });
        // Docs for the pick, asked for when the list didn't bring them.
        let sel = pop.sel;
        let Some(&(i, _)) = pop.shown.get(sel) else {
            return;
        };
        if pop.items[i].doc.is_none() && !pop.asked.contains(&i) {
            pop.asked.push(i);
            let (req, item) = (pop.req, pop.items[i].clone());
            self.service.resolve(req, i, &item);
        }
        let Some(pop) = &self.popup else { return };
        let it = &pop.items[i];
        let mut md = String::new();
        // The detail again, when the row had to cut it or there are docs
        // to go with it.
        if let Some(d) = &it.detail {
            let room = cols.saturating_sub(2 + width(&it.label) + 2);
            // Docs that bring their own signature don't need it twice.
            let has_code = it.doc.as_deref().is_some_and(|d| d.contains("```"));
            if !has_code && (it.doc.is_some() || d.contains('\n') || width(d) > room) {
                md.push_str(&format!("```{}\n{d}\n```\n\n", self.lang.id()));
            }
        }
        if let Some(d) = &it.doc {
            md.push_str(d);
        }
        if !md.trim().is_empty() {
            // Beside the list, as wide as the room there allows (never over
            // it); else under or over it, cut to the rows there are.
            let cols_in = |w: f32| ((w / CW) as usize).saturating_sub(3).min(64);
            let right = cols_in(screen.max.x - rect.max.x - 6.0);
            let left = cols_in(rect.min.x - screen.min.x - 6.0);
            let (lines, at) = if right >= 28 || left >= 28 {
                let on_right = right >= left;
                let lines = card::layout(&md, if on_right { right } else { left }, p);
                let size = card::size(&lines);
                let x = if on_right {
                    rect.max.x + 4.0
                } else {
                    rect.min.x - 4.0 - size.x
                };
                let y = rect
                    .min
                    .y
                    .min(screen.max.y - size.y - 1.0)
                    .max(screen.min.y + 1.0);
                (lines, Pos2::new(x, y))
            } else {
                let below = screen.max.y - rect.max.y - 6.0;
                let above = rect.min.y - screen.min.y - 6.0;
                let room = below.max(above);
                let mut lines = card::layout(&md, cols_in(screen.width()).min(72), p);
                let fit = (((room - 8.0) / CH).floor().max(1.0)) as usize;
                if lines.len() > fit {
                    lines.truncate(fit.saturating_sub(1));
                    lines.push(vec![("…".into(), Ink::new(p.fg_faint))]);
                }
                let size = card::size(&lines);
                let y = if below >= above {
                    rect.max.y + 4.0
                } else {
                    rect.min.y - 4.0 - size.y
                };
                (lines, Pos2::new(rect.min.x, y))
            };
            card::paint(ctx, "completion-doc", at, at.y, &lines, screen);
        }
        if let Some(k) = clicked {
            if let Some(pp) = &mut self.popup {
                pp.sel = k;
            }
            self.accept(cursor);
            self.focus(ctx);
        }
    }

    /// The right-click menu. A right click outside the selection moves the
    /// cursor there first, as a left click would.
    fn context_menu(&mut self, ctx: &Context, resp: &egui::Response, laid: &Laid, origin: Pos2) {
        use crate::tui::menubar::{Item as MItem, context_menu};
        let mut open = None;
        if resp.secondary_clicked()
            && let Some(ptr) = resp.interact_pointer_pos()
        {
            let idx = laid.index_at(ptr - origin);
            let sel = self.cursor();
            let inside = !sel.is_empty() && (sel.start..=sel.end).contains(&idx);
            if !inside {
                self.set_cursor(idx..idx);
            }
            ctx.memory_mut(|m| m.surrender_focus(self.id));
            self.menu_open = true;
            self.hover = None;
            let mut items = vec![
                MItem::new("Cut", MenuAct::Cut)
                    .key("ctrl+x")
                    .enabled(inside),
                MItem::new("Copy", MenuAct::Copy)
                    .key("ctrl+c")
                    .enabled(inside),
                MItem::new("Paste", MenuAct::Paste).key("ctrl+v"),
                MItem::Separator,
                MItem::new("Toggle comment", MenuAct::Comment).key("ctrl+/"),
                MItem::new("Indent", MenuAct::Indent).key("tab"),
                MItem::new("Outdent", MenuAct::Outdent).key("shift+tab"),
                MItem::Separator,
                MItem::new("Go to definition", MenuAct::Definition).key("F12"),
                MItem::new("Find", MenuAct::Find).key("ctrl+f"),
            ];
            // What the owner offers on this line goes first.
            let line = self.lines().line_of(idx);
            if let Some(g) = self.glyph_at(line) {
                let mut own: Vec<_> = (g.items.iter().enumerate())
                    .map(|(k, t)| MItem::new(t, MenuAct::Glyph(line, k)))
                    .collect();
                own.push(MItem::Separator);
                items.splice(0..0, own);
            }
            open = Some((ptr, items));
        }
        let chosen = context_menu(ctx, self.id.with("menu"), open);
        if self.menu_open
            && !crate::tui::menubar::context_menu_open::<MenuAct>(ctx, self.id.with("menu"))
        {
            self.menu_open = false;
            self.focus(ctx);
        }
        if let Some(m) = chosen {
            self.queued = match m {
                MenuAct::Cut => Some(Act::Cut),
                MenuAct::Copy => Some(Act::Copy),
                MenuAct::Paste => Some(Act::Paste),
                MenuAct::Comment => Some(Act::Comment),
                MenuAct::Indent => Some(Act::Shift(false)),
                MenuAct::Outdent => Some(Act::Shift(true)),
                MenuAct::Definition => Some(Act::Definition),
                MenuAct::Find => Some(Act::Bar(BarMode::Find)),
                MenuAct::Glyph(line, k) => {
                    self.glyph_picked = Some((line, k));
                    None
                }
            };
            ctx.request_repaint();
        }
    }

    /// The card for what the pointer rests on (or F1 asked about): problems
    /// there, then what the service says of the word. It behaves as VS
    /// Code's editor hover does: it comes after the pointer has rested
    /// 300 ms; it stays while the pointer is on the word or the card, or on
    /// its way to the card; once the pointer is off both it goes 300 ms
    /// later (or another word's card comes); a press or a key elsewhere
    /// shuts it at once. Clicked on, or with some of it selected, it has
    /// the focus and stays until Esc or a click off it.
    #[allow(clippy::too_many_arguments)]
    fn hover_card(
        &mut self,
        ctx: &Context,
        p: &Palette,
        resp: &egui::Response,
        laid: &Laid,
        origin: Pos2,
        lines: &Lines,
        screen: Rect,
    ) {
        // Not over the rename field, nor over the right-click menu.
        if self.rename.is_some() || self.menu_open {
            self.hover = None;
            return;
        }
        let (now, pointer, pressed, down, esc, typed, still) = ctx.input(|i| {
            let typed = i.events.iter().any(|e| match e {
                // F1 asks for a card; ctrl+c copies what's selected on it.
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    !matches!(key, Key::F1 | Key::Escape) && !(*key == Key::C && modifiers.command)
                }
                Event::Text(_) | Event::Paste(_) | Event::Cut => true,
                _ => false,
            });
            (
                i.time,
                i.pointer.hover_pos(),
                i.pointer.any_pressed(),
                i.pointer.primary_down(),
                i.key_pressed(Key::Escape),
                typed,
                i.pointer.time_since_last_movement(),
            )
        });
        let on = |h: &HoverCard| {
            h.rect
                .zip(pointer)
                .is_some_and(|(r, q)| r.expand(1.0).contains(q))
        };
        // Esc, a press off the card, or typing shuts it. Another card waits
        // for the pointer to move, or it would come straight back.
        if let Some(h) = &self.hover {
            let off_press = pressed && !on(h);
            if esc || off_press || (typed && !h.stuck) {
                self.hover = None;
                self.hover_shut = now;
                return;
            }
        }

        // The text under the pointer, if it's over some.
        let under = pointer
            .filter(|_| resp.hovered() && self.popup.as_ref().is_none_or(|p| p.shown.is_empty()))
            .and_then(|ptr| {
                let rel = ptr - origin;
                let idx = laid.index_at(rel);
                // Only over text, not the space past a line's end.
                let over = laid.pos(idx);
                let near = (over.min.x - rel.x).abs() <= CW * 1.2
                    && rel.y >= over.min.y
                    && rel.y <= over.max.y;
                let idx = if over.min.x > rel.x {
                    idx.saturating_sub(1)
                } else {
                    idx
                };
                near.then_some(idx)
            });

        if let Some(h) = &mut self.hover {
            let same = under.is_some_and(|i| lines.word_at(i) == h.word);
            let keep = if h.stuck || on(h) {
                h.left = None;
                true
            } else if h.pinned {
                // F1's card stays while the cursor is on its word.
                let cursor = self.buf.primary().head;
                (h.word.start..=h.word.end).contains(&cursor)
            } else if same {
                h.left = None;
                true
            } else if let Some(q) = pointer {
                let toward = h
                    .rect
                    .zip(h.origin)
                    .is_some_and(|(r, o)| in_safe_triangle(q, o, r));
                if toward {
                    h.left = None;
                    true
                } else {
                    // The hiding delay starts once, and isn't put off by
                    // moving.
                    let t = *h.left.get_or_insert(now);
                    let wait = HOVER_HIDE - (now - t);
                    if wait > 0.0 {
                        ctx.request_repaint_after_secs(wait as f32 + 0.02);
                    }
                    wait > 0.0
                }
            } else {
                // Out of the window.
                false
            };
            if !keep {
                self.hover = None;
            }
        }

        if self.hover.is_none() {
            let Some(idx) = under else {
                return;
            };
            let word = lines.word_at(idx);
            let diag_here = self.diags.iter().any(|d| {
                let (s, e) = (lines.index(d.start), lines.index(d.end));
                idx >= s && idx <= e.max(s + 1)
            });
            if word.is_empty() && !diag_here {
                return;
            }
            // Not while a button is held (a drag selecting text), not
            // before the pointer has rested, nor until it has moved since
            // a card was shut.
            if down || now - f64::from(still) <= self.hover_shut {
                return;
            }
            if still < HOVER_SHOW {
                ctx.request_repaint_after_secs(HOVER_SHOW - still + 0.01);
                return;
            }
            self.sync();
            let req = if word.is_empty() {
                0
            } else {
                self.service.hover(lines.pos(idx))
            };
            card::forget(ctx, "hover");
            let mut h = HoverCard::new(req, word, false, pointer);
            h.at = idx;
            self.hover = Some(h);
        }
        let Some(h) = &self.hover else { return };
        let idx = h.at;

        let mut md = String::new();
        for d in &self.diags {
            let (s, e) = (lines.index(d.start), lines.index(d.end));
            if !(idx >= s && idx <= e.max(s + 1)) {
                continue;
            }
            let what = match d.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
                Severity::Info => "info",
                Severity::Hint => "hint",
            };
            md.push_str(&format!("**{what}**: {}\n\n", d.message));
        }
        if let Some((l, why)) = &self.mark
            && *l as usize == lines.line_of(idx)
        {
            md.push_str(&format!("**error**: {why}\n\n"));
        }
        if let Some(m) = &h.markdown {
            if !md.is_empty() {
                md.push_str("---\n\n");
            }
            md.push_str(m);
        }
        if md.trim().is_empty() {
            return;
        }
        let card = card::layout(&md, 72, p);
        let r = laid.pos(h.word.start.min(idx)).translate(origin.to_vec2());
        // Touching its word's row, so the pointer can go straight onto it.
        let shown = card::show(
            ctx,
            "hover",
            Pos2::new(r.min.x, r.max.y),
            r.min.y,
            &card,
            screen,
        );
        let Some(h) = &mut self.hover else { return };
        h.rect = Some(shown.rect);
        if shown.pressed || shown.selection.is_some() {
            h.stuck = true;
        }
        h.selection = shown.selection;
    }
}

/// The mark for a severity, so it isn't told by colour alone.
pub fn severity_glyph(s: Severity) -> &'static str {
    match s {
        Severity::Error => "*",
        Severity::Warning => "!",
        Severity::Info => "i",
        Severity::Hint => "·",
    }
}

pub fn severity_color(s: Severity, p: &Palette) -> Color32 {
    match s {
        Severity::Error => p.error,
        Severity::Warning => p.warning,
        Severity::Info => p.info,
        Severity::Hint => p.fg_muted,
    }
}

fn kind_color(k: super::service::ItemKind, p: &Palette) -> Color32 {
    use super::service::ItemKind as K;
    match k {
        K::Function => p.accent,
        K::Field | K::Variable => p.info,
        K::Constant => p.warning,
        K::Keyword => p.highlight,
        K::Type | K::Module => p.success,
        _ => p.fg_muted,
    }
}

/// A wavy line from `x0` to `x1` along `y`.
fn squiggle(painter: &egui::Painter, x0: f32, x1: f32, y: f32, color: Color32) {
    let mut pts = Vec::new();
    let mut x = x0;
    let mut up = true;
    while x <= x1 {
        pts.push(Pos2::new(x, if up { y - 1.5 } else { y + 0.5 }));
        x += 2.0;
        up = !up;
    }
    if pts.len() > 1 {
        painter.add(Shape::line(pts, Stroke::new(1.0, color)));
    }
}

/// Signature help: the signature with the current parameter picked out
/// (a window of it around that parameter when it's wider than `cols`),
/// then that parameter's doc. The function's own doc is left to hover and
/// completion, which have just shown it: here it would cover the code
/// being written.
fn sig_card(sig: &Signature, p: &Palette, cols: usize) -> Vec<card::Line> {
    let chars: Vec<char> = sig.label.chars().collect();
    let (a, b) = sig.params.get(sig.active).copied().unwrap_or((0, 0));
    let (a, b) = (a.min(chars.len()), b.min(chars.len()));
    let cols = cols.max(20);
    let (mut from, mut to) = (0, chars.len());
    if chars.len() > cols {
        from = a.saturating_sub(cols / 3);
        to = (from + cols - 2).min(chars.len());
        from = to.saturating_sub(cols - 2).min(from);
    }
    let s = |r: Range<usize>| chars[r].iter().collect::<String>();
    let (a, b) = (a.clamp(from, to), b.clamp(from, to));
    let mut first: card::Line = vec![
        (
            if from > 0 {
                "…".into()
            } else {
                String::new()
            },
            Ink::new(p.fg_faint),
        ),
        (s(from..a), Ink::new(p.fg)),
        (s(a..b), Ink::new(p.accent).bold().underline()),
        (s(b..to), Ink::new(p.fg)),
        (
            if to < chars.len() {
                "…".into()
            } else {
                String::new()
            },
            Ink::new(p.fg_faint),
        ),
    ];
    first.retain(|(t, _)| !t.is_empty());
    let shown = first.iter().map(|(t, _)| width(t)).sum::<usize>();
    let mut out = vec![first];
    if let Some(Some(md)) = sig.param_docs.get(sig.active)
        && !md.trim().is_empty()
    {
        let w = shown.max(40).min(cols.min(72));
        out.push(vec![("─".repeat(w), Ink::new(p.border))]);
        out.extend(card::layout(md, w, p));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::c::CService;

    #[test]
    fn the_safe_triangle_runs_from_the_word_to_the_card() {
        let card = Rect::from_min_max(Pos2::new(100.0, 120.0), Pos2::new(500.0, 300.0));
        let origin = Pos2::new(130.0, 110.0);
        // On the way down to the card, wide of the word.
        assert!(in_safe_triangle(Pos2::new(200.0, 118.0), origin, card));
        assert!(in_safe_triangle(Pos2::new(400.0, 119.5), origin, card));
        // Off the other way, and beside it.
        assert!(!in_safe_triangle(Pos2::new(200.0, 100.0), origin, card));
        assert!(!in_safe_triangle(Pos2::new(600.0, 115.0), origin, card));
    }

    /// A test's own folder in %TEMP%, gone when this is dropped.
    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(name: &str) -> (Scratch, PathBuf) {
        let dir = std::env::temp_dir().join(format!("dlli-editor-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        (Scratch(dir), path)
    }

    fn editor(path: &Path) -> Editor {
        Editor::open(path, Box::new(CService::new(8, None, Vec::new())))
    }

    #[test]
    fn autosave_waits_then_keeps_crlf() {
        let (_dir, path) = scratch("crlf.h");
        std::fs::write(&path, "int a;\r\nint b;\r\n").unwrap();
        let mut e = editor(&path);
        assert_eq!(e.text(), "int a;\nint b;\n");
        e.set_text("int a;\nint c;\n".into());
        assert!(e.save_pending());
        // Not yet: it waits for a pause.
        assert!(!e.poll());
        std::thread::sleep(AUTOSAVE + Duration::from_millis(50));
        assert!(e.poll());
        assert!(!e.save_pending());
        assert_eq!(std::fs::read(&path).unwrap(), b"int a;\r\nint c;\r\n");
    }

    #[test]
    fn disk_change_holds_autosave_until_keep_mine() {
        let (_dir, path) = scratch("keep.h");
        std::fs::write(&path, "int a;\n").unwrap();
        let mut e = editor(&path);
        e.set_text("int mine;\n".into());
        e.disk_changed = true;
        std::thread::sleep(AUTOSAVE + Duration::from_millis(50));
        assert!(!e.poll(), "saved over a file that changed on disk");
        e.keep_mine();
        assert!(!e.disk_changed);
        std::thread::sleep(AUTOSAVE + Duration::from_millis(50));
        assert!(e.poll());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "int mine;\n");
    }
}
