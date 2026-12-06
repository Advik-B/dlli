//! Argument values to raw memory for the runner.
//!
//! Every object a pointer argument points at becomes a block the child
//! allocates; a pointer inside a block becomes a fixup. The arguments
//! themselves become register and stack words by the target's ABI. Pointers
//! anywhere in the blocks, and a returned pointer, are listed as follows, so
//! the child reads what they point at after the call.

use std::collections::HashMap;

use super::{Conv, RecordKind, Sig, Type, TypeDb};
use crate::runner::wire::{Abi, At, Block, Fetch, Fixup, Follow, Plan, Slot};

/// The longest string followed after a call, in bytes.
const STR_MAX: u32 = 8192;
/// The most pointers followed after one call.
const FOLLOW_MAX: usize = 256;
/// Elements of an array or buffer looked into for pointers.
const SCAN_MAX: u32 = 64;

/// Serialised for the Call window's history and presets (`calls/*.toml`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Value {
    /// Integers, characters, booleans and enums.
    Int(i64),
    Float(f64),
    Ptr(Pointer),
    /// One value per field of the struct.
    Record(Vec<Value>),
    /// One value per member; only `active` is written.
    Union {
        active: usize,
        fields: Vec<Value>,
    },
    Array(Vec<Value>),
    /// A `char` or `wchar_t` array, as text.
    Text(String),
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Pointer {
    Null,
    /// As hex text when saved: TOML's integers stop at i64.
    Addr(#[serde(with = "hex_u64")] u64),
    /// A new object of the pointee type; its address is passed.
    To(Box<Value>),
    /// A NUL-terminated string of the pointee's characters.
    Str(String),
    /// A zeroed buffer of this many elements, for the callee to fill.
    Buf(u32),
}

mod hex_u64 {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("0x{v:X}"))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        let t = String::deserialize(d)?;
        let hex = t.trim().trim_start_matches("0x").trim_start_matches("0X");
        u64::from_str_radix(hex, 16).map_err(D::Error::custom)
    }
}

fn is_char(t: &Type) -> bool {
    matches!(t.bare(), Type::Char8 | Type::Char16)
}

/// What a fresh argument of type `ty` starts as: zero, and for pointers
/// a sensible guess at what the function wants (an empty string for
/// `const char*`, a buffer for `char*`, a zeroed struct for `RECT*`).
pub fn default_value(db: &TypeDb, ty: &Type) -> Value {
    default_in(db, ty, 0)
}

fn default_in(db: &TypeDb, ty: &Type, depth: u32) -> Value {
    match ty.bare() {
        Type::Float | Type::Double => Value::Float(0.0),
        Type::Ptr(to) => Value::Ptr(default_ptr(db, to, depth)),
        Type::Array(e, n) if is_char(e) => {
            let _ = n;
            Value::Text(String::new())
        }
        Type::Array(e, n) => Value::Array(
            (0..(*n).min(4096))
                .map(|_| default_in(db, e, depth + 1))
                .collect(),
        ),
        Type::Record(i) => {
            let r = &db.records[*i];
            let fields = r
                .fields
                .iter()
                .map(|f| default_in(db, &f.ty, depth + 1))
                .collect();
            match r.kind {
                RecordKind::Struct => Value::Record(fields),
                RecordKind::Union => Value::Union { active: 0, fields },
            }
        }
        _ => Value::Int(0),
    }
}

pub fn default_ptr(db: &TypeDb, to: &Type, depth: u32) -> Pointer {
    if depth > 0 {
        return Pointer::Null;
    }
    match to.bare() {
        Type::Char8 | Type::Char16 if to.is_const() => Pointer::Str(String::new()),
        Type::Char8 | Type::Char16 => Pointer::Buf(260),
        Type::Void | Type::Fn(_) | Type::Opaque(_) => Pointer::Null,
        _ if !db.complete(to) => Pointer::Null,
        _ => Pointer::To(Box::new(default_in(db, to, depth + 1))),
    }
}

/// The call, ready for the runner, and what decoding needs to read it back.
#[derive(Clone, Debug)]
pub struct Encoded {
    pub plan: Plan,
    /// What each block holds: one element's type and how many.
    pub layout: Vec<(Type, u32)>,
    /// The follow for a pointer at (block, offset).
    pub follow_at: HashMap<(usize, u32), usize>,
    /// The follow for a returned pointer.
    pub ret_follow: Option<usize>,
    /// The block a returned struct is written to (passed by hidden pointer).
    pub ret_block: Option<usize>,
    /// For each argument: the block it points at (or its by-value copy).
    pub arg_block: Vec<Option<usize>>,
    /// For each argument passed by value: its bytes.
    pub arg_bytes: Vec<Vec<u8>>,
    /// x86: the bytes the callee should pop, by the declared convention.
    pub expected_pop: Option<u32>,
}

type Fix = Vec<(u32, usize)>;

struct Enc<'a> {
    db: &'a TypeDb,
    blocks: Vec<Block>,
    layout: Vec<(Type, u32)>,
    fixups: Vec<Fixup>,
}

fn write_le(buf: &mut [u8], off: u32, size: u32, v: u64) {
    let off = off as usize;
    let size = size as usize;
    if let Some(dst) = buf.get_mut(off..off + size) {
        dst.copy_from_slice(&v.to_le_bytes()[..size]);
    }
}

pub fn read_le(buf: &[u8], off: u32, size: u32) -> u64 {
    let off = off as usize;
    let size = (size as usize).min(8);
    let mut w = [0u8; 8];
    if let Some(src) = buf.get(off..off + size) {
        w[..size].copy_from_slice(src);
    }
    u64::from_le_bytes(w)
}

fn describe(v: &Value) -> &'static str {
    match v {
        Value::Int(_) => "a number",
        Value::Float(_) => "a floating-point number",
        Value::Ptr(_) => "a pointer",
        Value::Record(_) => "a struct",
        Value::Union { .. } => "a union",
        Value::Array(_) => "an array",
        Value::Text(_) => "text",
    }
}

impl Enc<'_> {
    fn block(&mut self, bytes: Vec<u8>, align: u32, fix: Fix, ty: Type, count: u32) -> usize {
        let idx = self.blocks.len();
        self.blocks.push(Block { bytes, align });
        self.layout.push((ty, count));
        for (offset, target) in fix {
            self.fixups.push(Fixup {
                block: idx,
                offset,
                target,
                add: 0,
            });
        }
        idx
    }

    /// Writes `v` as a `ty` at `off` in `buf`.
    fn put(
        &mut self,
        buf: &mut [u8],
        off: u32,
        ty: &Type,
        v: &Value,
        fix: &mut Fix,
    ) -> Result<(), String> {
        let db = self.db;
        let size = db.size_of(ty);
        match (ty.bare(), v) {
            (Type::Float, Value::Float(f)) => write_le(buf, off, 4, (*f as f32).to_bits() as u64),
            (Type::Double, Value::Float(f)) => write_le(buf, off, 8, f.to_bits()),
            (Type::Float, Value::Int(i)) => write_le(buf, off, 4, (*i as f32).to_bits() as u64),
            (Type::Double, Value::Int(i)) => write_le(buf, off, 8, (*i as f64).to_bits()),
            (
                Type::Int { .. } | Type::Bool | Type::Char8 | Type::Char16 | Type::Enum(_),
                Value::Int(i),
            ) => write_le(buf, off, size, *i as u64),
            (Type::Ptr(_), Value::Int(i)) => write_le(buf, off, db.ptr, *i as u64),
            (Type::Ptr(to), Value::Ptr(p)) => match self.pointer(to, p)? {
                Slot::Word(w) => write_le(buf, off, db.ptr, w),
                Slot::Addr { block, .. } => {
                    fix.push((off, block));
                    write_le(buf, off, db.ptr, 0);
                }
            },
            (Type::Array(e, n), Value::Text(s)) if is_char(e) => {
                let es = db.size_of(e);
                let units = text_units(s, es, *n);
                for (k, u) in units.iter().enumerate() {
                    write_le(buf, off + k as u32 * es, es, *u);
                }
            }
            (Type::Array(e, n), Value::Array(vs)) => {
                let es = db.size_of(e);
                for (k, v) in vs.iter().take(*n as usize).enumerate() {
                    self.put(buf, off + k as u32 * es, e, v, fix)?;
                }
            }
            (Type::Record(i), Value::Record(vs)) => {
                let r = &db.records[*i];
                for (f, v) in r.fields.iter().zip(vs) {
                    self.field(buf, off, f, v, fix)?;
                }
            }
            (Type::Record(i), Value::Union { active, fields }) => {
                let r = &db.records[*i];
                if let (Some(f), Some(v)) = (r.fields.get(*active), fields.get(*active)) {
                    self.field(buf, off, f, v, fix)?;
                }
            }
            _ => {
                return Err(format!("{} can't hold {}", db.spell(ty, ""), describe(v)));
            }
        }
        Ok(())
    }

    fn field(
        &mut self,
        buf: &mut [u8],
        base: u32,
        f: &super::Field,
        v: &Value,
        fix: &mut Fix,
    ) -> Result<(), String> {
        let off = base + f.offset;
        match (f.bits, v) {
            (Some((bit, width)), Value::Int(i)) => {
                let unit = self.db.size_of(&f.ty);
                let mask = if width >= 64 {
                    u64::MAX
                } else {
                    (1u64 << width) - 1
                } << bit;
                let old = read_le(buf, off, unit);
                let new = (old & !mask) | ((*i as u64) << bit & mask);
                write_le(buf, off, unit, new);
                Ok(())
            }
            _ => self.put(buf, off, &f.ty, v, fix),
        }
    }

    /// A pointer to `to`: a word for NULL or an address, a new block otherwise.
    fn pointer(&mut self, to: &Type, p: &Pointer) -> Result<Slot, String> {
        let db = self.db;
        Ok(match p {
            Pointer::Null => Slot::Word(0),
            Pointer::Addr(a) => Slot::Word(*a),
            Pointer::To(v) => {
                if !db.complete(to) {
                    return Err(format!(
                        "{} has no known size: declare it, or pass NULL or a buffer",
                        db.spell(to, "")
                    ));
                }
                let mut buf = vec![0u8; db.size_of(to) as usize];
                let mut fix = Vec::new();
                self.put(&mut buf, 0, to, v, &mut fix)?;
                let b = self.block(buf, db.align_of(to), fix, to.clone(), 1);
                Slot::Addr { block: b, add: 0 }
            }
            Pointer::Str(s) => {
                let (el, es) = match to.bare() {
                    Type::Char16 => (to.clone(), 2),
                    Type::Int { bytes: 2, .. } => (to.clone(), 2),
                    _ => (Type::Char8, 1),
                };
                let units = text_units(s, es, u32::MAX);
                let mut buf = vec![0u8; units.len() * es as usize];
                for (k, u) in units.iter().enumerate() {
                    write_le(&mut buf, k as u32 * es, es, *u);
                }
                let n = units.len() as u32;
                let b = self.block(buf, es, Vec::new(), el, n);
                Slot::Addr { block: b, add: 0 }
            }
            Pointer::Buf(n) => {
                let (el, es) = match to.bare() {
                    Type::Void | Type::Fn(_) | Type::Opaque(_) => (Type::int(1, false), 1),
                    _ if !db.complete(to) => (Type::int(1, false), 1),
                    _ => (to.clone(), db.size_of(to).max(1)),
                };
                let n = (*n).max(1);
                // The count is typed in the form: refuse a size that doesn't
                // fit, rather than overflow or ask for gigabytes.
                let bytes = n
                    .checked_mul(es)
                    .filter(|&b| b <= 256 << 20)
                    .ok_or_else(|| {
                        format!("a buffer of {n} × {es} bytes is too big (256 MB at most)")
                    })?;
                let buf = vec![0u8; bytes as usize];
                let align = db.align_of(&el);
                let b = self.block(buf, align, Vec::new(), el, n);
                Slot::Addr { block: b, add: 0 }
            }
        })
    }

    /// A struct passed by value: its bytes, and pointer fixups within them.
    fn by_value(&mut self, ty: &Type, v: &Value) -> Result<(Vec<u8>, Fix), String> {
        let mut buf = vec![0u8; self.db.size_of(ty) as usize];
        let mut fix = Vec::new();
        self.put(&mut buf, 0, ty, v, &mut fix)?;
        Ok((buf, fix))
    }
}

/// `s` as `unit`-byte characters with a NUL, cut to fit `room` units.
fn text_units(s: &str, unit: u32, room: u32) -> Vec<u64> {
    let mut v: Vec<u64> = if unit == 2 {
        s.encode_utf16().map(|u| u as u64).collect()
    } else {
        s.bytes().map(|b| b as u64).collect()
    };
    if room == 0 {
        return Vec::new();
    }
    v.truncate(room as usize - 1);
    v.push(0);
    v
}

/// Pointer fields in `ty` (placed at `base`): offsets and pointees.
pub fn pointer_fields(db: &TypeDb, ty: &Type, base: u32) -> Vec<(u32, Type)> {
    let mut out = Vec::new();
    collect_pointers(db, ty, base, &mut out);
    out
}

fn collect_pointers(db: &TypeDb, ty: &Type, base: u32, out: &mut Vec<(u32, Type)>) {
    match ty.bare() {
        Type::Ptr(to) => {
            if !out.iter().any(|(o, _)| *o == base) {
                out.push((base, (**to).clone()));
            }
        }
        Type::Record(i) => {
            for f in &db.records[*i].fields {
                if f.bits.is_none() {
                    collect_pointers(db, &f.ty, base + f.offset, out);
                }
            }
        }
        Type::Array(e, n) if !pointer_fields(db, e, 0).is_empty() => {
            let es = db.size_of(e);
            for k in 0..(*n).min(SCAN_MAX) {
                collect_pointers(db, e, base + k * es, out);
            }
        }
        _ => {}
    }
}

/// How to read what a pointer to `pointee` points at, and the pointers inside it.
pub fn fetch_for(db: &TypeDb, pointee: &Type, depth: u32) -> Option<(Fetch, Vec<Follow>)> {
    let fetch = match pointee.bare() {
        Type::Char8 => Fetch::Str8(STR_MAX / 2),
        Type::Char16 => Fetch::Str16(STR_MAX),
        Type::Void | Type::Fn(_) | Type::Opaque(_) => return None,
        _ if !db.complete(pointee) => return None,
        _ => Fetch::Bytes(db.size_of(pointee).clamp(1, 1 << 16)),
    };
    let then = if depth < 2 && matches!(fetch, Fetch::Bytes(_)) {
        child_follows(db, pointee, depth + 1)
            .into_iter()
            .map(|(_, f)| f)
            .collect()
    } else {
        Vec::new()
    };
    Some((fetch, then))
}

/// The follows inside a fetched `ty`, with their offsets, in the order the
/// child returns them.
pub fn child_follows(db: &TypeDb, ty: &Type, depth: u32) -> Vec<(u32, Follow)> {
    pointer_fields(db, ty, 0)
        .into_iter()
        .filter_map(|(offset, to)| {
            fetch_for(db, &to, depth).map(|(fetch, then)| {
                (
                    offset,
                    Follow {
                        at: At::Parent { offset },
                        fetch,
                        then,
                    },
                )
            })
        })
        .collect()
}

/// Whether a record return comes back in registers (else by hidden pointer).
fn ret_in_regs(db: &TypeDb, sig: &Sig) -> bool {
    match sig.ret.bare() {
        Type::Record(_) => {
            // MSVC returns a struct from a C++ member function through memory.
            sig.conv != Conv::Thiscall && matches!(db.size_of(&sig.ret), 1 | 2 | 4 | 8)
        }
        _ => true,
    }
}

/// Promotes a variadic argument the way C does: float to double, small
/// integers to int.
pub fn promote(t: &Type) -> Type {
    match t.bare() {
        Type::Float => Type::Double,
        Type::Bool | Type::Char8 | Type::Char16 => Type::int(4, true),
        Type::Int { bytes, signed } if *bytes < 4 => Type::int(4, *signed),
        _ => t.clone(),
    }
}

/// Lays out a call of `sig` with `args` (the declared parameters, then any
/// variadic extras, already typed).
pub fn encode(db: &TypeDb, sig: &Sig, args: &[(Type, Value)]) -> Result<Encoded, String> {
    let mut e = Enc {
        db,
        blocks: Vec::new(),
        layout: Vec::new(),
        fixups: Vec::new(),
    };
    for t in std::iter::once(&sig.ret).chain(args.iter().map(|(t, _)| t)) {
        if matches!(t.bare(), Type::Opaque(_))
            || (!matches!(t.bare(), Type::Void)
                && !db.complete(t)
                && !matches!(t.bare(), Type::Ptr(_)))
        {
            return Err(format!(
                "{} is passed by value but its layout isn't known: declare it",
                db.spell(t, "")
            ));
        }
    }

    let ret_block = (!ret_in_regs(db, sig)).then(|| {
        let size = db.size_of(&sig.ret) as usize;
        e.block(
            vec![0; size],
            db.align_of(&sig.ret),
            Vec::new(),
            sig.ret.clone(),
            1,
        )
    });
    let mut arg_block = Vec::with_capacity(args.len());
    let mut arg_bytes = Vec::with_capacity(args.len());
    // Each argument as words of the target's size.
    let mut words: Vec<Vec<Slot>> = Vec::with_capacity(args.len());
    let ptr = db.ptr;
    for (i, (ty, v)) in args.iter().enumerate() {
        let named = |m: String| match sig.params.get(i).and_then(|p| p.name.as_deref()) {
            Some(n) => format!("{n}: {m}"),
            None => format!("argument {}: {m}", i + 1),
        };
        let (bytes, fix) = match (ty.bare(), v) {
            (Type::Ptr(to), Value::Ptr(p)) => {
                let s = e.pointer(to, p).map_err(named)?;
                arg_block.push(match s {
                    Slot::Addr { block, .. } => Some(block),
                    Slot::Word(_) => None,
                });
                arg_bytes.push(Vec::new());
                words.push(vec![s]);
                continue;
            }
            _ => e.by_value(ty, v).map_err(named)?,
        };
        arg_bytes.push(bytes.clone());
        let size = bytes.len() as u32;
        let is_record = matches!(ty.bare(), Type::Record(_));
        if ptr == 8 {
            // Win64: anything not 1, 2, 4 or 8 bytes goes by pointer to a copy.
            if is_record && !matches!(size, 1 | 2 | 4 | 8) {
                let b = e.block(bytes, db.align_of(ty), fix, ty.clone(), 1);
                arg_block.push(Some(b));
                words.push(vec![Slot::Addr { block: b, add: 0 }]);
                continue;
            }
            arg_block.push(None);
            words.push(vec![as_word(&bytes, &fix, ty, 8).map_err(named)?]);
        } else {
            arg_block.push(None);
            let mut ws = Vec::new();
            for k in (0..size.max(1)).step_by(4) {
                let chunk_fix: Fix = fix
                    .iter()
                    .filter(|(o, _)| *o == k)
                    .map(|&(_, b)| (0, b))
                    .collect();
                let end = (k + 4).min(size) as usize;
                let chunk = bytes.get(k as usize..end).unwrap_or(&[]);
                ws.push(as_word(chunk, &chunk_fix, ty, 4).map_err(named)?);
            }
            if fix.iter().any(|(o, _)| o % 4 != 0) {
                return Err(named("a pointer inside this struct isn't 4-aligned".into()));
            }
            words.push(ws);
        }
    }

    let hidden = ret_block.map(|b| Slot::Addr { block: b, add: 0 });
    let (abi, expected_pop) = if ptr == 8 {
        let mut slots: Vec<Slot> = Vec::new();
        let mut it = words.into_iter();
        if let Some(h) = hidden {
            if sig.conv == Conv::Thiscall
                && let Some(this) = it.next()
            {
                slots.extend(this);
            }
            slots.push(h);
        }
        slots.extend(it.flatten());
        (Abi::X64 { slots }, None)
    } else {
        let conv = if sig.variadic { Conv::Cdecl } else { sig.conv };
        let mut stack = Vec::new();
        let mut regs: Vec<Slot> = Vec::new();
        let mut room = match conv {
            Conv::Fastcall => 2,
            Conv::Thiscall => 1,
            _ => 0,
        };
        for (i, ws) in words.into_iter().enumerate() {
            let fits = ws.len() == 1
                && match args[i].0.bare() {
                    Type::Ptr(_) => true,
                    Type::Int { bytes, .. } => *bytes <= 4,
                    Type::Bool | Type::Char8 | Type::Char16 | Type::Enum(_) => true,
                    _ => false,
                };
            if room > 0 && (fits || conv == Conv::Thiscall) && ws.len() == 1 {
                regs.push(ws[0]);
                room -= 1;
                continue;
            }
            stack.extend(ws);
        }
        if let Some(h) = hidden {
            stack.insert(0, h);
        }
        let pop = match conv {
            Conv::Cdecl => 0,
            _ => stack.len() as u32 * 4,
        };
        (
            Abi::X86 {
                stack,
                ecx: regs.first().copied(),
                edx: regs.get(1).copied(),
                float_ret: sig.ret.is_float(),
            },
            Some(pop),
        )
    };

    // What to read back after the call.
    let mut follows = Vec::new();
    let mut follow_at = HashMap::new();
    'blocks: for (b, (ty, count)) in e.layout.iter().enumerate() {
        let es = db.size_of(ty);
        let inner = pointer_fields(db, ty, 0);
        if inner.is_empty() {
            continue;
        }
        for k in 0..(*count).min(SCAN_MAX) {
            for (off, to) in &inner {
                if follows.len() >= FOLLOW_MAX {
                    break 'blocks;
                }
                if let Some((fetch, then)) = fetch_for(db, to, 1) {
                    let offset = k * es + off;
                    follow_at.insert((b, offset), follows.len());
                    follows.push(Follow {
                        at: At::Block { block: b, offset },
                        fetch,
                        then,
                    });
                }
            }
        }
    }
    let ret_follow = match sig.ret.bare() {
        Type::Ptr(to) => fetch_for(db, to, 1).map(|(fetch, then)| {
            follows.push(Follow {
                at: At::Ret,
                fetch,
                then,
            });
            follows.len() - 1
        }),
        _ => None,
    };

    Ok(Encoded {
        plan: Plan {
            ptr,
            blocks: e.blocks,
            fixups: e.fixups,
            abi,
            follows,
        },
        layout: e.layout,
        follow_at,
        ret_follow,
        ret_block,
        arg_block,
        arg_bytes,
        expected_pop,
    })
}

/// A value of at most one word as that word. A pointer in it must be the
/// whole word.
fn as_word(bytes: &[u8], fix: &Fix, ty: &Type, word: u32) -> Result<Slot, String> {
    match fix.as_slice() {
        [] => {
            let mut w = [0u8; 8];
            let n = bytes.len().min(word as usize);
            w[..n].copy_from_slice(&bytes[..n]);
            let mut v = u64::from_le_bytes(w);
            // Sign-extend small signed integers to the full word.
            if let Type::Int {
                bytes: b,
                signed: true,
            } = ty.bare()
            {
                v = super::format::extend(v, *b as u32, true) as u64;
                if word == 4 {
                    v &= 0xFFFF_FFFF;
                }
            }
            Ok(Slot::Word(v))
        }
        [(0, block)] if bytes.len() as u32 == word => Ok(Slot::Addr {
            block: *block,
            add: 0,
        }),
        _ => Err(
            "a struct passed by value can't hold a new object here; pass NULL or an address".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctype::cparse::{Mode, parse};

    fn setup(ptr: u32, src: &str) -> TypeDb {
        let mut db = TypeDb::with_prelude(ptr);
        parse(&mut db, src, Mode::C).unwrap();
        db
    }

    fn args(db: &TypeDb, sig: &Sig) -> Vec<(Type, Value)> {
        sig.params
            .iter()
            .map(|p| (p.ty.clone(), default_value(db, &p.ty)))
            .collect()
    }

    #[test]
    fn defaults_guess_inputs_and_outputs() {
        let db = setup(
            8,
            "BOOL WINAPI GetComputerNameW(LPWSTR buf, LPDWORD size);
             HANDLE WINAPI CreateFileW(LPCWSTR, DWORD, DWORD, LPSECURITY_ATTRIBUTES, DWORD, DWORD, HANDLE);",
        );
        let a = args(&db, &db.funcs["GetComputerNameW"]);
        assert_eq!(a[0].1, Value::Ptr(Pointer::Buf(260)));
        assert_eq!(a[1].1, Value::Ptr(Pointer::To(Box::new(Value::Int(0)))));
        let a = args(&db, &db.funcs["CreateFileW"]);
        assert_eq!(a[0].1, Value::Ptr(Pointer::Str(String::new())));
        // A struct pointer starts as a zeroed struct whose own pointers are NULL.
        let Value::Ptr(Pointer::To(sa)) = &a[3].1 else {
            panic!()
        };
        assert_eq!(
            **sa,
            Value::Record(vec![
                Value::Int(0),
                Value::Ptr(Pointer::Null),
                Value::Int(0)
            ])
        );
        assert_eq!(a[6].1, Value::Ptr(Pointer::Null));
    }

    #[test]
    fn x64_strings_structs_and_follows() {
        let db = setup(
            8,
            "typedef struct { LPCWSTR name; DWORD n; } ITEM;
             LPWSTR __stdcall F(ITEM *item, LPCWSTR s, POINT p, RECT r, double d);",
        );
        let sig = &db.funcs["F"];
        let mut a = args(&db, sig);
        a[0].1 = Value::Ptr(Pointer::To(Box::new(Value::Record(vec![
            Value::Ptr(Pointer::Str("hi".into())),
            Value::Int(7),
        ]))));
        a[1].1 = Value::Ptr(Pointer::Str("é".into()));
        a[2].1 = Value::Record(vec![Value::Int(3), Value::Int(-4)]);
        a[4].1 = Value::Float(2.5);
        let enc = encode(&db, sig, &a).unwrap();
        let p = &enc.plan;
        // "hi" goes in first (it is built inside ITEM), then ITEM, then "é", then RECT's copy.
        assert_eq!(p.blocks.len(), 4);
        assert_eq!(p.blocks[0].bytes, b"h\0i\0\0\0");
        assert_eq!(p.blocks[1].bytes.len(), 16);
        assert_eq!(&p.blocks[1].bytes[8..12], &7u32.to_le_bytes());
        assert_eq!(
            p.fixups,
            vec![Fixup {
                block: 1,
                offset: 0,
                target: 0,
                add: 0
            }]
        );
        assert_eq!(p.blocks[2].bytes, [0xe9, 0, 0, 0]);
        let Abi::X64 { slots } = &p.abi else { panic!() };
        assert_eq!(slots[0], Slot::Addr { block: 1, add: 0 });
        assert_eq!(slots[1], Slot::Addr { block: 2, add: 0 });
        assert_eq!(slots[2], Slot::Word(3 | (0xFFFF_FFFCu64 << 32)));
        assert_eq!(slots[3], Slot::Addr { block: 3, add: 0 });
        assert_eq!(slots[4], Slot::Word(2.5f64.to_bits()));
        // ITEM.name is followed, and so is the returned string.
        assert_eq!(enc.follow_at.get(&(1, 0)), Some(&0));
        assert_eq!(p.follows[0].fetch, Fetch::Str16(STR_MAX));
        assert_eq!(enc.ret_follow, Some(1));
        assert_eq!(p.follows[1].at, At::Ret);
    }

    #[test]
    fn big_returns_use_a_hidden_pointer() {
        let db = setup(8, "RECT __cdecl Get(int a); POINT __cdecl Small(void);");
        let enc = encode(
            &db,
            &db.funcs["Get"],
            &[(Type::int(4, true), Value::Int(9))],
        )
        .unwrap();
        let Abi::X64 { slots } = &enc.plan.abi else {
            panic!()
        };
        assert_eq!(slots, &vec![Slot::Addr { block: 0, add: 0 }, Slot::Word(9)]);
        assert_eq!(enc.ret_block, Some(0));
        let enc = encode(&db, &db.funcs["Small"], &[]).unwrap();
        assert_eq!(enc.ret_block, None);
    }

    #[test]
    fn x86_conventions() {
        let db = setup(
            4,
            "int __stdcall S(int a, __int64 b, double c, POINT p);
             int __fastcall F(int a, double b, char c, int d);
             int __thiscall T(void *self, int a);
             int __cdecl V(const char *fmt, ...);",
        );
        let sig = &db.funcs["S"];
        let enc = encode(
            &db,
            sig,
            &[
                (sig.params[0].ty.clone(), Value::Int(-1)),
                (sig.params[1].ty.clone(), Value::Int(0x1_0000_0002)),
                (sig.params[2].ty.clone(), Value::Float(1.0)),
                (
                    sig.params[3].ty.clone(),
                    Value::Record(vec![Value::Int(5), Value::Int(6)]),
                ),
            ],
        )
        .unwrap();
        let Abi::X86 {
            stack, ecx, edx, ..
        } = &enc.plan.abi
        else {
            panic!()
        };
        let w = |v: u64| Slot::Word(v);
        let one = 1.0f64.to_bits();
        assert_eq!(
            stack,
            &vec![
                w(0xFFFF_FFFF),
                w(2),
                w(1),
                w(one & 0xFFFF_FFFF),
                w(one >> 32),
                w(5),
                w(6)
            ]
        );
        assert_eq!((*ecx, *edx), (None, None));
        assert_eq!(enc.expected_pop, Some(28));

        // fastcall: the first two small integers go in ecx and edx, in order.
        let sig = &db.funcs["F"];
        let mut a = args(&db, sig);
        a[0].1 = Value::Int(1);
        a[2].1 = Value::Int(3);
        a[3].1 = Value::Int(4);
        let enc = encode(&db, sig, &a).unwrap();
        let Abi::X86 {
            stack, ecx, edx, ..
        } = &enc.plan.abi
        else {
            panic!()
        };
        assert_eq!((*ecx, *edx), (Some(w(1)), Some(w(3))));
        assert_eq!(stack.len(), 3);
        assert_eq!(enc.expected_pop, Some(12));

        let sig = &db.funcs["T"];
        let enc = encode(
            &db,
            sig,
            &[
                (sig.params[0].ty.clone(), Value::Int(0x1000)),
                (sig.params[1].ty.clone(), Value::Int(2)),
            ],
        )
        .unwrap();
        let Abi::X86 { stack, ecx, .. } = &enc.plan.abi else {
            panic!()
        };
        assert_eq!((*ecx, stack.clone()), (Some(w(0x1000)), vec![w(2)]));

        // variadic: always cdecl, the caller pops
        let sig = &db.funcs["V"];
        let enc = encode(
            &db,
            sig,
            &[
                (
                    sig.params[0].ty.clone(),
                    Value::Ptr(Pointer::Str("%d".into())),
                ),
                (promote(&Type::int(2, true)), Value::Int(7)),
            ],
        )
        .unwrap();
        assert_eq!(enc.expected_pop, Some(0));
    }

    #[test]
    fn bitfields_and_unions_are_written() {
        let db = setup(
            8,
            "struct B { unsigned a : 3; unsigned b : 5; };
             union U { int i; char c[8]; };
             void F(struct B *b, union U *u);",
        );
        let sig = &db.funcs["F"];
        let a = vec![
            (
                sig.params[0].ty.clone(),
                Value::Ptr(Pointer::To(Box::new(Value::Record(vec![
                    Value::Int(5),
                    Value::Int(3),
                ])))),
            ),
            (
                sig.params[1].ty.clone(),
                Value::Ptr(Pointer::To(Box::new(Value::Union {
                    active: 1,
                    fields: vec![Value::Int(0), Value::Text("ab".into())],
                }))),
            ),
        ];
        let enc = encode(&db, sig, &a).unwrap();
        assert_eq!(enc.plan.blocks[0].bytes[0], 5 | (3 << 3));
        assert_eq!(&enc.plan.blocks[1].bytes[..3], b"ab\0");
    }

    #[test]
    fn mistakes_are_named() {
        let db = setup(8, "void F(int count, struct Unknown u);");
        let sig = &db.funcs["F"];
        let e = encode(
            &db,
            sig,
            &[
                (sig.params[0].ty.clone(), Value::Int(1)),
                (sig.params[1].ty.clone(), Value::Record(vec![])),
            ],
        )
        .unwrap_err();
        assert!(e.contains("struct Unknown"), "{e}");
        let db = setup(8, "void G(int count);");
        let e = encode(
            &db,
            &db.funcs["G"],
            &[(Type::int(4, true), Value::Text("x".into()))],
        )
        .unwrap_err();
        assert!(e.starts_with("count:"), "{e}");
    }
}
