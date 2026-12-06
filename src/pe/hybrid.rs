//! ARM64 and its hybrids. An ARM64X file holds ARM64 code and ARM64EC code
//! (with x64 thunks) and says ARM64 in its header; an ARM64EC file says x64.
//! What tells them apart is the CHPE metadata the load config points at,
//! which also maps the code by kind and holds the exception table in the
//! other architecture's format. An x86 CHPE file (Windows 10 on ARM's
//! SyChpe32) says x86 and holds ARM64 code; its metadata is smaller.

use super::model::{Hybrid, HybridKind, PeDoc};

/// Where the load config keeps the CHPE metadata's address (a VA): a u64 in
/// a PE32+ file, a u32 in a PE32 one.
const CHPE_POINTER_64: usize = 200;
const CHPE_POINTER_32: usize = 124;
/// `CodeMapCount` and the like are read no further than this.
const MAX_ENTRIES: u32 = 1 << 20;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        b.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

/// Bytes in one exception table entry for `machine`'s format: x64 keeps a
/// start, an end and the unwind data; ARM keeps a start and packed data.
pub fn unwind_entry_size(machine: u16) -> Option<usize> {
    match machine {
        0x8664 | 0x0200 => Some(12),
        0xaa64 | 0x01c4 | 0x01c0 => Some(8),
        _ => None,
    }
}

/// The machine whose format the exception directory is in: the header's,
/// but ARM64 in an x86 CHPE file, where it covers the ARM64 code. Needs
/// `doc.hybrid` read first.
pub fn unwind_machine(doc: &PeDoc) -> u16 {
    match &doc.hybrid {
        Some(h) if h.kind == HybridKind::ChpeX86 => 0xaa64,
        _ => doc.machine,
    }
}

/// Entries in the exception directory; None when there's none, or it's
/// in a format we don't know (plain x86 has none).
pub fn unwind_count(doc: &PeDoc) -> Option<usize> {
    let d = doc.data_dirs.iter().find(|d| d.index == 3 && d.size != 0)?;
    Some(d.size as usize / unwind_entry_size(unwind_machine(doc))?)
}

/// The CHPE metadata of a hybrid file, or why it couldn't be read. Ok(None)
/// when the file isn't one.
pub fn hybrid(doc: &PeDoc) -> Result<Option<Hybrid>, String> {
    let kind = match (doc.is64, doc.machine) {
        (true, 0xaa64) => HybridKind::Arm64X,
        (true, 0x8664) => HybridKind::Arm64EC,
        (false, 0x014c) => HybridKind::ChpeX86,
        _ => return Ok(None),
    };
    let b = &doc.bytes[..];
    let Some(lc) = doc.data_dirs.iter().find(|d| d.index == 10 && d.size != 0) else {
        return Ok(None);
    };
    let Some(at) = doc.rva_to_offset(lc.rva) else {
        return Ok(None);
    };
    // The load config says how much of itself there is.
    let size = u32_at(b, at).unwrap_or(0) as usize;
    let (pointer, width) = if doc.is64 {
        (CHPE_POINTER_64, 8)
    } else {
        (CHPE_POINTER_32, 4)
    };
    if size < pointer + width {
        return Ok(None);
    }
    let va = if doc.is64 {
        u64_at(b, at + pointer)
    } else {
        u32_at(b, at + pointer).map(u64::from)
    };
    let va = match va {
        None | Some(0) => return Ok(None),
        Some(va) => va,
    };
    let bad = || format!("the CHPE metadata at VA {va:X} is outside the file");
    let rva = u32::try_from(va.wrapping_sub(doc.image_base)).map_err(|_| bad())?;
    let m = doc.rva_to_offset(rva).ok_or_else(bad)?;
    let field = |i: usize| u32_at(b, m + 4 * i).ok_or_else(bad);

    // IMAGE_ARM64EC_METADATA or IMAGE_CHPE_METADATA_X86, as far as they're
    // needed. Both start with the version and the code map.
    let version = field(0)?;
    let (map, map_count) = (field(1)?, field(2)?.min(MAX_ENTRIES));
    let (entry_points, extra, extra_size) = match kind {
        HybridKind::ChpeX86 => (None, 0, 0),
        _ => (Some(field(12)?), field(16)?, field(17)?),
    };

    // The code map: ranges of code, the kind in the low bits of the start.
    // ARM64EC's are ARM64 (0), ARM64EC (1) and x64 (2); x86 CHPE's are x86
    // (0) and ARM64 (1).
    let kind_mask = match kind {
        HybridKind::ChpeX86 => 1,
        _ => 3,
    };
    let mut code = [0u64; 3];
    if map_count > 0 {
        let at = doc
            .rva_to_offset(map)
            .ok_or_else(|| format!("its code map at RVA {map:08X} is outside the file"))?;
        for i in 0..map_count as usize {
            let (Some(start), Some(len)) = (u32_at(b, at + 8 * i), u32_at(b, at + 8 * i + 4))
            else {
                return Err("its code map runs past the end of the file".into());
            };
            if let Some(c) = code.get_mut((start & kind_mask) as usize) {
                *c += u64::from(len);
            }
        }
    }
    // The other exception table is in the other architecture's format.
    let extra_unwind = match kind.other_unwind() {
        Some((other, _)) if extra != 0 => {
            extra_size as usize / unwind_entry_size(other).unwrap_or(1)
        }
        _ => 0,
    };
    Ok(Some(Hybrid {
        kind,
        version,
        code,
        entry_points,
        extra_unwind,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(p: &str) -> Option<PeDoc> {
        let p = std::path::Path::new(p);
        p.is_file().then(|| crate::pe::parse::load(p).unwrap())
    }

    const KITS: &str = r"C:\Program Files (x86)\Windows Kits\10\Redist";

    /// The SDK's ARM64 ucrtbase is ARM64X: ARM64 and ARM64EC code with x64
    /// thunks, and x64 unwind data besides its own.
    #[test]
    fn an_arm64x_file() {
        let Some(doc) = load(&format!(
            r"{KITS}\10.0.26100.0\ucrt\DLLs\arm64\ucrtbase.dll"
        )) else {
            return;
        };
        let h = doc.hybrid.as_ref().expect("ARM64X");
        assert_eq!(h.kind, HybridKind::Arm64X);
        assert_eq!(doc.machine_name(), "ARM64X");
        assert_eq!(h.version, 2);
        assert!(h.code.iter().all(|&c| c > 0), "{:?}", h.code);
        assert!(h.extra_unwind > 0);
        assert_eq!(doc.unwind, unwind_count(&doc));
        // ARM64's entries are 8 bytes.
        let d = doc.data_dirs.iter().find(|d| d.index == 3).unwrap();
        assert_eq!(doc.unwind, Some(d.size as usize / 8));
    }

    /// NVIDIA's driver brings an ARM64EC DLL: x64 in its header, ARM64 unwind
    /// data in the CHPE metadata.
    #[test]
    fn an_arm64ec_file() {
        let Some(path) = std::fs::read_dir(r"C:\Windows\System32\DriverStore\FileRepository")
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("NvMemMapStorageaxec.dll"))
            .find(|p| p.is_file())
        else {
            return;
        };
        let doc = crate::pe::parse::load(&path).unwrap();
        let h = doc.hybrid.as_ref().expect("ARM64EC");
        assert_eq!(h.kind, HybridKind::Arm64EC);
        assert_eq!(doc.machine_name(), "ARM64EC");
        assert!(h.code[1] > 0 && h.extra_unwind > 0);
    }

    /// A plain ARM64 file has no CHPE metadata.
    #[test]
    fn a_plain_arm64_file() {
        let Some(doc) = load(&format!(r"{KITS}\D3D\arm64\d3dcsx_47.dll")) else {
            return;
        };
        assert_eq!(doc.machine_name(), "ARM64");
        assert!(doc.hybrid.is_none());
        assert!(doc.unwind.is_some_and(|n| n > 0));
    }

    /// A real x86 CHPE file: ARM64 Windows' SyChpe32, or one named by
    /// `DLLI_CHPE_X86` (Winbindex's ARM64 data lists them, and the symbol
    /// server serves them).
    #[test]
    fn an_x86_chpe_file() {
        let Some(path) = std::env::var_os("DLLI_CHPE_X86")
            .map(std::path::PathBuf::from)
            .into_iter()
            .chain([r"C:\Windows\SyChpe32\kernel32.dll".into()])
            .find(|p| p.is_file())
        else {
            return;
        };
        let doc = crate::pe::parse::load(&path).unwrap();
        let h = doc.hybrid.as_ref().expect("x86 CHPE");
        assert_eq!(h.kind, HybridKind::ChpeX86);
        assert_eq!(doc.machine_name(), "x86 CHPE");
        assert!(h.version >= 1 && h.entry_points.is_none());
        // x86 thunks and ARM64 code.
        assert!(h.code[0] > 0 && h.code[1] > h.code[0], "{:?}", h.code);
        // The exception directory covers the ARM64 code, in its format.
        let d = doc.data_dirs.iter().find(|d| d.index == 3).unwrap();
        assert_eq!(doc.unwind, Some(d.size as usize / 8));
    }

    /// An x86 file made into an x86 CHPE one: metadata written into zeros
    /// in a section, and the load config pointed at it.
    #[cfg(windows)]
    #[test]
    fn a_patched_x86_chpe_file() {
        let path = crate::pe::deps::windows_dir().join(r"SysWOW64\kernel32.dll");
        let Some(doc) = load(path.to_str().unwrap()) else {
            return;
        };
        let lc = doc.data_dirs.iter().find(|d| d.index == 10).unwrap();
        let lc = doc.rva_to_offset(lc.rva).unwrap();
        assert!(u32_at(&doc.bytes, lc).unwrap() >= 128);
        // 64 zero bytes whose address maps back to them.
        let at = (0..doc.bytes.len() - 64)
            .step_by(4)
            .find(|&o| {
                doc.bytes[o..o + 64].iter().all(|&x| x == 0)
                    && doc
                        .offset_to_rva(o)
                        .is_some_and(|r| doc.rva_to_offset(r) == Some(o))
            })
            .unwrap();
        let rva = doc.offset_to_rva(at).unwrap();
        let mut b = doc.bytes.to_vec();
        let mut put = |o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        // Version 3, the code map 48 bytes on with two ranges: x86, then
        // ARM64 (bit 0 of the start).
        put(at, 3);
        put(at + 4, rva + 48);
        put(at + 8, 2);
        put(at + 48, 0x1000);
        put(at + 52, 0x300);
        put(at + 56, 0x2001);
        put(at + 60, 0x100);
        put(lc + CHPE_POINTER_32, doc.image_base as u32 + rva);
        let doc2 = crate::pe::parse::parse(&path, b.clone().into()).unwrap();
        let h = doc2.hybrid.as_ref().expect("x86 CHPE");
        assert_eq!(h.kind, HybridKind::ChpeX86);
        assert_eq!(doc2.machine_name(), "x86 CHPE");
        assert_eq!((h.version, h.entry_points), (3, None));
        assert_eq!(h.code, [0x300, 0x100, 0]);
        assert_eq!(h.extra_unwind, 0);

        // Pointing past the file is a warning, not a hybrid.
        b[lc + CHPE_POINTER_32..lc + CHPE_POINTER_32 + 4]
            .copy_from_slice(&(doc.image_base as u32 + 0x7fff_0000).to_le_bytes());
        let doc3 = crate::pe::parse::parse(&path, b.into()).unwrap();
        assert!(doc3.hybrid.is_none());
        assert!(doc3.warnings.iter().any(|w| w.contains("CHPE metadata")));
    }

    #[test]
    fn x64_and_x86_files() {
        let doc = load(r"C:\Windows\System32\kernel32.dll").unwrap();
        assert!(doc.hybrid.is_none());
        let d = doc.data_dirs.iter().find(|d| d.index == 3).unwrap();
        assert_eq!(doc.unwind, Some(d.size as usize / 12));
        let doc = load(r"C:\Windows\SysWOW64\kernel32.dll").unwrap();
        assert_eq!(doc.unwind, None);
    }
}
