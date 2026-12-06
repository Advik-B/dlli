//! Where an export's signature comes from. An export table has names and
//! addresses only, so the types come from elsewhere, best first:
//!
//! - declarations you wrote: `decls/<file name>.h` and `decls/common.h`
//!   beside dlli.exe, in C;
//! - the module's PDB, when it is a private one with types;
//! - Windows' own metadata (`Windows.Win32.winmd`), for system DLLs;
//! - the export's mangled C++ name;
//! - its machine code, which tells how many parameters, integer or float,
//!   and the return (`infer.rs`);
//! - a guess: `intptr_t Name(void)`, or `@N` stack bytes on x86.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, Weak};
use std::time::SystemTime;

use crate::ctype::cparse::{self, Mode};
use crate::ctype::{Conv, Param, Sig, Type, TypeDb};
use crate::pe::{Export, PeDoc};

pub mod apidocs;
pub mod generate;
pub mod infer;
mod mangled;
pub mod pdb;
pub mod winmd;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Decl,
    Pdb,
    Winmd,
    Mangled,
    /// Read from its machine code.
    Code,
    Guess,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Decl => "decl",
            Source::Pdb => "PDB",
            Source::Winmd => "winmd",
            Source::Mangled => "mangled",
            Source::Code => "code",
            Source::Guess => "guess",
        }
    }

    /// Nothing vouches for it: a guess, or what the code seems to take.
    /// Scripts aren't given these until someone edits the line.
    pub fn unverified(self) -> bool {
        matches!(self, Source::Code | Source::Guess)
    }
}

#[derive(Clone, Debug)]
pub struct Resolved {
    pub sig: Sig,
    pub db: Arc<TypeDb>,
    pub source: Source,
    /// Something to say about it: "PDB has no types", "unknown: edit".
    pub note: Option<String>,
}

/// Every declaration source for one open file at one pointer size.
type PdbSlot = Arc<OnceLock<Result<Option<pdb::Symbols>, String>>>;
/// The exports' shapes read from the code, by RVA, once read.
type CodeSlot = Arc<OnceLock<HashMap<u32, infer::Shape>>>;

pub struct Sources {
    pub ptr: u32,
    /// The prelude and your declarations.
    pub db: Arc<TypeDb>,
    /// What scripts are given: `db` without the functions dlli only
    /// guessed or read from the code (lines still marked `// dlli:guess` or
    /// `// dlli:code`). LuaJIT would take a guess at its word and call with
    /// whatever's in the registers.
    pub script: Arc<TypeDb>,
    /// The functions left out of `script`, by name.
    pub unverified: Vec<String>,
    /// The prelude and common.h: what the file's own declarations are read
    /// after.
    pub common: Arc<TypeDb>,
    /// Problems in your declarations: `kernel32.dll.h line 3: ...`.
    pub errors: Vec<String>,
    /// Functions in the file's own declarations that dlli wrote and nobody
    /// has changed since, and where dlli had them from.
    generated: std::collections::HashMap<String, Source>,
    stamp: Vec<Option<SystemTime>>,
    /// The file the PDB was looked up for, so a reload can keep it.
    path: PathBuf,
    pdb_id: Option<crate::pe::PdbId>,
    /// Filled by a background thread once the PDB has been read.
    pdb: PdbSlot,
    /// The file `code` was read from, so a reload can keep it.
    image: Weak<[u8]>,
    /// Filled by a background thread once the code has been read.
    code: CodeSlot,
}

/// `db` without the functions whose line is a guess dlli wrote and nobody
/// has changed, and their names.
fn for_scripts(
    db: &TypeDb,
    generated: &std::collections::HashMap<String, Source>,
) -> (TypeDb, Vec<String>) {
    let mut out = db.clone();
    let mut left: Vec<String> = generated
        .iter()
        .filter(|(n, s)| s.unverified() && db.funcs.contains_key(*n))
        .map(|(n, _)| n.clone())
        .collect();
    left.sort();
    for n in &left {
        out.funcs.remove(n);
    }
    (out, left)
}

/// `decls` beside dlli.exe.
pub fn decls_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("decls")))
}

/// `decls/<file name>.h`
pub fn decl_path(doc: &PeDoc) -> Option<PathBuf> {
    decls_dir().map(|d| d.join(format!("{}.h", doc.file_name)))
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn stamps(doc: &PeDoc) -> Vec<Option<SystemTime>> {
    let dir = decls_dir();
    vec![
        dir.as_ref().and_then(|d| modified(&d.join("common.h"))),
        decl_path(doc).as_deref().and_then(modified),
    ]
}

impl Sources {
    /// Reads the declarations for `doc`. The PDB from `prev` is kept when it
    /// was for the same file and hasn't changed on disk.
    pub fn load(doc: &PeDoc, ptr: u32, prev: Option<&Sources>) -> Self {
        let mut db = TypeDb::with_prelude(ptr);
        let mut errors = Vec::new();
        let mut generated = std::collections::HashMap::new();
        let mut common = None;
        let files = [decls_dir().map(|d| d.join("common.h")), decl_path(doc)];
        for f in files.iter().flatten() {
            let own = Some(f) == files[1].as_ref();
            if own {
                common = Some(Arc::new(db.clone()));
            }
            let Ok(text) = std::fs::read_to_string(f) else {
                continue;
            };
            if own {
                generated = generate::unedited(&text);
            }
            if let Err(es) = cparse::parse(&mut db, &text, Mode::C) {
                let name = f
                    .file_name()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default();
                errors.extend(es.iter().map(|e| format!("{name} {e}")));
            }
        }
        let kept = prev.filter(|p| {
            p.path == doc.path
                && p.ptr == ptr
                && p.pdb_id == doc.pdb_id
                && match p.pdb.get() {
                    Some(Ok(Some(s))) => s.current(),
                    // Still reading.
                    None => true,
                    // Look again: the PDB may have been put there since.
                    Some(_) => false,
                }
        });
        let pdb = match kept {
            Some(p) => p.pdb.clone(),
            None => {
                let slot = PdbSlot::default();
                let lookup = pdb::Lookup::new(doc);
                let fill = slot.clone();
                std::thread::spawn(move || {
                    let _ = fill.set(lookup.open());
                });
                slot
            }
        };
        // The same bytes: the same file, read once.
        let code = match prev.filter(|p| p.image.ptr_eq(&Arc::downgrade(&doc.bytes))) {
            Some(p) => p.code.clone(),
            None => {
                let slot = CodeSlot::default();
                let fill = slot.clone();
                let doc = doc.clone();
                std::thread::Builder::new()
                    .name("dlli-code".into())
                    .spawn(move || {
                        // A file that trips the reader up says nothing.
                        let shapes =
                            std::panic::catch_unwind(|| infer::infer(&doc)).unwrap_or_default();
                        let _ = fill.set(shapes);
                    })
                    .expect("a thread starts");
                slot
            }
        };
        let (script, unverified) = for_scripts(&db, &generated);
        Self {
            ptr,
            common: common.unwrap_or_else(|| Arc::new(db.clone())),
            db: Arc::new(db),
            script: Arc::new(script),
            unverified,
            errors,
            generated,
            stamp: stamps(doc),
            path: doc.path.clone(),
            pdb_id: doc.pdb_id,
            pdb,
            image: Arc::downgrade(&doc.bytes),
            code,
        }
    }

    /// Whether the PDB is still being read.
    pub fn pdb_pending(&self) -> bool {
        self.pdb.get().is_none()
    }

    /// Whether the declaration files changed since `load`.
    pub fn stale(&self, doc: &PeDoc) -> bool {
        self.stamp != stamps(doc)
    }

    /// Whether the exports' code is still being read.
    pub fn code_pending(&self) -> bool {
        self.code.get().is_none()
    }

    /// Whether the PDB, the Windows metadata and the code have all been
    /// read (or won't be), so what's resolved now won't change by itself.
    pub fn settled(&self) -> bool {
        !self.pdb_pending()
            && !self.code_pending()
            && winmd::status(self.ptr) != winmd::Status::Loading
    }

    /// Where `name`'s declaration comes from, cheaply (no PDB or metadata
    /// is looked in): a line dlli wrote says its source, any other is your
    /// own. None when nothing declares it.
    pub fn source_of(&self, name: &str) -> Option<Source> {
        match self.generated.get(name) {
            Some(&s) => Some(s),
            None => self.db.funcs.contains_key(name).then_some(Source::Decl),
        }
    }

    pub fn resolve(&self, doc: &PeDoc, e: &Export) -> Resolved {
        let raw = e.name.clone().unwrap_or_else(|| format!("#{}", e.ordinal));
        let names = candidates(&raw, e.demangled.as_deref());
        // Your declarations first. A line dlli wrote that's as it wrote it
        // follows its source instead, so a newer PDB or metadata shows; it
        // stands only when that source isn't to hand.
        let mut written = None;
        for n in &names {
            if let Some(sig) = self.db.funcs.get(n) {
                let mut sig = sig.clone();
                sig.name = raw.clone();
                match self.generated.get(n) {
                    None => {
                        return Resolved {
                            sig,
                            db: self.db.clone(),
                            source: Source::Decl,
                            note: None,
                        };
                    }
                    Some(&source) => {
                        written = Some((sig, source));
                        break;
                    }
                }
            }
        }
        let mut db = (*self.db).clone();
        let (sig, source, note) = self.resolve_into(doc, e, &mut db);
        match written {
            Some((sig, from)) if source == Source::Guess && from != Source::Guess => Resolved {
                sig,
                db: self.db.clone(),
                source: from,
                note: Some(format!(
                    "as dlli wrote it in decls\\{}.h; its {} isn't to hand now",
                    doc.file_name,
                    from.label()
                )),
            },
            _ => Resolved {
                sig,
                db: Arc::new(db),
                source,
                note,
            },
        }
    }

    /// What `e` is declared as by anything but your declarations (the PDB,
    /// Windows metadata, its mangled name, a guess), the types it uses
    /// added to `db`: a copy of `self.db`, or one already added to.
    pub fn resolve_into(
        &self,
        doc: &PeDoc,
        e: &Export,
        db: &mut TypeDb,
    ) -> (Sig, Source, Option<String>) {
        let raw = e.name.clone().unwrap_or_else(|| format!("#{}", e.ordinal));
        let names = candidates(&raw, e.demangled.as_deref());
        // Why the PDB didn't give the signature, said with whatever does.
        let mut pdb_msg = match self.pdb.get() {
            None => Some("still reading its PDB".to_owned()),
            Some(Err(e)) => Some(e.clone()),
            Some(Ok(_)) => None,
        };
        if let Some(Ok(Some(p))) = self.pdb.get()
            && let Some(e_rva) = e.rva
        {
            match p.function(db, e_rva) {
                Ok(Some(mut sig)) => {
                    sig.name = raw.clone();
                    return (sig, Source::Pdb, None);
                }
                Ok(None) => pdb_msg = Some("its PDB has no function at this address".into()),
                Err(e) => pdb_msg = Some(e),
            }
        }
        // In the Windows folder: may host functions the metadata lists under another DLL.
        let system = doc
            .path
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains(r"\windows\");
        if winmd::status(self.ptr) == winmd::Status::Loading {
            pdb_msg = join(pdb_msg, Some("still indexing Windows API metadata".into()));
        }
        if let Some(w) = winmd::global(self.ptr) {
            for n in &names {
                if let Some((mut sig, note)) = w.function(db, &doc.file_name, system, n) {
                    sig.name = raw.clone();
                    return (sig, Source::Winmd, join(note, pdb_msg));
                }
            }
        }
        if let Some(name) = &e.name
            && let Some((mut sig, note)) = mangled::signature(db, name, e.demangled.as_deref())
        {
            sig.name = raw.clone();
            return (sig, Source::Mangled, join(note, pdb_msg));
        }
        match self.code.get() {
            None => pdb_msg = join(pdb_msg, Some("still reading its code".into())),
            Some(shapes) => {
                if let Some(s) = e.rva.and_then(|r| shapes.get(&r)) {
                    let note = "read from its machine code: check it in Declarations";
                    return (
                        from_code(&raw, s, self.ptr),
                        Source::Code,
                        join(Some(note.into()), pdb_msg),
                    );
                }
            }
        }
        let note = match &pdb_msg {
            Some(n) => format!("no declaration found ({n}): fix the guess in Declarations"),
            None => "no declaration found: fix the guess in Declarations".into(),
        };
        (guess(&raw, self.ptr), Source::Guess, Some(note))
    }
}

fn join(a: Option<String>, b: Option<String>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(format!("{a}; {b}")),
        (a, b) => a.or(b),
    }
}

/// The names a declaration may go by: the export's own, without x86
/// decoration (`_Foo@12`, `@Foo@8`, `_Foo`), and a C++ symbol's function name.
pub fn candidates(raw: &str, demangled: Option<&str>) -> Vec<String> {
    let mut out = vec![raw.to_owned()];
    let mut push = |s: &str| {
        if !s.is_empty() && !out.iter().any(|o| o == s) {
            out.push(s.to_owned());
        }
    };
    let undecorated = raw.trim_start_matches(['_', '@']);
    let undecorated = match undecorated.rsplit_once('@') {
        Some((n, bytes)) if !n.is_empty() && bytes.chars().all(|c| c.is_ascii_digit()) => n,
        _ => undecorated,
    };
    if !raw.starts_with('?') {
        push(undecorated);
    }
    if let Some(d) = demangled
        && let Some(open) = d.find('(')
    {
        let head = &d[..open];
        let qualified = head.rsplit(' ').next().unwrap_or(head);
        push(qualified);
        push(qualified.rsplit("::").next().unwrap_or(qualified));
    }
    out
}

/// A prototype for what an export's code takes and returns: `int`,
/// `intptr_t`, `float` or `double` for each, named `arg1` and on.
fn from_code(raw: &str, s: &infer::Shape, ptr: u32) -> Sig {
    let ty = |k: infer::Kind| match k {
        infer::Kind::Int32 => Type::int(4, true),
        infer::Kind::Int64 if ptr == 8 => Type::alias("intptr_t", Type::int(8, true)),
        infer::Kind::Int64 => Type::int(8, true),
        infer::Kind::Float => Type::Float,
        infer::Kind::Double => Type::Double,
    };
    Sig {
        name: raw.to_owned(),
        conv: s.conv,
        ret: s.ret.map_or(Type::Void, ty),
        params: s
            .params
            .iter()
            .enumerate()
            .map(|(i, &k)| Param {
                name: Some(format!("arg{}", i + 1)),
                ty: ty(k),
            })
            .collect(),
        variadic: s.variadic,
    }
}

/// What to call an export nobody declared: no arguments and a pointer-sized
/// result, or on x86 as many DWORDs as `@N` says it pops.
pub fn guess(raw: &str, ptr: u32) -> Sig {
    let stack = raw
        .rsplit_once('@')
        .filter(|(n, _)| !n.is_empty() && !raw.starts_with('?'))
        .and_then(|(_, b)| b.parse::<u32>().ok());
    let (conv, params) = match stack {
        Some(bytes) if ptr == 4 => (
            if raw.starts_with('@') {
                Conv::Fastcall
            } else {
                Conv::Stdcall
            },
            (0..bytes / 4)
                .map(|i| Param {
                    name: Some(format!("arg{}", i + 1)),
                    ty: Type::alias("DWORD", Type::int(4, false)),
                })
                .collect(),
        ),
        _ => (Conv::Cdecl, Vec::new()),
    };
    Sig {
        name: raw.to_owned(),
        conv,
        ret: Type::alias("intptr_t", Type::int(ptr as u8, true)),
        params,
        variadic: false,
    }
}

/// What a new `decls/<file>.h` starts with.
pub fn template_header(doc: &PeDoc) -> String {
    format!(
        "/* Declarations for {}: prototypes, structs, typedefs, #defines, in C.\n   \
         Windows types (DWORD, HANDLE, LPCWSTR, RECT, ...) are already known.\n   \
         common.h in this folder is read for every file. */\n",
        doc.file_name
    )
}

/// Where `name` is declared as a function in `text`: the byte offset of the
/// name in `name (`, as a whole word (so `Foo` doesn't find `MyFoo(`).
pub fn find_declaration(text: &str, name: &str) -> Option<usize> {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut from = 0;
    while let Some(i) = text[from..].find(name).map(|i| i + from) {
        let end = i + name.len();
        let before_ok = !text[..i].chars().next_back().is_some_and(word);
        let after = text[end..].trim_start();
        if before_ok && after.starts_with('(') {
            return Some(i);
        }
        from = end;
    }
    None
}

/// A starting point for `decls/<file>.h`, with `sig` in it when it isn't
/// yet, and where (in chars) the added prototype went.
pub fn template(
    doc: &PeDoc,
    existing: Option<&str>,
    db: &TypeDb,
    sig: &Sig,
    undecorated: &str,
) -> (String, Option<std::ops::Range<usize>>) {
    let mut text = existing
        .map(str::to_owned)
        .unwrap_or_else(|| template_header(doc));
    if find_declaration(&text, undecorated).is_some() {
        return (text, None);
    }
    let mut s = sig.clone();
    s.name = undecorated.to_owned();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push('\n');
    let start = text.chars().count();
    text.push_str(&db.prototype(&s));
    text.push(';');
    let end = text.chars().count();
    text.push('\n');
    (text, Some(start..end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declaration_is_found_as_a_whole_word() {
        let text = "int MyFoo(void);
/* Foo */
int Foo (int a);
";
        assert_eq!(find_declaration(text, "Foo"), text.find("Foo ("));
        assert_eq!(find_declaration("int MyFoo(void);", "Foo"), None);
        assert_eq!(find_declaration("Foo_x(1)", "Foo"), None);
    }

    #[test]
    fn names_a_declaration_may_have() {
        assert_eq!(candidates("_Foo@12", None), vec!["_Foo@12", "Foo"]);
        assert_eq!(candidates("@Bar@8", None), vec!["@Bar@8", "Bar"]);
        assert_eq!(candidates("_baz", None), vec!["_baz", "baz"]);
        assert_eq!(candidates("Plain", None), vec!["Plain"]);
        assert_eq!(
            candidates("?foo@ns@@YAHH@Z", Some("int __cdecl ns::foo(int)")),
            vec!["?foo@ns@@YAHH@Z", "ns::foo", "foo"]
        );
    }

    #[test]
    fn guesses_from_decoration() {
        let s = guess("_Thing@12", 4);
        assert_eq!((s.conv, s.params.len()), (Conv::Stdcall, 3));
        let s = guess("@Fast@8", 4);
        assert_eq!((s.conv, s.params.len()), (Conv::Fastcall, 2));
        let s = guess("Plain", 8);
        assert!(s.params.is_empty());
        assert_eq!(TypeDb::new(8).size_of(&s.ret), 8);
    }
}
