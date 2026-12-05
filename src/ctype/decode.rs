//! The call's reply as a typed tree: the return value, and every argument as
//! the function left it, with what changed marked.

use super::encode::{Encoded, Value, child_follows, read_le};
use super::format::{escape, float_text, int_text, ptr_text};
use super::{Conv, Sig, Type, TypeDb};
use crate::runner::wire::{Fetched, Regs};

/// How deep pointers are followed into our own blocks.
const DEPTH_MAX: u32 = 4;
/// Elements shown for an array or buffer.
const SHOW_MAX: u32 = 256;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub name: String,
    pub ty: String,
    pub value: String,
    /// The call changed it.
    pub changed: bool,
    pub kids: Vec<Node>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decoded {
    pub ret: Node,
    pub params: Vec<Node>,
    /// Things worth knowing, such as a stack that didn't balance.
    pub notes: Vec<String>,
}

/// Where a pointer found at some offset leads.
#[derive(Clone, Copy)]
enum Src<'a> {
    /// Inside block `b`: its follows are in `Encoded::follow_at`.
    Block(usize),
    /// Inside fetched memory of this type: its follows are these.
    Fetched(&'a [Fetched], &'a Type),
    /// Nowhere to look (a value passed in a register).
    None,
}

struct R<'a> {
    db: &'a TypeDb,
    enc: &'a Encoded,
    addrs: &'a [u64],
    after: &'a [Vec<u8>],
    follows: &'a [Fetched],
}

pub struct Reply<'a> {
    pub regs: &'a Regs,
    pub addrs: &'a [u64],
    pub blocks: &'a [Vec<u8>],
    pub follows: &'a [Fetched],
}

pub fn decode(
    db: &TypeDb,
    sig: &Sig,
    args: &[(Type, Value)],
    enc: &Encoded,
    reply: Reply,
) -> Decoded {
    let r = R {
        db,
        enc,
        addrs: reply.addrs,
        after: reply.blocks,
        follows: reply.follows,
    };
    let mut params = Vec::with_capacity(args.len());
    for (i, (ty, _)) in args.iter().enumerate() {
        let name = sig
            .params
            .get(i)
            .and_then(|p| p.name.clone())
            .unwrap_or_else(|| format!("arg{}", i + 1));
        let mut n = match (ty.bare(), enc.arg_block.get(i).copied().flatten()) {
            // A pointer we made: show where it went and what's there now.
            (Type::Ptr(_), Some(b)) => {
                let addr = r.addrs.get(b).copied().unwrap_or(0);
                r.pointer_node(&name, ty, addr, Some(b), None, 0)
            }
            // A struct copied for Win64: show the copy (the callee may write it).
            (_, Some(b)) => r.block_node(&name, ty, b),
            _ => {
                let bytes = enc.arg_bytes.get(i).cloned().unwrap_or_default();
                r.node(&name, ty, &bytes, None, 0, Src::None, 0)
            }
        };
        n.ty = db.spell(ty, "");
        params.push(n);
    }

    let mut notes = Vec::new();
    let ret = r.ret_node(sig, reply.regs);
    if let (Some(popped), Some(expected)) = (reply.regs.popped, enc.expected_pop)
        && popped != expected
    {
        let conv = if sig.variadic { Conv::Cdecl } else { sig.conv };
        notes.push(format!(
            "the function popped {popped} bytes of arguments, but a {} call with these \
             arguments pops {expected}: the convention or the parameters look wrong{}",
            conv.keyword(),
            match (conv, popped) {
                (Conv::Cdecl, p) if p > 0 => format!(" (try __stdcall, {} bytes of parameters)", p),
                (_, 0) => " (try __cdecl)".into(),
                _ => String::new(),
            }
        ));
    }
    Decoded { ret, params, notes }
}

impl R<'_> {
    fn ptr(&self) -> u32 {
        self.db.ptr
    }

    fn block_of(&self, addr: u64) -> Option<usize> {
        if addr == 0 {
            return None;
        }
        self.addrs.iter().position(|&a| a == addr)
    }

    fn ret_node(&self, sig: &Sig, regs: &Regs) -> Node {
        let db = self.db;
        let ty = &sig.ret;
        let mut n = match ty.bare() {
            Type::Void => Node {
                value: "void".into(),
                ..Node::default()
            },
            Type::Float | Type::Double => {
                let v = if self.ptr() == 4 {
                    f64::from_bits(regs.float)
                } else if matches!(ty.bare(), Type::Float) {
                    f32::from_bits(regs.float as u32) as f64
                } else {
                    f64::from_bits(regs.float)
                };
                Node {
                    value: float_text(v),
                    ..Node::default()
                }
            }
            Type::Ptr(_) => {
                let p = if self.ptr() == 4 {
                    regs.ret & 0xFFFF_FFFF
                } else {
                    regs.ret
                };
                let fetched = self.enc.ret_follow.and_then(|i| self.follows.get(i));
                self.pointer_node("", ty, p, self.block_of(p), fetched, 0)
            }
            Type::Record(_) => match self.enc.ret_block {
                Some(b) => self.block_node("", ty, b),
                None => {
                    let bytes = regs.ret.to_le_bytes();
                    let size = (db.size_of(ty) as usize).min(8);
                    self.node("", ty, &bytes[..size], None, 0, Src::None, 0)
                }
            },
            _ => {
                let bytes = regs.ret.to_le_bytes();
                self.node("", ty, &bytes, None, 0, Src::None, 0)
            }
        };
        n.name = "return".into();
        n.ty = db.spell(ty, "");
        n
    }

    /// A whole block as a value of `ty` (its one element).
    fn block_node(&self, name: &str, ty: &Type, b: usize) -> Node {
        let after = self.after.get(b).map(Vec::as_slice).unwrap_or(&[]);
        let before = self.enc.plan.blocks.get(b).map(|x| x.bytes.as_slice());
        self.node(name, ty, after, before, 0, Src::Block(b), 0)
    }

    /// A pointer with value `addr`: into block `b`, or to fetched memory.
    fn pointer_node(
        &self,
        name: &str,
        ty: &Type,
        addr: u64,
        b: Option<usize>,
        fetched: Option<&Fetched>,
        depth: u32,
    ) -> Node {
        let db = self.db;
        let mut n = Node {
            name: name.into(),
            ty: db.spell(ty, ""),
            value: ptr_text(addr, self.ptr()),
            ..Node::default()
        };
        let Some(to) = ty.pointee() else { return n };
        if let Some(b) = b.filter(|_| depth < DEPTH_MAX) {
            let (el, count) = &self.enc.layout[b];
            let after = self.after.get(b).map(Vec::as_slice).unwrap_or(&[]);
            let before = self.enc.plan.blocks.get(b).map(|x| x.bytes.as_slice());
            n.changed = before.is_some_and(|x| x != after);
            if matches!(el.bare(), Type::Char8 | Type::Char16) {
                n.value = format!("{} → \"{}\"", n.value, escape(&text_of(el, after)));
                return n;
            }
            let es = db.size_of(el).max(1);
            if *count == 1 {
                let inner = self.node("", el, after, before, 0, Src::Block(b), depth + 1);
                if inner.kids.is_empty() {
                    n.value = format!("{} → {}", n.value, inner.value);
                } else {
                    n.kids = inner.kids;
                }
            } else {
                n.kids = (0..(*count).min(SHOW_MAX))
                    .map(|k| {
                        self.node(
                            &format!("[{k}]"),
                            el,
                            after,
                            before,
                            k * es,
                            Src::Block(b),
                            depth + 1,
                        )
                    })
                    .collect();
                if *count > SHOW_MAX {
                    n.kids.push(Node {
                        name: "…".into(),
                        value: format!("{} more", count - SHOW_MAX),
                        ..Node::default()
                    });
                }
            }
            let _ = to;
            return n;
        }
        // Memory the function pointed us at.
        if let Some(f) = fetched {
            let Some(bytes) = &f.bytes else {
                if addr != 0 {
                    n.value = format!("{} (can't read)", n.value);
                }
                return n;
            };
            match to.bare() {
                Type::Char8 | Type::Char16 => {
                    n.value = format!("{} → \"{}\"", n.value, escape(&text_of(to, bytes)));
                }
                _ => {
                    let inner =
                        self.node("", to, bytes, None, 0, Src::Fetched(&f.then, to), depth + 1);
                    if inner.kids.is_empty() {
                        n.value = format!("{} → {}", n.value, inner.value);
                    } else {
                        n.kids = inner.kids;
                    }
                }
            }
        }
        n
    }

    /// A value of `ty` at `off` in `bytes`; `before` is the same memory as we sent it.
    #[allow(clippy::too_many_arguments)]
    fn node(
        &self,
        name: &str,
        ty: &Type,
        bytes: &[u8],
        before: Option<&[u8]>,
        off: u32,
        src: Src,
        depth: u32,
    ) -> Node {
        let db = self.db;
        let size = db.size_of(ty);
        let range = off as usize..(off + size) as usize;
        let changed = before.is_some_and(|b| b.get(range.clone()) != bytes.get(range.clone()));
        let mut n = Node {
            name: name.into(),
            ty: db.spell(ty, ""),
            changed,
            ..Node::default()
        };
        match ty.bare() {
            Type::Float => {
                n.value = float_text(f32::from_bits(read_le(bytes, off, 4) as u32) as f64)
            }
            Type::Double => n.value = float_text(f64::from_bits(read_le(bytes, off, 8))),
            Type::Ptr(_) => {
                let p = read_le(bytes, off, self.ptr());
                let fetched = match src {
                    Src::Block(b) => self
                        .enc
                        .follow_at
                        .get(&(b, off))
                        .and_then(|&i| self.follows.get(i)),
                    Src::Fetched(then, parent) => child_follows(db, parent, 2)
                        .iter()
                        .position(|(o, _)| *o == off)
                        .and_then(|i| then.get(i)),
                    Src::None => None,
                };
                let mut p_node = self.pointer_node(name, ty, p, self.block_of(p), fetched, depth);
                p_node.changed |= changed;
                return p_node;
            }
            Type::Array(e, count) => {
                if matches!(e.bare(), Type::Char8 | Type::Char16) {
                    let slice = bytes.get(range).unwrap_or(&[]);
                    n.value = format!("\"{}\"", escape(&text_of(e, slice)));
                } else {
                    let es = db.size_of(e);
                    n.kids = (0..(*count).min(SHOW_MAX))
                        .map(|k| {
                            self.node(
                                &format!("[{k}]"),
                                e,
                                bytes,
                                before,
                                off + k * es,
                                src,
                                depth,
                            )
                        })
                        .collect();
                    n.value = format!("[{count}]");
                }
            }
            Type::Record(i) => {
                let r = &db.records[*i];
                for f in &r.fields {
                    let fname = f.name.clone().unwrap_or_default();
                    let fo = off + f.offset;
                    match f.bits {
                        Some((bit, width)) => {
                            let unit = db.size_of(&f.ty);
                            let raw = read_le(bytes, fo, unit) >> bit;
                            let raw = if width >= 64 {
                                raw
                            } else {
                                raw & ((1u64 << width) - 1)
                            };
                            let was = before.map(|b| {
                                let r = read_le(b, fo, unit) >> bit;
                                if width >= 64 {
                                    r
                                } else {
                                    r & ((1u64 << width) - 1)
                                }
                            });
                            n.kids.push(Node {
                                name: fname,
                                ty: format!("{} : {width}", db.spell(&f.ty, "")),
                                value: int_text(raw as i64, &f.ty, db),
                                changed: was.is_some_and(|w| w != raw),
                                kids: Vec::new(),
                            });
                        }
                        None if f.name.is_none() => {
                            // An anonymous struct or union: its members belong to us.
                            let inner = self.node("", &f.ty, bytes, before, fo, src, depth);
                            n.kids.extend(inner.kids);
                        }
                        None => n
                            .kids
                            .push(self.node(&fname, &f.ty, bytes, before, fo, src, depth)),
                    }
                }
                n.value = if r.kind == super::RecordKind::Union {
                    "union"
                } else {
                    "struct"
                }
                .into();
            }
            Type::Void | Type::Fn(_) | Type::Opaque(_) => n.value = "?".into(),
            _ => {
                let raw = read_le(bytes, off, size);
                n.value = int_text(raw as i64, ty, db);
            }
        }
        n
    }
}

/// The text in `bytes` of `el` characters, up to the first NUL.
fn text_of(el: &Type, bytes: &[u8]) -> String {
    match el.bare() {
        Type::Char16 | Type::Int { bytes: 2, .. } => {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .collect();
            String::from_utf16_lossy(&units)
        }
        _ => {
            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            String::from_utf8_lossy(&bytes[..end]).into_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctype::cparse::{Mode, parse};
    use crate::ctype::encode::{Pointer, default_value, encode};
    use crate::runner::wire::Fetched;

    #[test]
    fn reads_back_what_changed() {
        let mut db = TypeDb::with_prelude(8);
        parse(
            &mut db,
            "typedef struct { LPWSTR name; DWORD n; } ITEM;
             BOOL __stdcall F(LPSYSTEMTIME st, LPWSTR buf, ITEM *item, int k);
             LPCSTR __stdcall G(void);",
            Mode::C,
        )
        .unwrap();
        let sig = &db.funcs["F"];
        let mut args: Vec<(Type, Value)> = sig
            .params
            .iter()
            .map(|p| (p.ty.clone(), default_value(&db, &p.ty)))
            .collect();
        args[1].1 = Value::Ptr(Pointer::Buf(8));
        args[3].1 = Value::Int(-2);
        let enc = encode(&db, sig, &args).unwrap();
        // blocks: 0 SYSTEMTIME, 1 buf, 2 ITEM
        let mut after: Vec<Vec<u8>> = enc.plan.blocks.iter().map(|b| b.bytes.clone()).collect();
        after[0][0..2].copy_from_slice(&2026u16.to_le_bytes());
        after[1][0..4].copy_from_slice(&[b'h', 0, b'i', 0]);
        after[2][8..12].copy_from_slice(&3u32.to_le_bytes());
        // The callee set ITEM.name to a string of its own.
        after[2][0..8].copy_from_slice(&0x5000u64.to_le_bytes());
        let addrs = vec![0x1000, 0x2000, 0x3000];
        let name_follow = enc.follow_at[&(2, 0)];
        let mut follows = vec![
            Fetched {
                addr: 0,
                bytes: None,
                then: vec![]
            };
            enc.plan.follows.len()
        ];
        follows[name_follow] = Fetched {
            addr: 0x5000,
            bytes: Some(vec![b'o', 0, b'k', 0]),
            then: vec![],
        };
        let regs = Regs {
            ret: 1,
            float: 0,
            popped: None,
        };
        let d = decode(
            &db,
            sig,
            &args,
            &enc,
            Reply {
                regs: &regs,
                addrs: &addrs,
                blocks: &after,
                follows: &follows,
            },
        );
        assert_eq!(d.ret.value, "TRUE (1)");
        let st = &d.params[0];
        assert_eq!(st.kids[0].name, "wYear");
        assert_eq!(st.kids[0].value, "2026");
        assert!(st.kids[0].changed && !st.kids[1].changed);
        assert!(
            d.params[1].value.ends_with("→ \"hi\""),
            "{}",
            d.params[1].value
        );
        let item = &d.params[2];
        assert_eq!(item.kids[0].value, "0x0000000000005000 → \"ok\"");
        assert!(item.kids[0].changed);
        assert_eq!(item.kids[1].value, "3");
        assert_eq!(d.params[3].value, "-2");
        assert!(d.notes.is_empty());
    }

    #[test]
    fn x86_stack_mismatch_is_noted() {
        let mut db = TypeDb::with_prelude(4);
        parse(&mut db, "int __cdecl F(int a, int b);", Mode::C).unwrap();
        let sig = &db.funcs["F"];
        let args = vec![
            (Type::int(4, true), Value::Int(1)),
            (Type::int(4, true), Value::Int(2)),
        ];
        let enc = encode(&db, sig, &args).unwrap();
        let regs = Regs {
            ret: 3,
            float: 0,
            popped: Some(8),
        };
        let d = decode(
            &db,
            sig,
            &args,
            &enc,
            Reply {
                regs: &regs,
                addrs: &[],
                blocks: &[],
                follows: &[],
            },
        );
        assert_eq!(d.notes.len(), 1);
        assert!(d.notes[0].contains("try __stdcall"), "{}", d.notes[0]);
    }
}
