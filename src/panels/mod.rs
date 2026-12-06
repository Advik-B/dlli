//! The dock panels. Each draws one view of the open file into a rect.

use std::collections::HashSet;

use egui::{Id, Key, Modifiers, Pos2, Rect, Ui, Vec2};
use serde::{Deserialize, Serialize};

use crate::pe::PeDoc;
use crate::pe::deps::{DepCache, Resolved};
use crate::tui::dock::{BodyOut, Panel};
use crate::tui::frame::Seek;
use crate::tui::grid::{CH, CW, Ink, Term};
use crate::tui::input::input;
use crate::tui::list::ListState;
use crate::tui::theme::pal;
use crate::tui::widgets::{Level, skeleton};

pub mod deps;
pub mod details;
pub mod exports;
pub mod headers;
pub mod hex;
pub mod imports;
pub mod log;
pub mod overview;
pub mod preview;
pub mod resources;
pub mod sections;
pub mod sheet;
pub mod strings;
pub mod structure;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PanelId {
    Structure,
    Dependencies,
    Overview,
    Headers,
    Sections,
    Exports,
    Imports,
    Resources,
    Hex,
    Details,
    Strings,
    Log,
}

impl PanelId {
    pub const ALL: [PanelId; 12] = [
        PanelId::Overview,
        PanelId::Headers,
        PanelId::Sections,
        PanelId::Exports,
        PanelId::Imports,
        PanelId::Resources,
        PanelId::Hex,
        PanelId::Structure,
        PanelId::Dependencies,
        PanelId::Details,
        PanelId::Strings,
        PanelId::Log,
    ];

    /// Where it goes when reopened from the View menu.
    pub fn home(self) -> crate::tui::dock::Side {
        use crate::tui::dock::Side;
        match self {
            PanelId::Structure | PanelId::Dependencies => Side::Left,
            PanelId::Details => Side::Right,
            PanelId::Strings | PanelId::Log => Side::Bottom,
            _ => Side::Center,
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            PanelId::Overview => "alt+1",
            PanelId::Headers => "alt+2",
            PanelId::Sections => "alt+3",
            PanelId::Exports => "alt+4",
            PanelId::Imports => "alt+5",
            PanelId::Resources => "alt+6",
            PanelId::Hex => "alt+7",
            _ => "",
        }
    }
}

impl Panel for PanelId {
    fn title(self) -> &'static str {
        match self {
            PanelId::Structure => "Structure",
            PanelId::Dependencies => "Dependencies",
            PanelId::Overview => "Overview",
            PanelId::Headers => "Headers",
            PanelId::Sections => "Sections",
            PanelId::Exports => "Exports",
            PanelId::Imports => "Imports",
            PanelId::Resources => "Resources",
            PanelId::Hex => "Hex",
            PanelId::Details => "Details",
            PanelId::Strings => "Strings",
            PanelId::Log => "Log",
        }
    }
    fn closable(self) -> bool {
        self != PanelId::Overview
    }
    /// The same icons as the Structure tree's.
    fn icon(self) -> Option<char> {
        use crate::tui::icons::*;
        Some(match self {
            PanelId::Structure => WORKFLOW,
            PanelId::Dependencies => FILE_BINARY,
            PanelId::Overview => INFO,
            PanelId::Headers => HASH,
            PanelId::Sections => DATABASE,
            PanelId::Exports => PACKAGE,
            PanelId::Imports => LINK,
            PanelId::Resources => MEDIA,
            PanelId::Hex => CODE,
            PanelId::Details => SEARCH,
            PanelId::Strings => TAG,
            PanelId::Log => LOG,
        })
    }
}

/// What is selected anywhere; the Details panel describes it.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Sel {
    #[default]
    None,
    Field(usize, usize),
    DataDir(usize),
    Section(usize),
    Export(usize),
    Import(usize, Option<usize>),
    Resource(usize),
    Str(usize),
    Byte(usize),
    Dep(String, Resolved),
}

/// Requests a panel makes of the app, handled after the dock is drawn.
#[derive(Clone, Debug)]
pub enum Nav {
    Show(PanelId),
    /// Put the hex cursor on a file offset and show the Hex panel.
    Hex(usize),
    /// Select something in its own panel and show that panel.
    Reveal(Sel),
    /// Call this export (an index into the exports) in the Call window.
    Call(usize),
    /// Ask where to save these bytes (a suggested file name), and save them.
    Save {
        name: String,
        bytes: Vec<u8>,
    },
}

/// A list with a filter field on top.
#[derive(Default)]
pub struct Filtered {
    pub filter: String,
    pub list: ListState,
    pub rows: Vec<usize>,
    key: Option<(u64, String, bool)>,
    pub focus_filter: bool,
    /// `refresh_more`: rows up to here have been tested.
    tested: usize,
    /// An item to select once the rows are back (see `reveal`).
    pending: Option<usize>,
}

impl Filtered {
    /// Clears the filter and selects item `i` once the rows have it again.
    pub fn reveal(&mut self, i: usize) {
        self.filter.clear();
        self.pending = Some(i);
    }

    /// Puts the selection on the item `reveal` asked for, when it's in the
    /// rows; `done` when they are all there, so one that isn't is let go.
    /// True when it moved the selection.
    pub fn take_reveal(&mut self, visible: usize, done: bool) -> bool {
        let Some(i) = self.pending else {
            return false;
        };
        match self.rows.binary_search(&i) {
            Ok(at) => {
                self.list.center_on(at, self.rows.len(), visible);
                self.pending = None;
                true
            }
            Err(_) => {
                if done {
                    self.pending = None;
                }
                false
            }
        }
    }

    /// Recomputes `rows` when the document, the filter or `flag` change.
    /// True when the filter changed, which puts the highlight back on top.
    pub fn refresh(
        &mut self,
        generation: u64,
        flag: bool,
        n: usize,
        matches: impl Fn(usize, &str) -> bool,
    ) -> bool {
        let key = (generation, self.filter.to_lowercase(), flag);
        if self.key.as_ref() == Some(&key) {
            return false;
        }
        let q = key.1.clone();
        self.rows = (0..n).filter(|&i| q.is_empty() || matches(i, &q)).collect();
        let refiltered = self
            .key
            .as_ref()
            .is_some_and(|k| k.0 == generation && k.1 != q);
        if self
            .key
            .as_ref()
            .is_some_and(|k| k.0 != generation || k.1 != q)
        {
            self.list = ListState::default();
        }
        self.key = Some(key);
        refiltered
    }

    /// `refresh` for a long list that grows while it's shown (the strings,
    /// as the scan finds them): rows are tested as they come, and a new
    /// filter goes through them a few milliseconds a frame rather than all
    /// at once. Returns (the filter changed, rows still to test).
    pub fn refresh_more(
        &mut self,
        generation: u64,
        n: usize,
        matches: impl Fn(usize, &str) -> bool,
    ) -> (bool, bool) {
        const BUDGET: std::time::Duration = std::time::Duration::from_millis(6);
        let key = (generation, self.filter.to_lowercase(), false);
        let mut refiltered = false;
        if self.key.as_ref() != Some(&key) {
            refiltered = self
                .key
                .as_ref()
                .is_some_and(|k| k.0 == generation && k.1 != key.1);
            if self.key.is_some() {
                self.list = ListState::default();
            }
            self.rows.clear();
            self.tested = 0;
            self.key = Some(key);
        }
        let Some((_, q, _)) = &self.key else {
            return (refiltered, false);
        };
        if q.is_empty() {
            self.rows.extend(self.tested..n);
            self.tested = n;
            return (refiltered, false);
        }
        let t = std::time::Instant::now();
        while self.tested < n {
            let end = (self.tested + 4096).min(n);
            self.rows
                .extend((self.tested..end).filter(|&i| matches(i, q)));
            self.tested = end;
            if t.elapsed() > BUDGET {
                break;
            }
        }
        (refiltered, self.tested < n)
    }
}

#[derive(Default)]
pub struct TreeView {
    pub filter: String,
    pub list: ListState,
    pub open: HashSet<String>,
    pub focus_filter: bool,
    /// The filter as last drawn, to notice when it changes.
    pub seen_filter: String,
}

#[derive(Default)]
pub struct HexView {
    pub list: ListState,
    pub col: usize,
    /// Bytes a row as last drawn (16, or 8 when narrow); 0 before then.
    pub per: usize,
}

impl HexView {
    pub fn per(&self) -> usize {
        if self.per == 0 { 16 } else { self.per }
    }
    pub fn offset(&self) -> usize {
        self.list.selected * self.per() + self.col
    }
}

#[derive(Default)]
pub struct Views {
    pub overview_top: usize,
    pub headers: ListState,
    pub sections: ListState,
    pub exports: Filtered,
    pub imports: TreeView,
    pub resources: TreeView,
    pub resource_preview: ListState,
    pub previews: preview::Previews,
    pub hex: HexView,
    pub strings: Filtered,
    pub log: ListState,
    /// Log lines when it was last drawn: the selection follows new ones
    /// only if it was on the last of those.
    pub log_seen: usize,
    pub structure: TreeView,
    pub deps: TreeView,
    pub details_top: usize,
    /// The selection Details last showed, so a new one starts at the top.
    pub details_key: u64,
}

pub struct LogLine {
    pub level: Level,
    pub text: String,
}

/// Everything a panel may read or change.
pub struct Cx<'a> {
    pub doc: Option<&'a PeDoc>,
    pub loading: bool,
    /// Changes with each loaded file; restarts the stagger.
    pub generation: u64,
    pub focused: bool,
    pub views: &'a mut Views,
    pub sel: &'a mut Sel,
    pub nav: &'a mut Vec<Nav>,
    pub demangle: bool,
    /// Tab was pressed and this panel has focus (egui never sees it).
    pub tab: bool,
    pub isolate_previews: bool,
    pub deps: Option<&'a DepCache>,
    pub log: &'a [LogLine],
    /// The scroll bar on the panel's frame was used: where to scroll to.
    pub seek: Option<Seek>,
}

impl Cx<'_> {
    pub fn id(&self, panel: PanelId) -> Id {
        Id::unique(("panel", panel))
    }
}

pub fn ui(ui: &mut Ui, panel: PanelId, rect: Rect, cx: &mut Cx) -> BodyOut {
    if panel == PanelId::Log {
        return log::ui(ui, rect, cx);
    }
    if cx.loading {
        let term = Term::new(ui.painter().clone());
        skeleton(&term, ui.ctx(), rect.shrink2(Vec2::new(CW, CH)), 5);
        return BodyOut::default();
    }
    let Some(doc) = cx.doc else {
        let p = pal(ui.ctx());
        Term::new(ui.painter().clone()).text_center(rect, "Nothing open.", Ink::new(p.fg_muted));
        return BodyOut::default();
    };
    match panel {
        PanelId::Overview => overview::ui(ui, rect, doc, cx),
        PanelId::Headers => headers::ui(ui, rect, doc, cx),
        PanelId::Sections => sections::ui(ui, rect, doc, cx),
        PanelId::Exports => exports::ui(ui, rect, doc, cx),
        PanelId::Imports => imports::ui(ui, rect, doc, cx),
        PanelId::Resources => resources::ui(ui, rect, doc, cx),
        PanelId::Hex => hex::ui(ui, rect, doc, cx),
        PanelId::Details => details::ui(ui, rect, doc, cx),
        PanelId::Strings => strings::ui(ui, rect, doc, cx),
        PanelId::Structure => structure::ui(ui, rect, doc, cx),
        PanelId::Dependencies => deps::ui(ui, rect, doc, cx),
        PanelId::Log => unreachable!(),
    }
}

// --- shared helpers ----------------------------------------------------------

/// A filter row: `/ ` prompt, the field, and a count at the right. Returns the rect below it.
/// `/` focuses it when the panel has focus; Escape clears it.
pub fn filter_row(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    filter: &mut String,
    focus: &mut bool,
    focused: bool,
    count: &str,
) -> Rect {
    let p = pal(ui.ctx());
    let row = Rect::from_min_size(
        rect.min + Vec2::new(CW, 0.0),
        Vec2::new(rect.width() - CW, CH),
    );
    let typing = ui.ctx().egui_wants_keyboard_input();
    if focused && !typing && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Slash)) {
        *focus = true;
    }
    let count_w = (count.chars().count() + 1) as f32 * CW;
    let field = Rect::from_min_max(row.min, Pos2::new(row.max.x - count_w, row.max.y));
    let out = input(ui, field, id, filter, "filter", "/ ", std::mem::take(focus));
    if out.cancelled {
        filter.clear();
        out.response.surrender_focus();
    }
    if out.submitted {
        out.response.surrender_focus();
        // Enter leaves the field; the list below mustn't take it as "open this row".
        ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    }
    Term::new(ui.painter().clone()).text_right(
        Pos2::new(rect.max.x - CW, row.min.y),
        count,
        Ink::new(p.fg_muted),
    );
    Rect::from_min_max(Pos2::new(rect.min.x, rect.min.y + CH), rect.max)
}

pub fn hex32(v: u32) -> String {
    format!("{v:08X}")
}

pub fn hex_sized(v: u64, bytes: u8) -> String {
    match bytes {
        1 => format!("{v:02X}"),
        2 => format!("{v:04X}"),
        8 => format!("{v:016X}"),
        _ => format!("{v:08X}"),
    }
}

/// `1,234,567`
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `1.2 MB`
pub fn size(n: usize) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

/// The export or import name to show, demangled when asked and possible.
pub fn shown_name<'a>(
    name: Option<&'a str>,
    demangled: Option<&'a str>,
    demangle: bool,
) -> &'a str {
    match (demangle, demangled, name) {
        (true, Some(d), _) => d,
        (_, _, Some(n)) => n,
        _ => "",
    }
}

/// What an empty list says: there's nothing of `what`, or nothing matches.
pub fn no_rows(ui: &Ui, body: Rect, filter: &str, what: &str) {
    let p = pal(ui.ctx());
    let text = if filter.is_empty() {
        format!("No {what}.")
    } else {
        format!("No matches for \u{201c}{}\u{201d}.", filter.trim())
    };
    let room = (body.width() / CW) as usize;
    Term::new(ui.painter().clone()).text_center(
        body,
        &crate::tui::grid::truncate(&text, room.saturating_sub(2)),
        Ink::new(p.fg_muted),
    );
}
/// What a row's right-click menu can do.
#[derive(Clone)]
pub enum RowAct {
    Copy(String),
    Hex(usize),
    Nav(Nav),
    Table(TableAct),
}

/// What a table's menu can do with the table, for the panel to carry out
/// (it knows the cells): see `table_act`.
#[derive(Clone, Copy, Debug)]
pub enum TableAct {
    /// Copy this row, its cells split by tabs.
    Row(usize),
    Markdown,
    Csv,
}

/// Whether a panel's row menu is open, so its list leaves the keys alone.
pub fn row_menu_open(ui: &Ui, id: Id) -> bool {
    crate::tui::menubar::context_menu_open::<RowAct>(ui.ctx(), id.with("menu"))
}

/// A row's right-click menu: `items` says what row `i` offers. A table (`table`:
/// how many rows it shows) adds Copy row, Copy table as Markdown and Save table
/// as CSV, which come back for `table_act`.
pub fn row_menu(
    ui: &Ui,
    id: Id,
    secondary: Option<usize>,
    items: impl FnOnce(usize) -> Vec<(String, RowAct)>,
    nav: &mut Vec<Nav>,
    table: Option<usize>,
) -> Option<TableAct> {
    use crate::tui::menubar::{Item, context_menu};
    let open = secondary
        .zip(ui.ctx().pointer_interact_pos())
        .map(|(i, at)| {
            let mut items = items(i)
                .into_iter()
                .map(|(label, act)| Item::new(label, act))
                .collect::<Vec<_>>();
            if let Some(n) = table {
                if !items.is_empty() {
                    items.push(Item::Separator);
                }
                let rows = if n == 1 {
                    "1 row".to_owned()
                } else {
                    format!("{} rows", thousands(n))
                };
                items.extend([
                    Item::new("Copy row", RowAct::Table(TableAct::Row(i))),
                    Item::new(
                        format!("Copy table as Markdown ({rows})"),
                        RowAct::Table(TableAct::Markdown),
                    ),
                    Item::new("Save table as CSV…", RowAct::Table(TableAct::Csv)),
                ]);
            }
            (at, items)
        })
        .filter(|(_, items)| !items.is_empty());
    match context_menu(ui.ctx(), id, open) {
        Some(RowAct::Copy(s)) => ui.ctx().copy_text(s),
        Some(RowAct::Hex(off)) => nav.push(Nav::Hex(off)),
        Some(RowAct::Nav(n)) => nav.push(n),
        Some(RowAct::Table(t)) => return Some(t),
        None => {}
    }
    None
}

/// Carries out what a table's menu asked. `sheet(only)` gives the table's
/// text: of row `only`, or of every row it shows. `what` names the table in
/// the suggested file name ("kernel32 exports.csv").
pub fn table_act(
    ui: &Ui,
    act: Option<TableAct>,
    doc: &PeDoc,
    what: &str,
    nav: &mut Vec<Nav>,
    sheet: impl Fn(Option<usize>) -> sheet::Sheet,
) {
    match act {
        Some(TableAct::Row(i)) => {
            if let Some(row) = sheet(Some(i)).rows.first() {
                ui.ctx().copy_text(sheet::Sheet::tsv(row));
            }
        }
        Some(TableAct::Markdown) => ui.ctx().copy_text(sheet(None).markdown()),
        Some(TableAct::Csv) => {
            let stem = doc.path.file_stem().unwrap_or_default().to_string_lossy();
            nav.push(Nav::Save {
                name: format!("{stem} {what}.csv"),
                bytes: sheet(None).csv(),
            });
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(12), "12");
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1536), "1.5 KB");
    }

    #[test]
    fn filtered_refreshes_on_change() {
        let mut f = Filtered::default();
        f.refresh(1, false, 5, |_, _| true);
        assert_eq!(f.rows.len(), 5);
        f.filter = "x".into();
        f.refresh(1, false, 5, |i, _| i % 2 == 0);
        assert_eq!(f.rows, vec![0, 2, 4]);
    }
}
