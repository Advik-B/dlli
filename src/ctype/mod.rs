//! C types for calling exports: the model, MSVC layout, a declaration parser,
//! and the encoding of argument values into raw memory for the call runner.
//!
//! Everything here is plain data and runs anywhere; the runner only ever sees
//! bytes, pointers and registers.

use std::collections::HashMap;

pub mod cdef;
pub mod cparse;
pub mod decode;
pub mod doxy;
pub mod encode;
pub mod format;
pub mod layout;
pub mod luameta;
mod merge;
pub mod sal;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Conv {
    Cdecl,
    Stdcall,
    Fastcall,
    Thiscall,
}

impl Conv {
    pub fn keyword(self) -> &'static str {
        match self {
            Conv::Cdecl => "__cdecl",
            Conv::Stdcall => "__stdcall",
            Conv::Fastcall => "__fastcall",
            Conv::Thiscall => "__thiscall",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Void,
    /// C++ `bool`, one byte.
    Bool,
    Int {
        bytes: u8,
        signed: bool,
    },
    Float,
    Double,
    /// `char`: an 8-bit character, so `char*` reads as a string.
    Char8,
    /// `wchar_t`: UTF-16 on Windows.
    Char16,
    Ptr(Box<Type>),
    Array(Box<Type>, u32),
    /// Index into `TypeDb::records`.
    Record(usize),
    /// Index into `TypeDb::enums`.
    Enum(usize),
    Fn(Box<Sig>),
    /// A typedef name over another type, kept for display (`HRESULT`, `BOOL`).
    Alias(String, Box<Type>),
    /// `const T`. Kept because it tells an input (`const char*`) from an
    /// output buffer (`char*`).
    Const(Box<Type>),
    /// Named but never defined, e.g. a C++ class from a mangled name.
    Opaque(String),
}

impl Type {
    pub fn int(bytes: u8, signed: bool) -> Type {
        Type::Int { bytes, signed }
    }

    pub fn ptr(to: Type) -> Type {
        Type::Ptr(Box::new(to))
    }

    pub fn alias(name: &str, to: Type) -> Type {
        Type::Alias(name.to_owned(), Box::new(to))
    }

    /// The type under any typedef names and `const`.
    pub fn bare(&self) -> &Type {
        let mut t = self;
        while let Type::Alias(_, inner) | Type::Const(inner) = t {
            t = inner;
        }
        t
    }

    /// Whether any typedef on the way down is called `name`.
    pub fn is_alias(&self, name: &str) -> bool {
        let mut t = self;
        loop {
            match t {
                Type::Alias(n, _) if n == name => return true,
                Type::Alias(_, inner) | Type::Const(inner) => t = inner,
                _ => return false,
            }
        }
    }

    /// Whether this is `const` (under typedefs).
    pub fn is_const(&self) -> bool {
        let mut t = self;
        loop {
            match t {
                Type::Const(_) => return true,
                Type::Alias(_, inner) => t = inner,
                _ => return false,
            }
        }
    }

    pub fn is_float(&self) -> bool {
        matches!(self.bare(), Type::Float | Type::Double)
    }

    /// The pointee, for a pointer.
    pub fn pointee(&self) -> Option<&Type> {
        match self.bare() {
            Type::Ptr(t) => Some(t),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    Struct,
    Union,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// None for an anonymous struct or union member.
    pub name: Option<String>,
    pub ty: Type,
    pub offset: u32,
    /// For a bitfield: the first bit within the storage unit at `offset`, and the width.
    pub bits: Option<(u8, u8)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub kind: RecordKind,
    /// The tag; None for an anonymous one.
    pub name: Option<String>,
    pub fields: Vec<Field>,
    pub size: u32,
    pub align: u32,
    /// Fields and size are known (not just a forward declaration).
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Enum {
    pub name: Option<String>,
    pub base: Type,
    pub consts: Vec<(String, i64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: Option<String>,
    pub ty: Type,
    /// Which way a pointer's data goes, from SAL or the metadata.
    pub sal: sal::Sal,
}

impl Param {
    pub fn new(name: Option<String>, ty: Type) -> Param {
        Param {
            name,
            ty,
            sal: sal::Sal::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sig {
    pub name: String,
    pub conv: Conv,
    pub ret: Type,
    pub params: Vec<Param>,
    pub variadic: bool,
}

/// Records, enums, typedefs and constants for one pointer size.
#[derive(Clone, Debug)]
pub struct TypeDb {
    /// 4 or 8.
    pub ptr: u32,
    pub records: Vec<Record>,
    pub enums: Vec<Enum>,
    pub typedefs: HashMap<String, Type>,
    /// `struct X` / `union X` / `enum X` tags.
    pub tags: HashMap<String, Type>,
    /// `#define`s and enum constants.
    pub consts: HashMap<String, i64>,
    pub funcs: HashMap<String, Sig>,
    /// What the comments say: by function, typedef or constant name, and
    /// `struct X` / `union X` / `enum X` for tags.
    pub docs: HashMap<String, String>,
    /// What the comments say about fields: (record index, field name).
    pub field_docs: HashMap<(usize, String), String>,
}

impl TypeDb {
    pub fn new(ptr: u32) -> Self {
        Self {
            ptr,
            records: Vec::new(),
            enums: Vec::new(),
            typedefs: HashMap::new(),
            tags: HashMap::new(),
            consts: HashMap::new(),
            funcs: HashMap::new(),
            docs: HashMap::new(),
            field_docs: HashMap::new(),
        }
    }

    /// A database with the Windows types every declaration can use.
    pub fn with_prelude(ptr: u32) -> Self {
        let mut db = Self::new(ptr);
        cparse::parse(&mut db, cparse::PRELUDE, cparse::Mode::C).expect("the prelude parses");
        db
    }

    pub fn size_of(&self, t: &Type) -> u32 {
        match t {
            Type::Void | Type::Fn(_) | Type::Opaque(_) => 0,
            Type::Bool | Type::Char8 => 1,
            Type::Char16 => 2,
            Type::Int { bytes, .. } => *bytes as u32,
            Type::Float => 4,
            Type::Double => 8,
            Type::Ptr(_) => self.ptr,
            Type::Array(e, n) => self.size_of(e).saturating_mul(*n),
            Type::Record(i) => self.records[*i].size,
            Type::Enum(i) => self.size_of(&self.enums[*i].base),
            Type::Alias(_, t) | Type::Const(t) => self.size_of(t),
        }
    }

    pub fn align_of(&self, t: &Type) -> u32 {
        match t {
            Type::Array(e, _) => self.align_of(e),
            Type::Record(i) => self.records[*i].align.max(1),
            Type::Alias(_, t) | Type::Const(t) => self.align_of(t),
            t => self.size_of(t).max(1),
        }
    }

    /// The record behind `t`, through typedefs.
    pub fn record(&self, t: &Type) -> Option<&Record> {
        match t.bare() {
            Type::Record(i) => Some(&self.records[*i]),
            _ => None,
        }
    }

    /// Whether `t` has a size a value can be built from.
    pub fn complete(&self, t: &Type) -> bool {
        match t.bare() {
            Type::Void | Type::Fn(_) | Type::Opaque(_) => false,
            Type::Record(i) => self.records[*i].complete,
            Type::Array(e, _) => self.complete(e),
            _ => true,
        }
    }

    /// `t` as C would spell it, with `name` in the declarator when given.
    pub fn spell(&self, t: &Type, name: &str) -> String {
        let (head, tail) = self.spell_parts(t, name.to_owned());
        if tail.is_empty() {
            head
        } else {
            format!("{head} {tail}")
        }
    }

    /// (specifiers, declarator)
    fn spell_parts(&self, t: &Type, inner: String) -> (String, String) {
        match t {
            Type::Ptr(to) => match to.bare() {
                Type::Fn(_) | Type::Array(..) if !matches!(**to, Type::Alias(..)) => {
                    self.spell_parts(to, format!("(*{inner})"))
                }
                _ => {
                    let (h, d) = self.spell_parts(to, inner);
                    (format!("{h}*"), d)
                }
            },
            Type::Array(e, n) => self.spell_parts(e, format!("{inner}[{n}]")),
            Type::Fn(s) => {
                let params: Vec<String> = s
                    .params
                    .iter()
                    .map(|p| self.spell(&p.ty, p.name.as_deref().unwrap_or("")))
                    .collect();
                let mut params = params.join(", ");
                if s.variadic {
                    params.push_str(if s.params.is_empty() { "..." } else { ", ..." });
                } else if params.is_empty() {
                    params.push_str("void");
                }
                self.spell_parts(&s.ret, format!("{} {inner}({params})", s.conv.keyword()))
            }
            Type::Const(to) => {
                let (h, d) = self.spell_parts(to, inner);
                (format!("const {h}"), d)
            }
            _ => (self.base_name(t), inner),
        }
    }

    fn base_name(&self, t: &Type) -> String {
        match t {
            Type::Void => "void".into(),
            Type::Bool => "bool".into(),
            Type::Char8 => "char".into(),
            Type::Char16 => "wchar_t".into(),
            Type::Float => "float".into(),
            Type::Double => "double".into(),
            Type::Int { bytes, signed } => {
                let n = match bytes {
                    1 => "char",
                    2 => "short",
                    4 => "int",
                    _ => "__int64",
                };
                if *signed && *bytes == 1 {
                    "signed char".into()
                } else if *signed {
                    n.into()
                } else {
                    format!("unsigned {n}")
                }
            }
            Type::Record(i) => {
                let r = &self.records[*i];
                let kw = match r.kind {
                    RecordKind::Struct => "struct",
                    RecordKind::Union => "union",
                };
                format!("{kw} {}", r.name.as_deref().unwrap_or("<anonymous>"))
            }
            Type::Enum(i) => format!(
                "enum {}",
                self.enums[*i].name.as_deref().unwrap_or("<anonymous>")
            ),
            Type::Alias(n, _) | Type::Opaque(n) => n.clone(),
            Type::Const(t) => format!("const {}", self.base_name(t)),
            Type::Ptr(_) | Type::Array(..) | Type::Fn(_) => self.spell(t, ""),
        }
    }

    /// The whole prototype: `BOOL __stdcall GetFoo(LPCWSTR name, DWORD* size)`.
    /// `s` as C, with SAL on the parameters that have it.
    pub fn prototype(&self, s: &Sig) -> String {
        let params: Vec<String> = s
            .params
            .iter()
            .map(|p| {
                let sal = p.sal.spell(&s.params);
                sal + &self.spell(&p.ty, p.name.as_deref().unwrap_or(""))
            })
            .collect();
        let mut params = params.join(", ");
        if s.variadic {
            params.push_str(if s.params.is_empty() { "..." } else { ", ..." });
        } else if params.is_empty() {
            params.push_str("void");
        }
        format!(
            "{} {}({params})",
            self.spell(&s.ret, s.conv.keyword()),
            s.name
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spells_types_like_c() {
        let db = TypeDb::with_prelude(8);
        let t = |s: &str| db.typedefs[s].clone();
        assert_eq!(db.spell(&t("LPCWSTR"), "name"), "LPCWSTR name");
        assert_eq!(db.spell(&Type::ptr(t("DWORD")), "n"), "DWORD* n");
        assert_eq!(
            db.spell(&Type::Array(Box::new(Type::Char16), 260), "path"),
            "wchar_t path[260]"
        );
    }
}
