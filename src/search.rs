//! Search everything (ctrl+shift+f, Go › Search everything): exports,
//! imports, sections, resources, header fields and strings at once, ranked
//! by nucleo and grouped by kind. Names match fuzzily; strings, which are
//! many and mostly noise, match only as written (case aside). A million
//! strings take a few frames: the search goes a slice at a time, and takes
//! in new ones while the scan still finds them.

use std::time::{Duration, Instant};

use egui::{Context, Id, Key, Modifiers, Pos2, Rect, Stroke, Vec2};
use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32Str};

use crate::panels::{Nav, Sel, hex32, shown_name, size, thousands};
use crate::pe::model::PeDoc;
use crate::tui::grid::{CH, CW, Ink, STROKE_LIGHT, Span, Term, truncate, width};
use crate::tui::icons;
use crate::tui::input::input;
use crate::tui::list::{ListOpts, ListState, list};
use crate::tui::theme::pal;
use crate::tui::widgets::Dialog;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Export,
    Import,
    Section,
    Resource,
    Header,
    String,
}

const KINDS: [Kind; 6] = [
    Kind::Export,
    Kind::Import,
    Kind::Section,
    Kind::Resource,
    Kind::Header,
    Kind::String,
];

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Export => "Exports",
            Kind::Import => "Imports",
            Kind::Section => "Sections",
            Kind::Resource => "Resources",
            Kind::Header => "Headers",
            Kind::String => "Strings",
        }
    }
}

/// One thing that can be found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    Export(usize),
    Module(usize),
    Import(usize, usize),
    Section(usize),
    Resource(usize),
    Field(usize, usize),
    Str(usize),
}

impl Item {
    pub fn kind(self) -> Kind {
        match self {
            Item::Export(_) => Kind::Export,
            Item::Module(_) | Item::Import(..) => Kind::Import,
            Item::Section(_) => Kind::Section,
            Item::Resource(_) => Kind::Resource,
            Item::Field(..) => Kind::Header,
            Item::Str(_) => Kind::String,
        }
    }

    /// What it's found by, and shown as.
    pub fn text(self, doc: &PeDoc, demangle: bool) -> String {
        match self {
            Item::Export(i) => {
                let e = &doc.exports[i];
                let n = shown_name(e.name.as_deref(), e.demangled.as_deref(), demangle);
                if n.is_empty() {
                    format!("#{}", e.ordinal)
                } else {
                    n.to_owned()
                }
            }
            Item::Module(m) => doc.imports[m].name.clone(),
            Item::Import(m, f) => {
                let f = &doc.imports[m].functions[f];
                let n = shown_name(f.name.as_deref(), f.demangled.as_deref(), demangle);
                let n = if n.is_empty() {
                    format!("#{}", f.ordinal.unwrap_or_default())
                } else {
                    n.to_owned()
                };
                format!("{}!{n}", doc.imports[m].name)
            }
            Item::Section(i) => doc.sections[i].name.clone(),
            Item::Resource(i) => {
                let r = &doc.resources[i];
                format!("{} {}", r.kind, r.name)
            }
            Item::Field(g, f) => {
                let g = &doc.headers[g];
                format!("{}.{}", g.title, g.fields[f].name)
            }
            Item::Str(i) => doc.strings[i].text.clone(),
        }
    }

    /// A word on where it is, shown to the right.
    fn detail(self, doc: &PeDoc) -> String {
        match self {
            Item::Export(i) => {
                let e = &doc.exports[i];
                match (&e.forward, e.rva) {
                    (Some(f), _) => format!("→ {f}"),
                    (None, Some(r)) => format!("RVA {}", hex32(r)),
                    _ => String::new(),
                }
            }
            Item::Module(m) => {
                let n = doc.imports[m].functions.len();
                format!("{n} function{}", if n == 1 { "" } else { "s" })
            }
            Item::Import(m, f) => format!("IAT {}", hex32(doc.imports[m].functions[f].iat_rva)),
            Item::Section(i) => format!("RVA {}", hex32(doc.sections[i].va)),
            Item::Resource(i) => {
                let r = &doc.resources[i];
                format!("{} • {}", r.lang, size(r.size as usize))
            }
            Item::Field(g, f) => {
                let f = &doc.headers[g].fields[f];
                if f.note.is_empty() {
                    format!("{:X}", f.raw)
                } else {
                    f.note.clone()
                }
            }
            Item::Str(i) => format!("{:08X}", doc.strings[i].offset),
        }
    }

    pub fn nav(self) -> Nav {
        Nav::Reveal(match self {
            Item::Export(i) => Sel::Export(i),
            Item::Module(m) => Sel::Import(m, None),
            Item::Import(m, f) => Sel::Import(m, Some(f)),
            Item::Section(i) => Sel::Section(i),
            Item::Resource(i) => Sel::Resource(i),
            Item::Field(g, f) => Sel::Field(g, f),
            Item::Str(i) => Sel::Str(i),
        })
    }
}

/// Everything but the strings, which are searched by index as they come.
fn names(doc: &PeDoc) -> Vec<Item> {
    let mut out: Vec<Item> = (0..doc.exports.len()).map(Item::Export).collect();
    for (m, module) in doc.imports.iter().enumerate() {
        out.push(Item::Module(m));
        out.extend((0..module.functions.len()).map(|f| Item::Import(m, f)));
    }
    out.extend((0..doc.sections.len()).map(Item::Section));
    out.extend((0..doc.resources.len()).map(Item::Resource));
    for (g, group) in doc.headers.iter().enumerate() {
        out.extend((0..group.fields.len()).map(|f| Item::Field(g, f)));
    }
    out
}

/// Hits kept for each kind: the best of them, pruned as they come.
const KEEP: usize = 256;
/// Hits shown for each kind when more than one kind has some.
const PER_GROUP: usize = 6;

fn patterns(q: &str) -> (Pattern, Pattern) {
    (
        Pattern::parse(q, CaseMatching::Smart, Normalization::Smart),
        Pattern::new(
            q,
            CaseMatching::Smart,
            Normalization::Smart,
            AtomKind::Substring,
        ),
    )
}

#[derive(Default)]
pub struct Search {
    pub open: bool,
    query: String,
    list: ListState,
    just_opened: bool,
    /// Only this kind, with all its hits.
    scope: Option<Kind>,
    /// The list was reset: the selection goes to the first hit, not its heading,
    /// so enter right after typing goes to the best one.
    fresh: bool,
    /// What the hits are for: the file, the query and the demangle setting.
    key: Option<(u64, String, bool)>,
    items: Vec<Item>,
    /// How far through `items`, then the strings, it has got.
    cursor: usize,
    hits: [Vec<(u32, Item)>; 6],
    counts: [usize; 6],
    matcher: Matcher,
    buf: Vec<char>,
}

impl Search {
    fn reset_list(&mut self) {
        self.list = ListState::default();
        self.fresh = true;
    }

    pub fn show(&mut self) {
        self.open = true;
        self.just_opened = true;
        self.reset_list();
    }

    /// Starts over when the file, the query or demangling change.
    fn restart(&mut self, doc: &PeDoc, generation: u64, demangle: bool) {
        let key = (generation, self.query.trim().to_owned(), demangle);
        if self.key.as_ref() == Some(&key) {
            return;
        }
        if self.key.as_ref().is_none_or(|k| k.0 != generation) {
            self.items = names(doc);
        }
        self.key = Some(key);
        self.cursor = 0;
        self.hits = Default::default();
        self.counts = [0; 6];
        self.reset_list();
    }

    /// Searches for up to `budget`; true while there is more to search.
    pub fn step(&mut self, doc: &PeDoc, demangle: bool, budget: Duration) -> bool {
        let Some((_, q, _)) = &self.key else {
            return false;
        };
        if q.is_empty() {
            return false;
        }
        let (fuzzy, exact) = patterns(q);
        let total = self.items.len() + doc.strings.len();
        let t = Instant::now();
        while self.cursor < total {
            let (item, score) = if self.cursor < self.items.len() {
                let item = self.items[self.cursor];
                let text = item.text(doc, demangle);
                let s = fuzzy.score(Utf32Str::new(&text, &mut self.buf), &mut self.matcher);
                (item, s)
            } else {
                let i = self.cursor - self.items.len();
                let s = exact.score(
                    Utf32Str::new(&doc.strings[i].text, &mut self.buf),
                    &mut self.matcher,
                );
                (Item::Str(i), s)
            };
            if let Some(s) = score {
                let k = item.kind() as usize;
                self.counts[k] += 1;
                let hits = &mut self.hits[k];
                hits.push((s, item));
                if hits.len() >= KEEP * 4 {
                    hits.sort_by_key(|a| std::cmp::Reverse(a.0));
                    hits.truncate(KEEP);
                }
            }
            self.cursor += 1;
            if self.cursor.is_multiple_of(256) && t.elapsed() > budget {
                break;
            }
        }
        self.cursor < total || doc.scanning.is_some()
    }

    /// The hits of each kind, best first, and the kinds by their best hit.
    fn ranked(&mut self) -> Vec<Kind> {
        for h in &mut self.hits {
            h.sort_by_key(|a| std::cmp::Reverse(a.0));
            h.truncate(KEEP);
        }
        let mut kinds: Vec<Kind> = KINDS
            .into_iter()
            .filter(|&k| self.counts[k as usize] > 0)
            .collect();
        kinds.sort_by_key(|&k| std::cmp::Reverse(self.hits[k as usize][0].0));
        kinds
    }

    fn fraction(&self, doc: &PeDoc) -> f32 {
        let total = self.items.len() + doc.strings.len();
        let f = self.cursor as f32 / total.max(1) as f32;
        // While the scan goes on, the strings to come count too.
        doc.scanning.map_or(f, |s| f * s)
    }
}

#[derive(Clone, Copy)]
enum Row {
    Head(Kind),
    Hit(Kind, usize),
}

/// Draws the search while open. Returns where to go.
pub fn show(
    ctx: &Context,
    st: &mut Search,
    doc: &PeDoc,
    demangle: bool,
    generation: u64,
) -> Option<Nav> {
    if !st.open {
        return None;
    }
    let p = pal(ctx);
    st.restart(doc, generation, demangle);
    let pending = st.step(doc, demangle, Duration::from_millis(6));
    if pending {
        ctx.request_repaint();
    }
    let kinds = st.ranked();
    if st.scope.is_some_and(|k| !kinds.contains(&k)) {
        st.scope = None;
    }
    let mut rows = Vec::new();
    for &k in &kinds {
        if st.scope.is_some_and(|s| s != k) {
            continue;
        }
        let shown = if st.scope.is_some() || kinds.len() == 1 {
            KEEP
        } else {
            PER_GROUP
        };
        rows.push(Row::Head(k));
        let n = st.hits[k as usize].len().min(shown);
        rows.extend((0..n).map(|i| Row::Hit(k, i)));
    }

    // esc: the one kind first, then the query, then close. tab: one kind.
    let mut close = false;
    let (esc, tab) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::NONE, Key::Tab),
        )
    });
    if esc {
        if st.scope.is_some() {
            st.scope = None;
        } else if st.query.is_empty() {
            close = true;
        } else {
            st.query.clear();
        }
        st.reset_list();
    }
    if tab && !kinds.is_empty() {
        st.scope = match st.scope.and_then(|s| kinds.iter().position(|&k| k == s)) {
            None => Some(kinds[0]),
            Some(i) if i + 1 < kinds.len() => Some(kinds[i + 1]),
            Some(_) => None,
        };
        st.reset_list();
    }

    let mut chosen = None;
    let mut scope_to = None;
    let id = Id::unique("search");
    let out = Dialog::new(id, "Search everything")
        .icon(icons::SEARCH, pal(ctx).accent)
        .tight()
        .body(80, 20)
        .hints(&[("enter", "open"), ("esc", "close")])
        .show(ctx, |ui, inner| {
            let row0 = Rect::from_min_size(inner.min, Vec2::new(inner.width() - 18.0 * CW, CH));
            let focus =
                std::mem::take(&mut st.just_opened) || !ui.ctx().egui_wants_keyboard_input();
            let inp = input(
                ui,
                row0,
                id.with("q"),
                &mut st.query,
                "Exports, imports, strings, sections, resources…",
                "> ",
                focus,
            );
            let term = Term::new(ui.painter().clone());
            let found: usize = st.counts.iter().sum();
            let status = if st.query.trim().is_empty() {
                String::new()
            } else if pending {
                format!("searching {:.0}%", st.fraction(doc) * 100.0)
            } else {
                format!("{} found", thousands(found))
            };
            term.text_right(
                Pos2::new(inner.max.x, inner.min.y),
                &status,
                Ink::new(p.fg_muted),
            );
            term.hline(
                inner.min.x - CW,
                inner.max.x + CW,
                inner.min.y + CH,
                Stroke::new(STROKE_LIGHT, p.border),
            );
            let foot_y = inner.max.y - CH;
            let hint = match st.scope {
                Some(k) => format!(
                    "Only {}. tab: the next kind · esc: every kind",
                    k.label().to_lowercase()
                ),
                None => "enter: go there · tab: one kind, all its hits · esc: close".to_owned(),
            };
            term.text(Pos2::new(inner.min.x, foot_y), &hint, Ink::new(p.fg_muted));
            let body = Rect::from_min_max(
                inner.min + Vec2::new(-CW, 2.0 * CH),
                Pos2::new(inner.max.x + CW, foot_y - CH),
            );
            if rows.is_empty() {
                let msg = if st.query.trim().is_empty() {
                    "Names match loosely (crtfl finds CreateFileW); strings as written."
                } else if pending {
                    "Searching…"
                } else {
                    "Nothing matches."
                };
                term.text(body.min + Vec2::new(CW, 0.0), msg, Ink::new(p.fg_muted));
                return;
            }
            let n = rows.len();
            let visible = (body.height() / CH) as usize;
            if std::mem::take(&mut st.fresh) && n > 1 {
                st.list.selected = 1;
            }
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::CTRL, Key::N) || i.consume_key(Modifiers::CTRL, Key::J)
                {
                    st.list.select(st.list.selected + 1, n, visible);
                }
                if i.consume_key(Modifiers::CTRL, Key::P) || i.consume_key(Modifiers::CTRL, Key::K)
                {
                    st.list
                        .select(st.list.selected.saturating_sub(1), n, visible);
                }
            });
            let (fuzzy, exact) = patterns(st.query.trim());
            let mut idx = Vec::new();
            let opts = ListOpts::new(ui, id.with("list"))
                .focused(true)
                .no_stagger();
            let lo = list(ui, body, n, &mut st.list, opts, |t, r, rs| {
                let base = if rs.lit { p.selection_fg } else { p.fg };
                let muted = if rs.lit { p.selection_fg } else { p.fg_muted };
                match rows[rs.index] {
                    Row::Head(k) => {
                        let label = k.label();
                        let x = t.text(
                            Pos2::new(r.min.x + CW, r.min.y),
                            label,
                            Ink::new(if rs.lit { p.selection_fg } else { p.accent }).bold(),
                        );
                        let count = st.counts[k as usize];
                        let kept = st.hits[k as usize].len();
                        let shown = rows
                            .iter()
                            .filter(|r| matches!(r, Row::Hit(h, _) if *h == k))
                            .count();
                        let more = if count > shown {
                            if kept > shown {
                                format!("  {}, tab for more", thousands(count))
                            } else {
                                format!("  {}, the best {shown} shown", thousands(count))
                            }
                        } else {
                            format!("  {}", thousands(count))
                        };
                        t.text(Pos2::new(x, r.min.y), &more, Ink::new(muted));
                    }
                    Row::Hit(k, i) => {
                        let item = st.hits[k as usize][i].1;
                        let text = item.text(doc, demangle);
                        let detail = truncate(&item.detail(doc), 28);
                        let room = ((r.width() / CW) as usize).saturating_sub(width(&detail) + 6);
                        let shown = truncate(&text, room);
                        idx.clear();
                        let pat = if k == Kind::String { &exact } else { &fuzzy };
                        pat.indices(Utf32Str::new(&text, &mut st.buf), &mut st.matcher, &mut idx);
                        let mut x = r.min.x + 3.0 * CW;
                        for (ci, ch) in shown.chars().enumerate() {
                            let s = ch.to_string();
                            let ink = if idx.contains(&(ci as u32)) {
                                Ink::new(if rs.lit { p.selection_fg } else { p.highlight }).bold()
                            } else {
                                Ink::new(base)
                            };
                            let span: [Span; 1] = [(&s, ink)];
                            x = t.spans(Pos2::new(x, r.min.y), &span);
                        }
                        t.text_right(Pos2::new(r.max.x - CW, r.min.y), &detail, Ink::new(muted));
                    }
                }
            });
            let pick = if inp.submitted {
                Some(st.list.selected)
            } else {
                lo.activated.or(lo.clicked)
            };
            match pick.and_then(|i| rows.get(i)) {
                Some(Row::Hit(k, i)) => chosen = Some(st.hits[*k as usize][*i].1.nav()),
                Some(Row::Head(k)) => scope_to = Some(*k),
                None => {}
            }
        });
    if let Some(k) = scope_to {
        st.scope = if st.scope == Some(k) { None } else { Some(k) };
        st.reset_list();
        st.just_opened = true;
    }
    if out.close || close || chosen.is_some() {
        st.open = false;
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kernel32() -> PeDoc {
        let path = std::path::Path::new(r"C:\Windows\System32\kernel32.dll");
        let mut doc = crate::pe::parse::load(path).expect("kernel32 parses");
        crate::pe::parse::scan_now(&mut doc);
        doc
    }

    fn search(doc: &PeDoc, q: &str) -> Search {
        let mut s = Search {
            query: q.to_owned(),
            ..Default::default()
        };
        s.restart(doc, 1, true);
        while s.step(doc, true, Duration::from_secs(60)) {}
        s.ranked();
        s
    }

    #[test]
    fn finds_names_loosely_and_ranks_them() {
        let doc = kernel32();
        let s = search(&doc, "crtfilew");
        let exports = &s.hits[Kind::Export as usize];
        assert!(!exports.is_empty());
        let best = exports[0].1.text(&doc, true);
        assert_eq!(best, "CreateFileW", "best was {best}");
    }

    #[test]
    fn strings_match_only_as_written() {
        let doc = kernel32();
        let s = search(&doc, "crtfilew");
        assert_eq!(s.counts[Kind::String as usize], 0);
        let s = search(&doc, "kernelbase");
        assert!(s.counts[Kind::String as usize] > 0);
        for (_, it) in &s.hits[Kind::String as usize] {
            let t = it.text(&doc, true).to_lowercase();
            assert!(t.contains("kernelbase"), "{t}");
        }
    }

    #[test]
    fn imports_by_module_and_name() {
        let doc = kernel32();
        let s = search(&doc, "ntdll!ntclose");
        let hits = &s.hits[Kind::Import as usize];
        assert!(
            hits.iter().any(|(_, it)| it
                .text(&doc, true)
                .eq_ignore_ascii_case("ntdll.dll!NtClose")),
            "{:?}",
            hits.iter()
                .map(|(_, it)| it.text(&doc, true))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn an_empty_query_finds_nothing() {
        let doc = kernel32();
        let s = search(&doc, "  ");
        assert_eq!(s.counts.iter().sum::<usize>(), 0);
    }
}
