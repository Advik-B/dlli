//! A resource as a file of its own: an icon or cursor group put back
//! together as a `.ico` / `.cur` from its images, a bitmap with the
//! BITMAPFILEHEADER that resources leave out, a manifest as `.manifest`,
//! and anything else as its bytes.

use super::{u16_at, u32_at};
use crate::pe::model::{PeDoc, Resource};

pub struct File {
    /// The extension it's saved with.
    pub ext: &'static str,
    pub bytes: Vec<u8>,
}

fn data<'a>(doc: &'a PeDoc, r: &Resource) -> Option<&'a [u8]> {
    let at = r.offset?;
    doc.bytes.get(at..at.checked_add(r.size as usize)?)
}

/// Resource `i` of `doc` as a file.
pub fn file(doc: &PeDoc, i: usize) -> Result<File, String> {
    let r = &doc.resources[i];
    let b = data(doc, r).ok_or("its data isn't in the file")?;
    let raw = |ext| {
        Ok(File {
            ext,
            bytes: b.to_vec(),
        })
    };
    match r.kind.as_str() {
        "GROUP_ICON" => group(doc, r, b, false),
        "GROUP_CURSOR" => group(doc, r, b, true),
        "ICON" => {
            let (w, h, colors, bpp) = dims(b)?;
            Ok(icon_file(false, &[Entry::new(w, h, colors, 1, bpp, b)]))
        }
        "CURSOR" => {
            let (x, y) = hotspot(b)?;
            let (w, h, colors, _) = dims(&b[4..])?;
            Ok(icon_file(true, &[Entry::new(w, h, colors, x, y, &b[4..])]))
        }
        "BITMAP" => bitmap(b),
        "MANIFEST" => raw("manifest"),
        "HTML" => raw("html"),
        _ => raw("bin"),
    }
}

/// One image in an icon file's directory.
struct Entry<'a> {
    width: u8,
    height: u8,
    colors: u8,
    /// Planes for an icon; the hotspot's x for a cursor.
    a: u16,
    /// Bits per pixel for an icon; the hotspot's y for a cursor.
    b: u16,
    data: &'a [u8],
}

impl<'a> Entry<'a> {
    fn new(w: u32, h: u32, colors: u8, a: u16, b: u16, data: &'a [u8]) -> Self {
        // A byte each: 256 is written 0.
        let byte = |v: u32| if v >= 256 { 0 } else { v as u8 };
        Self {
            width: byte(w),
            height: byte(h),
            colors,
            a,
            b,
            data,
        }
    }
}

fn icon_file(cursor: bool, entries: &[Entry]) -> File {
    let mut out = Vec::new();
    out.extend(0u16.to_le_bytes());
    out.extend((if cursor { 2u16 } else { 1 }).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    let mut at = 6 + 16 * entries.len();
    for e in entries {
        out.extend([e.width, e.height, e.colors, 0]);
        out.extend(e.a.to_le_bytes());
        out.extend(e.b.to_le_bytes());
        out.extend((e.data.len() as u32).to_le_bytes());
        out.extend((at as u32).to_le_bytes());
        at += e.data.len();
    }
    for e in entries {
        out.extend(e.data);
    }
    File {
        ext: if cursor { "cur" } else { "ico" },
        bytes: out,
    }
}

/// An icon or cursor group with the images it names, found among the
/// `ICON` / `CURSOR` resources (the group's language first).
fn group(doc: &PeDoc, r: &Resource, b: &[u8], cursor: bool) -> Result<File, String> {
    let member = if cursor { "CURSOR" } else { "ICON" };
    let count = u16_at(b, 4).ok_or("too short for a group")? as usize;
    let mut entries = Vec::new();
    for i in 0..count {
        let o = 6 + i * 14;
        let e = b.get(o..o + 14).ok_or("the group is cut short")?;
        let id = u16::from_le_bytes([e[12], e[13]]);
        let name = format!("#{id}");
        let mut found = doc
            .resources
            .iter()
            .filter(|x| x.kind == member && x.name == name);
        let Some(m) = found
            .clone()
            .find(|x| x.lang == r.lang)
            .or_else(|| found.next())
        else {
            continue;
        };
        let Some(d) = data(doc, m) else { continue };
        entries.push(if cursor {
            // The group has 16-bit sizes, the height doubled for the mask;
            // the image starts with its hotspot.
            let (x, y) = hotspot(d)?;
            let w = u16::from_le_bytes([e[0], e[1]]) as u32;
            let h = u16::from_le_bytes([e[2], e[3]]) as u32 / 2;
            Entry::new(w, h, 0, x, y, &d[4..])
        } else {
            let dim = |v: u8| if v == 0 { 256 } else { v as u32 };
            let planes = u16::from_le_bytes([e[4], e[5]]);
            let bpp = u16::from_le_bytes([e[6], e[7]]);
            Entry::new(dim(e[0]), dim(e[1]), e[2], planes, bpp, d)
        });
    }
    if entries.is_empty() {
        return Err(format!("none of its {count} images is in the file"));
    }
    Ok(icon_file(cursor, &entries))
}

fn hotspot(b: &[u8]) -> Result<(u16, u16), String> {
    match (u16_at(b, 0), u16_at(b, 2)) {
        (Some(x), Some(y)) if b.len() > 4 => Ok((x, y)),
        _ => Err("too short for a cursor".into()),
    }
}

/// An icon image's width, height, palette size and bits per pixel.
fn dims(b: &[u8]) -> Result<(u32, u32, u8, u16), String> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        let be = |o: usize| {
            b.get(o..o + 4)
                .map(|s| u32::from_be_bytes(s.try_into().unwrap()))
        };
        return match (be(16), be(20)) {
            (Some(w), Some(h)) => Ok((w, h, 0, 32)),
            _ => Err("too short for a PNG".into()),
        };
    }
    let (Some(w), Some(h), Some(bpp)) = (u32_at(b, 4), u32_at(b, 8), u16_at(b, 14)) else {
        return Err("too short for an icon".into());
    };
    // The height covers the image and its mask.
    let h = (h as i32).unsigned_abs() / 2;
    let colors = if bpp < 8 { 1u8 << bpp } else { 0 };
    Ok((w, h, colors, bpp))
}

const BI_BITFIELDS: u32 = 3;
const BI_ALPHABITFIELDS: u32 = 6;

/// A `BITMAP` resource is a DIB: a .bmp is the same with a 14-byte
/// header in front saying where the pixels start.
fn bitmap(b: &[u8]) -> Result<File, String> {
    let hsize = u32_at(b, 0).ok_or("too short for a bitmap")? as usize;
    let (bpp, masks, colors, entry) = if hsize == 12 {
        (u16_at(b, 10).ok_or("too short")?, 0, 0, 3)
    } else if hsize >= 40 {
        let comp = u32_at(b, 16).ok_or("too short")?;
        // Masks follow a plain BITMAPINFOHEADER; later headers hold them.
        let masks = match (hsize, comp) {
            (40, BI_BITFIELDS) => 12,
            (40, BI_ALPHABITFIELDS) => 16,
            _ => 0,
        };
        (
            u16_at(b, 14).ok_or("too short")?,
            masks,
            u32_at(b, 32).ok_or("too short")? as usize,
            4,
        )
    } else {
        return Err(format!("unknown bitmap header ({hsize} bytes)"));
    };
    let palette = match (colors, bpp) {
        (0, 1..=8) => 1usize << bpp,
        (n, _) => n,
    };
    let start = 14 + hsize + masks + palette * entry;
    let mut out = Vec::with_capacity(14 + b.len());
    out.extend(b"BM");
    out.extend(((14 + b.len()) as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend((start as u32).to_le_bytes());
    out.extend(b);
    Ok(File {
        ext: "bmp",
        bytes: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::res;

    /// System files with icon groups, cursors and bitmaps: the first that
    /// has `kind`.
    fn with(kind: &str) -> Option<(PeDoc, usize)> {
        for f in [
            r"C:\Windows\explorer.exe",
            r"C:\Windows\System32\comctl32.dll",
            r"C:\Windows\System32\mmc.exe",
            r"C:\Windows\System32\user32.dll",
            r"C:\Windows\System32\regedit.exe",
        ] {
            let Ok(doc) = crate::pe::parse::load(std::path::Path::new(f)) else {
                continue;
            };
            if let Some(i) = doc.resources.iter().position(|r| r.kind == kind) {
                return Some((doc, i));
            }
        }
        None
    }

    /// Reads an .ico/.cur back: each image where the directory says, and
    /// readable as one.
    fn read_back(f: &File, cursor: bool) -> usize {
        let b = &f.bytes;
        assert_eq!(u16_at(b, 2), Some(if cursor { 2 } else { 1 }));
        let n = u16_at(b, 4).unwrap() as usize;
        for i in 0..n {
            let e = 6 + i * 16;
            let len = u32_at(b, e + 8).unwrap() as usize;
            let at = u32_at(b, e + 12).unwrap() as usize;
            let img = &b[at..at + len];
            assert!(res::icon(img).is_ok(), "image {i} doesn't read back");
        }
        assert_eq!(
            b.len(),
            6 + 16 * n
                + (0..n)
                    .map(|i| u32_at(b, 6 + i * 16 + 8).unwrap() as usize)
                    .sum::<usize>()
        );
        n
    }

    #[test]
    fn an_icon_group_becomes_an_ico() {
        let (doc, i) = with("GROUP_ICON").expect("a system file with icons");
        let f = file(&doc, i).unwrap();
        assert_eq!(f.ext, "ico");
        let r = &doc.resources[i];
        let group = res::group(data(&doc, r).unwrap()).unwrap();
        assert_eq!(read_back(&f, false), group.len());
    }

    #[test]
    fn a_cursor_group_becomes_a_cur() {
        let Some((doc, i)) = with("GROUP_CURSOR") else {
            eprintln!("no system file with cursors here: skipped");
            return;
        };
        let f = file(&doc, i).unwrap();
        assert_eq!(f.ext, "cur");
        assert!(read_back(&f, true) > 0);
    }

    #[test]
    fn a_bitmap_gets_its_file_header() {
        let (doc, i) = with("BITMAP").expect("a system file with bitmaps");
        let f = file(&doc, i).unwrap();
        assert_eq!(f.ext, "bmp");
        let b = &f.bytes;
        assert_eq!(&b[..2], b"BM");
        assert_eq!(u32_at(b, 2).unwrap() as usize, b.len());
        // The pixels are where the header says: the DIB header, its
        // palette, then them.
        let start = u32_at(b, 10).unwrap() as usize;
        assert!(start > 14 && start < b.len());
        assert_eq!(
            res::bitmap(&b[14..]),
            res::bitmap(data(&doc, &doc.resources[i]).unwrap())
        );
    }

    #[test]
    fn handmade_bitmap_offsets() {
        // 2×1, 8-bit, two palette colours used: the pixels start after
        // the 40-byte header and 2 × 4 bytes of palette.
        let mut dib = vec![0u8; 40];
        dib[0] = 40;
        dib[4] = 2;
        dib[8] = 1;
        dib[12] = 1;
        dib[14] = 8;
        dib[32] = 2;
        dib.extend([0; 8]);
        dib.extend([0, 1, 0, 0]);
        let f = bitmap(&dib).unwrap();
        assert_eq!(u32_at(&f.bytes, 10), Some(14 + 40 + 8));
    }
}
