//! Declarations as Lua type annotations (`---@meta`), for the Lua language
//! server: the module's functions, constants and structs, with their docs,
//! so `sdl.SDL_CreateWindow` completes with its parameters and hovers with
//! what the header says about it.
//!
//! The open file's library is the class `dlli.lib`, which is what
//! `dlli.load()` returns.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use super::doxy;
use super::{RecordKind, Sig, Type, TypeDb};

const KEYWORDS: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

fn ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && c.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

fn lua_name(s: &str) -> String {
    if KEYWORDS.contains(&s) {
        format!("{s}_")
    } else {
        s.to_owned()
    }
}

/// `--- text` for each line.
fn comment(out: &mut String, text: &str) {
    for l in text.lines() {
        if l.is_empty() {
            out.push_str("---\n");
        } else {
            let _ = writeln!(out, "--- {l}");
        }
    }
}

struct M<'a> {
    db: &'a TypeDb,
    /// Record index -> the class it's known by (`SDL_Rect`).
    classes: HashMap<usize, String>,
}

impl M<'_> {
    /// The Lua type of a value of C type `t`. `arg`: what a call accepts,
    /// which is wider than what comes back.
    fn lua(&self, t: &Type, arg: bool) -> String {
        match t.bare() {
            Type::Void => "nil".into(),
            Type::Bool => "boolean".into(),
            Type::Int { bytes: 8, .. } => {
                if arg {
                    "integer|ffi.cdata*".into()
                } else {
                    "ffi.cdata*".into()
                }
            }
            Type::Int { .. } | Type::Enum(_) | Type::Char8 | Type::Char16 => "integer".into(),
            Type::Float | Type::Double => "number".into(),
            Type::Ptr(to) => {
                let class = match to.bare() {
                    Type::Char8 | Type::Char16 if arg => return "string|ffi.cdata*|nil".into(),
                    Type::Fn(_) => {
                        return if arg {
                            "function|ffi.cdata*|nil".into()
                        } else {
                            "ffi.cdata*".into()
                        };
                    }
                    Type::Record(i) => self.classes.get(i).cloned(),
                    _ => None,
                };
                match (class, arg) {
                    (Some(c), true) => format!("{c}|ffi.cdata*|nil"),
                    (Some(c), false) => c,
                    (None, true) => "ffi.cdata*|nil".into(),
                    (None, false) => "ffi.cdata*".into(),
                }
            }
            Type::Record(i) => self
                .classes
                .get(i)
                .cloned()
                .unwrap_or_else(|| "ffi.cdata*".into()),
            Type::Fn(_) => "function|ffi.cdata*".into(),
            _ => "ffi.cdata*".into(),
        }
    }

    fn function(&self, out: &mut String, s: &Sig) {
        let doc = self
            .db
            .docs
            .get(&s.name)
            .map(|d| doxy::split(d))
            .unwrap_or_default();
        if !doc.text.is_empty() {
            comment(out, &doc.text);
            out.push_str("---\n");
        }
        let _ = writeln!(out, "--- ```c\n--- {}\n--- ```", self.db.prototype(s));
        for (h, body) in &doc.notes {
            let _ = writeln!(out, "---\n--- **{h}** {body}");
        }
        let mut names = Vec::new();
        for (k, p) in s.params.iter().enumerate() {
            let name = match &p.name {
                Some(n) if ident(n) => lua_name(n),
                _ => format!("arg{}", k + 1),
            };
            let what = p.name.as_deref().and_then(|n| doc.param(n)).unwrap_or("");
            let c = self.db.spell(&p.ty, "");
            let _ = writeln!(
                out,
                "---@param {name} {} `{c}`{}",
                self.lua(&p.ty, true),
                if what.is_empty() {
                    String::new()
                } else {
                    format!(" {what}")
                }
            );
            names.push(name);
        }
        if s.variadic {
            out.push_str("---@param ... any\n");
            names.push("...".into());
        }
        if !matches!(s.ret.bare(), Type::Void) {
            let _ = writeln!(
                out,
                "---@return {} # `{}`{}",
                self.lua(&s.ret, false),
                self.db.spell(&s.ret, ""),
                doc.returns
                    .as_deref()
                    .map(|r| format!(" {r}"))
                    .unwrap_or_default()
            );
        }
        let _ = writeln!(out, "function lib.{}({}) end\n", s.name, names.join(", "));
    }

    fn record(&self, out: &mut String, i: usize, class: &str) {
        let r = &self.db.records[i];
        let kw = if r.kind == RecordKind::Struct {
            "struct"
        } else {
            "union"
        };
        let tag = r.name.as_ref().map(|n| format!("{kw} {n}"));
        let doc = self
            .db
            .docs
            .get(class)
            .or_else(|| tag.as_ref().and_then(|t| self.db.docs.get(t)));
        if let Some(d) = doc {
            comment(out, &doxy::split(d).markdown());
        }
        let _ = writeln!(out, "---@class {class}: ffi.cdata*");
        self.fields(out, i);
        out.push('\n');
    }

    /// Fields, with those of anonymous members brought up a level, as C
    /// (and LuaJIT) reach them.
    fn fields(&self, out: &mut String, i: usize) {
        for f in &self.db.records[i].fields {
            match (&f.name, f.ty.bare()) {
                (None, Type::Record(j)) => self.fields(out, *j),
                (Some(n), _) if ident(n) => {
                    let doc = self
                        .db
                        .field_docs
                        .get(&(i, n.clone()))
                        .map(|d| d.replace('\n', " "));
                    let _ = writeln!(
                        out,
                        "---@field {n} {} `{}`{}",
                        self.lua(&f.ty, false),
                        self.db.spell(&f.ty, ""),
                        doc.map(|d| format!(" {d}")).unwrap_or_default()
                    );
                }
                _ => {}
            }
        }
    }
}

/// The stub for the open file's library. `file`: its name, for the header.
pub fn stub(db: &TypeDb, file: &str) -> String {
    stub_as(db, file, "dlli.lib")
}

/// The class name a library named to `dlli.load_from` gets:
/// `dlli.lib.SDL2_mixer` for `SDL2_mixer.dll`.
pub fn lib_class(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let ident: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("dlli.lib.{ident}")
}

/// As [`stub`], the library being the class `class`.
pub fn stub_as(db: &TypeDb, file: &str, class: &str) -> String {
    // A struct is best known by a typedef that names it directly.
    let mut classes: HashMap<usize, String> = HashMap::new();
    let mut typedefs: Vec<(&String, &Type)> = db.typedefs.iter().collect();
    typedefs.sort_by(|a, b| a.0.cmp(b.0));
    for (name, t) in &typedefs {
        let inner = match t {
            Type::Alias(n, to) if n == *name => &**to,
            t => t,
        };
        if let Type::Record(i) = inner
            && ident(name)
        {
            let tag = db.records[*i].name.as_deref();
            let better = tag == Some(name.as_str()) || !classes.contains_key(i);
            if better {
                classes.insert(*i, (*name).clone());
            }
        }
    }
    for (i, r) in db.records.iter().enumerate() {
        if let Some(n) = &r.name
            && ident(n)
        {
            classes.entry(i).or_insert_with(|| n.clone());
        }
    }
    let m = M { db, classes };

    let mut out = String::new();
    let _ = writeln!(
        out,
        "---@meta\n-- What dlli knows of {file}: its declarations as Lua types.\n\
         -- dlli writes this file again whenever they change; edit the .h instead.\n"
    );
    let _ = writeln!(out, "---@class {class}: ffi.namespace*\nlocal lib = {{}}\n");

    let mut funcs: Vec<&Sig> = db.funcs.values().filter(|s| ident(&s.name)).collect();
    funcs.sort_by(|a, b| a.name.cmp(&b.name));
    for s in funcs {
        m.function(&mut out, s);
    }

    let consts: BTreeMap<&String, &i64> = db.consts.iter().filter(|(n, _)| ident(n)).collect();
    for (n, v) in consts {
        if let Some(d) = db.docs.get(n) {
            comment(&mut out, &doxy::split(d).markdown());
        }
        let _ = writeln!(out, "lib.{n} = {v}\n");
    }

    let mut records: Vec<(&usize, &String)> = m.classes.iter().collect();
    records.sort_by(|a, b| a.1.cmp(b.1));
    for (i, class) in records {
        if db.records[*i].complete {
            m.record(&mut out, *i, class);
        } else {
            let _ = writeln!(out, "---@class {class}: ffi.cdata*\n");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctype::cparse::{self, Mode};

    #[test]
    fn stub_carries_types_and_docs() {
        let mut db = TypeDb::with_prelude(8);
        cparse::parse(
            &mut db,
            r#"
            /// A rectangle.
            typedef struct SDL_Rect { int x, y; int w; /**< how wide */ int h; } SDL_Rect;
            typedef struct SDL_Window SDL_Window;
            #define SDL_INIT_VIDEO 0x20 /**< video */
            /**
             * Create a window.
             *
             * \param title the title
             * \returns the window, or NULL
             * \since SDL 2.0.0
             */
            SDL_Window* __cdecl SDL_CreateWindow(const char* title, int x, int y, int w, int h, unsigned int end);
            int __cdecl SDL_GetRect(SDL_Rect* rect);
            "#,
            Mode::C,
        )
        .unwrap();
        let s = stub(&db, "SDL2.dll");
        assert!(
            s.contains(
                "--- Create a window.\n---\n--- ```c\n--- SDL_Window* __cdecl SDL_CreateWindow("
            ),
            "{s}"
        );
        assert!(
            s.contains("---@param title string|ffi.cdata*|nil `const char*` the title\n"),
            "{s}"
        );
        assert!(s.contains("---@param end_ integer `unsigned int`\n"), "{s}");
        assert!(
            s.contains("---@return SDL_Window # `SDL_Window*` the window, or NULL\n"),
            "{s}"
        );
        assert!(
            s.contains("function lib.SDL_CreateWindow(title, x, y, w, h, end_) end"),
            "{s}"
        );
        assert!(
            s.contains("---@param rect SDL_Rect|ffi.cdata*|nil `SDL_Rect*`"),
            "{s}"
        );
        assert!(s.contains("--- video\nlib.SDL_INIT_VIDEO = 32\n"), "{s}");
        assert!(
            s.contains(
                "--- A rectangle.\n---@class SDL_Rect: ffi.cdata*\n---@field x integer `int`\n"
            ),
            "{s}"
        );
        assert!(s.contains("---@field w integer `int` how wide\n"), "{s}");
        assert!(s.contains("---@class SDL_Window: ffi.cdata*\n"), "{s}");
    }
}
