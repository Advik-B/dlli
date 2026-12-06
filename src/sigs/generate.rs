//! `decls\<file>.h` filled in from the start: every export's prototype
//! from the best source there is (the PDB, Windows metadata, the mangled
//! C++ name, or a guess), the types they use, grouped by where each came
//! from, ready to edit.
//!
//! Each prototype dlli writes ends in a mark: `// dlli:winmd 3f9a1c`, its
//! source and a check of the line. While a line is as dlli wrote it, it
//! follows its source (a newer PDB or metadata wins, and the Call window
//! says where it came from) and [`refresh`] may rewrite it. Edit the line,
//! or take the mark off, and it's yours: a declaration like any other.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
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

fn tag(s: Source) -> &'static str {
    match s {
        Source::Decl => "decl",
        Source::Pdb => "pdb",
        Source::Winmd => "winmd",
        Source::Mangled => "mangled",
        Source::Guess => "guess",
    }
}

fn from_tag(s: &str) -> Option<Source> {
    Some(match s {
        "pdb" => Source::Pdb,
        "winmd" => Source::Winmd,
        "mangled" => Source::Mangled,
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
    format!("{proto} {MARK}{} {:06x}", tag(source), check(proto))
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

/// A marked line, as dlli wrote it: (its prototype, the name it declares,
/// its source). None if it has no mark or was changed since.
fn unedited_line(line: &str) -> Option<(&str, &str, Source)> {
    let at = line.find(MARK)?;
    let proto = line[..at].trim();
    let mut rest = line[at + MARK.len()..].split_whitespace();
    let source = from_tag(rest.next()?)?;
    let sum = u32::from_str_radix(rest.next()?, 16).ok()?;
    if check(proto) != sum {
        return None;
    }
    Some((proto, declared_name(proto)?, source))
}

/// The functions in `text` that dlli wrote and nobody has changed since,
/// and where it had them from.
pub fn unedited(text: &str) -> HashMap<String, Source> {
    text.lines()
        .filter_map(unedited_line)
        .map(|(_, name, s)| (name.to_owned(), s))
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
    // [PDB, winmd, mangled, guess]: (name, line).
    let mut groups: [Vec<(String, String)>; 4] = Default::default();
    for &i in which {
        if !progress.step() {
            return None;
        }
        let e = &doc.exports[i];
        let Some(name) = declared_as(e) else { continue };
        let (sig, source, _) = sources.resolve_into(doc, e, &mut db);
        let sig = Sig {
            name: name.clone(),
            ..sig
        };
        adopt_aliases(&mut db, &Type::Fn(Box::new(sig.clone())));
        let mut line = marked(&format!("{};", db.prototype(&sig)), source);
        if source == Source::Winmd {
            line = docs_for(&sig) + &line;
        }
        let k = match source {
            Source::Pdb => 0,
            Source::Winmd => 1,
            Source::Mangled => 2,
            _ => 3,
        };
        groups[k].push((name, line));
    }
    let mut out = String::new();
    let types = cdef::c_types(&db, base);
    if !types.is_empty() {
        let _ = write!(out, "\n/* Types */\n{types}");
    }
    let heads = [
        "From its PDB",
        "From Windows metadata",
        "From the C++ (mangled) names",
        "Guessed: nothing says what these take. Check them",
    ];
    for (g, head) in groups.iter_mut().zip(heads) {
        if g.is_empty() {
            continue;
        }
        g.sort();
        let _ = write!(out, "\n/* {head} */\n");
        for (_, line) in g.iter() {
            let _ = writeln!(out, "{line}");
        }
    }
    Some(out)
}

/// Microsoft's docs for a function Windows metadata declared, as a doc
/// comment to go above it after a blank line; empty when they don't know it.
fn docs_for(sig: &Sig) -> String {
    let params: Vec<Option<String>> = sig.params.iter().map(|p| p.name.clone()).collect();
    super::apidocs::comment(&sig.name, &params)
        .map(|c| format!("\n{c}"))
        .unwrap_or_default()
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
         it's yours. Docs go in a comment just above a prototype. */\n",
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
/// something else (a PDB that turned up, newer metadata), or that came from
/// Windows metadata and have no doc comment yet: (line index, what goes in
/// its place, which may be several lines). Only those whose types are known
/// already: a new type would need writing out too. None when cancelled.
pub fn refresh(
    text: &str,
    doc: &PeDoc,
    sources: &Sources,
    progress: &Progress,
) -> Option<Vec<(usize, String)>> {
    let by_name: HashMap<String, &Export> = doc
        .exports
        .iter()
        .filter_map(|e| declared_as(e).map(|n| (n, e)))
        .collect();
    let all: Vec<&str> = text.lines().collect();
    let lines: Vec<(usize, &str, &str, Source)> = all
        .iter()
        .enumerate()
        .filter_map(|(k, l)| unedited_line(l).map(|(p, n, s)| (k, p, n, s)))
        .collect();
    progress.start(lines.len());
    let mut out = Vec::new();
    // One copy for every line: a line whose source adds a type to it is
    // left alone (the new type would need writing out too).
    let mut db = (*sources.db).clone();
    for (k, proto, name, was) in lines {
        if !progress.step() {
            return None;
        }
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
        let changed = now != proto || source != was;
        if changed && sizes(&db) != before {
            continue;
        }
        // Headers written before dlli had the docs.
        let docs = if source == Source::Winmd && !doc_above(&all, k) {
            docs_for(&sig)
        } else {
            String::new()
        };
        if changed || !docs.is_empty() {
            out.push((k, docs + &marked(&now, source)));
        }
    }
    Some(out)
}

/// Whether a doc comment (`/** ... */`) ends just above line `k`. Another
/// comment there, such as a group's heading, doesn't count.
fn doc_above(lines: &[&str], k: usize) -> bool {
    if k == 0 || !lines[k - 1].trim_end().ends_with("*/") {
        return false;
    }
    // Up to where that comment opens.
    lines[..k]
        .iter()
        .rev()
        .find_map(|l| {
            let at = l.find("/*")?;
            Some(l[at..].starts_with("/**") && !l[at..].starts_with("/**/"))
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(text.contains("/* From Windows metadata */"));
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
        assert!(
            refresh(&text, &doc, &sources, &Progress::default())
                .unwrap()
                .is_empty()
        );
        // A header written before the docs gets them all from refresh,
        // the first line under a group's heading too.
        if crate::sigs::apidocs::version().is_some() {
            let mut bare: Vec<&str> = Vec::new();
            let mut in_doc = false;
            for l in text.lines() {
                if l == "/**" {
                    in_doc = true;
                    // And the blank line dlli puts before it.
                    if bare.last() == Some(&"") {
                        bare.pop();
                    }
                } else if in_doc {
                    in_doc = l != " */";
                } else {
                    bare.push(l);
                }
            }
            let bare = bare.join("\n") + "\n";
            assert!(!bare.contains("@see https://"));
            let changes = refresh(&bare, &doc, &sources, &Progress::default()).unwrap();
            let mut lines: Vec<String> = bare.lines().map(str::to_owned).collect();
            for (k, l) in changes {
                lines[k] = l;
            }
            let mut again = (*sources.common).clone();
            cparse::parse(&mut again, &(lines.join("\n") + "\n"), Mode::C).unwrap();
            let docs = |db: &TypeDb| db.docs.keys().filter(|n| db.funcs.contains_key(*n)).count();
            assert_eq!(docs(&again), docs(&db));
            assert!(again.docs.contains_key("ActivateActCtx"));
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
        ];
        let above: Vec<bool> = [1, 5, 7, 9].iter().map(|&k| doc_above(&lines, k)).collect();
        assert_eq!(above, [false, true, true, false]);
        assert!(!doc_above(&lines, 0));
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
