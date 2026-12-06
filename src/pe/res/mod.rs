//! Resource formats dlli can preview: bitmaps and icons (DIB or PNG), icon
//! groups, dialog templates, menus and string tables. Pure parsing, no
//! Windows calls.

mod dialog;
mod file;
mod menu;
mod strings;

pub use dialog::*;
pub use file::file;
pub use menu::*;
pub use strings::*;

/// Decoded pixels, straight (not premultiplied) RGBA, top row first.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    /// What it was: `8-bit, 256 colours`, `PNG`.
    pub about: String,
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn i32_at(b: &[u8], o: usize) -> Option<i32> {
    u32_at(b, o).map(|v| v as i32)
}

const BI_RGB: u32 = 0;
const BI_RLE8: u32 = 1;
const BI_RLE4: u32 = 2;
const BI_BITFIELDS: u32 = 3;
const BI_ALPHABITFIELDS: u32 = 6;

/// A `BITMAP` resource: a BITMAPINFO and its pixels, no file header.
pub fn bitmap(b: &[u8]) -> Result<Image, String> {
    dib(b, false)
}

/// An `ICON` (or the image part of a `CURSOR`): PNG, or a DIB whose height
/// covers the colour rows plus a 1-bit AND mask.
pub fn icon(b: &[u8]) -> Result<Image, String> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return png_image(b);
    }
    dib(b, true)
}

/// A `CURSOR` resource: a hotspot, then an icon image.
pub fn cursor(b: &[u8]) -> Result<Image, String> {
    let (x, y) = (
        u16_at(b, 0).ok_or("too short")?,
        u16_at(b, 2).ok_or("too short")?,
    );
    let mut img = icon(&b[4..])?;
    img.about = format!("{}, hotspot {x},{y}", img.about);
    Ok(img)
}

fn png_image(b: &[u8]) -> Result<Image, String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(b));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| format!("bad PNG: {e}"))?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("PNG too large")?];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("bad PNG: {e}"))?;
    let (w, h) = (info.width as usize, info.height as usize);
    let px = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => px
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("PNG palette was not expanded".into()),
    };
    Ok(Image {
        width: w,
        height: h,
        rgba,
        about: "PNG".into(),
    })
}

fn dib(b: &[u8], is_icon: bool) -> Result<Image, String> {
    let hsize = u32_at(b, 0).ok_or("too short for a bitmap header")? as usize;
    let (w, h_raw, bpp, comp, clr_used, mut masks_at, pal_entry) = if hsize == 12 {
        // BITMAPCOREHEADER (OS/2): 16-bit sizes, 3-byte palette entries.
        let w = u16_at(b, 4).ok_or("short")? as i32;
        let h = u16_at(b, 6).ok_or("short")? as i32;
        (w, h, u16_at(b, 10).ok_or("short")?, BI_RGB, 0, 0, 3)
    } else if hsize >= 40 {
        (
            i32_at(b, 4).ok_or("short")?,
            i32_at(b, 8).ok_or("short")?,
            u16_at(b, 14).ok_or("short")?,
            u32_at(b, 16).ok_or("short")?,
            u32_at(b, 32).ok_or("short")? as usize,
            if hsize >= 52 { 40 } else { 0 },
            4,
        )
    } else {
        return Err(format!("unknown bitmap header ({hsize} bytes)"));
    };
    let top_down = h_raw < 0;
    let h_total = h_raw.unsigned_abs() as usize;
    let h = if is_icon { h_total / 2 } else { h_total };
    let w = usize::try_from(w).map_err(|_| "negative width")?;
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return Err(format!("unlikely size {w}×{h}"));
    }
    match comp {
        BI_RGB | BI_BITFIELDS | BI_ALPHABITFIELDS => {}
        BI_RLE8 | BI_RLE4 => return Err("RLE-compressed bitmaps aren't previewed".into()),
        4 => return Err("contains a JPEG (BI_JPEG), not previewed".into()),
        5 => return Err("contains a PNG (BI_PNG), not previewed".into()),
        c => return Err(format!("unknown compression {c}")),
    }

    let mut at = hsize;
    // Masks come after a 40-byte header, or inside a V4/V5 one.
    if matches!(comp, BI_BITFIELDS | BI_ALPHABITFIELDS) && masks_at == 0 {
        masks_at = at;
        at += if comp == BI_ALPHABITFIELDS { 16 } else { 12 };
    }
    let masks = if matches!(comp, BI_BITFIELDS | BI_ALPHABITFIELDS) {
        let a = if comp == BI_ALPHABITFIELDS || hsize >= 56 {
            u32_at(b, masks_at + 12).unwrap_or(0)
        } else {
            0
        };
        Some([
            u32_at(b, masks_at).ok_or("short")?,
            u32_at(b, masks_at + 4).ok_or("short")?,
            u32_at(b, masks_at + 8).ok_or("short")?,
            a,
        ])
    } else {
        None
    };

    let pal_len = if bpp <= 8 {
        if clr_used > 0 {
            clr_used.min(256)
        } else {
            1 << bpp
        }
    } else {
        0
    };
    let palette: Vec<[u8; 3]> = (0..pal_len)
        .map(|i| {
            let o = at + i * pal_entry;
            b.get(o..o + 3)
                .map(|c| [c[2], c[1], c[0]])
                .unwrap_or([0, 0, 0])
        })
        .collect();
    at += pal_len * pal_entry;

    let stride = (w * bpp as usize).div_ceil(32) * 4;
    let pixels = b.get(at..).unwrap_or(&[]);
    if pixels.len() < stride * h {
        return Err(format!(
            "pixel data is cut short ({} of {} bytes)",
            pixels.len(),
            stride * h
        ));
    }
    let row_of = |y: usize| if top_down { y } else { h - 1 - y };

    let mut rgba = vec![0u8; w * h * 4];
    let mut any_alpha = false;
    for y in 0..h {
        let row = &pixels[row_of(y) * stride..][..stride];
        for x in 0..w {
            let px = match bpp {
                1 | 2 | 4 | 8 => {
                    let bit = x * bpp as usize;
                    let v =
                        (row[bit / 8] >> (8 - bpp as usize - bit % 8)) & ((1u16 << bpp) - 1) as u8;
                    let c = palette.get(v as usize).copied().unwrap_or([0, 0, 0]);
                    [c[0], c[1], c[2], 255]
                }
                16 => {
                    let v = u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) as u32;
                    match masks {
                        Some(m) => [
                            chan(v, m[0]),
                            chan(v, m[1]),
                            chan(v, m[2]),
                            if m[3] != 0 { chan(v, m[3]) } else { 255 },
                        ],
                        None => [chan(v, 0x7C00), chan(v, 0x03E0), chan(v, 0x001F), 255],
                    }
                }
                24 => [row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255],
                32 => {
                    let v = u32::from_le_bytes(row[x * 4..x * 4 + 4].try_into().unwrap());
                    match masks {
                        Some(m) => [
                            chan(v, m[0]),
                            chan(v, m[1]),
                            chan(v, m[2]),
                            if m[3] != 0 { chan(v, m[3]) } else { 255 },
                        ],
                        None => {
                            let a = (v >> 24) as u8;
                            any_alpha |= a != 0;
                            [(v >> 16) as u8, (v >> 8) as u8, v as u8, a]
                        }
                    }
                }
                _ => return Err(format!("{bpp}-bit pixels aren't supported")),
            };
            rgba[(y * w + x) * 4..][..4].copy_from_slice(&px);
        }
    }
    // A 32-bit BI_RGB image with no alpha at all is opaque (alpha just unused).
    if bpp == 32 && masks.is_none() && !any_alpha {
        rgba.as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p[3] = 255);
    }

    // Icons: the AND mask marks transparent pixels (unless real alpha says more).
    if is_icon && !(bpp == 32 && any_alpha) {
        let mstride = w.div_ceil(32) * 4;
        if let Some(mask) = pixels.get(stride * h..stride * h + mstride * h) {
            for y in 0..h {
                let row = &mask[row_of(y) * mstride..][..mstride];
                for x in 0..w {
                    if row[x / 8] & (0x80 >> (x % 8)) != 0 {
                        rgba[(y * w + x) * 4 + 3] = 0;
                    }
                }
            }
        }
    }

    let about = match bpp {
        1..=8 => format!("{bpp}-bit, {} colours", palette.len()),
        32 if is_icon && any_alpha => "32-bit with alpha".into(),
        _ => format!("{bpp}-bit"),
    };
    Ok(Image {
        width: w,
        height: h,
        rgba,
        about,
    })
}

/// One channel from a bit mask, scaled to 0..=255.
fn chan(v: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max = mask >> shift;
    ((((v & mask) >> shift) as u64 * 255) / max as u64) as u8
}

/// One entry of a `GROUP_ICON` / `GROUP_CURSOR` directory.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupEntry {
    pub width: u32,
    pub height: u32,
    pub bits: u16,
    pub bytes: u32,
    /// The `ICON` / `CURSOR` resource holding the image.
    pub id: u16,
}

pub fn group(b: &[u8]) -> Result<Vec<GroupEntry>, String> {
    let count = u16_at(b, 4).ok_or("too short for an icon group")? as usize;
    (0..count)
        .map(|i| {
            let o = 6 + i * 14;
            let e = b.get(o..o + 14).ok_or("icon group is cut short")?;
            // 0 in the byte-sized fields means 256.
            let dim = |v: u8| if v == 0 { 256 } else { v as u32 };
            Ok(GroupEntry {
                width: dim(e[0]),
                height: dim(e[1]),
                bits: u16::from_le_bytes([e[6], e[7]]),
                bytes: u32::from_le_bytes(e[8..12].try_into().unwrap()),
                id: u16::from_le_bytes([e[12], e[13]]),
            })
        })
        .collect()
}

/// Reads a resource template; `what` names it in errors ("menu template").
struct Rd<'a> {
    what: &'static str,
    b: &'a [u8],
    at: usize,
}

impl Rd<'_> {
    fn short(&self) -> String {
        format!("{} is cut short", self.what)
    }
    fn u16(&mut self) -> Result<u16, String> {
        let v = u16_at(self.b, self.at).ok_or_else(|| self.short())?;
        self.at += 2;
        Ok(v)
    }
    fn u32(&mut self) -> Result<u32, String> {
        let v = u32_at(self.b, self.at).ok_or_else(|| self.short())?;
        self.at += 4;
        Ok(v)
    }
    fn i16(&mut self) -> Result<i16, String> {
        self.u16().map(|v| v as i16)
    }
    fn u8(&mut self) -> Result<u8, String> {
        let v = *self.b.get(self.at).ok_or_else(|| self.short())?;
        self.at += 1;
        Ok(v)
    }
    fn sz(&mut self) -> Result<String, String> {
        let mut units = Vec::new();
        loop {
            match self.u16()? {
                0 => break,
                c => units.push(c),
            }
        }
        Ok(String::from_utf16_lossy(&units))
    }
    fn name_or_id(&mut self) -> Result<NameOrId, String> {
        match u16_at(self.b, self.at).ok_or_else(|| self.short())? {
            0 => {
                self.at += 2;
                Ok(NameOrId::None)
            }
            0xFFFF => {
                self.at += 2;
                Ok(NameOrId::Id(self.u16()?))
            }
            _ => Ok(NameOrId::Name(self.sz()?)),
        }
    }
    fn align4(&mut self) {
        self.at = self.at.next_multiple_of(4);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn utf16(s: &str) -> Vec<u8> {
        let mut v: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        v.extend([0, 0]);
        v
    }

    fn header(w: i32, h: i32, bpp: u16, clr_used: u32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(40u32.to_le_bytes());
        b.extend(w.to_le_bytes());
        b.extend(h.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(bpp.to_le_bytes());
        b.extend([0u8; 16]); // compression, size, ppm x2
        b.extend(clr_used.to_le_bytes());
        b.extend(0u32.to_le_bytes());
        b
    }

    #[test]
    fn decodes_bottom_up_24_bit() {
        let mut b = header(2, 2, 24, 0);
        // bottom row: blue, green (+2 padding); top row: red, white
        b.extend([255, 0, 0, 0, 255, 0, 0, 0]);
        b.extend([0, 0, 255, 255, 255, 255, 0, 0]);
        let img = bitmap(&b).unwrap();
        assert_eq!((img.width, img.height), (2, 2));
        assert_eq!(&img.rgba[0..8], &[255, 0, 0, 255, 255, 255, 255, 255]);
        assert_eq!(&img.rgba[8..16], &[0, 0, 255, 255, 0, 255, 0, 255]);
    }

    #[test]
    fn icon_mask_makes_pixels_transparent() {
        // 1-bit 2×1 icon (height 2 = colour + mask), palette black/white.
        let mut b = header(2, 2, 1, 2);
        b.extend([0, 0, 0, 0, 255, 255, 255, 0]);
        b.extend([0b0100_0000, 0, 0, 0]); // colour: pixel 1 white
        b.extend([0b1000_0000, 0, 0, 0]); // mask: pixel 0 transparent
        let img = icon(&b).unwrap();
        assert_eq!((img.width, img.height), (2, 1));
        assert_eq!(img.rgba[3], 0);
        assert_eq!(&img.rgba[4..8], &[255, 255, 255, 255]);
    }

    #[test]
    fn group_directory() {
        let mut b = vec![0, 0, 1, 0, 1, 0];
        b.extend([0, 0, 0, 0, 1, 0, 32, 0]);
        b.extend(1234u32.to_le_bytes());
        b.extend(7u16.to_le_bytes());
        let g = group(&b).unwrap();
        assert_eq!(
            g,
            vec![GroupEntry {
                width: 256,
                height: 256,
                bits: 32,
                bytes: 1234,
                id: 7
            }]
        );
    }

    /// Windows keeps UI resources in the language's .mui file beside the DLL.
    pub fn system_mui(name: &str) -> std::path::PathBuf {
        // System32 for DLLs, the Windows folder for a few programs (regedit).
        // The real System32, also from a 32-bit build.
        let dirs = [
            crate::pe::deps::system_dir(true),
            crate::pe::deps::windows_dir(),
        ];
        let file = format!("{name}.mui");
        if let Some(en) = dirs
            .iter()
            .map(|d| d.join("en-US").join(&file))
            .find(|p| p.exists())
        {
            return en;
        }
        dirs.iter()
            .flat_map(|d| std::fs::read_dir(d).into_iter().flatten())
            .filter_map(|e| e.ok())
            .map(|e| e.path().join(&file))
            .find(|p| p.exists())
            .expect("no .mui for this file")
    }

    #[test]
    fn real_icons_and_bitmaps_decode() {
        // Windows 11 keeps shell icons in SystemResources\*.mun; older ones in shell32.dll.
        let mun = std::path::Path::new(r"C:\Windows\SystemResources\shell32.dll.mun");
        let path = if mun.exists() {
            mun
        } else {
            std::path::Path::new(r"C:\Windows\System32\shell32.dll")
        };
        let doc = crate::pe::parse::load(path).unwrap();
        let data = |r: &crate::pe::Resource| &doc.bytes[r.offset.unwrap()..][..r.size as usize];
        let mut icons = 0;
        for r in doc.resources.iter().filter(|r| r.kind == "ICON").take(200) {
            let img = icon(data(r)).unwrap_or_else(|e| panic!("icon {}: {e}", r.name));
            assert_eq!(img.rgba.len(), img.width * img.height * 4);
            icons += 1;
        }
        assert!(icons > 50, "{icons} icons");
        for r in doc
            .resources
            .iter()
            .filter(|r| r.kind == "GROUP_ICON")
            .take(20)
        {
            assert!(!group(data(r)).unwrap().is_empty());
        }
        let bitmaps = doc
            .resources
            .iter()
            .filter(|r| r.kind == "BITMAP")
            .map(|r| bitmap(data(r)))
            .filter(|r| r.is_ok())
            .count();
        assert!(bitmaps > 0, "no bitmap decoded");
    }
}
