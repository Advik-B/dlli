//! `decls\<file>.h` filled in from the start: every export's prototype
//! from the best source there is (the PDB, Windows metadata, the mangled
//! C++ name, its machine code, or a guess), the types they use, grouped by
//! where each came from, ready to edit.
//!
//! Each prototype dlli writes ends in a mark: `// dlli:winmd 3f9a1c`, its
//! source and a check of the line. While a line is as dlli wrote it, it
//! follows its source (a newer PDB or metadata wins, and the Call window
//! says where it came from) and [`refresh`] may rewrite it. Edit the line,
//! or take the mark off, and it's yours: a declaration like any other.
//!
//! A prototype from Windows metadata gets Microsoft's docs in a doc comment
//! above it, and its mark a check of that comment too: `// dlli:winmd
//! 3f9a1c doc:07be42`. While the comment is as dlli wrote it, newer docs
//! replace it. Edit it and it's yours; delete it and it stays deleted.
//!
//! The types the prototypes use go first, in a block whose heading is
//! marked with its length and a check: `/* Types */ // dlli:types 1524
//! 3f9a1c`. While it's as dlli wrote it, [`refresh`] writes it again from
//! the sources (as a new header would have it), so a fix to how types are
//! written, or a type a newer source needs, reaches it.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::{Source, Sources, candidates, template_header};
use crate::ctype::cdef;
use crate::ctype::cparse::{self, Mode};
use crate::ctype::{Sig, Type, TypeDb};
use crate::pe::{Export, PeDoc};

/// How far a run of the generator has got, shared with whoever shows it;
/// `cancel` stops it early.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub cancel: AtomicBool,
}

impl Progress {
    fn start(&self, total: usize) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    /// One more done; false once it's been cancelled.
    fn step(&self) -> bool {
        self.done.fetch_add(1, Ordering::Relaxed);
        !self.cancel.load(Ordering::Relaxed)
    }

    /// (done, total)
    pub fn get(&self) -> (usize, usize) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }
}

/// What starts a mark.
const MARK: &str = "// dlli:";

/// The heading of the block of types.
pub const TYPES: &str = "/* Types */";

/// The groups' headings, in the order they're written: what the
/// declarations under each came from.
const GROUPS: [&str; 5] = [
    "From its PDB",
    "From Windows metadata",
    "From the C++ (mangled) names",
    "Read from its machine code: check these",
    "Guessed: nothing says what these take. Check them",
];

/// `line` is a group's heading.
pub fn is_group_heading(line: &str) -> bool {
    let line = line.trim_end();
    GROUPS.iter().any(|h| {
        line.strip_prefix("/* ")
            .and_then(|l| l.strip_suffix(" */"))
            .is_some_and(|l| l == *h)
    })
}

/// The headings with a line right under them, not a blank one. A comment
/// right above a declaration is its doc, so a blank line goes between.
fn tight_headings(all: &[&str]) -> Vec<usize> {
    all.windows(2)
        .enumerate()
        .filter(|(_, w)| is_group_heading(w[0]) && !w[1].trim().is_empty())
        .map(|(k, _)| k)
        .collect()
}

/// The heading for a block of `types` (its lines, without the last
/// newline): `/* Types */ // dlli:types <lines> <check>`.
fn types_heading(types: &str) -> String {
    let n = if types.is_empty() {
        0
    } else {
        types.lines().count()
    };
    format!("{TYPES} {MARK}types {n} {:06x}", check(types))
}

fn tag(s: Source) -> &'static str {
    match s {
        Source::Decl => "decl",
        Source::Pdb => "pdb",
        Source::Winmd => "winmd",
        Source::Mangled => "mangled",
        Source::Code => "code",
        Source::Guess => "guess",
    }
}

fn from_tag(s: &str) -> Option<Source> {
    Some(match s {
        "pdb" => Source::Pdb,
        "winmd" => Source::Winmd,
        "mangled" => Source::Mangled,
        "code" => Source::Code,
        "guess" => Source::Guess,
        _ => return None,
    })
}

/// A check of a prototype's text (FNV-1a, spaces left out), so an edit to
/// the line shows. Spacing doesn't count.
fn check(proto: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in proto.bytes().filter(|b| !b.is_ascii_whitespace()) {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h & 0xff_ffff
}

/// A prototype as dlli writes it: `proto; // dlli:<source> <check>`.
fn marked(proto: &str, source: Source) -> String {
    marked_doc(proto, source, None)
}

/// The same, with the check of the doc comment dlli wrote above it:
/// `proto; // dlli:<source> <check> doc:<check>`.
fn marked_doc(proto: &str, source: Source, doc: Option<u32>) -> String {
    let doc = doc.map(|d| format!(" doc:{d:06x}")).unwrap_or_default();
    format!("{proto} {MARK}{} {:06x}{doc}", tag(source), check(proto))
}

/// The function a prototype declares: the name before its first `(`.
fn declared_name(proto: &str) -> Option<&str> {
    let head = &proto[..proto.find('(')?];
    let end = head.trim_end();
    let start = end
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    let name = &end[start..];
    (!name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit())).then_some(name)
}

/// A marked line, as dlli wrote it.
struct Mark<'a> {
    proto: &'a str,
    /// The function it declares.
    name: &'a str,
    source: Source,
    /// The check of the doc comment dlli wrote above it, if it wrote one.
    doc: Option<u32>,
}

/// `line`'s mark; None if it has none or the line was changed since.
fn unedited_line(line: &str) -> Option<Mark<'_>> {
    let at = line.find(MARK)?;
    let proto = line[..at].trim();
    let mut rest = line[at + MARK.len()..].split_whitespace();
    let source = from_tag(rest.next()?)?;
    let sum = u32::from_str_radix(rest.next()?, 16).ok()?;
    if check(proto) != sum {
        return None;
    }
    let doc = rest
        .next()
        .and_then(|d| d.strip_prefix("doc:"))
        .and_then(|d| u32::from_str_radix(d, 16).ok());
    Some(Mark {
        proto,
        name: declared_name(proto)?,
        source,
        doc,
    })
}

/// The functions in `text` that dlli wrote and nobody has changed since,
/// and where it had them from.
pub fn unedited(text: &str) -> HashMap<String, Source> {
    text.lines()
        .filter_map(unedited_line)
        .map(|m| (m.name.to_owned(), m.source))
        .collect()
}

/// The name an export is declared by: undecorated (`_Foo@8` is `Foo`), a
/// C++ function by its own name. None when it can't be declared by name:
/// an ordinal-only export, a forward, an empty slot.
pub fn declared_as(e: &Export) -> Option<String> {
    let raw = e.name.as_ref()?;
    if e.forward.is_some() || e.rva.is_none() {
        return None;
    }
    let name = candidates(raw, e.demangled.as_deref()).pop()?;
    let ident = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    ident.then_some(name)
}

/// The exports `db` doesn't declare, by any of the names they go by.
pub fn undeclared(doc: &PeDoc, db: &TypeDb) -> Vec<usize> {
    let mut seen = HashSet::new();
    (0..doc.exports.len())
        .filter(|&i| {
            let e = &doc.exports[i];
            let Some(name) = declared_as(e) else {
                return false;
            };
            let raw = e.name.as_deref().unwrap_or_default();
            let known = candidates(raw, e.demangled.as_deref())
                .iter()
                .any(|n| db.funcs.contains_key(n));
            !known && seen.insert(name)
        })
        .collect()
}

/// Prototypes for exports `which`, in groups by source, with the types they
/// need that `base` hasn't got: text to append to a header read into `base`.
/// None when cancelled.
fn body(
    doc: &PeDoc,
    sources: &Sources,
    base: &TypeDb,
    which: &[usize],
    progress: &Progress,
) -> Option<String> {
    progress.start(which.len());
    let mut db = base.clone();
    // [PDB, winmd, mangled, code, guess]: (name, line).
    let mut groups: [Vec<(String, String)>; 5] = Default::default();
    for &i in which {
        if !progress.step() {
            return None;
        }
        let Some((name, sig, source)) = declare(doc, sources, &mut db, &doc.exports[i]) else {
            continue;
        };
        let proto = format!("{};", db.prototype(&sig));
        let line = match docs_for(&sig, source) {
            // A blank line, its docs, then it.
            Some(c) => format!("\n{c}{}", marked_doc(&proto, source, Some(check(&c)))),
            None => marked(&proto, source),
        };
        let k = match source {
            Source::Pdb => 0,
            Source::Winmd => 1,
            Source::Mangled => 2,
            Source::Code => 3,
            _ => 4,
        };
        groups[k].push((name, line));
    }
    let mut out = String::new();
    let types = cdef::c_types(&db, base);
    if !types.is_empty() {
        let _ = write!(
            out,
            "\n{}\n{types}",
            types_heading(types.trim_end_matches('\n'))
        );
    }
    for (g, head) in groups.iter_mut().zip(GROUPS) {
        if g.is_empty() {
            continue;
        }
        g.sort();
        let _ = write!(out, "\n/* {head} */\n");
        // A blank line under it (a documented line brings its own), or it
        // would read as the first line's doc.
        if !g[0].1.starts_with('\n') {
            out.push('\n');
        }
        for (_, line) in g.iter() {
            let _ = writeln!(out, "{line}");
        }
    }
    Some(out)
}

/// How export `e` is declared (by its name, the signature, where that came
/// from), with the types it uses put in `db`. None when it can't be
/// declared by name.
fn declare(
    doc: &PeDoc,
    sources: &Sources,
    db: &mut TypeDb,
    e: &Export,
) -> Option<(String, Sig, Source)> {
    let name = declared_as(e)?;
    let (sig, source, _) = sources.resolve_into(doc, e, db);
    let sig = Sig {
        name: name.clone(),
        ..sig
    };
    adopt_aliases(db, &Type::Fn(Box::new(sig.clone())));
    Some((name, sig, source))
}

/// Microsoft's docs for a function Windows metadata declared, as a doc
/// comment to go above it (ending in a newline). None for other sources,
/// and when the docs don't know it.
fn docs_for(sig: &Sig, source: Source) -> Option<String> {
    if source != Source::Winmd {
        return None;
    }
    let params: Vec<Option<String>> = sig.params.iter().map(|p| p.name.clone()).collect();
    super::apidocs::comment(&sig.name, &params)
}

/// Puts the typedefs `t` is spelled with into `db`, so they're written out
/// with the types: metadata names them (`PSID`) without declaring them.
fn adopt_aliases(db: &mut TypeDb, t: &Type) {
    match t {
        Type::Alias(n, to) => {
            let ident = n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if ident && !db.typedefs.contains_key(n) {
                // Stored as cparse stores one: the name, around what it stands for.
                db.typedefs.insert(n.clone(), t.clone());
            }
            adopt_aliases(db, to);
        }
        Type::Ptr(to) | Type::Const(to) | Type::Array(to, _) => adopt_aliases(db, to),
        Type::Fn(s) => {
            adopt_aliases(db, &s.ret);
            for p in &s.params {
                adopt_aliases(db, &p.ty);
            }
        }
        _ => {}
    }
}

/// What a new header says first.
fn header(doc: &PeDoc) -> String {
    let mut h = template_header(doc);
    h.push_str(
        "/* dlli wrote what follows. A line that ends in `// dlli:<source>` is\n   \
         as dlli wrote it: it follows its source (a newer PDB or Windows\n   \
         metadata replaces it). Change the line, or take the mark off, and\n   \
         it's yours. Docs go in a comment just above a prototype. The doc\n   \
         comments and the types dlli wrote follow their sources too, until\n   \
         you change or delete them. */\n",
    );
    h
}

/// Comments out the lines of `text` that `cparse` can't read (a C++ type
/// in a prototype, say), so the rest still reads; at most `tries` rounds.
fn readable(mut text: String, base: &TypeDb, tries: usize) -> String {
    for _ in 0..tries {
        let mut db = base.clone();
        let Err(errs) = cparse::parse(&mut db, &text, Mode::C) else {
            break;
        };
        let bad: HashSet<u32> = errs.iter().map(|e| e.line).collect();
        let mut changed = false;
        let lines: Vec<String> = text
            .lines()
            .enumerate()
            .map(|(k, l)| {
                if bad.contains(&(k as u32 + 1)) && !l.trim_start().starts_with("//") {
                    changed = true;
                    format!("// not C, so left out: {l}")
                } else {
                    l.to_owned()
                }
            })
            .collect();
        text = lines.join("\n") + "\n";
        if !changed {
            break;
        }
    }
    text
}

/// A whole new `decls\<file>.h`: every export that can be declared by name.
/// None when cancelled.
pub fn generate(doc: &PeDoc, sources: &Sources, progress: &Progress) -> Option<String> {
    let all = undeclared(doc, &sources.common);
    let text = header(doc) + &body(doc, sources, &sources.common, &all, progress)?;
    Some(readable(text, &sources.common, 8))
}

/// What to append to a header to declare the exports `db` (the header as
/// read now) doesn't, and how many; None when there are none. The header's
/// own lines aren't touched. None too when cancelled.
pub fn add_undeclared(
    doc: &PeDoc,
    sources: &Sources,
    db: &TypeDb,
    progress: &Progress,
) -> Option<(String, usize)> {
    let missing = undeclared(doc, db);
    if missing.is_empty() {
        return None;
    }
    let more = body(doc, sources, db, &missing, progress)?;
    Some((readable(more, db, 8), missing.len()))
}

/// The lines of `text` dlli wrote and nobody changed whose source now says
/// something else (a PDB that turned up, newer metadata), with the doc
/// comments dlli wrote above them (see [`doc_step`]), the block of types
/// (see [`types_step`]) and a blank line under each group's heading (see
/// [`tight_headings`]): (the lines to replace, in order and apart, and what
/// goes in their place: several lines, or none when it's empty). While the
/// block of types isn't dlli's, a line whose source needs a type the header
/// hasn't got is left as it is. None when cancelled.
pub fn refresh(
    text: &str,
    doc: &PeDoc,
    sources: &Sources,
    progress: &Progress,
) -> Option<Vec<(Range<usize>, String)>> {
    let by_name: HashMap<String, &Export> = doc
        .exports
        .iter()
        .filter_map(|e| declared_as(e).map(|n| (n, e)))
        .collect();
    let all: Vec<&str> = text.lines().collect();
    let lines: Vec<(usize, Mark)> = all
        .iter()
        .enumerate()
        .filter_map(|(k, l)| unedited_line(l).map(|m| (k, m)))
        .collect();
    progress.start(lines.len() + doc.exports.len());
    // (lines, what goes there, whether it needs a type the header hasn't)
    let mut out: Vec<(Range<usize>, String, bool)> = Vec::new();
    // One copy for every line, to see what a line's source adds to it.
    let mut db = (*sources.db).clone();
    for (k, mark) in lines {
        if !progress.step() {
            return None;
        }
        let (name, was) = (mark.name, mark.source);
        let Some(e) = by_name.get(name) else { continue };
        let sizes = |db: &TypeDb| (db.records.len(), db.enums.len(), db.typedefs.len());
        let before = sizes(&db);
        let (sig, source, _) = sources.resolve_into(doc, e, &mut db);
        if source == Source::Guess && was != Source::Guess {
            // The source isn't to hand now: keep what it said.
            continue;
        }
        let sig = Sig {
            name: name.to_owned(),
            ..sig
        };
        let now = format!("{};", db.prototype(&sig));
        let changed = now != mark.proto || source != was;
        let grew = changed && sizes(&db) != before;
        let block = doc_block(&all, k);
        let block_sum = block.clone().map(|r| check(&all[r].join("\n")));
        let want = docs_for(&sig, source);
        let (start, docs, doc) = match doc_step(mark.doc, block_sum, want.as_deref().map(check)) {
            DocStep::Keep => (k, String::new(), mark.doc),
            DocStep::Adopt => (k, String::new(), block_sum),
            DocStep::Write => {
                let w = want.unwrap_or_default();
                let sum = Some(check(&w));
                match block {
                    Some(r) => (r.start, w, sum),
                    // A blank line before it, as a new header has.
                    None if k > 0 && !all[k - 1].trim().is_empty() => (k, format!("\n{w}"), sum),
                    None => (k, w, sum),
                }
            }
        };
        if changed || !docs.is_empty() || doc != mark.doc {
            out.push((start..k + 1, docs + &marked_doc(&now, source, doc), grew));
        }
    }
    // Headings from before the blank line under them get it, unless the
    // change under one brings it.
    for h in tight_headings(&all) {
        if !out
            .iter()
            .any(|(r, s, _)| r.start == h + 1 && s.starts_with('\n'))
        {
            out.push((h..h + 1, format!("{}\n", all[h].trim_end()), false));
        }
    }
    out.sort_by_key(|(r, _, _)| r.start);
    let plain: Vec<(Range<usize>, String)> = out
        .iter()
        .filter(|c| !c.2)
        .map(|(r, s, _)| (r.clone(), s.clone()))
        .collect();
    let blocks = types_blocks(&all);
    let Some(first) = blocks.first() else {
        return Some(plain);
    };
    // Only a block dlli wrote is written again, or one it can take as its
    // own: the only one, unmarked, and just as dlli would write it.
    let adoptable = blocks.len() == 1 && first.state == Kept::Unmarked;
    if !adoptable && blocks.iter().any(|b| b.state != Kept::Dlli) {
        return Some(plain);
    }
    let types = rebuilt_types(text, doc, sources, progress)?;
    let mut changes: Vec<(Range<usize>, String)> = match types_step(&all, &blocks, &types) {
        TypesStep::Keep => return Some(plain),
        // The same types: nothing to check.
        TypesStep::Adopt => {
            let mut c = plain;
            c.push((first.at..first.at + 1, types_heading(&types)));
            c.sort_by_key(|(r, _)| r.start);
            return Some(c);
        }
        TypesStep::Write(c) => out.into_iter().map(|(r, s, _)| (r, s)).chain(c).collect(),
    };
    changes.sort_by_key(|(r, _)| r.start);
    debug_assert!(changes.windows(2).all(|w| w[0].0.end <= w[1].0.start));
    // Unless it takes out a type something still uses, or defines one the
    // header's own lines define too: then it's left as it was.
    let after = applied(text, &changes);
    if !types_fit(text, &after, &all, &blocks, &types, &sources.common) {
        return Some(plain);
    }
    Some(changes)
}

/// `text` with `changes` (as [`refresh`] gives them) made.
pub fn applied(text: &str, changes: &[(Range<usize>, String)]) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<&str> = text.lines().collect();
    // From the end, so the ranges before stay where they are.
    for (r, s) in changes.iter().rev() {
        let new: Vec<&str> = if s.is_empty() {
            Vec::new()
        } else {
            s.split('\n').collect()
        };
        lines.splice(r.clone(), new);
    }
    let mut out = lines.join(nl);
    if text.ends_with('\n') {
        out.push_str(nl);
    }
    out
}

/// Whose a block of types is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kept {
    /// As dlli wrote it: its mark's check matches.
    Dlli,
    /// Changed since.
    Edited,
    /// From before dlli marked them.
    Unmarked,
}

#[derive(Debug, PartialEq)]
struct TypesBlock {
    /// Its heading's line.
    at: usize,
    /// The line after its last.
    end: usize,
    state: Kept,
}

/// The blocks of types in a header: the one a new header has, and one more
/// each time "+ Add N undeclared" needed types.
fn types_blocks(lines: &[&str]) -> Vec<TypesBlock> {
    let mut out = Vec::new();
    for (at, l) in lines.iter().enumerate() {
        if !l.trim_start().starts_with(TYPES) {
            continue;
        }
        // Unmarked, it runs to the first blank line.
        let blank = (at + 1..lines.len())
            .find(|&j| lines[j].trim().is_empty())
            .unwrap_or(lines.len());
        let marked = l.find(MARK).and_then(|m| {
            let mut rest = l[m + MARK.len()..].split_whitespace();
            (rest.next()? == "types").then_some(())?;
            let n: usize = rest.next()?.parse().ok()?;
            let sum = u32::from_str_radix(rest.next()?, 16).ok()?;
            Some((n, sum))
        });
        let (end, state) = match marked {
            None => (blank, Kept::Unmarked),
            Some((n, sum)) => {
                let end = at + 1 + n;
                let ours = end <= lines.len() && check(&lines[at + 1..end].join("\n")) == sum;
                if ours {
                    (end, Kept::Dlli)
                } else {
                    (blank, Kept::Edited)
                }
            }
        };
        out.push(TypesBlock { at, end, state });
    }
    out
}

/// The types a new header would have for the exports `text` declares in
/// lines dlli wrote (edited since or not), without the last newline: as
/// [`generate`] writes them, from `common.h` on and in the exports' order.
/// None when cancelled.
fn rebuilt_types(
    text: &str,
    doc: &PeDoc,
    sources: &Sources,
    progress: &Progress,
) -> Option<String> {
    let names: HashSet<&str> = text
        .lines()
        .filter_map(|l| declared_name(l[..l.find(MARK)?].trim()))
        .collect();
    let mut db = (*sources.common).clone();
    for e in &doc.exports {
        if !progress.step() {
            return None;
        }
        if declared_as(e).is_some_and(|n| names.contains(n.as_str())) {
            declare(doc, sources, &mut db, e);
        }
    }
    let types = cdef::c_types(&db, &sources.common);
    Some(types.trim_end_matches('\n').to_owned())
}

/// What [`refresh`] does with the blocks of types.
#[derive(Debug, PartialEq)]
enum TypesStep {
    /// They're as they'd be written now.
    Keep,
    /// The only one is as it'd be written now, but unmarked: it's marked.
    Adopt,
    /// These changes write them again: all in the first, the rest taken out.
    Write(Vec<(Range<usize>, String)>),
}

/// From the blocks there are and `types` (as [`rebuilt_types`] gives them).
fn types_step(lines: &[&str], blocks: &[TypesBlock], types: &str) -> TypesStep {
    let first = &blocks[0];
    if blocks.len() == 1 && lines[first.at + 1..first.end].join("\n") == types {
        return match first.state {
            Kept::Unmarked => TypesStep::Adopt,
            _ => TypesStep::Keep,
        };
    }
    if first.state == Kept::Unmarked {
        // Different: it may be someone's.
        return TypesStep::Keep;
    }
    let mut new = types_heading(types);
    if !types.is_empty() {
        new = format!("{new}\n{types}");
    }
    let mut changes = vec![(first.at..first.end, new)];
    for b in &blocks[1..] {
        // With the blank line dlli put before it.
        let start = if b.at > 0 && lines[b.at - 1].trim().is_empty() {
            b.at - 1
        } else {
            b.at
        };
        changes.push((start..b.end, String::new()));
    }
    TypesStep::Write(changes)
}

/// Whether `after` (`before` with its blocks of types written again as
/// `types`) still reads: no more errors than before (a type taken out that
/// something uses), and no type the new block brings in that the header's
/// own lines define (C would take both; LuaJIT wouldn't).
fn types_fit(
    before: &str,
    after: &str,
    lines: &[&str],
    blocks: &[TypesBlock],
    types: &str,
    common: &TypeDb,
) -> bool {
    let read = |t: &str| {
        let mut db = common.clone();
        let errors = cparse::parse(&mut db, t, Mode::C)
            .err()
            .map_or(0, |e| e.len());
        (db, errors)
    };
    let (whole, errors_before) = read(before);
    if read(after).1 > errors_before {
        return false;
    }
    let old: String = blocks
        .iter()
        .map(|b| lines[b.at + 1..b.end].join("\n") + "\n")
        .collect();
    let had = defined(&read(&old).0, common);
    let brings = defined(&read(types).0, common);
    let own = defined(&whole, common);
    brings.difference(&had).all(|n| !own.contains(n))
}

/// The types `db` defines that `base` doesn't: typedefs, and the tags of
/// structs, unions and enums with their bodies.
fn defined(db: &TypeDb, base: &TypeDb) -> HashSet<String> {
    let mut out: HashSet<String> = db
        .typedefs
        .keys()
        .filter(|n| !base.typedefs.contains_key(*n))
        .cloned()
        .collect();
    for (n, t) in &db.tags {
        let whole = match t {
            Type::Record(i) => db.records[*i].complete,
            Type::Enum(_) => true,
            _ => false,
        };
        if whole && !base.tags.contains_key(n) {
            out.insert(format!("tag {n}"));
        }
    }
    out
}

/// What [`refresh`] does with the doc comment above a line dlli wrote.
#[derive(Debug, PartialEq)]
enum DocStep {
    /// Leaves it as it is, or leaves it out.
    Keep,
    /// Writes the docs there are now, over the comment dlli wrote or where
    /// there was none.
    Write,
    /// Leaves it, and marks it as dlli's: dlli wrote it before it marked
    /// what it wrote.
    Adopt,
}

/// From the checks of: the comment the line's mark says dlli wrote above
/// it, the comment that's there, and the docs there are now.
fn doc_step(mark: Option<u32>, there: Option<u32>, now: Option<u32>) -> DocStep {
    match (mark, there, now) {
        // No docs to write: leave what's there (a build without them
        // mustn't take them out).
        (_, _, None) => DocStep::Keep,
        // As dlli wrote it, and the docs have changed since.
        (Some(m), Some(t), Some(n)) if m == t && t != n => DocStep::Write,
        // As dlli wrote it and still right, or changed or deleted since.
        (Some(_), _, _) => DocStep::Keep,
        // A header from before the docs.
        (None, None, Some(_)) => DocStep::Write,
        (None, Some(t), Some(n)) if t == n => DocStep::Adopt,
        // Someone's own.
        (None, Some(_), _) => DocStep::Keep,
    }
}

/// The lines of the doc comment (`/** ... */`) that ends just above line
/// `k`, when it starts a line of its own. Another comment there, such as a
/// group's heading, isn't one.
fn doc_block(lines: &[&str], k: usize) -> Option<Range<usize>> {
    if k == 0 || !lines[k - 1].trim_end().ends_with("*/") {
        return None;
    }
    // Up to where that comment opens.
    let start = (0..k).rev().find(|&j| lines[j].contains("/*"))?;
    let open = lines[start].trim_start();
    (open.starts_with("/**") && !open.starts_with("/**/")).then_some(start..k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_stand_apart() {
        assert!(is_group_heading("/* From Windows metadata */"));
        assert!(!is_group_heading("/* Types */"));
        assert!(!is_group_heading("/* From Windows metadata */ int x;"));
        let all = [
            "/* From its PDB */",
            "int A(void);",
            "",
            "/* From Windows metadata */",
            "",
            "int B(void);",
            "/* Guessed: nothing says what these take. Check them */",
        ];
        assert_eq!(tight_headings(&all), [0]);
    }

    #[test]
    fn marks_know_their_line() {
        let line = marked("BOOL CloseHandle(HANDLE hObject);", Source::Winmd);
        assert!(line.starts_with("BOOL CloseHandle(HANDLE hObject); // dlli:winmd "));
        let u = unedited(&format!("int x;\n{line}\n"));
        assert_eq!(u.get("CloseHandle"), Some(&Source::Winmd));
        // Spacing doesn't count; a change does.
        let spaced = line.replace("(HANDLE", "( HANDLE");
        assert_eq!(unedited(&spaced).len(), 1);
        let edited = line.replace("hObject", "h");
        assert!(unedited(&edited).is_empty());
        // Nor does a line without the mark.
        assert!(unedited("BOOL CloseHandle(HANDLE hObject);").is_empty());
    }

    /// kernel32's header, written from Windows metadata, reads back as the
    /// same prototypes. Returns early when System32 or the metadata isn't
    /// there.
    #[test]
    fn a_generated_header_reads_back() {
        let path = std::path::Path::new(r"C:\Windows\System32\kernel32.dll");
        let Ok(doc) = crate::pe::parse::load(path) else {
            return;
        };
        let sources = Sources::load(&doc, 8, None);
        let start = std::time::Instant::now();
        while !sources.settled() && start.elapsed().as_secs() < 120 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if crate::sigs::winmd::global(8).is_none() {
            eprintln!("no Windows metadata: skipped");
            return;
        }
        let text = generate(&doc, &sources, &Progress::default()).unwrap();
        let left_out: Vec<&str> = text.lines().filter(|l| l.starts_with("// not C")).collect();
        assert!(
            left_out.is_empty(),
            "{} left out: {:#?}",
            left_out.len(),
            &left_out[..left_out.len().min(8)]
        );
        let mut db = (*sources.common).clone();
        cparse::parse(&mut db, &text, Mode::C).expect("the generated header parses");

        let marks = unedited(&text);
        assert!(marks.len() > 1000, "only {} declared", marks.len());
        assert_eq!(marks.get("CloseHandle"), Some(&Source::Winmd));
        assert!(text.contains("/* From Windows metadata */\n\n"));
        // Microsoft's docs come along, when the build had them.
        if crate::sigs::apidocs::version().is_some() {
            let d = db.docs.get("CreateFileW").expect("CreateFileW's docs");
            assert!(d.starts_with("Creates or opens a file"), "{d}");
            let documented = db.docs.keys().filter(|n| db.funcs.contains_key(*n)).count();
            eprintln!("{documented} of {} functions documented", marks.len());
            assert!(documented > 1000, "only {documented} documented");
        }
        let mut checked = 0;
        let mut spelled = Vec::new();
        for e in &doc.exports {
            let Some(name) = declared_as(e) else { continue };
            let Some(read) = db.funcs.get(&name) else {
                continue;
            };
            let mut want_db = (*sources.common).clone();
            let (sig, _, _) = sources.resolve_into(&doc, e, &mut want_db);
            // The same call: convention, and the size of everything passed.
            let shape = |db: &TypeDb, s: &Sig| {
                let p: Vec<u32> = s.params.iter().map(|p| db.size_of(&p.ty)).collect();
                (s.conv, s.variadic, db.size_of(&s.ret), p)
            };
            assert_eq!(shape(&db, read), shape(&want_db, &sig), "{name}");
            let want = want_db.prototype(&Sig {
                name: name.clone(),
                ..sig
            });
            if db.prototype(read) != want && !want.contains("intptr_t") {
                spelled.push(format!("{}  vs  {want}", db.prototype(read)));
            }
            checked += 1;
        }
        // Spelled alike too, but for `intptr_t`, which reads back as `__int64`.
        assert!(
            spelled.is_empty(),
            "spelled otherwise: {:#?}",
            &spelled[..spelled.len().min(10)]
        );
        assert!(checked > 1000, "only {checked} checked");
        // Nothing to bring up to date straight after.
        let start = std::time::Instant::now();
        assert!(
            refresh(&text, &doc, &sources, &Progress::default())
                .unwrap()
                .is_empty()
        );
        eprintln!("refresh took {} ms", start.elapsed().as_millis());
        // Headings from before the blank line under them get it.
        let tight = GROUPS.iter().fold(text.clone(), |t, h| {
            t.replace(&format!("/* {h} */\n\n"), &format!("/* {h} */\n"))
        });
        assert_ne!(tight, text);
        let changes = refresh(&tight, &doc, &sources, &Progress::default()).unwrap();
        assert!(
            applied(&tight, &changes) == text,
            "the headings weren't spaced"
        );
        refresh_keeps_to_the_types_mark(&text, &doc, &sources);
        if crate::sigs::apidocs::version().is_some() {
            refresh_keeps_to_the_doc_marks(&text, &doc, &sources);
        }
        // LuaJIT takes what scripts are given: one definition per tag.
        let lua = crate::session::new_lua().unwrap();
        let cdef = crate::ctype::cdef::cdef(&db);
        let declared: mlua::Result<()> = lua
            .load("local ffi = require('ffi'); ffi.cdef(...)")
            .call(cdef.as_str());
        if let Err(e) = declared {
            let at = std::env::temp_dir().join("dlli-kernel32-cdef.h");
            let _ = std::fs::write(&at, &cdef);
            panic!("LuaJIT won't take it ({}): {e}", at.display());
        }
    }

    /// What `refresh` does with the doc comments dlli wrote in `text`
    /// (kernel32's header, as generated), as they're kept, changed, deleted
    /// or come from an older dlli.
    fn refresh_keeps_to_the_doc_marks(text: &str, doc: &PeDoc, sources: &Sources) {
        let refreshed = |t: &str| {
            let changes = refresh(t, doc, sources, &Progress::default()).unwrap();
            (applied(t, &changes), changes.len())
        };
        // Without the doc comments, and the blank line before each but one
        // under a heading.
        let strip = |t: &str| {
            let mut out: Vec<&str> = Vec::new();
            let mut in_doc = false;
            for l in t.lines() {
                if l == "/**" {
                    in_doc = true;
                    let n = out.len();
                    if out.last() == Some(&"") && !(n > 1 && is_group_heading(out[n - 2])) {
                        out.pop();
                    }
                } else if in_doc {
                    in_doc = l != " */";
                } else {
                    out.push(l);
                }
            }
            out.join("\n") + "\n"
        };
        // Without the `doc:` checks in the marks.
        let unmark = |t: &str| {
            let lines: Vec<String> = t
                .lines()
                .map(|l| match l.find(" doc:") {
                    Some(at) if l[..at].contains(MARK) => format!("{}{}", &l[..at], &l[at + 11..]),
                    _ => l.to_owned(),
                })
                .collect();
            lines.join("\n") + "\n"
        };
        assert!(text.contains(" doc:"));

        // A header from before the docs gets them, the first line under a
        // group's heading too, just as a new header has them.
        let old = strip(&unmark(text));
        assert!(!old.contains("@see https://"));
        assert!(refreshed(&old).0 == text, "the docs weren't all added back");
        // One from before the marks: the same docs are taken as dlli's.
        let (adopted, n) = refreshed(&unmark(text));
        assert!(n > 1000, "only {n} adopted");
        assert!(adopted == text, "the docs weren't adopted");
        // Deleted, they stay deleted.
        assert_eq!(refreshed(&strip(text)).1, 0);
        // Changed, they're someone's own.
        let link =
            "@see https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-closehandle";
        assert!(text.contains(link));
        let edited = text.replace(link, "@see my notes");
        assert_eq!(refreshed(&edited).1, 0);

        // As an older dlli wrote them, newer docs replace them.
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let k = lines
            .iter()
            .position(|l| l.starts_with("BOOL __stdcall CloseHandle("))
            .unwrap();
        let all: Vec<&str> = text.lines().collect();
        let block = doc_block(&all, k).expect("CloseHandle's docs");
        lines[block.start + 1] = " * What older docs said.".into();
        let sum = check(&lines[block.clone()].join("\n"));
        let m = unedited_line(all[k]).unwrap();
        lines[k] = marked_doc(m.proto, Source::Winmd, Some(sum));
        let stale = lines.join("\n") + "\n";
        assert_eq!(refreshed(&stale), (text.to_owned(), 1));
    }

    /// What `refresh` does with the block of types in `text` (kernel32's
    /// header, as generated), as it's kept, changed, deleted, split or comes
    /// from an older dlli.
    fn refresh_keeps_to_the_types_mark(text: &str, doc: &PeDoc, sources: &Sources) {
        let refreshed = |t: &str| {
            let changes = refresh(t, doc, sources, &Progress::default()).unwrap();
            (applied(t, &changes), changes.len())
        };
        let lines: Vec<&str> = text.lines().collect();
        let blocks = types_blocks(&lines);
        assert_eq!(blocks.len(), 1);
        let b = &blocks[0];
        assert_eq!(b.state, Kept::Dlli);
        assert!(lines[b.end].is_empty() && b.end - b.at > 1000, "{b:?}");
        let types = lines[b.at + 1..b.end].join("\n");
        // The header with its block's lines as `new`, marked as dlli's or not.
        let with = |new: &str, marked: bool| {
            let heading = if marked {
                types_heading(new)
            } else {
                TYPES.to_owned()
            };
            let mut l: Vec<&str> = lines[..b.at].to_vec();
            l.push(&heading);
            l.extend(new.lines());
            l.extend(&lines[b.end..]);
            l.join("\n") + "\n"
        };
        assert!(with(&types, true) == text);

        // As an older dlli wrote it, it's written again.
        let older = format!("struct OLDER_THING;\n{types}");
        assert!(refreshed(&with(&older, true)) == (text.to_owned(), 1));
        // Changed, it's someone's own.
        let mark = lines[b.at];
        let edited = text.replacen(&format!("{mark}\n"), &format!("{mark}\nstruct MINE;\n"), 1);
        assert_eq!(refreshed(&edited).1, 0);
        // Deleted, it stays deleted.
        assert_eq!(
            refreshed(&with("", false).replacen("/* Types */\n", "", 1)).1,
            0
        );
        // One more, as "+ Add N undeclared" leaves: put in the first.
        let more = format!(
            "{text}\n{}\nstruct EXTRA_ONE;\n",
            types_heading("struct EXTRA_ONE;")
        );
        assert!(refreshed(&more) == (text.to_owned(), 2));
        // Unmarked, from an older dlli: taken as dlli's when it's the same.
        assert!(refreshed(&with(&types, false)) == (text.to_owned(), 1));
        assert_eq!(refreshed(&with(&older, false)).1, 0);

        // dlli's, and it would be written again but for the checks after.
        let would_write = |t: &str| {
            let l: Vec<&str> = t.lines().collect();
            let bl = types_blocks(&l);
            bl[0].state == Kept::Dlli && matches!(types_step(&l, &bl, &types), TypesStep::Write(_))
        };
        // Written again, it would take out a type the header's own line uses.
        let mine = format!("{types}\ntypedef int MY_OWN_INT;");
        let uses = with(&mine, true) + "MY_OWN_INT __stdcall UseMine(void);\n";
        assert!(would_write(&uses));
        assert_eq!(refreshed(&uses).1, 0);
        // Or put in one the header's own lines define too.
        let one = lines[b.at + 1..b.end]
            .iter()
            .find(|l| l.starts_with("typedef ") && !l.contains('{'))
            .unwrap();
        let without: Vec<&str> = types.lines().filter(|l| l != one).collect();
        let own = with(&without.join("\n"), true) + one + "\n";
        assert!(would_write(&own));
        assert_eq!(refreshed(&own).1, 0);
    }

    #[test]
    fn blocks_of_types_know_whose_they_are() {
        let types = "struct A;\n\nstruct B { int x; };";
        let text = format!(
            "{}\n{types}\nint F(void);\n\n{TYPES}\nstruct C;\n\n{} 1 000000\nstruct D;\n",
            types_heading(types),
            TYPES.to_owned() + " " + MARK + "types",
        );
        let lines: Vec<&str> = text.lines().collect();
        let blocks = types_blocks(&lines);
        // Its length is in its mark, blank lines and all.
        assert_eq!(
            blocks[0],
            TypesBlock {
                at: 0,
                end: 4,
                state: Kept::Dlli
            }
        );
        assert_eq!(
            blocks[1],
            TypesBlock {
                at: 6,
                end: 8,
                state: Kept::Unmarked
            }
        );
        assert_eq!(blocks[2].state, Kept::Edited);
        // Written again: into the first, the rest taken out with the blank
        // line before them.
        let TypesStep::Write(c) = types_step(&lines, &blocks, "struct A;") else {
            panic!("not written again");
        };
        assert_eq!(
            c[0],
            (0..4, format!("{}\nstruct A;", types_heading("struct A;")))
        );
        assert_eq!(c[1], (5..8, String::new()));
        let back = applied(&text, &c);
        assert!(back.starts_with(&types_heading("struct A;")), "{back}");
    }

    #[test]
    fn only_doc_comments_count_as_docs() {
        let lines = [
            "/* From Windows metadata */",
            "BOOL A(void);",
            "/**",
            " * Does B.",
            " */",
            "BOOL B(void);",
            "/** Does C. */",
            "BOOL C(void);",
            "/* not a doc */",
            "BOOL D(void);",
            "int x; /** after code */",
            "BOOL E(void);",
        ];
        let blocks: Vec<_> = [0, 1, 5, 7, 9, 11]
            .iter()
            .map(|&k| doc_block(&lines, k))
            .collect();
        assert_eq!(blocks, [None, None, Some(2..5), Some(6..7), None, None]);
    }

    #[test]
    fn doc_comments_follow_their_marks() {
        use DocStep::*;
        let (a, b) = (Some(1), Some(2));
        // dlli's, as it wrote them: newer docs replace them.
        assert_eq!(doc_step(a, a, b), Write);
        assert_eq!(doc_step(a, a, a), Keep);
        // Changed or deleted: left be.
        assert_eq!(doc_step(a, b, b), Keep);
        assert_eq!(doc_step(a, None, b), Keep);
        // No docs to write: nothing is taken out.
        assert_eq!(doc_step(a, a, None), Keep);
        assert_eq!(doc_step(None, None, None), Keep);
        // Older headers: the docs added, or taken as dlli's.
        assert_eq!(doc_step(None, None, a), Write);
        assert_eq!(doc_step(None, a, a), Adopt);
        assert_eq!(doc_step(None, a, b), Keep);
    }

    #[test]
    fn marks_keep_the_doc_check() {
        let line = marked_doc(
            "BOOL CloseHandle(HANDLE hObject);",
            Source::Winmd,
            Some(0xabc),
        );
        assert!(line.ends_with(" doc:000abc"), "{line}");
        let m = unedited_line(&line).unwrap();
        assert_eq!(
            (m.name, m.source, m.doc),
            ("CloseHandle", Source::Winmd, Some(0xabc))
        );
        assert_eq!(
            unedited_line(&marked("int F(void);", Source::Pdb))
                .unwrap()
                .doc,
            None
        );
    }

    #[test]
    fn names_of_prototypes() {
        assert_eq!(declared_name("int __stdcall Foo(int a);"), Some("Foo"));
        assert_eq!(declared_name("void* Bar (void);"), Some("Bar"));
        assert_eq!(declared_name("(void);"), None);
    }

    #[test]
    fn marks_are_not_docs() {
        let mut db = TypeDb::with_prelude(8);
        let text = format!(
            "/** Closes it. */\n{}\n",
            marked("BOOL CloseHandle(HANDLE hObject);", Source::Winmd)
        );
        cparse::parse(&mut db, &text, Mode::C).unwrap();
        assert!(db.funcs.contains_key("CloseHandle"));
        assert_eq!(
            db.docs.get("CloseHandle").map(String::as_str),
            Some("Closes it.")
        );
    }
}
