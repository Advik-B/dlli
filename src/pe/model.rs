//! Everything the UI shows about one PE file, owned so it can cross threads.

use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Debug, Default)]
pub struct Field {
    pub name: &'static str,
    /// The raw number, for alignment and copying.
    pub raw: u64,
    /// Width in bytes, so hex prints with the right number of digits.
    pub size: u8,
    /// A human reading of it, e.g. `x64` or `2024-03-01 10:12:00 UTC`.
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub struct FieldGroup {
    pub title: &'static str,
    /// File offset of the structure.
    pub offset: usize,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug)]
pub struct DataDir {
    pub index: usize,
    pub name: &'static str,
    pub rva: u32,
    pub size: u32,
    /// Section the directory lives in, if any.
    pub section: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub name: String,
    pub va: u32,
    pub vsize: u32,
    pub raw_offset: u32,
    pub raw_size: u32,
    pub characteristics: u32,
    pub entropy: f32,
}

impl Section {
    pub fn readable(&self) -> bool {
        self.characteristics & 0x4000_0000 != 0
    }
    pub fn writable(&self) -> bool {
        self.characteristics & 0x8000_0000 != 0
    }
    pub fn executable(&self) -> bool {
        self.characteristics & 0x2000_0000 != 0
    }
    /// `r-x`, `rw-` and so on.
    pub fn rwx(&self) -> String {
        format!(
            "{}{}{}",
            if self.readable() { 'r' } else { '-' },
            if self.writable() { 'w' } else { '-' },
            if self.executable() { 'x' } else { '-' }
        )
    }
    pub fn contains_rva(&self, rva: u32) -> bool {
        let size = self.vsize.max(self.raw_size);
        rva >= self.va && rva < self.va.saturating_add(size)
    }
}

#[derive(Clone, Debug)]
pub struct Export {
    pub ordinal: u32,
    /// None for forwarders and empty slots.
    pub rva: Option<u32>,
    pub name: Option<String>,
    /// `NTDLL.RtlAllocateHeap` style target.
    pub forward: Option<String>,
    pub demangled: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ImportFn {
    pub name: Option<String>,
    pub ordinal: Option<u16>,
    pub hint: Option<u16>,
    pub demangled: Option<String>,
    /// RVA of the IAT slot the loader fills in.
    pub iat_rva: u32,
}

#[derive(Clone, Debug)]
pub struct ImportModule {
    pub name: String,
    pub delay: bool,
    pub functions: Vec<ImportFn>,
}

#[derive(Clone, Debug)]
pub struct Resource {
    pub kind: String,
    pub name: String,
    pub lang: String,
    pub rva: u32,
    pub size: u32,
    pub code_page: u32,
    pub offset: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Version {
    pub file_version: Option<String>,
    pub product_version: Option<String>,
    /// CompanyName, FileDescription, ... in file order.
    pub strings: Vec<(String, String)>,
    pub language: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Flag {
    pub name: &'static str,
    pub on: bool,
    pub about: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Ascii,
    Utf16,
}

#[derive(Clone, Debug)]
pub struct FoundString {
    pub offset: usize,
    pub encoding: Encoding,
    pub text: String,
    pub section: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dll,
    Exe,
    Driver,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Dll => "DLL",
            Kind::Exe => "EXE",
            Kind::Driver => "driver",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PeDoc {
    pub path: PathBuf,
    pub file_name: String,
    pub bytes: Arc<[u8]>,
    pub is64: bool,
    pub kind: Kind,
    pub machine: u16,
    pub image_base: u64,
    pub entry_rva: u32,
    pub subsystem: u16,
    pub checksum_stored: u32,
    pub checksum_computed: u32,
    pub linker: String,
    pub os_version: String,
    pub size_of_image: u32,
    pub headers: Vec<FieldGroup>,
    pub data_dirs: Vec<DataDir>,
    pub sections: Vec<Section>,
    pub export_name: Option<String>,
    pub exports: Vec<Export>,
    pub imports: Vec<ImportModule>,
    pub resources: Vec<Resource>,
    pub version: Option<Version>,
    pub manifest: Option<String>,
    pub flags: Vec<Flag>,
    pub pdb: Option<String>,
    /// The CodeView (RSDS) record's GUID and age, which the PDB must match.
    pub pdb_id: Option<PdbId>,
    /// Entropy of each 256-byte block, 0..=8.
    pub block_entropy: Vec<f32>,
    pub strings: Vec<FoundString>,
    /// The background scan for strings and block entropy: how far it has
    /// got, 0..=1, or None once it's done.
    pub scanning: Option<f32>,
    /// Things that were off but did not stop parsing.
    pub warnings: Vec<String>,
    /// pefile's import hash; None when nothing is imported.
    pub imphash: Option<String>,
    /// Data past the last section (and the signature).
    pub overlay: Option<Overlay>,
    pub rich: Option<Rich>,
    /// None when there's no TLS directory.
    pub tls: Option<Tls>,
    /// Entries in the exception directory, when its format is known.
    pub unwind: Option<usize>,
    /// ARM64X, ARM64EC and x86 CHPE files' CHPE metadata.
    pub hybrid: Option<Hybrid>,
    /// Checked in the background after loading.
    pub signature: super::sign::Signature,
    /// RVAs of the pointers Control Flow Guard's indirect calls go through
    /// (`__guard_check_icall_fptr`, `__guard_dispatch_icall_fptr`).
    pub cfg_slots: Vec<u32>,
}

/// Bytes appended past the image: an installer's payload, a game's data.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlay {
    pub at: usize,
    pub len: usize,
    /// From the background scan, once it has passed the overlay.
    pub entropy: Option<f32>,
}

/// The Rich header: what the linker was told built the objects it linked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rich {
    pub tools: Vec<RichTool>,
    /// Whether the stored checksum matches the DOS stub and the records:
    /// when it doesn't, the header was edited after linking.
    pub checksum_ok: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RichTool {
    pub product: u16,
    pub build: u16,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HybridKind {
    /// ARM64 in the header, with ARM64EC code for x64 processes as well.
    Arm64X,
    /// x64 in the header, ARM64 code inside.
    Arm64EC,
    /// x86 in the header, ARM64 code inside: Windows 10 on ARM's SyChpe32.
    ChpeX86,
}

impl HybridKind {
    pub fn name(self) -> &'static str {
        match self {
            HybridKind::Arm64X => "ARM64X",
            HybridKind::Arm64EC => "ARM64EC",
            HybridKind::ChpeX86 => "x86 CHPE",
        }
    }

    /// The code map's kinds of code, by the number it gives each.
    pub fn code_kinds(self) -> &'static [&'static str] {
        match self {
            HybridKind::Arm64X | HybridKind::Arm64EC => &["ARM64", "EC", "x64"],
            HybridKind::ChpeX86 => &["x86", "ARM64"],
        }
    }

    /// The machine and name of the second exception table, in the other
    /// architecture's format. x86 CHPE has none.
    pub fn other_unwind(self) -> Option<(u16, &'static str)> {
        match self {
            HybridKind::Arm64X => Some((0x8664, "x64")),
            HybridKind::Arm64EC => Some((0xaa64, "ARM64")),
            HybridKind::ChpeX86 => None,
        }
    }
}

/// What the CHPE metadata of an ARM64X, ARM64EC or x86 CHPE file says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hybrid {
    pub kind: HybridKind,
    pub version: u32,
    /// Bytes of code by the code map, indexed as `kind.code_kinds()`.
    pub code: [u64; 3],
    /// Where x64 callers come into ARM64EC code; x86 CHPE has none.
    pub entry_points: Option<u32>,
    /// Entries in the other exception table: x64's in an ARM64X file,
    /// ARM64's in an ARM64EC one.
    pub extra_unwind: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tls {
    /// Callbacks the loader runs before the entry point.
    pub callbacks: Vec<TlsCallback>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TlsCallback {
    pub rva: u32,
    /// Where its code is in the file, if it is in a section's bytes.
    pub offset: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PdbId {
    pub guid: (u32, u16, u16, [u8; 8]),
    pub age: u32,
}

impl PdbId {
    /// As symbol servers spell it: the GUID's hex, then the age.
    pub fn key(&self) -> String {
        let (a, b, c, d) = self.guid;
        let tail: String = d.iter().map(|x| format!("{x:02X}")).collect();
        format!("{a:08X}{b:04X}{c:04X}{tail}{:X}", self.age)
    }
}

impl PeDoc {
    /// The header's machine, or the hybrid it stands for.
    pub fn machine_name(&self) -> &'static str {
        match &self.hybrid {
            Some(h) => h.kind.name(),
            None => machine_name(self.machine),
        }
    }

    pub fn format_name(&self) -> &'static str {
        if self.is64 { "PE32+" } else { "PE32" }
    }

    pub fn subsystem_name(&self) -> &'static str {
        subsystem_name(self.subsystem)
    }

    /// Where header field `f` of group `g` sits in the file.
    pub fn field_offset(&self, g: usize, f: usize) -> Option<usize> {
        let grp = self.headers.get(g)?;
        let name = grp.fields.get(f)?.name;
        // PE32 has BaseOfData where PE32+ widens ImageBase; past the stack
        // reserve, PE32+ fields are 8 bytes wide.
        let (base, wide) = if self.is64 { (24, 8) } else { (28, 4) };
        let tail = 72 + wide;
        let at = match name {
            "e_magic" | "Machine" | "Magic" => 0,
            "e_cblp" | "NumberOfSections" | "LinkerVersion" => 2,
            "e_cp" | "TimeDateStamp" | "SizeOfCode" => 4,
            "e_cparhdr" | "PointerToSymbolTable" | "SizeOfInitializedData" => 8,
            "NumberOfSymbols" | "SizeOfUninitializedData" => 12,
            "SizeOfOptionalHeader" | "AddressOfEntryPoint" => 16,
            "Characteristics" => 18,
            "BaseOfCode" => 20,
            "BaseOfData" => 24,
            "ImageBase" => base,
            "SectionAlignment" => 32,
            "FileAlignment" => 36,
            "OperatingSystemVersion" => 40,
            "ImageVersion" => 44,
            "SubsystemVersion" => 48,
            "SizeOfImage" => 56,
            "SizeOfHeaders" => 60,
            "CheckSum" => 64,
            "e_lfanew" => 0x3C,
            "Subsystem" => 68,
            "DllCharacteristics" => 70,
            "SizeOfStackReserve" => 72,
            "SizeOfStackCommit" => tail,
            "SizeOfHeapReserve" => tail + wide,
            "SizeOfHeapCommit" => tail + 2 * wide,
            "NumberOfRvaAndSizes" => tail + 3 * wide + 4,
            _ => return None,
        };
        Some(grp.offset + at)
    }

    pub fn section_of_rva(&self, rva: u32) -> Option<usize> {
        self.sections.iter().position(|s| s.contains_rva(rva))
    }

    pub fn section_of_offset(&self, off: usize) -> Option<usize> {
        self.sections.iter().position(|s| {
            let start = s.raw_offset as usize;
            off >= start && off < start.saturating_add(s.raw_size as usize)
        })
    }

    pub fn rva_to_offset(&self, rva: u32) -> Option<usize> {
        let s = &self.sections[self.section_of_rva(rva)?];
        let delta = rva - s.va;
        (delta < s.raw_size).then(|| (s.raw_offset as usize).saturating_add(delta as usize))
    }

    pub fn offset_to_rva(&self, off: usize) -> Option<u32> {
        let s = &self.sections[self.section_of_offset(off)?];
        Some(s.va.wrapping_add((off - s.raw_offset as usize) as u32))
    }

    pub fn import_count(&self) -> usize {
        self.imports.iter().map(|m| m.functions.len()).sum()
    }
}

pub fn machine_name(m: u16) -> &'static str {
    match m {
        0x014c => "x86",
        0x8664 => "x64",
        0xaa64 => "ARM64",
        0xa641 => "ARM64EC",
        0xa64e => "ARM64X",
        0x01c4 => "ARMv7",
        0x01c0 => "ARM",
        0x0200 => "IA-64",
        0 => "any",
        _ => "unknown",
    }
}

pub fn subsystem_name(s: u16) -> &'static str {
    match s {
        1 => "native",
        2 => "Windows GUI",
        3 => "Windows console",
        5 => "OS/2 console",
        7 => "POSIX console",
        9 => "Windows CE GUI",
        10 => "EFI application",
        11 => "EFI boot driver",
        12 => "EFI runtime driver",
        13 => "EFI ROM",
        14 => "Xbox",
        16 => "boot application",
        _ => "unknown",
    }
}

pub const DATA_DIR_NAMES: [&str; 16] = [
    "Export",
    "Import",
    "Resource",
    "Exception",
    "Security",
    "Base relocation",
    "Debug",
    "Architecture",
    "Global pointer",
    "TLS",
    "Load config",
    "Bound import",
    "IAT",
    "Delay import",
    "CLR runtime",
    "Reserved",
];
