//! ARM64 and its hybrids. An ARM64X file holds ARM64 code and ARM64EC code
//! (with x64 thunks) and says ARM64 in its header; an ARM64EC file says x64.
//! What tells them apart is the CHPE metadata the load config points at,
//! which also maps the code by kind and holds the exception table in the
//! other architecture's format.

use super::model::{Hybrid, HybridKind, PeDoc};

/// Where the load config keeps the CHPE metadata's address (a VA), in a
/// PE32+ file. PE32 files can point at x86 CHPE metadata, which isn't read.
const CHPE_POINTER: usize = 200;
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

/// Entries in the exception directory; None when there's none, or it's
/// in a format we don't know (x86 has none).
pub fn unwind_count(doc: &PeDoc) -> Option<usize> {
    let d = doc.data_dirs.iter().find(|d| d.index == 3 && d.size != 0)?;
    Some(d.size as usize / unwind_entry_size(doc.machine)?)
}

/// The CHPE metadata of a hybrid file, or why it couldn't be read. Ok(None)
/// when the file isn't one.
pub fn hybrid(doc: &PeDoc) -> Result<Option<Hybrid>, String> {
    let kind = match (doc.is64, doc.machine) {
        (true, 0xaa64) => HybridKind::Arm64X,
        (true, 0x8664) => HybridKind::Arm64EC,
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
    if size < CHPE_POINTER + 8 {
        return Ok(None);
    }
    let va = match u64_at(b, at + CHPE_POINTER) {
        None | Some(0) => return Ok(None),
        Some(va) => va,
    };
    let bad = || format!("the CHPE metadata at VA {va:X} is outside the file");
    let rva = u32::try_from(va.wrapping_sub(doc.image_base)).map_err(|_| bad())?;
    let m = doc.rva_to_offset(rva).ok_or_else(bad)?;
    let field = |i: usize| u32_at(b, m + 4 * i).ok_or_else(bad);

    // IMAGE_ARM64EC_METADATA, as far as it's needed.
    let version = field(0)?;
    let (map, map_count) = (field(1)?, field(2)?.min(MAX_ENTRIES));
    let entry_points = field(12)?;
    let (extra, extra_size) = (field(16)?, field(17)?);

    // The code map: ranges of ARM64 (0), ARM64EC (1) and x64 (2) code, the
    // kind in the low bits of the start.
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
            if let Some(c) = code.get_mut((start & 3) as usize) {
                *c += u64::from(len);
            }
        }
    }
    // The other exception table is in the other architecture's format.
    let other = match kind {
        HybridKind::Arm64X => 0x8664,
        HybridKind::Arm64EC => 0xaa64,
    };
    let extra_unwind = if extra == 0 {
        0
    } else {
        extra_size as usize / unwind_entry_size(other).unwrap_or(1)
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
