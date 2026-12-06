//! The argument tree: rows for each parameter and what it contains, and
//! the edits a row takes (typed text, or `[`/`]` to step through choices).
//!
//! A path names a value: its first step is the argument, then a field,
//! union member or element; a pointer to a new object steps into it with 0.

use std::collections::HashSet;

use crate::ctype::encode::{Pointer, Value, default_ptr, default_value};
use crate::ctype::format::{
    escape, float_text, int_text, parse_float, parse_int, ptr_text, unescape,
};
use crate::ctype::sal::{Count, Dir};
use crate::ctype::{Param, RecordKind, Type, TypeDb};

/// Elements of an array shown as rows.
const ROWS_MAX: usize = 256;

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub path: Vec<usize>,
    pub depth: usize,
    pub name: String,
    pub ty: String,
    pub value: String,
    /// None for a leaf, else whether it's open.
    pub open: Option<bool>,
    /// Enter edits it as text.
    pub editable: bool,
    /// `[`/`]` step through choices.
    pub choices: bool,
}

/// The (type, value) of each argument.
pub type Args = Vec<(Type, Value)>;

fn compound(v: &Value) -> bool {
    matches!(v, Value::Record(_) | Value::Union { .. } | Value::Array(_))
}

/// The steps below a value: (step, name, type).
fn children(db: &TypeDb, ty: &Type, v: &Value) -> Vec<(usize, String, Type)> {
    match (ty.bare(), v) {
        (Type::Record(i), Value::Record(_)) => db.records[*i]
            .fields
            .iter()
            .enumerate()
            .map(|(k, f)| {
                let name = f.name.clone().unwrap_or_else(|| "(anonymous)".into());
                (k, name, f.ty.clone())
            })
            .collect(),
        (Type::Record(i), Value::Union { active, .. }) => db.records[*i]
            .fields
            .get(*active)
            .map(|f| {
                vec![(
                    *active,
                    f.name.clone().unwrap_or_else(|| "(anonymous)".into()),
                    f.ty.clone(),
                )]
            })
            .unwrap_or_default(),
        (Type::Array(e, _), Value::Array(vs)) => (0..vs.len().min(ROWS_MAX))
            .map(|k| (k, format!("[{k}]"), (**e).clone()))
            .collect(),
        _ => Vec::new(),
    }
}

pub fn rows(db: &TypeDb, names: &[String], args: &Args, open: &HashSet<Vec<usize>>) -> Vec<Row> {
    let mut out = Vec::new();
    for (i, (ty, v)) in args.iter().enumerate() {
        walk(db, &names[i], ty, v, vec![i], 0, open, &mut out);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn walk(
    db: &TypeDb,
    name: &str,
    ty: &Type,
    v: &Value,
    path: Vec<usize>,
    depth: usize,
    open: &HashSet<Vec<usize>>,
    out: &mut Vec<Row>,
) {
    // A pointer to a new struct opens onto the struct's fields.
    let (inner_ty, inner_v, inner_path) = match (ty.bare(), v) {
        (Type::Ptr(to), Value::Ptr(Pointer::To(b))) if compound(b) => {
            let mut p = path.clone();
            p.push(0);
            ((**to).clone(), &**b, p)
        }
        _ => (ty.clone(), v, path.clone()),
    };
    let kids = children(db, &inner_ty, inner_v);
    let is_open = open.contains(&path);
    out.push(Row {
        path: path.clone(),
        depth,
        name: name.to_owned(),
        ty: db.spell(ty, ""),
        value: text(db, ty, v),
        open: (!kids.is_empty()).then_some(is_open),
        editable: edit_text(db, ty, v).is_some(),
        choices: has_choices(db, ty, v),
    });
    if is_open {
        for (k, kname, kty) in kids {
            let Some(kv) = child(inner_v, k) else {
                continue;
            };
            let mut p = inner_path.clone();
            p.push(k);
            walk(db, &kname, &kty, kv, p, depth + 1, open, out);
        }
    }
}

fn child(v: &Value, k: usize) -> Option<&Value> {
    match v {
        Value::Record(fs) | Value::Union { fields: fs, .. } | Value::Array(fs) => fs.get(k),
        Value::Ptr(Pointer::To(b)) if k == 0 => Some(b),
        _ => None,
    }
}

fn child_mut(v: &mut Value, k: usize) -> Option<&mut Value> {
    match v {
        Value::Record(fs) | Value::Union { fields: fs, .. } | Value::Array(fs) => fs.get_mut(k),
        Value::Ptr(Pointer::To(b)) if k == 0 => Some(b),
        _ => None,
    }
}

fn child_ty(db: &TypeDb, ty: &Type, k: usize) -> Option<Type> {
    match ty.bare() {
        Type::Record(i) => db.records[*i].fields.get(k).map(|f| f.ty.clone()),
        Type::Array(e, _) => Some((**e).clone()),
        Type::Ptr(to) if k == 0 => Some((**to).clone()),
        _ => None,
    }
}

/// The value at `path`, and its type.
pub fn at<'a>(db: &TypeDb, args: &'a mut Args, path: &[usize]) -> Option<(Type, &'a mut Value)> {
    let (first, rest) = path.split_first()?;
    let (ty, v) = args.get_mut(*first)?;
    let mut ty = ty.clone();
    let mut v = v;
    for &k in rest {
        ty = child_ty(db, &ty, k)?;
        v = child_mut(v, k)?;
    }
    Some((ty, v))
}

/// How a value reads in its row.
pub fn text(db: &TypeDb, ty: &Type, v: &Value) -> String {
    match v {
        Value::Int(i) => int_text(*i, ty, db),
        Value::Float(f) => float_text(*f),
        Value::Text(s) => format!("\"{}\"", escape(s)),
        Value::Record(_) => "{…}".into(),
        Value::Array(vs) => format!("[{}]", vs.len()),
        Value::Union { active, .. } => {
            let member = db
                .record(ty)
                .and_then(|r| r.fields.get(*active))
                .and_then(|f| f.name.clone())
                .unwrap_or_else(|| format!("member {active}"));
            format!("union: {member}")
        }
        Value::Ptr(p) => match p {
            Pointer::Null => "NULL".into(),
            Pointer::Addr(a) => ptr_text(*a, db.ptr),
            Pointer::Str(s) => format!("\"{}\"", escape(s)),
            Pointer::Buf(n) => format!("buffer of {n}, for the function to fill"),
            Pointer::To(b) if compound(b) => {
                let to = ty.pointee().map(|t| db.spell(t, "")).unwrap_or_default();
                format!("→ new {to}")
            }
            Pointer::To(b) => {
                let to = ty.pointee().cloned().unwrap_or(Type::Void);
                format!("→ {}", text(db, &to, b))
            }
        },
    }
}

/// The text a row's editor starts with, or None if it isn't edited as text.
pub fn edit_text(db: &TypeDb, ty: &Type, v: &Value) -> Option<String> {
    Some(match v {
        Value::Int(i) => {
            if matches!(ty.bare(), Type::Int { signed: false, .. }) && *i < 0 {
                let size = db.size_of(ty);
                format!(
                    "0x{:X}",
                    crate::ctype::format::extend(*i as u64, size, false)
                )
            } else {
                i.to_string()
            }
        }
        Value::Float(f) => float_text(*f),
        Value::Text(s) => escape(s),
        Value::Ptr(Pointer::Str(s)) => escape(s),
        Value::Ptr(Pointer::Buf(n)) => n.to_string(),
        Value::Ptr(Pointer::Addr(a)) => format!("0x{a:X}"),
        Value::Ptr(Pointer::To(b)) if !compound(b) => {
            let to = ty.pointee()?;
            return edit_text(db, to, b);
        }
        _ => return None,
    })
}

/// Takes typed text into the value at `path`.
pub fn apply(db: &TypeDb, args: &mut Args, path: &[usize], input: &str) -> Result<(), String> {
    let (ty, v) = at(db, args, path).ok_or("that value is gone")?;
    set(db, &ty, v, input)
}

fn set(db: &TypeDb, ty: &Type, v: &mut Value, input: &str) -> Result<(), String> {
    match v {
        Value::Int(i) => {
            let n = parse_int(input, db)?;
            in_range(db, ty, n)?;
            *i = n;
        }
        Value::Float(f) => *f = parse_float(input)?,
        Value::Text(s) => {
            let t = unescape(input);
            if let Type::Array(_, n) = ty.bare()
                && t.chars().count() >= *n as usize
            {
                return Err(format!("too long: it holds {} characters and a NUL", n - 1));
            }
            *s = t;
        }
        Value::Ptr(Pointer::Str(s)) => *s = unescape(input),
        Value::Ptr(Pointer::Buf(n)) => {
            let c = parse_int(input, db)?;
            if !(1..=1 << 24).contains(&c) {
                return Err("a buffer holds 1 to 16777216 elements".into());
            }
            *n = c as u32;
        }
        Value::Ptr(Pointer::Addr(a)) => {
            let n = parse_int(input, db)?;
            in_range(db, ty, n)?;
            *a = n as u64;
        }
        Value::Ptr(Pointer::To(b)) if !compound(b) => {
            let to = ty.pointee().cloned().ok_or("not a pointer")?;
            return set(db, &to, b, input);
        }
        _ => return Err("this isn't edited as text: [ and ] change it".into()),
    }
    Ok(())
}

/// Whether `n` fits in a `ty` (an integer, character, enum, bool or the
/// address in a pointer). Either reading of its bits will do, as C code
/// writes them: -1 for a DWORD, 0x80004005 for an HRESULT, which is signed.
/// A bool is 0 or 1.
fn in_range(db: &TypeDb, ty: &Type, n: i64) -> Result<(), String> {
    if matches!(ty.bare(), Type::Bool) {
        return if n == 0 || n == 1 {
            Ok(())
        } else {
            Err(format!("{n} isn't a bool: 0 or 1 (false or true)"))
        };
    }
    let bytes = db.size_of(ty);
    if bytes == 0 || bytes >= 8 {
        return Ok(());
    }
    let bits = bytes * 8;
    let lo = -(1i64 << (bits - 1));
    let hi = (1i64 << bits) - 1;
    if (lo..=hi).contains(&n) {
        return Ok(());
    }
    let signed = match ty.bare() {
        Type::Int { signed, .. } => *signed,
        Type::Enum(i) => matches!(db.enums[*i].base.bare(), Type::Int { signed: true, .. }),
        _ => false,
    };
    let (from, to) = if signed {
        (lo, (1i64 << (bits - 1)) - 1)
    } else {
        (0, hi)
    };
    let name = if matches!(ty.bare(), Type::Ptr(_)) {
        format!("a {bits}-bit address")
    } else {
        format!("a {}", db.spell(ty, ""))
    };
    Err(format!("{n} doesn't fit in {name} ({from} to {to})"))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Null,
    Addr,
    To,
    Str,
    Buf,
}

fn kinds(db: &TypeDb, to: &Type) -> Vec<Kind> {
    match to.bare() {
        Type::Char8 | Type::Char16 => vec![Kind::Str, Kind::Buf, Kind::Null, Kind::Addr],
        Type::Void => vec![Kind::Null, Kind::Buf, Kind::Addr],
        Type::Fn(_) | Type::Opaque(_) => vec![Kind::Null, Kind::Addr],
        _ if !db.complete(to) => vec![Kind::Null, Kind::Addr],
        _ => vec![Kind::To, Kind::Buf, Kind::Null, Kind::Addr],
    }
}

fn kind_of(p: &Pointer) -> Kind {
    match p {
        Pointer::Null => Kind::Null,
        Pointer::Addr(_) => Kind::Addr,
        Pointer::To(_) => Kind::To,
        Pointer::Str(_) => Kind::Str,
        Pointer::Buf(_) => Kind::Buf,
    }
}

fn is_bool(ty: &Type) -> bool {
    matches!(ty.bare(), Type::Bool) || ty.is_alias("BOOL") || ty.is_alias("BOOLEAN")
}

fn has_choices(db: &TypeDb, ty: &Type, v: &Value) -> bool {
    !choices(db, ty, v).is_empty()
}

/// What the value can be switched to, in the order `cycle` steps through
/// them: what a pointer passes, which union member is set, an enum constant,
/// FALSE/TRUE. Empty when it has none.
pub fn choices(db: &TypeDb, ty: &Type, v: &Value) -> Vec<String> {
    match (ty.bare(), v) {
        (Type::Ptr(to), Value::Ptr(_)) => kinds(db, to)
            .into_iter()
            .map(|k| match k {
                Kind::Null => "NULL".to_owned(),
                Kind::Addr => "an address".to_owned(),
                Kind::Str => "a string".to_owned(),
                Kind::Buf => "a buffer to fill".to_owned(),
                Kind::To => format!("→ new {}", db.spell(to, "")),
            })
            .collect(),
        (Type::Record(i), Value::Union { fields, .. }) if fields.len() > 1 => db.records[*i]
            .fields
            .iter()
            .enumerate()
            .map(|(k, f)| f.name.clone().unwrap_or_else(|| format!("member {k}")))
            .collect(),
        (Type::Enum(i), Value::Int(_)) => {
            db.enums[*i].consts.iter().map(|(n, _)| n.clone()).collect()
        }
        (_, Value::Int(_)) if is_bool(ty) => vec!["FALSE".into(), "TRUE".into()],
        _ => Vec::new(),
    }
}

/// Which of `choices` the value is now, if any.
pub fn chosen(db: &TypeDb, ty: &Type, v: &Value) -> Option<usize> {
    match (ty.bare(), v) {
        (Type::Ptr(to), Value::Ptr(p)) => kinds(db, to).iter().position(|k| *k == kind_of(p)),
        (Type::Record(_), Value::Union { active, .. }) => Some(*active),
        (Type::Enum(i), Value::Int(x)) => db.enums[*i].consts.iter().position(|(_, c)| c == x),
        (_, Value::Int(x)) if is_bool(ty) => Some((*x != 0) as usize),
        _ => None,
    }
}

/// Sets the value at `path` to its `k`th choice. False if there's no such
/// choice, or it already is that one.
pub fn choose(db: &TypeDb, args: &mut Args, path: &[usize], k: usize) -> bool {
    let Some((ty, v)) = at(db, args, path) else {
        return false;
    };
    if k >= choices(db, &ty, v).len() || chosen(db, &ty, v) == Some(k) {
        return false;
    }
    match (ty.bare(), &mut *v) {
        (Type::Ptr(to), Value::Ptr(p)) => {
            *p = match kinds(db, to)[k] {
                Kind::Null => Pointer::Null,
                Kind::Addr => Pointer::Addr(0),
                Kind::Str => Pointer::Str(String::new()),
                Kind::Buf => Pointer::Buf(match to.bare() {
                    Type::Void => 256,
                    Type::Char8 | Type::Char16 => 260,
                    _ => 1,
                }),
                Kind::To => match default_ptr(db, to, 0) {
                    Pointer::To(b) => Pointer::To(b),
                    _ => Pointer::To(Box::new(default_value(db, to))),
                },
            };
        }
        (Type::Record(_), Value::Union { active, .. }) => *active = k,
        (Type::Enum(i), Value::Int(x)) => *x = db.enums[*i].consts[k].1,
        (_, Value::Int(x)) => *x = k as i64,
        _ => return false,
    }
    true
}

/// Steps the value at `path` to its next (`dir` 1) or previous (-1) choice.
/// An enum holding no constant goes to the first.
pub fn cycle(db: &TypeDb, args: &mut Args, path: &[usize], dir: i32) -> bool {
    let Some((ty, v)) = at(db, args, path) else {
        return false;
    };
    let n = choices(db, &ty, v).len();
    if n == 0 {
        return false;
    }
    let k = match chosen(db, &ty, v) {
        Some(c) => (c as i32 + dir).rem_euclid(n as i32) as usize,
        None => 0,
    };
    choose(db, args, path, k)
}

/// What a call's arguments start as: zero, and what each pointer's SAL
/// asks for. An optional input starts NULL; an output with a size starts
/// as a buffer, and the argument that gives the size holds its size.
pub fn starting(db: &TypeDb, params: &[Param]) -> Args {
    let mut args: Args = params
        .iter()
        .map(|p| (p.ty.clone(), start(db, p)))
        .collect();
    for (k, p) in params.iter().enumerate() {
        let (Some(size), Some(to)) = (p.sal.size, p.ty.pointee()) else {
            continue;
        };
        let (Count::Param(j), Value::Ptr(Pointer::Buf(n))) = (size.count, &args[k].1) else {
            continue;
        };
        let n = i64::from(*n) * if size.bytes { elem_size(db, to) } else { 1 };
        let Some((ty, v)) = args.get_mut(j) else {
            continue;
        };
        // The size itself, or what it points at (`_Inout_ LPDWORD nSize`).
        let (ty, x) = match (v, ty.pointee()) {
            (Value::Int(x), _) => (ty.clone(), x),
            (Value::Ptr(Pointer::To(b)), Some(t)) => match &mut **b {
                Value::Int(x) => (t.clone(), x),
                _ => continue,
            },
            _ => continue,
        };
        if in_range(db, &ty, n).is_ok() {
            *x = n;
        }
    }
    args
}

fn elem_size(db: &TypeDb, t: &Type) -> i64 {
    i64::from(db.size_of(t).max(1))
}

fn start(db: &TypeDb, p: &Param) -> Value {
    let Some(to) = p.ty.pointee() else {
        return default_value(db, &p.ty);
    };
    let text = matches!(to.bare(), Type::Char8 | Type::Char16);
    match (p.sal.dir, p.sal.size) {
        (Some(Dir::Out | Dir::InOut), Some(size))
            if text || matches!(to.bare(), Type::Void) || db.complete(to) =>
        {
            let n = match size.count {
                Count::Const(c) if size.bytes => c / elem_size(db, to) as u32,
                Count::Const(c) => c,
                Count::Param(_) if text => 260,
                // Bytes: `void*`, `BYTE*`.
                Count::Param(_) if db.size_of(to) <= 1 => 256,
                Count::Param(_) => 16,
            };
            Value::Ptr(Pointer::Buf(n.clamp(1, 1 << 16)))
        }
        (Some(Dir::In | Dir::InOut), _) if p.sal.opt && !text => Value::Ptr(Pointer::Null),
        _ => default_value(db, &p.ty),
    }
}

/// Whether `v` has the shape of a `ty`: values kept from before your
/// declarations changed are used again only if they still fit.
pub fn fits(db: &TypeDb, ty: &Type, v: &Value) -> bool {
    match (ty.bare(), v) {
        (Type::Record(i), Value::Record(fs)) => {
            let r = &db.records[*i];
            r.kind == RecordKind::Struct
                && r.fields.len() == fs.len()
                && r.fields.iter().zip(fs).all(|(f, v)| fits(db, &f.ty, v))
        }
        (Type::Record(i), Value::Union { active, fields }) => {
            let r = &db.records[*i];
            r.kind == RecordKind::Union
                && r.fields.len() == fields.len()
                && *active < fields.len()
                && r.fields.iter().zip(fields).all(|(f, v)| fits(db, &f.ty, v))
        }
        (Type::Array(e, n), Value::Array(vs)) => {
            vs.len() == (*n).min(4096) as usize && vs.iter().all(|v| fits(db, e, v))
        }
        (Type::Array(e, _), Value::Text(_)) => matches!(e.bare(), Type::Char8 | Type::Char16),
        (Type::Ptr(to), Value::Ptr(Pointer::To(b))) => fits(db, to, b),
        (Type::Ptr(_), Value::Ptr(_)) => true,
        (Type::Float | Type::Double, Value::Float(_)) => true,
        (
            Type::Int { .. } | Type::Bool | Type::Char8 | Type::Char16 | Type::Enum(_),
            Value::Int(_),
        ) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctype::cparse::{Mode, parse};

    fn setup() -> (TypeDb, Args, Vec<String>) {
        let mut db = TypeDb::with_prelude(8);
        parse(
            &mut db,
            "enum mode { FAST = 1, SLOW = 2 };
             BOOL WINAPI F(LPCWSTR name, LPSYSTEMTIME st, LPDWORD n, enum mode m, BOOL flag, PLARGE_INTEGER li);",
            Mode::C,
        )
        .unwrap();
        let sig = db.funcs["F"].clone();
        let args: Args = sig
            .params
            .iter()
            .map(|p| (p.ty.clone(), default_value(&db, &p.ty)))
            .collect();
        let names = sig.params.iter().map(|p| p.name.clone().unwrap()).collect();
        (db, args, names)
    }

    #[test]
    fn sal_sets_where_arguments_start() {
        let mut db = TypeDb::with_prelude(8);
        parse(
            &mut db,
            "BOOL WINAPI Read(_In_ HANDLE h, _Out_writes_bytes_opt_(n) LPVOID buf, _In_ DWORD n,
                 _Out_opt_ LPDWORD got, _Inout_opt_ LPSYSTEMTIME st, _In_opt_ LPCWSTR name);
             BOOL WINAPI Name(_Out_writes_to_opt_(*size, *size + 1) LPWSTR buf, _Inout_ LPDWORD size);
             void Fill(_Out_writes_(n) DWORD *out, BYTE n, _Out_writes_(8) DWORD *eight,
                       _Out_writes_(m) BYTE *bytes, int m);",
            Mode::C,
        )
        .unwrap();
        let text = |f: &str| -> Vec<String> {
            let sig = &db.funcs[f];
            starting(&db, &sig.params)
                .iter()
                .map(|(t, v)| super::text(&db, t, v))
                .collect()
        };
        // A buffer whose size the next argument gives; an optional input is NULL.
        let read = text("Read");
        assert_eq!(read[1], text_of(&db, Pointer::Buf(256)));
        assert_eq!(read[2], "256");
        assert_eq!(read[4], "NULL");
        // An optional out stays a new DWORD; a string stays a string.
        assert_eq!(read[3], "→ 0");
        assert_eq!(read[5], "\"\"");
        // The size behind a pointer.
        let name = text("Name");
        assert_eq!(name[0], text_of(&db, Pointer::Buf(260)));
        let sig = &db.funcs["Name"];
        let a = starting(&db, &sig.params);
        let Value::Ptr(Pointer::To(b)) = &a[1].1 else {
            panic!()
        };
        assert_eq!(**b, Value::Int(260));
        // Elements, not bytes; and a constant size.
        let a = starting(&db, &db.funcs["Fill"].params);
        assert_eq!(a[0].1, Value::Ptr(Pointer::Buf(16)));
        assert_eq!(a[1].1, Value::Int(16));
        assert_eq!(a[2].1, Value::Ptr(Pointer::Buf(8)));
        assert_eq!(a[3].1, Value::Ptr(Pointer::Buf(256)));
        assert_eq!(a[4].1, Value::Int(256));
    }

    fn text_of(db: &TypeDb, p: Pointer) -> String {
        let ty = Type::ptr(Type::Void);
        super::text(db, &ty, &Value::Ptr(p))
    }

    #[test]
    fn rows_open_into_structs() {
        let (db, args, names) = setup();
        let mut open = HashSet::new();
        let r = rows(&db, &names, &args, &open);
        assert_eq!(r.len(), 6);
        assert_eq!(r[1].value, "→ new struct _SYSTEMTIME");
        assert_eq!(r[1].open, Some(false));
        assert_eq!(r[2].value, "→ 0");
        open.insert(vec![1]);
        let r = rows(&db, &names, &args, &open);
        assert_eq!(r.len(), 14);
        assert_eq!(r[2].name, "wYear");
        assert_eq!(r[2].path, vec![1, 0, 0]);
        assert_eq!(r[2].depth, 1);
    }

    #[test]
    fn typed_text_lands_in_place() {
        let (db, mut args, _) = setup();
        apply(&db, &mut args, &[0], "hi\\n").unwrap();
        assert_eq!(args[0].1, Value::Ptr(Pointer::Str("hi\n".into())));
        apply(&db, &mut args, &[1, 0, 0], "2026").unwrap();
        apply(&db, &mut args, &[2], "0x40").unwrap();
        assert_eq!(args[2].1, Value::Ptr(Pointer::To(Box::new(Value::Int(64)))));
        apply(&db, &mut args, &[3], "SLOW").unwrap();
        assert_eq!(args[3].1, Value::Int(2));
        let Value::Ptr(Pointer::To(st)) = &args[1].1 else {
            panic!()
        };
        let Value::Record(f) = &**st else { panic!() };
        assert_eq!(f[0], Value::Int(2026));
        assert!(apply(&db, &mut args, &[1], "5").is_err());
        assert!(
            apply(&db, &mut args, &[3], "nope")
                .unwrap_err()
                .contains("nope")
        );
    }

    #[test]
    fn brackets_step_through_choices() {
        let (db, mut args, _) = setup();
        // LPCWSTR: string → buffer → NULL → address → string
        assert!(cycle(&db, &mut args, &[0], 1));
        assert_eq!(args[0].1, Value::Ptr(Pointer::Buf(260)));
        cycle(&db, &mut args, &[0], 1);
        assert_eq!(args[0].1, Value::Ptr(Pointer::Null));
        cycle(&db, &mut args, &[0], -1);
        assert_eq!(args[0].1, Value::Ptr(Pointer::Buf(260)));
        // enum constants, BOOL
        cycle(&db, &mut args, &[3], 1);
        assert_eq!(args[3].1, Value::Int(1));
        cycle(&db, &mut args, &[3], 1);
        assert_eq!(args[3].1, Value::Int(2));
        cycle(&db, &mut args, &[4], 1);
        assert_eq!(args[4].1, Value::Int(1));
        // LARGE_INTEGER is a union: QuadPart next
        let li = vec![5, 0];
        assert!(cycle(&db, &mut args, &li, 1));
        let (_, v) = at(&db, &mut args, &li).unwrap();
        assert!(matches!(v, Value::Union { active: 1, .. }));
        // plain integers have no choices
        assert!(!cycle(&db, &mut args, &[1, 0, 0], 1));
    }

    #[test]
    fn numbers_must_fit_their_type() {
        let (db, mut args, _) = setup();
        // wYear is a WORD.
        let e = apply(&db, &mut args, &[1, 0, 0], "99999").unwrap_err();
        assert!(e.contains("doesn't fit in a WORD (0 to 65535)"), "{e}");
        apply(&db, &mut args, &[1, 0, 0], "65535").unwrap();
        // Its bits, written as C writes them: -1 is 0xFFFF.
        apply(&db, &mut args, &[1, 0, 0], "-1").unwrap();
        assert!(apply(&db, &mut args, &[1, 0, 0], "-32769").is_err());
        // What the LPDWORD points at.
        apply(&db, &mut args, &[2], "0xFFFFFFFF").unwrap();
        assert!(apply(&db, &mut args, &[2], "0x100000000").is_err());
        // The failed ones left the value alone.
        let Value::Ptr(Pointer::To(st)) = &args[1].1 else {
            panic!()
        };
        let Value::Record(f) = &**st else { panic!() };
        assert_eq!(f[0], Value::Int(-1));

        // A 32-bit process: an address is 32 bits.
        let mut db = TypeDb::with_prelude(4);
        parse(&mut db, "void G(void* p);", Mode::C).unwrap();
        let ty = db.funcs["G"].params[0].ty.clone();
        let mut args: Args = vec![(ty.clone(), default_value(&db, &ty))];
        let k = {
            let (ty, v) = at(&db, &mut args, &[0]).unwrap();
            choices(&db, &ty, v)
                .iter()
                .position(|c| c == "an address")
                .unwrap()
        };
        choose(&db, &mut args, &[0], k);
        apply(&db, &mut args, &[0], "0xFFFF0000").unwrap();
        let e = apply(&db, &mut args, &[0], "0x100000000").unwrap_err();
        assert!(e.contains("32-bit address"), "{e}");
    }

    #[test]
    fn choices_list_what_brackets_step_through() {
        let (db, mut args, _) = setup();
        let labels = |args: &mut Args, path: &[usize]| {
            let (ty, v) = at(&db, args, path).unwrap();
            (choices(&db, &ty, v), chosen(&db, &ty, v))
        };
        assert_eq!(
            labels(&mut args, &[0]),
            (
                vec![
                    "a string".into(),
                    "a buffer to fill".into(),
                    "NULL".into(),
                    "an address".into()
                ],
                Some(0)
            )
        );
        assert_eq!(
            labels(&mut args, &[3]),
            (vec!["FAST".into(), "SLOW".into()], None)
        );
        assert_eq!(
            labels(&mut args, &[4]),
            (vec!["FALSE".into(), "TRUE".into()], Some(0))
        );
        let (li, _) = labels(&mut args, &[5, 0]);
        assert_eq!(li.len(), 2);
        assert!(labels(&mut args, &[1, 0, 0]).0.is_empty());

        // choose lands where cycle would, and refuses what's already set
        assert!(choose(&db, &mut args, &[0], 2));
        assert_eq!(args[0].1, Value::Ptr(Pointer::Null));
        assert!(!choose(&db, &mut args, &[0], 2));
        assert!(!choose(&db, &mut args, &[0], 9));
        assert!(choose(&db, &mut args, &[3], 1));
        assert_eq!(args[3].1, Value::Int(2));
        assert!(choose(&db, &mut args, &[4], 1));
        assert_eq!(args[4].1, Value::Int(1));
        assert!(choose(&db, &mut args, &[1], 2));
        assert_eq!(args[1].1, Value::Ptr(Pointer::Null));
        assert!(choose(&db, &mut args, &[1], 0));
        assert!(matches!(args[1].1, Value::Ptr(Pointer::To(_))));
    }
}
