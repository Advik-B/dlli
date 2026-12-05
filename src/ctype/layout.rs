//! Struct and union layout as MSVC does it: each field aligns to the smaller
//! of its own alignment and the `#pragma pack` in force, a record aligns to its
//! most aligned field, and its size rounds up to that.
//!
//! Bitfields share a storage unit with the bitfield before them while the
//! declared type has the same size and the bits fit; otherwise a new unit starts.

use super::{Field, RecordKind, Type, TypeDb};

/// A field as declared, before it has an offset.
pub struct Member {
    pub name: Option<String>,
    pub ty: Type,
    /// Bitfield width.
    pub width: Option<u8>,
}

fn round_up(v: u32, a: u32) -> u32 {
    v.div_ceil(a.max(1)) * a.max(1)
}

/// Lays out `members`; returns (fields, size, align).
pub fn lay_out(
    db: &TypeDb,
    kind: RecordKind,
    members: Vec<Member>,
    pack: u32,
) -> (Vec<Field>, u32, u32) {
    let pack = pack.max(1);
    let mut fields = Vec::with_capacity(members.len());
    let mut align = 1;
    let mut end = 0u32;
    // The open bitfield unit: (offset, size in bytes, bits used).
    let mut unit: Option<(u32, u32, u32)> = None;

    for m in members {
        let size = db.size_of(&m.ty);
        let a = db.align_of(&m.ty).min(pack);
        if kind == RecordKind::Union {
            align = align.max(a);
            end = end.max(size);
            let bits = m.width.filter(|&w| w > 0).map(|w| (0, w));
            if m.width != Some(0) {
                fields.push(Field {
                    name: m.name,
                    ty: m.ty,
                    offset: 0,
                    bits,
                });
            }
            continue;
        }
        match m.width {
            None => {
                unit = None;
                let off = round_up(end, a);
                fields.push(Field {
                    name: m.name,
                    ty: m.ty,
                    offset: off,
                    bits: None,
                });
                end = off + size;
                align = align.max(a);
            }
            Some(0) => {
                // A zero-width bitfield closes the unit.
                unit = None;
            }
            Some(w) => {
                let w32 = w as u32;
                let fits =
                    unit.filter(|&(_, usize_, used)| usize_ == size && used + w32 <= size * 8);
                let (off, bit) = match fits {
                    Some((off, s, used)) => {
                        unit = Some((off, s, used + w32));
                        (off, used)
                    }
                    None => {
                        let off = round_up(end, a);
                        end = off + size;
                        align = align.max(a);
                        unit = Some((off, size, w32));
                        (off, 0)
                    }
                };
                fields.push(Field {
                    name: m.name,
                    ty: m.ty,
                    offset: off,
                    bits: Some((bit as u8, w)),
                });
            }
        }
    }
    (fields, round_up(end, align), align)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctype::cparse::{Mode, parse};

    fn db(ptr: u32, src: &str) -> TypeDb {
        let mut db = TypeDb::with_prelude(ptr);
        parse(&mut db, src, Mode::C).unwrap();
        db
    }

    fn layout(db: &TypeDb, tag: &str) -> (u32, u32, Vec<(String, u32)>) {
        let r = db.record(&db.tags[tag]).unwrap();
        let f = r
            .fields
            .iter()
            .map(|f| (f.name.clone().unwrap_or_default(), f.offset))
            .collect();
        (r.size, r.align, f)
    }

    #[test]
    fn windows_structs() {
        let d = db(8, "");
        let st = d.record(&d.typedefs["SYSTEMTIME"]).unwrap();
        assert_eq!((st.size, st.align), (16, 2));
        let rect = d.record(&d.typedefs["RECT"]).unwrap();
        assert_eq!(rect.size, 16);
        let guid = d.record(&d.typedefs["GUID"]).unwrap();
        assert_eq!(guid.size, 16);
        assert_eq!(guid.fields[3].offset, 8);
        let li = d.record(&d.typedefs["LARGE_INTEGER"]).unwrap();
        assert_eq!((li.size, li.align), (8, 8));
        // a pointer between DWORDs pads on x64 but not on x86
        let sa = |ptr| {
            let d = db(ptr, "");
            let r = d
                .record(&d.typedefs["SECURITY_ATTRIBUTES"])
                .unwrap()
                .clone();
            (r.size, r.fields[1].offset)
        };
        assert_eq!(sa(8), (24, 8));
        assert_eq!(sa(4), (12, 4));
    }

    #[test]
    fn padding_and_pack() {
        let src = "
            struct a { char c; double d; short s; };
            #pragma pack(push, 1)
            struct b { char c; double d; short s; };
            #pragma pack(pop)
            #pragma pack(push, 4)
            struct c { char c; double d; };
            #pragma pack(pop)
            struct d { struct a inner; char tail[3]; };
        ";
        let d = db(8, src);
        assert_eq!(
            layout(&d, "a"),
            (
                24,
                8,
                vec![("c".into(), 0), ("d".into(), 8), ("s".into(), 16)]
            )
        );
        assert_eq!(
            layout(&d, "b"),
            (
                11,
                1,
                vec![("c".into(), 0), ("d".into(), 1), ("s".into(), 9)]
            )
        );
        assert_eq!(
            layout(&d, "c"),
            (12, 4, vec![("c".into(), 0), ("d".into(), 4)])
        );
        assert_eq!(layout(&d, "d").0, 32);
    }

    #[test]
    fn bitfields_follow_msvc() {
        let src = "
            struct f { unsigned a : 3; unsigned b : 5; unsigned c : 30; };
            struct g { unsigned char a : 4; unsigned short b : 4; };
            struct h { int a : 4; int : 0; int b : 4; };
        ";
        let d = db(8, src);
        let r = d.record(&d.tags["f"]).unwrap();
        assert_eq!(r.size, 8);
        assert_eq!(r.fields[0].bits, Some((0, 3)));
        assert_eq!(r.fields[1].bits, Some((3, 5)));
        assert_eq!((r.fields[2].offset, r.fields[2].bits), (4, Some((0, 30))));
        // a different declared size starts a new unit
        let g = d.record(&d.tags["g"]).unwrap();
        assert_eq!((g.size, g.fields[1].offset), (4, 2));
        let h = d.record(&d.tags["h"]).unwrap();
        assert_eq!((h.size, h.fields[1].offset), (8, 4));
    }

    #[test]
    fn unions_and_anonymous_members() {
        let src = "
            union u { char c; double d; int i[3]; };
            struct s { int kind; union { int i; void *p; }; };
        ";
        let d = db(8, src);
        assert_eq!(layout(&d, "u").0, 16);
        let s = d.record(&d.tags["s"]).unwrap();
        assert_eq!((s.size, s.fields.len(), s.fields[1].offset), (16, 2, 8));
        assert!(s.fields[1].name.is_none());
    }
}
