//! The editor: one file in an egui TextEdit (which does the typing, the
//! selection, undo and the clipboard), with highlighting, a gutter, the
//! language service's diagnostics, completion as you type with a docs
//! panel, hover cards, signature help, go to definition, find/replace and
//! go to line.
//!
//! Keys: ctrl+s save, ctrl+space complete, ctrl+/ comment, F12 or
//! ctrl+click definition, ctrl+f find, ctrl+h replace, ctrl+g go to line,
//! Tab / shift+Tab indent, Esc closes whatever's open.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use egui::text::{CCursor, CCursorRange, LayoutJob};
use egui::text_edit::TextEditState;
use egui::{
    Align, Color32, Context, Event, Frame, Id, Key, Margin, Order, Pos2, Rect, Sense, Shape,
    Stroke, TextBuffer, Ui, UiBuilder, Vec2,
};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use super::card;
use super::edit::{self, Change};
use super::highlight::{self, Kind, Lang};
use super::service::{Answer, Diag, Item, ItemKind, Service, Severity, Signature, Target};
use super::text::{Lines, Pos, is_ident};
use crate::tui::grid::{CH, CW, Ink, Term, truncate, width};
use crate::tui::input::input;
use crate::tui::theme::pal;
use crate::tui::tokens::Palette;

/// Rows of completion shown at once.
const ROWS: usize = 10;
/// How long after the last edit the file is saved.
const AUTOSAVE: Duration = Duration::from_secs(1);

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
    markdown: Option<String>,
    /// F1 asked for it: it follows the cursor, not the pointer.
    pinned: bool,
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
}

/// What the keys pressed this frame ask for, gathered before the TextEdit
/// sees them.
enum Act {
    Type(char),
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
    /// Backspace between a pair: both go.
    Unpair,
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
    text: String,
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
    lines: (u64, Lines),
    spans: (u64, Vec<(Range<usize>, Kind)>),
    /// When the text last changed without the service hearing of it.
    unsent: Option<f64>,
    popup: Option<Popup>,
    hover: Option<HoverCard>,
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
    /// The TextEdit had the keys last frame.
    had_focus: bool,
    pub problem: Option<String>,
    /// A definition in another file came back: `show` hands it on.
    open_target: Option<Target>,
}

/// The file's text with `\n` line breaks, when it was last changed, and
/// whether it had `\r\n` ones (saving writes those back).
fn read(path: &Path) -> (String, Option<SystemTime>, bool) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let crlf = text.contains("\r\n");
    // Keep it simple for the TextEdit: one kind of line break.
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
            text,
            stamp,
            checked: 0.0,
            disk_changed: false,
            crlf,
            edited: None,
            service,
            diags: Vec::new(),
            version: 1,
            lines: (0, Lines::default()),
            spans: (0, Vec::new()),
            unsent: None,
            popup: None,
            hover: None,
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
        self.text = text;
        self.stamp = stamp;
        self.disk_changed = false;
        self.diags.clear();
        self.unsent = None;
        (
            self.popup, self.hover, self.sig, self.def, self.bar, self.mark,
        ) = (None, None, None, None, None, None);
        self.version += 1;
    }

    /// Answers from `service` from now on.
    pub fn set_service(&mut self, mut service: Box<dyn Service>) {
        service.open(&self.path, &self.text);
        self.service = service;
        self.diags.clear();
        self.unsent = None;
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn dirty(&self) -> bool {
        self.text != self.saved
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
        if self.crlf {
            std::fs::write(&self.path, self.text.replace('\n', "\r\n"))?;
        } else {
            std::fs::write(&self.path, &self.text)?;
        }
        self.saved = self.text.clone();
        self.edited = None;
        self.problem = None;
        self.stamp = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok();
        self.disk_changed = false;
        self.sync();
        self.service.saved(&self.text);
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

    pub fn set_text(&mut self, text: String) {
        self.text = text;
        self.changed();
    }

    /// Adds `s` at the end, selects it and shows it.
    pub fn append(&mut self, s: &str) {
        let mut t = self.text.clone();
        if !t.is_empty() && !t.ends_with('\n') {
            t.push('\n');
        }
        if !t.is_empty() {
            t.push('\n');
        }
        let start = t.chars().count();
        t.push_str(s);
        let end = t.chars().count();
        self.set_text(t);
        self.jump = Some(start..end);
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

    /// The selected text, if any.
    pub fn selection(&self, ctx: &Context) -> Option<String> {
        let r = self.cursor(ctx)?;
        (!r.is_empty()).then(|| self.text.chars().skip(r.start).take(r.len()).collect())
    }

    /// Where the cursor is, as line and column from 1 (for another editor).
    pub fn cursor_line_col(&mut self, ctx: &Context) -> (u32, u32) {
        let at = self.cursor(ctx).map(|r| r.end).unwrap_or(0);
        let p = self.lines().pos(at);
        (p.line + 1, p.col + 1)
    }

    pub fn focus(&self, ctx: &Context) {
        ctx.memory_mut(|m| m.request_focus(self.id));
    }

    fn changed(&mut self) {
        self.version += 1;
        self.unsent.get_or_insert(0.0);
        self.edited = Some(Instant::now());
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
            self.service.change(&self.text);
        }
    }

    fn lines(&mut self) -> &Lines {
        if self.lines.0 != self.version {
            self.lines = (self.version, Lines::new(&self.text));
        }
        &self.lines.1
    }

    fn cursor(&self, ctx: &Context) -> Option<Range<usize>> {
        let st = TextEditState::load(ctx, self.id)?;
        let r = st.cursor.char_range()?;
        let r = r.as_sorted_char_range();
        Some(r.start.0..r.end.0)
    }

    fn set_cursor(&self, ctx: &Context, sel: Range<usize>) {
        // After a reload or a replace the text may be shorter than it was.
        let n = self.text.chars().count();
        let sel = sel.start.min(n)..sel.end.min(n);
        let mut st = TextEditState::load(ctx, self.id).unwrap_or_default();
        st.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(sel.start),
            CCursor::new(sel.end),
        )));
        st.store(ctx, self.id);
    }

    fn apply(&mut self, ctx: &Context, c: &Change) {
        edit::apply(&mut self.text, c);
        self.set_cursor(ctx, c.select.clone());
        self.follow = Some(c.select.end);
        self.changed();
    }

    fn pos_of(&mut self, idx: usize) -> Pos {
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
        let chars: Vec<char> = self.text.chars().collect();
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

    fn accept(&mut self, ctx: &Context, cursor: usize) {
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
            && self.text.chars().nth(cursor) != Some('(');
        let (text, select) = if it.snippet {
            edit::expand_snippet(&it.insert)
        } else if call {
            let n = it.insert.chars().count();
            (format!("{}()", it.insert), n + 1..n + 1)
        } else {
            let n = it.insert.chars().count();
            (it.insert.clone(), n..n)
        };
        let c = Change {
            range: start..cursor,
            text,
            select: start + select.start..start + select.end,
        };
        self.apply(ctx, &c);
        self.sig = None;
        if call {
            self.ask_signature(c.select.end);
        }
    }

    /// The keys this frame, taken out of egui's input where they mean
    /// something here.
    fn keys(&self, ui: &Ui, focused: bool, bar_focused: bool) -> Vec<Act> {
        let popup = self.popup.as_ref().is_some_and(|p| !p.shown.is_empty());
        let pair = self
            .cursor(ui.ctx())
            .filter(|r| r.is_empty())
            .and_then(|r| edit::unpair(&self.text, r.start))
            .is_some();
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
                        match key {
                            Key::S if ctrl => Some(Act::Save),
                            Key::F if ctrl => Some(Act::Bar(BarMode::Find)),
                            Key::H if ctrl => Some(Act::Bar(BarMode::Replace)),
                            Key::G if ctrl => Some(Act::Bar(BarMode::Line)),
                            _ if bar_focused => None,
                            _ if !focused => None,
                            Key::Space if ctrl && m.shift => Some(Act::Signature),
                            Key::Space if ctrl => Some(Act::Complete),
                            Key::Slash if ctrl => Some(Act::Comment),
                            Key::F12 => Some(Act::Definition),
                            Key::F1 => Some(Act::Hover),
                            Key::F8 => Some(Act::Problem(!m.shift)),
                            Key::Backspace if pair && m.is_none() => Some(Act::Unpair),
                            Key::ArrowUp if popup && m.is_none() => Some(Act::Up),
                            Key::ArrowDown if popup && m.is_none() => Some(Act::Down),
                            Key::PageUp if popup => Some(Act::PageUp),
                            Key::PageDown if popup => Some(Act::PageDown),
                            Key::Enter | Key::Tab if popup && m.is_none() => Some(Act::Accept),
                            Key::Enter if m.is_none() => Some(Act::Newline),
                            Key::Tab if m.shift => Some(Act::Untab),
                            Key::Tab if m.is_none() => Some(Act::Tab),
                            _ => None,
                        }
                    }
                    // Pairs and closers; other typing goes to the TextEdit.
                    Event::Text(t) if focused && !bar_focused => {
                        let mut cs = t.chars();
                        match (cs.next(), cs.next()) {
                            (Some(c), None) if "([{\"')]}".contains(c) => Some(Act::Type(c)),
                            _ => None,
                        }
                    }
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

    /// Draws the editor in `rect`.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect) -> EditorOut {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let now = ctx.input(|i| i.time);
        let saved = self.poll();
        let mut out = EditorOut {
            open: self.open_target.take(),
            saved,
        };
        if self.save_pending() {
            ctx.request_repaint_after(AUTOSAVE);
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
                    let keep = self.cursor(&ctx);
                    self.reload();
                    if let Some(k) = keep {
                        self.set_cursor(&ctx, k);
                    }
                }
            }
            ctx.request_repaint_after_secs(1.0);
        }

        // The find / replace / go to line strip.
        let mut area = rect;
        let mut bar_focused = false;
        let mut bar_act: Option<(bool, bool, bool)> = None; // (submitted, shift, alt)
        let cur = self.cursor(&ctx).unwrap_or(0..0);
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
                edit::find_all(&self.text, &bar.query, bar.opts)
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
                let hits = edit::find_all(&self.text, &bar.query, bar.opts);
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
            self.set_cursor(&ctx, h.clone());
            self.jump = Some(h);
            self.jump_quiet = true;
            // The count and the lit match read the cursor: show them again.
            ctx.request_repaint();
        }
        match bar_act {
            Some((false, ..)) => {
                // The editor picks up where Find was.
                if let Some(h) = self.bar.take().and_then(|b| b.current) {
                    self.set_cursor(&ctx, h);
                }
                self.focus(&ctx);
            }
            Some((true, back, all)) => self.bar_submit(&ctx, back, all),
            None => {}
        }

        // egui lets go of focus on Escape before anything here runs: Escape
        // closes what's open and the editor keeps the keys.
        let escaped = self.had_focus && !bar_focused && ctx.input(|i| i.key_pressed(Key::Escape));
        if escaped {
            self.focus(&ctx);
            if self.popup.take().is_none()
                && self.sig.take().is_none()
                && self.hover.take().is_none()
            {
                self.bar = None;
            }
        }
        let focused = escaped || ctx.memory(|m| m.has_focus(self.id));
        let before = self.version;
        let mut acts = self.keys(ui, focused, bar_focused);
        if let Some(a) = self.queued.take() {
            acts.insert(0, a);
            self.focus(&ctx);
        }
        let mut typed: Vec<char> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    Event::Text(t) if focused => Some(t.chars().collect::<Vec<_>>()),
                    _ => None,
                })
                .flatten()
                .collect()
        });
        for act in acts {
            let sel = self.cursor(&ctx).unwrap_or(0..0);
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
                    let pick = self.selection(&ctx).filter(|s| !s.contains('\n'));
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
                Act::Unpair => {
                    if let Some(c) = edit::unpair(&self.text, sel.start) {
                        self.apply(&ctx, &c);
                    }
                }
                Act::Problem(forward) => {
                    let at = self.pos_of(sel.end);
                    self.next_problem(at, forward);
                }
                Act::Comment => {
                    let c = edit::toggle_comment(&self.text, sel, self.lang.line_comment());
                    self.apply(&ctx, &c);
                }
                Act::Cut | Act::Copy => {
                    if !sel.is_empty() {
                        let s: String = self.text.chars().skip(sel.start).take(sel.len()).collect();
                        ctx.copy_text(s);
                        if matches!(act, Act::Cut) {
                            let c = Change {
                                range: sel.clone(),
                                text: String::new(),
                                select: sel.start..sel.start,
                            };
                            self.apply(&ctx, &c);
                        }
                    }
                }
                Act::Paste => match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                    Ok(t) => {
                        let t = t.replace("\r\n", "\n");
                        let end = sel.start + t.chars().count();
                        let c = Change {
                            range: sel.clone(),
                            text: t,
                            select: end..end,
                        };
                        self.apply(&ctx, &c);
                    }
                    Err(e) => self.problem = Some(format!("can't paste: {e}")),
                },
                Act::Shift(out) => {
                    let c = edit::shift_lines(&self.text, sel, out);
                    self.apply(&ctx, &c);
                }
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
                    self.hover = Some(HoverCard {
                        req,
                        word,
                        markdown: None,
                        pinned: true,
                    });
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
                Act::Accept => self.accept(&ctx, sel.end),
                Act::Newline => {
                    let c = edit::newline(self.lang, &self.text, sel);
                    self.apply(&ctx, &c);
                    self.popup = None;
                }
                Act::Tab | Act::Untab => {
                    let multi = self
                        .text
                        .chars()
                        .skip(sel.start)
                        .take(sel.len())
                        .any(|c| c == '\n');
                    let c = if matches!(act, Act::Untab) || multi {
                        edit::shift_lines(&self.text, sel, matches!(act, Act::Untab))
                    } else {
                        edit::tab(&self.text, sel.start)
                    };
                    self.apply(&ctx, &c);
                }
                Act::Type(ch) => {
                    let c = edit::typed(&self.text, sel.clone(), ch).unwrap_or(Change {
                        range: sel.clone(),
                        text: ch.to_string(),
                        select: sel.start + 1..sel.start + 1,
                    });
                    self.apply(&ctx, &c);
                    typed.push(ch);
                }
            }
        }

        // Highlighting, kept until the text changes.
        if self.spans.0 != self.version {
            self.spans = (self.version, highlight::spans(self.lang, &self.text));
        }
        let lines = self.lines().clone();
        let digits = lines.count().to_string().len().max(3);
        let gutter_cols = digits + 3;
        let gutter = Rect::from_min_max(
            area.min,
            Pos2::new(area.min.x + gutter_cols as f32 * CW, area.max.y),
        );
        let body = Rect::from_min_max(Pos2::new(gutter.max.x, area.min.y), area.max);
        ui.painter().rect_filled(area, 0.0, p.bg);

        // The layouter colours from the cached spans.
        let spans = self.spans.1.clone();
        let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, _wrap: f32| -> Arc<egui::Galley> {
            ui.fonts_mut(|f| f.layout_job(job(buf.as_str(), &spans, &p)))
        };

        let jump = self.jump.take();
        let quiet = std::mem::take(&mut self.jump_quiet);
        let follow = self.follow.take();
        if let Some(j) = &jump {
            self.set_cursor(&ctx, j.clone());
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
        let rows = (body.height() / CH).floor().max(1.0) as usize;
        let mut bg_idx = None;
        let mut te_out = None;
        egui::ScrollArea::both()
            .id_salt(self.id.with("scroll"))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                bg_idx = Some(ui.painter().add(Shape::Noop));
                let o = egui::TextEdit::multiline(&mut self.text)
                    .id(self.id)
                    .code_editor()
                    .lock_focus(true)
                    .frame(Frame::NONE)
                    .margin(Margin::symmetric(4, 0))
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .layouter(&mut layouter)
                    .show(ui);
                if let Some(j) = &jump {
                    let r = o
                        .galley
                        .pos_from_cursor(CCursor::new(j.start))
                        .translate(o.galley_pos.to_vec2());
                    ui.scroll_to_rect(
                        r.expand2(Vec2::new(4.0 * CW, 2.0 * CH)),
                        Some(Align::Center),
                    );
                }
                if let Some(at) = follow {
                    let r = o
                        .galley
                        .pos_from_cursor(CCursor::new(at))
                        .translate(o.galley_pos.to_vec2());
                    ui.scroll_to_rect(r.expand2(Vec2::new(2.0 * CW, 0.0)), None);
                }
                te_out = Some(o);
            });
        let Some(o) = te_out else { return out };
        let resp = o.response.response.clone();
        self.had_focus = resp.has_focus();
        if resp.changed() {
            self.changed();
        }
        let edited = self.version != before;
        if edited {
            self.mark = None;
        }
        let cursor = o.cursor_range.map(|r| r.primary.index.0).unwrap_or(0);
        let galley = o.galley.clone();
        let origin = o.galley_pos;
        let clip = body;
        let at = |idx: usize| {
            galley
                .pos_from_cursor(CCursor::new(idx))
                .translate(origin.to_vec2())
        };
        let cursor_line = lines.line_of(cursor.min(lines.len_chars()));
        // A row is CH rounded to whole pixels, so not quite CH: going by CH,
        // the numbers drift from their lines further down a long file.
        let row_h = galley.size().y / galley.rows.len().max(1) as f32;
        let first = (((clip.min.y - origin.y) / row_h).floor().max(0.0)) as usize;
        let last = ((((clip.max.y - origin.y) / row_h).ceil()) as usize).min(lines.count());
        let line_y = |l: usize| origin.y + l as f32 * row_h;

        // Behind the text: the cursor's line, the marked line, find hits.
        let mut bg: Vec<Shape> = Vec::new();
        let full = |l: usize, c: Color32| {
            Shape::rect_filled(
                Rect::from_min_size(
                    Pos2::new(clip.min.x, line_y(l)),
                    Vec2::new(clip.width().max(galley.size().x + 8.0), row_h),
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
            for h in edit::find_all(&self.text, &bar.query, bar.opts) {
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
        if let Some(i) = bg_idx {
            child.painter().set(i, Shape::Vec(bg));
        }

        let painter = ui.painter_at(clip);
        // The bracket matching the one by the cursor.
        if focused && let Some((a, b)) = edit::matching_bracket(&self.text, cursor) {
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

        // The gutter: numbers, and a mark on lines with something to say.
        let gp = ui.painter_at(gutter);
        let term = Term::new(gp.clone());
        term.fill(gutter, p.bg);
        for l in first..last {
            let y = line_y(l);
            let num = format!("{:>digits$}", l + 1);
            let ink = Ink::new(if l == cursor_line { p.fg } else { p.fg_faint });
            term.text(Pos2::new(gutter.min.x + CW, y), &num, ink);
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
                    Pos2::new(gutter.min.x + (digits + 1) as f32 * CW, y),
                    s,
                    Ink::new(c),
                );
            }
        }

        // ctrl+click: go to definition.
        if resp.clicked() && ui.input(|i| i.modifiers.command) {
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
        self.hover_card(&ctx, &p, &resp, &galley, origin, &lines, screen);
        self.context_menu(&ctx, &resp, &galley, origin);
        out
    }

    fn bar_submit(&mut self, ctx: &Context, back: bool, all: bool) {
        let Some(bar) = &self.bar else { return };
        let (mode, query, with, opts) = (bar.mode, bar.query.clone(), bar.with.clone(), bar.opts);
        let cursor = self.cursor(ctx).unwrap_or(0..0);
        let sel = bar.current.clone().unwrap_or(cursor);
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
                let hits = edit::find_all(&self.text, &query, opts);
                if hits.is_empty() {
                    return;
                }
                if mode == BarMode::Replace && all {
                    for h in hits.iter().rev() {
                        edit::apply(
                            &mut self.text,
                            &Change {
                                range: h.clone(),
                                text: with.clone(),
                                select: 0..0,
                            },
                        );
                    }
                    self.changed();
                    // The cursor stays near where it was, inside the new text.
                    self.set_cursor(ctx, sel.start..sel.start);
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
                    edit::apply(&mut self.text, &c);
                    self.changed();
                    let n = with.chars().count();
                    from = sel.start + n..sel.start + n;
                }
                let hits = edit::find_all(&self.text, &query, opts);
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
                    self.set_cursor(ctx, h.clone());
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
            self.accept(ctx, cursor);
            self.focus(ctx);
        }
    }

    /// The right-click menu. A right click outside the selection moves the
    /// cursor there first, as a left click would.
    fn context_menu(
        &mut self,
        ctx: &Context,
        resp: &egui::Response,
        galley: &egui::Galley,
        origin: Pos2,
    ) {
        use crate::tui::menubar::{Item as MItem, context_menu};
        let mut open = None;
        if resp.secondary_clicked()
            && let Some(ptr) = resp.interact_pointer_pos()
        {
            let idx = galley.cursor_from_pos(ptr - origin).index.0;
            let sel = self.cursor(ctx).unwrap_or(idx..idx);
            let inside = !sel.is_empty() && (sel.start..=sel.end).contains(&idx);
            if !inside {
                self.set_cursor(ctx, idx..idx);
            }
            ctx.memory_mut(|m| m.surrender_focus(self.id));
            self.menu_open = true;
            self.hover = None;
            let items = vec![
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
            self.queued = Some(match m {
                MenuAct::Cut => Act::Cut,
                MenuAct::Copy => Act::Copy,
                MenuAct::Paste => Act::Paste,
                MenuAct::Comment => Act::Comment,
                MenuAct::Indent => Act::Shift(false),
                MenuAct::Outdent => Act::Shift(true),
                MenuAct::Definition => Act::Definition,
                MenuAct::Find => Act::Bar(BarMode::Find),
            });
            ctx.request_repaint();
        }
    }

    /// The card for what the pointer rests on (or F1 asked about): problems
    /// there, then what the service says of the word.
    #[allow(clippy::too_many_arguments)]
    fn hover_card(
        &mut self,
        ctx: &Context,
        p: &Palette,
        resp: &egui::Response,
        galley: &egui::Galley,
        origin: Pos2,
        lines: &Lines,
        screen: Rect,
    ) {
        let pointer = ctx.pointer_hover_pos();
        // The pointer on a card that scrolls keeps it, to scroll it.
        let on_card = pointer.is_some_and(|p| card::over_card(ctx, p));
        let held = self
            .hover
            .as_ref()
            .filter(|h| h.pinned || on_card)
            .map(|h| (h.word.clone(), h.pinned));
        let (idx, near) = if let Some((word, pinned)) = held {
            // F1's card goes when the cursor leaves its word.
            let cursor = self.cursor(ctx).map(|r| r.end);
            if pinned && !on_card && cursor.is_none_or(|c| !(word.start..=word.end).contains(&c)) {
                self.hover = None;
                return;
            }
            (word.start, true)
        } else {
            let Some(ptr) = pointer.filter(|_| {
                resp.hovered() && self.popup.as_ref().is_none_or(|p| p.shown.is_empty())
            }) else {
                self.hover = None;
                return;
            };
            let rel = ptr - origin;
            let idx = galley.cursor_from_pos(rel).index.0;
            // Only over text, not the space past a line's end.
            let over = galley.pos_from_cursor(CCursor::new(idx));
            let near = (over.min.x - rel.x).abs() <= CW * 1.2
                && rel.y >= over.min.y
                && rel.y <= over.max.y;
            let idx = if over.min.x > rel.x {
                idx.saturating_sub(1)
            } else {
                idx
            };
            (idx, near)
        };
        let word = lines.word_at(idx);
        let diags: Vec<Diag> = self
            .diags
            .iter()
            .filter(|d| {
                let (s, e) = (lines.index(d.start), lines.index(d.end));
                idx >= s && idx <= e.max(s + 1)
            })
            .cloned()
            .collect();
        if !near || (word.is_empty() && diags.is_empty()) {
            self.hover = None;
            return;
        }
        let resting = ctx.input(|i| i.pointer.time_since_last_movement()) >= 0.35;
        if self.hover.as_ref().is_none_or(|h| h.word != word) {
            if !resting {
                ctx.request_repaint_after_secs(0.36);
                self.hover = None;
                return;
            }
            self.sync();
            let pos = lines.pos(idx);
            let req = if word.is_empty() {
                0
            } else {
                self.service.hover(pos)
            };
            self.hover = Some(HoverCard {
                req,
                word: word.clone(),
                markdown: None,
                pinned: false,
            });
        }
        let mut md = String::new();
        for d in &diags {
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
        if let Some(h) = self.hover.as_ref().and_then(|h| h.markdown.as_ref()) {
            if !md.is_empty() {
                md.push_str("---\n\n");
            }
            md.push_str(h);
        }
        if md.trim().is_empty() {
            return;
        }
        let card = card::layout(&md, 72, p);
        let r = galley
            .pos_from_cursor(CCursor::new(word.start.min(idx)))
            .translate(origin.to_vec2());
        card::paint(
            ctx,
            "hover",
            Pos2::new(r.min.x, r.max.y + 2.0),
            r.min.y - 2.0,
            &card,
            screen,
        );
    }
}

/// The text as a layout job, coloured by `spans`.
fn job(text: &str, spans: &[(Range<usize>, Kind)], p: &Palette) -> LayoutJob {
    let mut job = LayoutJob::default();
    let plain = Ink::new(p.fg).format(1.0);
    let mut chars = text
        .char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(text.len()));
    let mut byte_at = Vec::with_capacity(text.len() + 1);
    byte_at.extend(&mut chars);
    let b = |i: usize| byte_at[i.min(byte_at.len() - 1)];
    let mut done = 0;
    for (r, k) in spans {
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

/// The mark for a severity, so it isn't told by colour alone.
fn severity_glyph(s: Severity) -> &'static str {
    match s {
        Severity::Error => "*",
        Severity::Warning => "!",
        Severity::Info => "i",
        Severity::Hint => "·",
    }
}

fn severity_color(s: Severity, p: &Palette) -> Color32 {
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
/// then that parameter's doc and the function's.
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
    let mut md = String::new();
    if let Some(Some(d)) = sig.param_docs.get(sig.active) {
        md.push_str(d);
        md.push_str("\n\n");
    }
    if let Some(d) = &sig.doc {
        md.push_str(d);
    }
    if !md.trim().is_empty() {
        let w = shown.clamp(20, cols.min(72));
        out.push(vec![("─".repeat(w), Ink::new(p.border))]);
        out.extend(card::layout(&md, w, p));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::c::CService;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dlli-editor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn editor(path: &Path) -> Editor {
        Editor::open(path, Box::new(CService::new(8, None, Vec::new())))
    }

    #[test]
    fn autosave_waits_then_keeps_crlf() {
        let path = scratch("crlf.h");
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
        let path = scratch("keep.h");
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
