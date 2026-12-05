//! C declarations, answered by dlli itself: its parser's errors as
//! diagnostics, and completion, hover and go to definition from what the
//! declarations (with the Windows prelude and `common.h`) define. This is
//! the parser the Call form and scripts use, so what it says is what counts.

use std::path::{Path, PathBuf};

use super::service::{Answer, Diag, Item, ItemKind, Service, Severity, Signature, Target};
use super::text::{Lines, Pos};
use crate::ctype::cparse::{self, Mode};
use crate::ctype::{RecordKind, Type, TypeDb, doxy};

const KEYWORDS: &[&str] = &[
    "typedef",
    "struct",
    "union",
    "enum",
    "const",
    "unsigned",
    "signed",
    "void",
    "char",
    "short",
    "int",
    "long",
    "float",
    "double",
    "bool",
    "wchar_t",
    "__int64",
    "__cdecl",
    "__stdcall",
    "__fastcall",
    "__thiscall",
    "#define",
    "#pragma pack",
];

/// Where a name is defined: which text, and the line.
#[derive(Clone)]
struct Source {
    path: PathBuf,
    text: String,
}

pub struct CService {
    ptr: u32,
    path: PathBuf,
    text: String,
    /// The prelude and, for a module's own file, `common.h`: read before it.
    before: Vec<Source>,
    /// The module's exports, offered while they aren't declared.
    exports: Vec<String>,
    db: TypeDb,
    next: u64,
    out: Vec<Answer>,
}

impl CService {
    /// `common`: `common.h` (path and text) when the file being edited is
    /// a module's own; `exports`: that module's export names.
    pub fn new(ptr: u32, common: Option<(PathBuf, String)>, exports: Vec<String>) -> Self {
        let mut before = vec![Source {
            path: PathBuf::from("<prelude>.h"),
            text: cparse::PRELUDE.to_owned(),
        }];
        if let Some((path, text)) = common {
            before.push(Source { path, text });
        }
        Self {
            ptr,
            path: PathBuf::new(),
            text: String::new(),
            before,
            exports,
            db: TypeDb::new(ptr),
            next: 1,
            out: Vec::new(),
        }
    }

    fn id(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }

    /// Parses everything again and reports the file's errors.
    fn reparse(&mut self) {
        let mut db = TypeDb::new(self.ptr);
        for s in &self.before {
            let _ = cparse::parse(&mut db, &s.text, Mode::C);
        }
        let lines = Lines::new(&self.text);
        let diags = match cparse::parse(&mut db, &self.text, Mode::C) {
            Ok(()) => Vec::new(),
            Err(es) => es
                .into_iter()
                .map(|e| {
                    let l = e.line.saturating_sub(1) as usize;
                    let r = lines.line_range(l);
                    // The whole line, from its first non-space.
                    let indent = lines.indent(l).chars().count();
                    let start = lines.pos(r.start + indent.min(r.len()));
                    Diag {
                        start,
                        end: lines.pos(r.end),
                        severity: Severity::Error,
                        message: e.msg,
                    }
                })
                .collect(),
        };
        self.db = db;
        self.out.push(Answer::Diagnostics(diags));
    }

    fn word_at(&self, at: Pos) -> String {
        let lines = Lines::new(&self.text);
        lines.text(lines.word_at(lines.index(at)))
    }

    /// The word before the one at `at` (`struct` in `struct Fo|`).
    fn word_before(&self, at: Pos) -> String {
        let lines = Lines::new(&self.text);
        let mut i = lines.word_start(lines.index(at));
        while i > 0 && lines.char(i - 1).is_some_and(char::is_whitespace) {
            i -= 1;
        }
        let s = lines.word_start(i);
        lines.text(s..i)
    }

    fn record_doc(&self, i: usize, name: &str) -> String {
        let db = &self.db;
        let r = &db.records[i];
        let kw = if r.kind == RecordKind::Struct {
            "struct"
        } else {
            "union"
        };
        let tag = r.name.clone().unwrap_or_default();
        let mut code = format!("{kw} {} {{", if tag.is_empty() { name } else { &tag });
        if !r.complete {
            code = format!("{kw} {tag}; // declared, not defined");
            return format!("```c\n{code}\n```");
        }
        code.push_str(&format!("   // {} bytes, aligned to {}\n", r.size, r.align));
        for f in &r.fields {
            let n = f.name.clone().unwrap_or_default();
            let bits = f.bits.map(|(_, w)| format!(" : {w}")).unwrap_or_default();
            let decl = format!("    {}{bits};", db.spell(&f.ty, &n));
            code.push_str(&format!("{decl:<36} // +{}\n", f.offset));
        }
        code.push_str("};");
        let mut md = format!("```c\n{code}\n```");
        let doc = db
            .docs
            .get(name)
            .or_else(|| db.docs.get(&format!("{kw} {tag}")));
        if let Some(d) = doc {
            md.push_str("\n\n");
            md.push_str(&doxy::split(d).markdown());
        }
        md
    }

    /// What the cursor is on, as Markdown.
    fn describe(&self, word: &str) -> Option<String> {
        let db = &self.db;
        let doc = |name: &str| {
            db.docs
                .get(name)
                .map(|d| format!("\n\n{}", doxy::split(d).markdown()))
                .unwrap_or_default()
        };
        if let Some(s) = db.funcs.get(word) {
            return Some(format!("```c\n{};\n```{}", db.prototype(s), doc(word)));
        }
        if let Some(t) = db.typedefs.get(word) {
            let inner = match t {
                Type::Alias(n, to) if n == word => &**to,
                t => t,
            };
            if let Type::Record(i) = inner.bare() {
                return Some(self.record_doc(*i, word));
            }
            let size = db.size_of(inner);
            let mut md = format!("```c\ntypedef {};\n```", db.spell(inner, word));
            if size > 0 {
                md.push_str(&format!("\n\n{size} bytes"));
            }
            md.push_str(&doc(word));
            return Some(md);
        }
        if let Some(t) = db.tags.get(word) {
            return match t {
                Type::Record(i) => Some(self.record_doc(*i, word)),
                Type::Enum(i) => {
                    let e = &db.enums[*i];
                    let list: Vec<String> = e
                        .consts
                        .iter()
                        .map(|(n, v)| format!("    {n} = {v},"))
                        .collect();
                    Some(format!(
                        "```c\nenum {word} {{\n{}\n}};\n```{}",
                        list.join("\n"),
                        doc(&format!("enum {word}"))
                    ))
                }
                _ => None,
            };
        }
        if let Some(v) = db.consts.get(word) {
            let hex = if *v < 0 {
                String::new()
            } else {
                format!(" (0x{v:X})")
            };
            return Some(format!(
                "```c\n#define {word} {v}\n```\n\n{v}{hex}{}",
                doc(word)
            ));
        }
        let builtin = match word {
            "char" | "bool" => Some(1),
            "short" | "wchar_t" => Some(2),
            "int" | "long" | "float" => Some(4),
            "double" | "__int64" => Some(8),
            _ => None,
        };
        builtin.map(|n| format!("```c\n{word}\n```\n\n{n} bytes"))
    }

    /// The line where `word` is declared in `text`, roughly: the first
    /// line that uses it as a name in a declaration.
    fn find_decl(text: &str, word: &str) -> Option<(u32, u32)> {
        for (l, line) in text.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") {
                continue;
            }
            let mut from = 0;
            while let Some(k) = line[from..].find(word) {
                let a = from + k;
                let b = a + word.len();
                let before = line[..a].chars().next_back();
                let after = line[b..].chars().next();
                let whole = !before.is_some_and(super::text::is_ident)
                    && !after.is_some_and(super::text::is_ident);
                let rest = line[b..].trim_start();
                let decl = t.starts_with("#define")
                    || t.starts_with("typedef")
                    || rest.starts_with(['(', ';', ',', '{', '=', '['])
                    || line[..a].trim_end().ends_with("struct")
                    || line[..a].trim_end().ends_with("union")
                    || line[..a].trim_end().ends_with("enum");
                if whole && decl {
                    let col = line[..a].encode_utf16().count() as u32;
                    return Some((l as u32, col));
                }
                from = b;
            }
        }
        None
    }

    /// Writes the prelude where the editor can show it.
    /// The prototype of `name` as signature help shows it, with argument
    /// `arg` (from 0) the one being written.
    fn signature_of(&self, name: &str, arg: usize) -> Option<Signature> {
        let db = &self.db;
        let s = db.funcs.get(name)?;
        let docs = db.docs.get(name).map(|d| doxy::split(d));
        let mut label = format!("{} {}(", db.spell(&s.ret, s.conv.keyword()), s.name);
        let mut params = Vec::new();
        let mut param_docs = Vec::new();
        for (i, p) in s.params.iter().enumerate() {
            if i > 0 {
                label.push_str(", ");
            }
            let start = label.chars().count();
            label.push_str(&db.spell(&p.ty, p.name.as_deref().unwrap_or("")));
            params.push((start, label.chars().count()));
            param_docs.push(
                p.name
                    .as_deref()
                    .and_then(|n| docs.as_ref()?.param(n))
                    .map(str::to_owned),
            );
        }
        if s.variadic {
            if !s.params.is_empty() {
                label.push_str(", ");
            }
            let start = label.chars().count();
            label.push_str("...");
            params.push((start, label.chars().count()));
            param_docs.push(None);
        } else if s.params.is_empty() {
            label.push_str("void");
        }
        label.push(')');
        // Past the last one, a variadic function is still on its `...`.
        let active = if s.variadic {
            arg.min(params.len().saturating_sub(1))
        } else {
            arg
        };
        Some(Signature {
            label,
            params,
            param_docs,
            active,
            doc: docs.map(|d| d.markdown()).filter(|m| !m.trim().is_empty()),
        })
    }

    fn prelude_file() -> Option<PathBuf> {
        let dir = crate::sigs::decls_dir()?.join(".dlli");
        let path = dir.join("prelude.h");
        let text = format!(
            "/* The Windows types dlli knows before any declaration of yours. Read-only:\n   dlli writes this file again. */\n\n{}",
            cparse::PRELUDE
        );
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::create_dir_all(&dir).ok()?;
            std::fs::write(&path, text).ok()?;
        }
        Some(path)
    }
}

/// The call or prototype whose parentheses `at` (a char index) is inside:
/// the name before the `(` and which argument, from 0, the cursor is on.
fn call_at(text: &str, at: usize) -> Option<(String, usize)> {
    let before: Vec<char> = text.chars().take(at).collect();
    let (mut depth, mut arg) = (0usize, 0usize);
    for i in (0..before.len()).rev() {
        match before[i] {
            ')' => depth += 1,
            '(' if depth > 0 => depth -= 1,
            '(' => {
                let mut end = i;
                while end > 0 && before[end - 1].is_whitespace() {
                    end -= 1;
                }
                let mut start = end;
                while start > 0 && (before[start - 1].is_alphanumeric() || before[start - 1] == '_')
                {
                    start -= 1;
                }
                let name: String = before[start..end].iter().collect();
                return (!name.is_empty()).then_some((name, arg));
            }
            ',' if depth == 0 => arg += 1,
            ';' | '{' | '}' => return None,
            _ => {}
        }
    }
    None
}

impl Service for CService {
    fn open(&mut self, path: &Path, text: &str) {
        self.path = path.to_path_buf();
        self.text = text.to_owned();
        self.reparse();
    }

    fn change(&mut self, text: &str) {
        self.text = text.to_owned();
        self.reparse();
    }

    fn complete(&mut self, at: Pos) -> u64 {
        let req = self.id();
        let db = &self.db;
        let mut items: Vec<Item> = Vec::new();
        let mut add = |label: &str, kind: ItemKind, detail: Option<String>, doc: Option<String>| {
            items.push(Item {
                label: label.to_owned(),
                kind,
                detail,
                doc,
                insert: label.trim_start_matches('#').to_owned(),
                snippet: false,
                replace: None,
                filter: label.trim_start_matches('#').to_owned(),
                sort: label.to_owned(),
                data: None,
            });
        };
        let doc = |name: &str| db.docs.get(name).map(|d| doxy::split(d).markdown());
        let prev = self.word_before(at);
        if matches!(prev.as_str(), "struct" | "union" | "enum") {
            for (name, t) in &db.tags {
                let fits = match (prev.as_str(), t) {
                    ("enum", Type::Enum(_)) => true,
                    ("struct", Type::Record(i)) => db.records[*i].kind == RecordKind::Struct,
                    ("union", Type::Record(i)) => db.records[*i].kind == RecordKind::Union,
                    _ => false,
                };
                if fits {
                    add(name, ItemKind::Type, None, doc(&format!("{prev} {name}")));
                }
            }
        } else {
            for k in KEYWORDS {
                add(k, ItemKind::Keyword, None, None);
            }
            for (name, t) in &db.typedefs {
                let inner = match t {
                    Type::Alias(n, to) if n == name => &**to,
                    t => t,
                };
                add(name, ItemKind::Type, Some(db.spell(inner, "")), doc(name));
            }
            for (name, v) in &db.consts {
                add(name, ItemKind::Constant, Some(v.to_string()), doc(name));
            }
            for (name, s) in &db.funcs {
                add(name, ItemKind::Function, Some(db.prototype(s)), doc(name));
            }
            for e in &self.exports {
                if !db.funcs.contains_key(e) {
                    add(
                        e,
                        ItemKind::Function,
                        Some("export, not declared yet".into()),
                        None,
                    );
                }
            }
            // Undeclared exports after what's declared, when they match as well.
            for it in &mut items {
                if it.detail.as_deref() == Some("export, not declared yet") {
                    it.sort = format!("~{}", it.label);
                }
            }
        }
        self.out.push(Answer::Completion {
            req,
            items,
            incomplete: false,
        });
        req
    }

    fn resolve(&mut self, _: u64, _: usize, _: &Item) -> Option<u64> {
        None
    }

    fn hover(&mut self, at: Pos) -> u64 {
        let req = self.id();
        let word = self.word_at(at);
        let markdown = (!word.is_empty()).then(|| self.describe(&word)).flatten();
        self.out.push(Answer::Hover { req, markdown });
        req
    }

    fn signature(&mut self, at: Pos) -> u64 {
        let req = self.id();
        let lines = Lines::new(&self.text);
        let sig = call_at(&self.text, lines.index(at))
            .and_then(|(name, arg)| self.signature_of(&name, arg));
        self.out.push(Answer::Signature { req, sig });
        req
    }

    fn definition(&mut self, at: Pos) -> u64 {
        let req = self.id();
        let word = self.word_at(at);
        let mut target = None;
        if !word.is_empty() {
            if let Some((line, col)) = Self::find_decl(&self.text, &word) {
                target = Some(Target {
                    path: self.path.clone(),
                    pos: Pos { line, col },
                });
            } else {
                for s in self.before.iter().rev() {
                    if let Some((line, col)) = Self::find_decl(&s.text, &word) {
                        let (path, line) = if s.path.to_string_lossy() == "<prelude>.h" {
                            // The prelude file starts with three lines of its own.
                            match Self::prelude_file() {
                                Some(p) => (p, line + 3),
                                None => break,
                            }
                        } else {
                            (s.path.clone(), line)
                        };
                        target = Some(Target {
                            path,
                            pos: Pos { line, col },
                        });
                        break;
                    }
                }
            }
        }
        self.out.push(Answer::Definition { req, target });
        req
    }

    fn poll(&mut self) -> Vec<Answer> {
        std::mem::take(&mut self.out)
    }

    fn triggers(&self) -> &'static [char] {
        &[]
    }

    fn status(&self) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "/// A rectangle.\ntypedef struct SDL_Rect { int x, y; int w, h; } SDL_Rect;\n\
                     #define SDL_INIT_VIDEO 0x20 /**< video */\n\
                     int __cdecl SDL_Init(unsigned flags);\nstruct SDL_Rect* bad(;\n";

    fn svc() -> CService {
        let mut s = CService::new(8, None, vec!["SDL_Init".into(), "SDL_Quit".into()]);
        s.open(Path::new("SDL2.dll.h"), H);
        s
    }

    #[test]
    fn errors_hover_and_completion() {
        let mut s = svc();
        let a = s.poll();
        let Answer::Diagnostics(d) = &a[0] else {
            panic!("{a:?}")
        };
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].start.line, 4);

        s.hover(Pos { line: 1, col: 18 });
        let Answer::Hover {
            markdown: Some(md), ..
        } = &s.poll()[0]
        else {
            panic!()
        };
        assert!(md.contains("16 bytes, aligned to 4"), "{md}");
        assert!(md.contains("+12"), "{md}");
        assert!(md.contains("A rectangle."), "{md}");

        s.hover(Pos { line: 2, col: 10 });
        let Answer::Hover {
            markdown: Some(md), ..
        } = &s.poll()[0]
        else {
            panic!()
        };
        assert!(md.contains("32 (0x20)") && md.contains("video"), "{md}");

        s.complete(Pos { line: 0, col: 0 });
        let Answer::Completion { items, .. } = &s.poll()[0] else {
            panic!()
        };
        let find = |l: &str| items.iter().find(|i| i.label == l);
        assert!(find("SDL_Rect").is_some());
        assert!(find("DWORD").is_some(), "the prelude's types");
        assert_eq!(
            find("SDL_Init").unwrap().detail.as_deref(),
            Some("int __cdecl SDL_Init(unsigned int flags)")
        );
        assert_eq!(
            find("SDL_Quit").unwrap().detail.as_deref(),
            Some("export, not declared yet")
        );

        // `SDL_Rect` in `struct SDL_Rect* bad(;`
        s.definition(Pos { line: 4, col: 8 });
        let Answer::Definition {
            target: Some(t), ..
        } = &s.poll()[0]
        else {
            panic!()
        };
        assert_eq!(t.pos.line, 1);
    }

    #[test]
    fn signature_help() {
        assert_eq!(call_at("x = f(a, g(b), ", 15), Some(("f".into(), 2)));
        assert_eq!(call_at("SDL_Init (", 10), Some(("SDL_Init".into(), 0)));
        assert_eq!(call_at("f(a); g", 7), None);
        let s = svc();
        let sig = s.signature_of("SDL_Init", 0).unwrap();
        assert_eq!(sig.label, "int __cdecl SDL_Init(unsigned int flags)");
        let (a, b) = sig.params[0];
        let p: String = sig.label.chars().skip(a).take(b - a).collect();
        assert_eq!(p, "unsigned int flags");
        assert!(s.signature_of("nope", 0).is_none());
    }
}
