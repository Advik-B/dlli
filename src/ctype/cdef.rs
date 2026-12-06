//! Declarations as LuaJIT reads them: a `TypeDb` written out as text for
//! `ffi.cdef`, so a script sees the same types, layouts and prototypes the
//! Call form does.
//!
//! C needs a name declared before it's used and a struct complete before
//! it's held by value, so the text is ordered: forward declarations of every
//! struct first, then typedefs, enums and struct bodies, each after what it
//! needs; then constants and prototypes. Anonymous structs that are named by
//! a typedef get a made-up tag (`__dlli_r3`); anonymous members stay inline.
//! Layout comes across as `#pragma pack` and `aligned`, so LuaJIT lays every
//! struct out as dlli did.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use super::{Enum, Record, RecordKind, Sig, Type, TypeDb};

/// Names LuaJIT knows already; declaring them again is an error.
const BUILTIN: &[&str] = &[
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "intptr_t",
    "uintptr_t",
    "size_t",
    "ptrdiff_t",
    "wchar_t",
    "va_list",
    "bool",
];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Item {
    Typedef(usize),
    Record(usize),
    Enum(usize),
}

struct W<'a> {
    db: &'a TypeDb,
    /// Typedef names in a fixed order; `Item::Typedef` indexes this.
    names: Vec<&'a str>,
    /// Typedefs that are written out (or built in): spelled by name.
    named: HashSet<&'a str>,
    /// Anonymous records written inside their parent, never on their own.
    inline: HashSet<usize>,
    done: HashSet<Item>,
    busy: HashSet<Item>,
    out: String,
    /// For a header dlli reads back, not LuaJIT: an enum keeps its own
    /// integer type (`enum X : uint16_t { ... }`).
    typed_enums: bool,
}

fn ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && c.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// The fixed-size name of an integer: `int32_t`, `uint8_t`.
fn int_name(bytes: u8, signed: bool) -> String {
    format!("{}int{}_t", if signed { "" } else { "u" }, bytes as u32 * 8)
}

impl<'a> W<'a> {
    fn record_tag(&self, i: usize) -> String {
        match &self.db.records[i].name {
            Some(n) if ident(n) => n.clone(),
            _ => format!("__dlli_r{i}"),
        }
    }

    fn enum_tag(&self, i: usize) -> String {
        match &self.db.enums[i].name {
            Some(n) if ident(n) => n.clone(),
            _ => format!("__dlli_e{i}"),
        }
    }

    /// Whether an enum is int-sized, as LuaJIT's are; others are spelled as
    /// their integer type.
    fn enum_is_int(&self, e: &Enum) -> bool {
        self.typed_enums || self.db.size_of(&e.base) == 4
    }

    fn spelled_by_name(&self, t: &Type) -> bool {
        matches!(t, Type::Alias(n, _) if self.named.contains(n.as_str()))
    }

    /// `t` as a declaration of `inner`.
    fn spell(&self, t: &Type, inner: &str) -> String {
        let (h, d) = self.parts(t, inner.to_owned());
        if d.is_empty() { h } else { format!("{h} {d}") }
    }

    fn parts(&self, t: &Type, inner: String) -> (String, String) {
        match t {
            Type::Alias(n, _) if self.named.contains(n.as_str()) => (n.clone(), inner),
            Type::Alias(_, to) => self.parts(to, inner),
            Type::Ptr(to) => {
                let under = if self.spelled_by_name(to) {
                    &**to
                } else {
                    self.under(to)
                };
                if matches!(under, Type::Fn(_) | Type::Array(..)) && !self.spelled_by_name(to) {
                    self.parts(to, format!("(*{inner})"))
                } else {
                    let (h, d) = self.parts(to, inner);
                    (format!("{h}*"), d)
                }
            }
            Type::Array(e, n) => self.parts(e, format!("{inner}[{n}]")),
            Type::Fn(s) => {
                let params = self.params(s);
                self.parts(&s.ret, format!("{} {inner}({params})", s.conv.keyword()))
            }
            Type::Const(to) => {
                let (h, d) = self.parts(to, inner);
                (format!("const {h}"), d)
            }
            Type::Void => ("void".into(), inner),
            Type::Bool => ("bool".into(), inner),
            Type::Char8 => ("char".into(), inner),
            Type::Char16 => ("wchar_t".into(), inner),
            Type::Float => ("float".into(), inner),
            Type::Double => ("double".into(), inner),
            Type::Int { bytes, signed } => (int_name(*bytes, *signed), inner),
            Type::Record(i) => {
                let kw = match self.db.records[*i].kind {
                    RecordKind::Struct => "struct",
                    RecordKind::Union => "union",
                };
                (format!("{kw} {}", self.record_tag(*i)), inner)
            }
            Type::Enum(i) => {
                let e = &self.db.enums[*i];
                if self.enum_is_int(e) {
                    (format!("enum {}", self.enum_tag(*i)), inner)
                } else {
                    self.parts(&e.base, inner)
                }
            }
            Type::Opaque(n) => (format!("struct {}", opaque_tag(n)), inner),
        }
    }

    /// Under typedefs that are dissolved (not spelled by name) and const.
    fn under<'t>(&self, mut t: &'t Type) -> &'t Type {
        loop {
            match t {
                Type::Alias(n, to) if !self.named.contains(n.as_str()) => t = to,
                Type::Const(to) => t = to,
                _ => return t,
            }
        }
    }

    fn params(&self, s: &Sig) -> String {
        let mut p: Vec<String> = s
            .params
            .iter()
            .map(|p| self.spell(&p.ty, p.name.as_deref().filter(|n| ident(n)).unwrap_or("")))
            .collect();
        if s.variadic {
            p.push("...".into());
        } else if p.is_empty() {
            p.push("void".into());
        }
        p.join(", ")
    }

    /// What must come before a use of `t`. `whole`: the use needs its size
    /// (a field or an array element), not just its name.
    fn needs(&self, t: &Type, whole: bool, out: &mut Vec<Item>) {
        match t {
            Type::Alias(n, to) => {
                if let Some(k) = self.names.iter().position(|m| *m == n) {
                    out.push(Item::Typedef(k));
                }
                if whole || !self.named.contains(n.as_str()) {
                    self.needs(to, whole, out);
                } else {
                    // Only the name is needed, but enums are never forward.
                    self.needs_enums(to, out);
                }
            }
            Type::Const(to) => self.needs(to, whole, out),
            Type::Ptr(to) => self.needs(to, false, out),
            Type::Array(e, _) => self.needs(e, true, out),
            Type::Record(i) => {
                if self.inline.contains(i) {
                    self.record_needs(*i, out);
                } else if whole {
                    out.push(Item::Record(*i));
                }
            }
            Type::Enum(i) => out.push(Item::Enum(*i)),
            Type::Fn(s) => {
                self.needs(&s.ret, false, out);
                for p in &s.params {
                    self.needs(&p.ty, false, out);
                }
            }
            _ => {}
        }
    }

    fn needs_enums(&self, t: &Type, out: &mut Vec<Item>) {
        match t {
            Type::Enum(i) => out.push(Item::Enum(*i)),
            Type::Alias(_, to) | Type::Const(to) => self.needs_enums(to, out),
            _ => {}
        }
    }

    fn record_needs(&self, i: usize, out: &mut Vec<Item>) {
        for f in &self.db.records[i].fields {
            self.needs(&f.ty, true, out);
        }
    }

    fn item_needs(&self, item: Item) -> Vec<Item> {
        let mut out = Vec::new();
        match item {
            Item::Typedef(k) => {
                let name = self.names[k];
                let t = match &self.db.typedefs[name] {
                    Type::Alias(n, to) if n == name => &**to,
                    t => t,
                };
                self.needs(t, false, &mut out);
            }
            Item::Record(i) => self.record_needs(i, &mut out),
            Item::Enum(_) => {}
        }
        out
    }

    fn visit(&mut self, item: Item) {
        if self.done.contains(&item) || !self.busy.insert(item) {
            return;
        }
        for n in self.item_needs(item) {
            if n != item {
                self.visit(n);
            }
        }
        self.busy.remove(&item);
        self.done.insert(item);
        self.emit(item);
    }

    fn emit(&mut self, item: Item) {
        match item {
            Item::Typedef(k) => {
                let name = self.names[k];
                if BUILTIN.contains(&name) {
                    return;
                }
                let t = &self.db.typedefs[name];
                // Spell what it stands for, not itself.
                let (h, d) = match t {
                    Type::Alias(n, to) if n == name => self.parts(to, name.to_owned()),
                    t => self.parts(t, name.to_owned()),
                };
                let decl = if d.is_empty() { h } else { format!("{h} {d}") };
                let _ = writeln!(self.out, "typedef {decl};");
            }
            Item::Record(i) => {
                if !self.db.records[i].complete {
                    return;
                }
                let body = self.record_body(i, "");
                let r = &self.db.records[i];
                let natural = self.natural_align(r);
                let kw = match r.kind {
                    RecordKind::Struct => "struct",
                    RecordKind::Union => "union",
                };
                let tag = self.record_tag(i);
                if r.align < natural {
                    let _ = writeln!(self.out, "#pragma pack(push, {})", r.align.max(1));
                    let _ = writeln!(self.out, "{kw} {tag} {body};");
                    let _ = writeln!(self.out, "#pragma pack(pop)");
                } else if r.align > natural {
                    let _ = writeln!(
                        self.out,
                        "{kw} __attribute__((aligned({}))) {tag} {body};",
                        r.align
                    );
                } else {
                    let _ = writeln!(self.out, "{kw} {tag} {body};");
                }
            }
            Item::Enum(i) => {
                let e = &self.db.enums[i];
                let four = self.db.size_of(&e.base) == 4;
                let mut consts: Vec<String> = e
                    .consts
                    .iter()
                    .filter(|(n, _)| ident(n))
                    .filter_map(|&(ref n, v)| {
                        if self.typed_enums {
                            return Some(format!("{n} = {v}"));
                        }
                        // LuaJIT's enums are ints: a DWORD's 0xFFFFFFF6 goes
                        // as the same bits, -10. lib.X reads the real value.
                        let v = i32::try_from(v)
                            .ok()
                            .or_else(|| four.then(|| u32::try_from(v).ok().map(|u| u as i32))?)?;
                        Some(format!("{n} = {v}"))
                    })
                    .collect();
                if self.enum_is_int(e) {
                    if consts.is_empty() {
                        // C has no empty enum.
                        consts.push(format!("__dlli_e{i}_none = 0"));
                    }
                    let base = if self.db.size_of(&e.base) == 4 {
                        String::new()
                    } else {
                        format!(" : {}", self.spell(&e.base, ""))
                    };
                    let _ = writeln!(
                        self.out,
                        "enum {}{base} {{ {} }};",
                        self.enum_tag(i),
                        consts.join(", ")
                    );
                } else if !consts.is_empty() {
                    // Its type is spelled as its integer; the names still count.
                    let _ = writeln!(self.out, "enum {{ {} }};", consts.join(", "));
                }
            }
        }
    }

    /// The widest alignment of a record's members, before any packing.
    fn natural_align(&self, r: &Record) -> u32 {
        r.fields
            .iter()
            .map(|f| match self.db.record(&f.ty) {
                // A packed member keeps its own (smaller) alignment.
                Some(_) => self.db.align_of(&f.ty),
                None => self.natural_of(&f.ty),
            })
            .max()
            .unwrap_or(1)
    }

    fn natural_of(&self, t: &Type) -> u32 {
        match t {
            Type::Array(e, _) => self.natural_of(e),
            Type::Alias(_, t) | Type::Const(t) => self.natural_of(t),
            t => self.db.align_of(t),
        }
    }

    /// `{ int a; struct { ... }; }`
    fn record_body(&self, i: usize, indent: &str) -> String {
        let r = &self.db.records[i];
        let inner = format!("{indent}    ");
        let mut s = String::from("{\n");
        for f in &r.fields {
            let name = f.name.as_deref().filter(|n| ident(n));
            let decl = match (&f.ty, name) {
                // An anonymous struct or union member: written in place.
                (Type::Record(j), None) if self.inline.contains(j) => {
                    let kw = match self.db.records[*j].kind {
                        RecordKind::Struct => "struct",
                        RecordKind::Union => "union",
                    };
                    format!("{kw} {}", self.record_body(*j, &inner))
                }
                (t, name) => self.spell(t, name.unwrap_or("")),
            };
            match f.bits {
                Some((_, w)) => {
                    let _ = writeln!(s, "{inner}{decl} : {w};");
                }
                None => {
                    let _ = writeln!(s, "{inner}{decl};");
                }
            }
        }
        s.push_str(indent);
        s.push('}');
        s
    }
}

fn opaque_tag(n: &str) -> String {
    let s: String = n
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("__dlli_o_{s}")
}

fn collect_opaque(t: &Type, out: &mut HashSet<String>) {
    match t {
        Type::Opaque(n) => {
            out.insert(n.clone());
        }
        Type::Alias(_, t) | Type::Const(t) | Type::Ptr(t) | Type::Array(t, _) => {
            collect_opaque(t, out)
        }
        Type::Fn(s) => {
            collect_opaque(&s.ret, out);
            for p in &s.params {
                collect_opaque(&p.ty, out);
            }
        }
        _ => {}
    }
}

/// A writer for `db`, nothing written yet.
fn writer(db: &TypeDb) -> W<'_> {
    let mut names: Vec<&str> = db
        .typedefs
        .keys()
        .map(String::as_str)
        .filter(|n| ident(n))
        .collect();
    names.sort_unstable();
    let mut named: HashSet<&str> = names.iter().copied().collect();
    named.extend(BUILTIN.iter().copied());

    // Anonymous records held by an anonymous member go inside their parent.
    let mut inline = HashSet::new();
    for r in &db.records {
        for f in &r.fields {
            if let (None, Type::Record(j)) = (&f.name, &f.ty)
                && db.records[*j].name.is_none()
            {
                inline.insert(*j);
            }
        }
    }

    W {
        db,
        names,
        named,
        inline,
        done: HashSet::new(),
        busy: HashSet::new(),
        out: String::new(),
        typed_enums: false,
    }
}

/// The whole database as `ffi.cdef` text.
pub fn cdef(db: &TypeDb) -> String {
    let mut w = writer(db);

    let mut opaque = HashSet::new();
    for t in db.typedefs.values() {
        collect_opaque(t, &mut opaque);
    }
    for s in db.funcs.values() {
        collect_opaque(&Type::Fn(Box::new(s.clone())), &mut opaque);
    }
    let mut opaque: Vec<_> = opaque.into_iter().collect();
    opaque.sort();
    for n in opaque {
        let _ = writeln!(w.out, "struct {};", opaque_tag(&n));
    }

    for i in 0..db.records.len() {
        if !w.inline.contains(&i) {
            let kw = match db.records[i].kind {
                RecordKind::Struct => "struct",
                RecordKind::Union => "union",
            };
            let _ = writeln!(w.out, "{kw} {};", w.record_tag(i));
        }
    }
    for k in 0..w.names.len() {
        w.visit(Item::Typedef(k));
    }
    for i in 0..db.records.len() {
        if !w.inline.contains(&i) {
            w.visit(Item::Record(i));
        }
    }
    for i in 0..db.enums.len() {
        w.visit(Item::Enum(i));
    }

    // `#define`s: the constants no enum declares.
    let in_enums: HashSet<&str> = db
        .enums
        .iter()
        .flat_map(|e| e.consts.iter().map(|(n, _)| n.as_str()))
        .collect();
    let taken: HashSet<&str> = w
        .names
        .iter()
        .copied()
        .chain(db.funcs.keys().map(String::as_str))
        .collect();
    let mut defines: Vec<(&String, &i64)> = db
        .consts
        .iter()
        .filter(|(n, _)| ident(n) && !in_enums.contains(n.as_str()) && !taken.contains(n.as_str()))
        .collect();
    defines.sort();
    for (n, v) in defines {
        // LuaJIT keeps constants of up to 32 bits; bigger ones are in `consts`.
        if i32::try_from(*v).is_ok() {
            let _ = writeln!(w.out, "static const int {n} = {v};");
        } else if u32::try_from(*v).is_ok() {
            let _ = writeln!(w.out, "static const unsigned int {n} = {v}u;");
        }
    }

    let mut funcs: Vec<&Sig> = db.funcs.values().filter(|s| ident(&s.name)).collect();
    funcs.sort_by(|a, b| a.name.cmp(&b.name));
    for s in funcs {
        let t = Type::Fn(Box::new(s.clone()));
        let _ = writeln!(w.out, "{};", w.spell(&t, &s.name));
    }
    w.out
}

/// The types `db` has and `base` hasn't (`db` is `base` with more added),
/// as C for a header: forward declarations, then typedefs, structs, unions
/// and enums, each after what it needs, so `cparse` reads them back with
/// the same layout. What `base` has (the prelude, common.h) isn't written.
pub fn c_types(db: &TypeDb, base: &TypeDb) -> String {
    let mut w = writer(db);
    w.typed_enums = true;
    for (k, n) in w.names.iter().enumerate() {
        if base.typedefs.contains_key(*n) {
            w.done.insert(Item::Typedef(k));
        }
    }
    let old_records = base.records.len().min(db.records.len());
    for i in 0..old_records {
        w.done.insert(Item::Record(i));
    }
    for i in 0..base.enums.len().min(db.enums.len()) {
        w.done.insert(Item::Enum(i));
    }
    for i in old_records..db.records.len() {
        if !w.inline.contains(&i) {
            let kw = match db.records[i].kind {
                RecordKind::Struct => "struct",
                RecordKind::Union => "union",
            };
            let _ = writeln!(w.out, "{kw} {};", w.record_tag(i));
        }
    }
    for k in 0..w.names.len() {
        w.visit(Item::Typedef(k));
    }
    for i in old_records..db.records.len() {
        if !w.inline.contains(&i) {
            w.visit(Item::Record(i));
        }
    }
    for i in 0..db.enums.len() {
        w.visit(Item::Enum(i));
    }
    w.out
}

/// Every constant (enum members and `#define`s), for the module table:
/// LuaJIT's own can't hold the ones wider than 32 bits.
pub fn consts(db: &TypeDb) -> HashMap<String, i64> {
    db.consts
        .iter()
        .filter(|(n, _)| ident(n))
        .map(|(n, v)| (n.clone(), *v))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctype::cparse::{self, Mode};

    const SAMPLE: &str = r#"
        #define SDL_INIT_VIDEO 0x00000020
        #define BIG 0x100000000
        typedef unsigned int Uint32;
        typedef struct SDL_Window SDL_Window;
        typedef struct SDL_Rect { int x, y; int w, h; } SDL_Rect;
        typedef struct { SDL_Rect r[2]; unsigned char flags : 3; unsigned char more : 5; } Pair;
        typedef enum { SDL_FALSE = 0, SDL_TRUE = 1 } SDL_bool;
        typedef int (__cdecl *SDL_EventFilter)(void* userdata, SDL_Rect* event);
        #pragma pack(push, 1)
        typedef struct Packed { char c; DWORD d; SDL_Rect r; } Packed;
        #pragma pack(pop)
        typedef struct Holder { union { int i; float f; }; Packed p; SDL_bool b; } Holder;
        int __cdecl SDL_Init(Uint32 flags);
        SDL_Window* __cdecl SDL_CreateWindow(const char* title, int x, int y, int w, int h, Uint32 flags);
        void __cdecl SDL_SetEventFilter(SDL_EventFilter filter, void* userdata);
        BOOL __stdcall GetWindowRect(HWND hWnd, LPRECT lpRect);
    "#;

    fn db() -> TypeDb {
        let mut db = TypeDb::with_prelude(size_of::<usize>() as u32);
        cparse::parse(&mut db, SAMPLE, Mode::C).unwrap();
        db
    }

    /// What `c_types` writes reads back with the same layouts: packing,
    /// alignment, anonymous members and a 16-bit enum, as a PDB gives them.
    #[test]
    fn dword_enums_keep_their_bits() {
        let mut db = TypeDb::with_prelude(8);
        cparse::parse(
            &mut db,
            "typedef enum STD_HANDLE : unsigned int { STD_INPUT_HANDLE = 0xFFFFFFF6, STD_OK = 1 } STD_HANDLE;
             HANDLE __stdcall GetStdHandle(STD_HANDLE h);",
            Mode::C,
        )
        .unwrap();
        let text = cdef(&db);
        assert!(
            text.contains("STD_INPUT_HANDLE = -10, STD_OK = 1"),
            "{text}"
        );
        // As LuaJIT reads it; lib.X still gives the real value.
        assert_eq!(consts(&db)["STD_INPUT_HANDLE"], 0xFFFF_FFF6);
        let lua = crate::session::new_lua().unwrap();
        lua.load("require('ffi').cdef(...)")
            .call::<()>(text.as_str())
            .unwrap();
    }

    #[test]
    fn c_types_read_back_alike() {
        let base = TypeDb::with_prelude(8);
        let mut db = base.clone();
        let more = "
            enum Small : unsigned short { S_A = 1, S_B = 0x8000 };
            typedef struct __declspec(align(16)) Wide { int a; } Wide;
            typedef struct Uses { enum Small s; Wide w; SDL_bool b; } Uses;
        ";
        cparse::parse(&mut db, &format!("{SAMPLE}{more}"), Mode::C).unwrap();
        let text = c_types(&db, &base);
        assert!(
            !text.contains("RECT"),
            "the prelude's types are left out:
{text}"
        );
        let mut back = base.clone();
        if let Err(e) = cparse::parse(&mut back, &text, Mode::C) {
            panic!(
                "{e:?}
---
{text}"
            );
        }
        for name in [
            "SDL_Rect", "Pair", "Packed", "Holder", "Wide", "Uses", "SDL_bool",
        ] {
            let (a, b) = (&db.typedefs[name], &back.typedefs[name]);
            assert_eq!(
                db.size_of(a),
                back.size_of(b),
                "sizeof {name}
{text}"
            );
            assert_eq!(
                db.align_of(a),
                back.align_of(b),
                "alignof {name}
{text}"
            );
            if let (Some(ra), Some(rb)) = (db.record(a), back.record(b)) {
                let offs = |r: &Record| r.fields.iter().map(|f| f.offset).collect::<Vec<_>>();
                assert_eq!(offs(ra), offs(rb), "offsets in {name}");
            }
        }
        assert_eq!(back.consts["S_B"], 0x8000);
    }

    /// LuaJIT takes the text, and lays out every named struct as dlli did.
    #[test]
    fn luajit_agrees_on_layout() {
        let db = db();
        let text = cdef(&db);
        let lua = crate::session::new_lua().unwrap();
        let ffi: mlua::Table = lua.load("return require('ffi')").eval().unwrap();
        let cdef_fn: mlua::Function = ffi.get("cdef").unwrap();
        if let Err(e) = cdef_fn.call::<()>(text.clone()) {
            panic!("{e}\n---\n{text}");
        }
        let sizeof: mlua::Function = ffi.get("sizeof").unwrap();
        let offsetof: mlua::Function = ffi.get("offsetof").unwrap();
        let mut checked = 0;
        for (i, r) in db.records.iter().enumerate() {
            let Some(name) = &r.name else { continue };
            if !r.complete || !ident(name) {
                continue;
            }
            let kw = if r.kind == RecordKind::Struct {
                "struct"
            } else {
                "union"
            };
            let ct = format!("{kw} {name}");
            let size: u32 = sizeof.call(ct.clone()).unwrap();
            assert_eq!(size, r.size, "sizeof({ct}) (record {i})");
            for f in &r.fields {
                let (Some(n), None) = (&f.name, f.bits) else {
                    continue;
                };
                let off: u32 = offsetof.call((ct.clone(), n.clone())).unwrap();
                assert_eq!(off, f.offset, "offsetof({ct}, {n})");
            }
            checked += 1;
        }
        assert!(checked > 10, "only {checked} records checked");
        // Typedef'd anonymous structs work by their typedef name too.
        let pair: u32 = sizeof.call("Pair").unwrap();
        assert_eq!(pair, db.size_of(&db.typedefs["Pair"]));
    }

    #[test]
    fn constants_and_prototypes_come_across() {
        let db = db();
        let lua = crate::session::new_lua().unwrap();
        lua.globals().set("text", cdef(&db)).unwrap();
        let (video, truth, has_init): (i64, i64, bool) = lua
            .load(
                r#"
                local ffi = require('ffi')
                ffi.cdef(text)
                local ok = pcall(function() return ffi.typeof(ffi.C.GetWindowRect) end)
                return ffi.C.SDL_INIT_VIDEO, ffi.C.SDL_TRUE, ok
                "#,
            )
            .eval()
            .unwrap();
        assert_eq!((video, truth), (0x20, 1));
        assert!(has_init, "GetWindowRect resolves in user32");
        assert_eq!(consts(&db)["BIG"], 0x1_0000_0000);
    }
}
