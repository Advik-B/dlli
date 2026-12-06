//! pelite → `PeDoc`. One body, written once as a macro and expanded for PE32 and PE32+.

use std::{path::Path, sync::Arc};

use pelite::resources::Name;

use super::demangle::demangle;
use super::model::*;
use super::scan;

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    NotPe(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "can't read the file: {e}"),
            LoadError::NotPe(why) => write!(f, "not a PE file ({why})"),
        }
    }
}

pub fn load(path: &Path) -> Result<PeDoc, LoadError> {
    let bytes: Arc<[u8]> = std::fs::read(super::deps::native(path))
        .map_err(LoadError::Io)?
        .into();
    parse(path, bytes)
}

pub fn parse(path: &Path, bytes: Arc<[u8]>) -> Result<PeDoc, LoadError> {
    if bytes.len() < 2 || &bytes[..2] != b"MZ" {
        return Err(LoadError::NotPe("no MZ header".into()));
    }
    let file =
        pelite::PeFile::from_bytes(&bytes[..]).map_err(|e| LoadError::NotPe(e.to_string()))?;
    let sections = match &file {
        pelite::Wrap::T32(f) => pelite::pe32::Pe::section_headers(*f).image(),
        pelite::Wrap::T64(f) => pelite::pe64::Pe::section_headers(*f).image(),
    };
    // pelite checks a read's alignment against its address, not where it
    // sits in the file, so a section whose file offset and address disagree
    // mod 8 would be read through misaligned pointers. Windows wouldn't map
    // such a file either.
    if let Some(s) = sections.iter().find(|s| {
        s.SizeOfRawData != 0 && s.PointerToRawData.wrapping_sub(s.VirtualAddress) % 8 != 0
    }) {
        let name = String::from_utf8_lossy(&s.Name);
        return Err(LoadError::NotPe(format!(
            "section {} is at file offset {:X} but address {:X}, which don't line up",
            name.trim_end_matches('\0'),
            s.PointerToRawData,
            s.VirtualAddress
        )));
    }
    let mut doc = match file {
        pelite::Wrap::T32(file) => pe32::build(path, file),
        pelite::Wrap::T64(file) => pe64::build(path, file),
    };
    doc.bytes = bytes;
    finish(&mut doc);
    Ok(doc)
}

/// The parts that don't depend on bitness.
fn finish(doc: &mut PeDoc) {
    let bytes = doc.bytes.clone();
    doc.checksum_computed = checksum(&bytes, doc.headers.get(2).map(|g| g.offset + 64));
    for s in &mut doc.sections {
        let start = (s.raw_offset as usize).min(bytes.len());
        let end = start.saturating_add(s.raw_size as usize).min(bytes.len());
        s.entropy = scan::entropy(&bytes[start..end]);
    }
    // Strings and block entropy come later, from a background scan: see
    // `scan::Scan` and `scan_now`.
    for d in &mut doc.data_dirs {
        d.section = doc.sections.iter().position(|s| s.contains_rva(d.rva));
    }
    doc.imphash = super::insight::imphash(doc);
    doc.hybrid = super::hybrid::hybrid(doc).unwrap_or_else(|e| {
        doc.warnings.push(e);
        None
    });
    // After the hybrid: an x86 CHPE file's table is ARM64's.
    doc.unwind = super::hybrid::unwind_count(doc);
    // Its entropy comes with the background scan.
    doc.overlay = super::insight::overlay(doc).map(|(at, len)| Overlay {
        at,
        len,
        entropy: None,
    });
    if doc.checksum_stored != 0 && doc.checksum_stored != doc.checksum_computed {
        doc.warnings.push(format!(
            "stored checksum {:08X} differs from computed {:08X}",
            doc.checksum_stored, doc.checksum_computed
        ));
    }
}

/// The sections' raw (start, end) offsets, for a scan to say where a string is.
pub fn raw_ranges(doc: &PeDoc) -> Vec<(usize, usize)> {
    doc.sections
        .iter()
        .map(|s| {
            let start = s.raw_offset as usize;
            (start, start.saturating_add(s.raw_size as usize))
        })
        .collect()
}

/// The strings and block entropy, here and now, for tests. The app runs
/// `scan::Scan` instead.
#[cfg(test)]
pub fn scan_now(doc: &mut PeDoc) {
    let ranges = raw_ranges(doc);
    let bytes = doc.bytes.clone();
    doc.strings = scan::strings(&bytes, 5, |off| {
        ranges.iter().position(|&(s, e)| off >= s && off < e)
    });
    doc.block_entropy = scan::block_entropy(&bytes);
    if let Some(o) = &mut doc.overlay {
        o.entropy = Some(scan::entropy(&bytes[o.at..o.at + o.len]));
    }
    doc.scanning = None;
}

/// The PE checksum (as `CheckSumMappedFile` computes it). `skip` is the
/// file offset of the CheckSum field, which counts as zero.
pub fn checksum(bytes: &[u8], skip: Option<usize>) -> u32 {
    let mut sum: u64 = 0;
    let mut i = 0;
    while i < bytes.len() {
        if Some(i) == skip {
            i += 4;
            continue;
        }
        let lo = bytes[i] as u64;
        let hi = bytes.get(i + 1).copied().unwrap_or(0) as u64;
        sum += lo | (hi << 8);
        sum = (sum & 0xffff) + (sum >> 16);
        i += 2;
    }
    sum = (sum & 0xffff) + (sum >> 16);
    (sum as u32 & 0xffff) + bytes.len() as u32
}

fn field(name: &'static str, raw: impl Into<u64>, size: u8, note: impl Into<String>) -> Field {
    Field {
        name,
        raw: raw.into(),
        size,
        note: note.into(),
    }
}

fn timestamp_note(t: u32) -> String {
    // Reproducible builds store a hash here, not a time: anything before
    // PE existed or more than a year from now isn't a date.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(u64::from(u32::MAX), |d| d.as_secs());
    let t64 = u64::from(t);
    if t64 < 631_152_000 || t64 > now + 365 * 86_400 {
        return "not a date (reproducible build hash?)".into();
    }
    let days = t as i64 / 86_400;
    let secs = t as i64 % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

/// Howard Hinnant's days → civil date.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn file_characteristics(c: u16) -> String {
    let names = [
        (0x0001, "relocs stripped"),
        (0x0002, "executable"),
        (0x0020, "large address aware"),
        (0x0100, "32-bit"),
        (0x0200, "debug stripped"),
        (0x1000, "system"),
        (0x2000, "DLL"),
    ];
    names
        .iter()
        .filter(|(b, _)| c & b != 0)
        .map(|(_, n)| *n)
        .collect::<Vec<_>>()
        .join(", ")
}

fn flags(dllc: u16, file_c: u16, has_cfg_table: bool) -> Vec<Flag> {
    let f = |name, bit: u16, about| Flag {
        name,
        on: dllc & bit != 0,
        about,
    };
    vec![
        f("ASLR", 0x0040, "dynamic base: loads at a random address"),
        f(
            "High-entropy VA",
            0x0020,
            "64-bit ASLR with the full address range",
        ),
        f("DEP", 0x0100, "NX compatible: data pages aren't executable"),
        Flag {
            name: "CFG",
            on: dllc & 0x4000 != 0 && has_cfg_table,
            about: "control flow guard checks indirect calls",
        },
        f("Force integrity", 0x0080, "the loader checks the signature"),
        f("No SEH", 0x0400, "no structured exception handlers"),
        f("AppContainer", 0x1000, "must run inside an AppContainer"),
        f("Terminal server aware", 0x8000, ""),
        Flag {
            name: "Large address aware",
            on: file_c & 0x0020 != 0,
            about: "can use more than 2 GB",
        },
    ]
}

fn resource_type_name(id: u32) -> String {
    let name = match id {
        1 => "CURSOR",
        2 => "BITMAP",
        3 => "ICON",
        4 => "MENU",
        5 => "DIALOG",
        6 => "STRING",
        7 => "FONTDIR",
        8 => "FONT",
        9 => "ACCELERATOR",
        10 => "RCDATA",
        11 => "MESSAGETABLE",
        12 => "GROUP_CURSOR",
        14 => "GROUP_ICON",
        16 => "VERSION",
        17 => "DLGINCLUDE",
        19 => "PLUGPLAY",
        20 => "VXD",
        21 => "ANICURSOR",
        22 => "ANIICON",
        23 => "HTML",
        24 => "MANIFEST",
        240 => "DLGINIT",
        241 => "TOOLBAR",
        _ => return format!("#{id}"),
    };
    name.to_owned()
}

fn name_string(n: &Name<'_>) -> String {
    match n {
        Name::Id(id) => format!("#{id}"),
        Name::Wide(w) => String::from_utf16_lossy(w),
        Name::Str(s) => (*s).to_owned(),
    }
}

fn walk_resources(
    res: &pelite::resources::Resources<'_>,
    out: &mut Vec<Resource>,
    warnings: &mut Vec<String>,
) {
    let Ok(root) = res.root() else {
        warnings.push("resource directory is unreadable".into());
        return;
    };
    for ty in root.entries() {
        let kind = match ty.name() {
            Ok(Name::Id(id)) => resource_type_name(id),
            Ok(n) => name_string(&n),
            Err(_) => "<unreadable>".into(),
        };
        let Some(names) = ty.entry().ok().and_then(|e| e.dir()) else {
            continue;
        };
        for nm in names.entries() {
            let name = nm
                .name()
                .map(|n| name_string(&n))
                .unwrap_or_else(|_| "<unreadable>".into());
            let Some(langs) = nm.entry().ok().and_then(|e| e.dir()) else {
                continue;
            };
            for lg in langs.entries() {
                let lang = match lg.name() {
                    Ok(Name::Id(id)) => format!("{id:04X}"),
                    Ok(n) => name_string(&n),
                    Err(_) => "<unreadable>".into(),
                };
                let Some(data) = lg.entry().ok().and_then(|e| e.data()) else {
                    continue;
                };
                out.push(Resource {
                    kind: kind.clone(),
                    name: name.clone(),
                    lang,
                    rva: data.image().OffsetToData,
                    size: data.size() as u32,
                    code_page: data.code_page(),
                    offset: None,
                });
            }
        }
    }
}

macro_rules! bitness {
    ($module:ident, $is64:expr, $thunk:ty) => {
        mod $module {
            use super::*;
            use pelite::$module::{Pe, PeFile};

            pub fn build(path: &Path, file: PeFile<'_>) -> PeDoc {
                let mut warnings = Vec::new();
                let dos = file.dos_header();
                let fh = file.file_header();
                let oh = file.optional_header();
                let nt_offset = dos.e_lfanew as usize;
                let oh_offset = nt_offset + 4 + 20;

                let mut headers = vec![
                    FieldGroup {
                        title: "DOS header",
                        offset: 0,
                        fields: vec![
                            field("e_magic", dos.e_magic, 2, "MZ"),
                            field("e_cblp", dos.e_cblp, 2, ""),
                            field("e_cp", dos.e_cp, 2, ""),
                            field("e_cparhdr", dos.e_cparhdr, 2, ""),
                            field("e_lfanew", dos.e_lfanew, 4, "offset of the PE header"),
                        ],
                    },
                    FieldGroup {
                        title: "File header",
                        offset: nt_offset + 4,
                        fields: vec![
                            field("Machine", fh.Machine, 2, machine_name(fh.Machine)),
                            field("NumberOfSections", fh.NumberOfSections, 2, ""),
                            field(
                                "TimeDateStamp",
                                fh.TimeDateStamp,
                                4,
                                timestamp_note(fh.TimeDateStamp),
                            ),
                            field("PointerToSymbolTable", fh.PointerToSymbolTable, 4, ""),
                            field("NumberOfSymbols", fh.NumberOfSymbols, 4, ""),
                            field("SizeOfOptionalHeader", fh.SizeOfOptionalHeader, 2, ""),
                            field(
                                "Characteristics",
                                fh.Characteristics,
                                2,
                                file_characteristics(fh.Characteristics),
                            ),
                        ],
                    },
                ];

                let ptr = if $is64 { 8 } else { 4 };
                let mut opt = vec![
                    field("Magic", oh.Magic, 2, if $is64 { "PE32+" } else { "PE32" }),
                    field("LinkerVersion", 0u64, 0, oh.LinkerVersion.to_string()),
                    field("SizeOfCode", oh.SizeOfCode, 4, ""),
                    field("SizeOfInitializedData", oh.SizeOfInitializedData, 4, ""),
                    field("SizeOfUninitializedData", oh.SizeOfUninitializedData, 4, ""),
                    field(
                        "AddressOfEntryPoint",
                        oh.AddressOfEntryPoint,
                        4,
                        if oh.AddressOfEntryPoint == 0 {
                            "none"
                        } else {
                            ""
                        },
                    ),
                    field("BaseOfCode", oh.BaseOfCode, 4, ""),
                ];
                oh.push_to(&mut opt);
                opt.extend([
                    field("ImageBase", oh.ImageBase as u64, ptr, ""),
                    field("SectionAlignment", oh.SectionAlignment, 4, ""),
                    field("FileAlignment", oh.FileAlignment, 4, ""),
                    field(
                        "OperatingSystemVersion",
                        0u64,
                        0,
                        oh.OperatingSystemVersion.to_string(),
                    ),
                    field("ImageVersion", 0u64, 0, oh.ImageVersion.to_string()),
                    field("SubsystemVersion", 0u64, 0, oh.SubsystemVersion.to_string()),
                    field("SizeOfImage", oh.SizeOfImage, 4, ""),
                    field("SizeOfHeaders", oh.SizeOfHeaders, 4, ""),
                    field("CheckSum", oh.CheckSum, 4, ""),
                    field("Subsystem", oh.Subsystem, 2, subsystem_name(oh.Subsystem)),
                    field("DllCharacteristics", oh.DllCharacteristics, 2, ""),
                    field("SizeOfStackReserve", oh.SizeOfStackReserve as u64, ptr, ""),
                    field("SizeOfStackCommit", oh.SizeOfStackCommit as u64, ptr, ""),
                    field("SizeOfHeapReserve", oh.SizeOfHeapReserve as u64, ptr, ""),
                    field("SizeOfHeapCommit", oh.SizeOfHeapCommit as u64, ptr, ""),
                    field("NumberOfRvaAndSizes", oh.NumberOfRvaAndSizes, 4, ""),
                ]);
                headers.push(FieldGroup {
                    title: "Optional header",
                    offset: oh_offset,
                    fields: opt,
                });

                let data_dirs = file
                    .data_directory()
                    .iter()
                    .enumerate()
                    .map(|(index, d)| DataDir {
                        index,
                        name: DATA_DIR_NAMES.get(index).copied().unwrap_or("?"),
                        rva: d.VirtualAddress,
                        size: d.Size,
                        section: None,
                    })
                    .collect::<Vec<_>>();

                let sections = file
                    .section_headers()
                    .iter()
                    .map(|s| {
                        let raw = &s.Name;
                        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                        Section {
                            name: String::from_utf8_lossy(&raw[..end]).into_owned(),
                            va: s.VirtualAddress,
                            vsize: s.VirtualSize,
                            raw_offset: s.PointerToRawData,
                            raw_size: s.SizeOfRawData,
                            characteristics: s.Characteristics,
                            entropy: 0.0,
                        }
                    })
                    .collect::<Vec<_>>();

                // Exports
                let mut exports = Vec::new();
                let mut export_name = None;
                match file.exports() {
                    Ok(exp) => {
                        export_name = exp.dll_name().ok().map(|n| n.to_string());
                        match exp.by() {
                            Ok(by) => {
                                let base = exp.ordinal_base() as u32;
                                let mut names: Vec<Option<String>> =
                                    vec![None; by.functions().len()];
                                for (name, idx) in by.iter_name_indices() {
                                    if let (Ok(name), Some(slot)) = (name, names.get_mut(idx)) {
                                        *slot = Some(name.to_string());
                                    }
                                }
                                for (i, res) in by.iter().enumerate() {
                                    let name = names[i].take();
                                    let (rva, forward) = match res {
                                        Ok(pelite::$module::exports::Export::Symbol(&rva)) => {
                                            (Some(rva), None)
                                        }
                                        Ok(pelite::$module::exports::Export::Forward(f)) => {
                                            (None, Some(f.to_string()))
                                        }
                                        Err(_) => (None, None),
                                    };
                                    if rva == Some(0) && name.is_none() {
                                        continue; // unused slot
                                    }
                                    let demangled = name.as_deref().and_then(demangle);
                                    exports.push(Export {
                                        ordinal: base + i as u32,
                                        rva,
                                        name,
                                        forward,
                                        demangled,
                                    });
                                }
                            }
                            Err(e) => warnings.push(format!("export table: {e}")),
                        }
                    }
                    Err(pelite::Error::Null) => {}
                    Err(e) => warnings.push(format!("export directory: {e}")),
                }

                // Imports
                let mut imports = Vec::new();
                match file.imports() {
                    Ok(imp) => {
                        for desc in imp {
                            let name = desc
                                .dll_name()
                                .map(|n| n.to_string())
                                .unwrap_or_else(|_| "<unreadable>".into());
                            let first_thunk = desc.image().FirstThunk;
                            let mut functions = Vec::new();
                            match desc.int() {
                                Ok(int) => {
                                    for (i, imp) in int.enumerate() {
                                        let iat_rva =
                                            first_thunk.wrapping_add((i * ptr as usize) as u32);
                                        functions.push(import_fn(imp.ok(), iat_rva));
                                    }
                                }
                                Err(e) => warnings.push(format!("imports from {name}: {e}")),
                            }
                            imports.push(ImportModule {
                                name,
                                delay: false,
                                functions,
                            });
                        }
                    }
                    Err(pelite::Error::Null) => {}
                    Err(e) => warnings.push(format!("import directory: {e}")),
                }
                delay_imports(&file, &mut imports, &mut warnings);

                // Resources, version, manifest
                let mut resources = Vec::new();
                let mut version = None;
                let mut manifest = None;
                // pelite checks alignment within the slice it reads, not in
                // memory: a directory at an odd file offset would be read
                // through misaligned pointers. Turn those down.
                let misaligned = file
                    .data_directory()
                    .get(2)
                    .filter(|d| d.VirtualAddress != 0)
                    .and_then(|d| file.rva_to_file_offset(d.VirtualAddress).ok())
                    .is_some_and(|off| off % 4 != 0);
                let res = if misaligned {
                    Err(pelite::Error::Misaligned)
                } else {
                    file.resources()
                };
                match res {
                    Ok(res) => {
                        walk_resources(&res, &mut resources, &mut warnings);
                        // pelite panics on some damaged version blocks.
                        let read = std::panic::catch_unwind(|| {
                            let vi = res.version_info().ok()?;
                            let info = vi.file_info();
                            let lang = info.langs.first().copied();
                            let mut strings = Vec::new();
                            if let Some(lang) = lang {
                                vi.strings(lang, |k, v| {
                                    strings
                                        .push((k.to_owned(), v.trim_end_matches('\0').to_owned()))
                                });
                            }
                            Some(Version {
                                file_version: info.fixed.map(|f| f.dwFileVersion.to_string()),
                                product_version: info.fixed.map(|f| f.dwProductVersion.to_string()),
                                strings,
                                language: lang.map(|l| l.to_string()),
                            })
                        });
                        match read {
                            Ok(v) => version = v,
                            Err(_) => warnings.push("version block is damaged".into()),
                        }
                        manifest = res.manifest().ok().map(str::to_owned);
                    }
                    Err(pelite::Error::Null) => {}
                    Err(e) => warnings.push(format!("resource directory: {e}")),
                }

                let pdb = file
                    .debug()
                    .ok()
                    .and_then(|d| d.pdb_file_name().map(|n| n.to_string()));
                let pdb_id = file.debug().ok().and_then(|d| {
                    use pelite::$module::debug::{CodeView, Entry};
                    d.iter().find_map(|dir| match dir.entry() {
                        Ok(Entry::CodeView(CodeView::Cv70 { image, .. })) => Some(PdbId {
                            guid: (
                                image.Signature.Data1,
                                image.Signature.Data2,
                                image.Signature.Data3,
                                image.Signature.Data4,
                            ),
                            age: image.Age,
                        }),
                        _ => None,
                    })
                });
                let has_cfg = file.load_config().is_ok();
                // Control Flow Guard's two pointers, in the block just past
                // the load config's first fields (pelite reads it as
                // IMAGE_GUARDCF), when the load config is that long.
                let cfg_slots: Vec<u32> = file
                    .data_directory()
                    .get(10)
                    .and_then(|d| {
                        use pelite::$module::image::{IMAGE_GUARDCF, IMAGE_LOAD_CONFIG_DIRECTORY};
                        let lc: &IMAGE_LOAD_CONFIG_DIRECTORY = file.derva(d.VirtualAddress).ok()?;
                        let head = std::mem::size_of::<IMAGE_LOAD_CONFIG_DIRECTORY>();
                        let need = head + 2 * std::mem::size_of_val(&lc.SecurityCookie);
                        if (lc.Size as usize) < need {
                            return None;
                        }
                        let at = d.VirtualAddress.checked_add(head as u32)?;
                        let g: &IMAGE_GUARDCF = file.derva(at).ok()?;
                        Some(
                            [
                                g.GuardCFCheckFunctionPointer,
                                g.GuardCFDispatchFunctionPointer,
                            ]
                            .into_iter()
                            .filter(|&va| va != 0)
                            .map(|va| (va as u64).wrapping_sub(oh.ImageBase as u64) as u32)
                            .collect(),
                        )
                    })
                    .unwrap_or_default();

                let kind = if fh.Characteristics & 0x2000 != 0 {
                    Kind::Dll
                } else if oh.Subsystem == 1 {
                    Kind::Driver
                } else {
                    Kind::Exe
                };

                let mut doc = PeDoc {
                    path: path.to_owned(),
                    file_name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    bytes: Arc::from(&[][..]),
                    is64: $is64,
                    kind,
                    machine: fh.Machine,
                    image_base: oh.ImageBase as u64,
                    entry_rva: oh.AddressOfEntryPoint,
                    subsystem: oh.Subsystem,
                    checksum_stored: oh.CheckSum,
                    checksum_computed: 0,
                    linker: oh.LinkerVersion.to_string(),
                    os_version: oh.OperatingSystemVersion.to_string(),
                    size_of_image: oh.SizeOfImage,
                    headers,
                    data_dirs,
                    sections,
                    export_name,
                    exports,
                    imports,
                    resources,
                    version,
                    manifest,
                    flags: flags(oh.DllCharacteristics, fh.Characteristics, has_cfg),
                    pdb,
                    pdb_id,
                    block_entropy: Vec::new(),
                    strings: Vec::new(),
                    scanning: Some(0.0),
                    warnings,
                    imphash: None,
                    overlay: None,
                    signature: crate::pe::sign::Signature::Checking,
                    unwind: None,
                    hybrid: None,
                    cfg_slots,
                    rich: file.rich_structure().ok().map(|r| Rich {
                        tools: r
                            .records()
                            .map(|t| RichTool {
                                product: t.product,
                                build: t.build,
                                count: t.count,
                            })
                            .collect(),
                        checksum_ok: r.checksum() == r.xor_key(),
                    }),
                    tls: match file.tls() {
                        Ok(t) => Some(Tls {
                            callbacks: t
                                .callbacks()
                                .unwrap_or_default()
                                .iter()
                                .map(|&va| {
                                    let rva = (va as u64).wrapping_sub(oh.ImageBase as u64) as u32;
                                    TlsCallback {
                                        rva,
                                        offset: file.rva_to_file_offset(rva).ok(),
                                    }
                                })
                                .collect(),
                        }),
                        Err(_) => None,
                    },
                };
                for r in &mut doc.resources {
                    r.offset = file.rva_to_file_offset(r.rva).ok();
                }
                doc
            }

            fn import_fn(
                imp: Option<pelite::$module::imports::Import<'_>>,
                iat_rva: u32,
            ) -> ImportFn {
                match imp {
                    Some(pelite::$module::imports::Import::ByName { hint, name }) => {
                        let name = name.to_string();
                        ImportFn {
                            demangled: demangle(&name),
                            name: Some(name),
                            ordinal: None,
                            hint: Some(hint as u16),
                            iat_rva,
                        }
                    }
                    Some(pelite::$module::imports::Import::ByOrdinal { ord }) => ImportFn {
                        name: None,
                        ordinal: Some(ord),
                        hint: None,
                        demangled: None,
                        iat_rva,
                    },
                    None => ImportFn {
                        name: Some("<unreadable>".into()),
                        ordinal: None,
                        hint: None,
                        demangled: None,
                        iat_rva,
                    },
                }
            }

            /// The delay-load directory (`ImgDelayDescr`), which pelite doesn't walk.
            fn delay_imports(
                file: &PeFile<'_>,
                out: &mut Vec<ImportModule>,
                warnings: &mut Vec<String>,
            ) {
                let Some(dir) = file.data_directory().get(13) else {
                    return;
                };
                if dir.VirtualAddress == 0 {
                    return;
                }
                const ORDINAL_FLAG: u64 = 1 << (std::mem::size_of::<$thunk>() * 8 - 1);
                let ptr = std::mem::size_of::<$thunk>() as u32;
                for i in 0..256u32 {
                    let at = dir.VirtualAddress.wrapping_add(i * 32);
                    let Ok(desc) = file.derva_copy::<[u32; 8]>(at) else {
                        warnings.push("delay import directory is cut short".into());
                        return;
                    };
                    let [attrs, name_rva, _hmod, iat, int, ..] = desc;
                    if name_rva == 0 {
                        return;
                    }
                    // Old (VC6) descriptors hold VAs instead of RVAs.
                    let base = if attrs & 1 == 0 {
                        file.optional_header().ImageBase as u32
                    } else {
                        0
                    };
                    let rva = |v: u32| v.wrapping_sub(base);
                    let name = file
                        .derva_c_str(rva(name_rva))
                        .map(|n| n.to_string())
                        .unwrap_or_else(|_| "<unreadable>".into());
                    let mut functions = Vec::new();
                    for j in 0..65_536u32 {
                        let Ok(thunk) = file.derva_copy::<$thunk>(rva(int).wrapping_add(j * ptr))
                        else {
                            break;
                        };
                        let thunk = thunk as u64;
                        if thunk == 0 {
                            break;
                        }
                        let iat_rva = rva(iat).wrapping_add(j * ptr);
                        if thunk & ORDINAL_FLAG != 0 {
                            functions.push(ImportFn {
                                name: None,
                                ordinal: Some(thunk as u16),
                                hint: None,
                                demangled: None,
                                iat_rva,
                            });
                        } else {
                            let hn = rva(thunk as u32);
                            let hint = file.derva_copy::<u16>(hn).ok();
                            let fname = file
                                .derva_c_str(hn.wrapping_add(2))
                                .map(|n| n.to_string())
                                .ok();
                            functions.push(ImportFn {
                                demangled: fname.as_deref().and_then(demangle),
                                name: fname,
                                ordinal: None,
                                hint,
                                iat_rva,
                            });
                        }
                    }
                    out.push(ImportModule {
                        name,
                        delay: true,
                        functions,
                    });
                }
            }
        }
    };
}

/// PE32 has a BaseOfData field that PE32+ dropped.
trait BaseOfData {
    fn push_to(&self, opt: &mut Vec<Field>);
}
impl BaseOfData for pelite::image::IMAGE_OPTIONAL_HEADER32 {
    fn push_to(&self, opt: &mut Vec<Field>) {
        opt.push(field("BaseOfData", self.BaseOfData, 4, ""));
    }
}
impl BaseOfData for pelite::image::IMAGE_OPTIONAL_HEADER64 {
    fn push_to(&self, _: &mut Vec<Field>) {}
}

bitness!(pe32, false, u32);
bitness!(pe64, true, u64);

#[cfg(test)]
mod tests {
    use super::*;

    /// How long a big file takes to open, and where the time goes.
    /// `cargo test --release large_file_timing -- --ignored --nocapture`
    #[test]
    #[ignore = "times a 180 MB file; run by hand, in release"]
    fn large_file_timing() {
        let path = Path::new(r"D:\SDK\Godot_v4.7.2-stable_win64\Godot_v4.7.2-stable_win64.exe");
        if !path.is_file() {
            eprintln!("skipped: {} isn't there", path.display());
            return;
        }
        let t = std::time::Instant::now();
        let bytes: Arc<[u8]> = std::fs::read(path).unwrap().into();
        let read = t.elapsed();
        let t = std::time::Instant::now();
        let mut doc = parse(path, bytes.clone()).unwrap();
        let parsed = t.elapsed();
        let t = std::time::Instant::now();
        let mut job = scan::Scan::start(bytes.clone(), raw_ranges(&doc), None, || {});
        let (mut n, mut blocks) = (0, 0);
        while !job.poll(|b| {
            n += b.strings.len();
            blocks += b.blocks.len();
        }) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let scanned = t.elapsed();
        let t = std::time::Instant::now();
        let s = scan::strings(&bytes, 5, |_| None).len();
        let strings = t.elapsed();
        let t = std::time::Instant::now();
        scan::block_entropy(&bytes);
        let entropy = t.elapsed();
        eprintln!(
            "{} MB: read {read:?}, parse (usable) {parsed:?}; background scan {scanned:?} ({n} strings, {blocks} blocks), of which strings ~{strings:?} ({s}) and block entropy ~{entropy:?}",
            bytes.len() / 1_000_000,
        );
        scan_now(&mut doc);
        let t = std::time::Instant::now();
        let hits = doc
            .strings
            .iter()
            .filter(|s| s.text.to_lowercase().contains("vulkan"))
            .count();
        eprintln!(
            "one filter pass over the strings: {:?} ({hits} hits)",
            t.elapsed()
        );
    }

    #[test]
    fn dates() {
        assert_eq!(timestamp_note(0x5000_0000), "2012-07-13 11:01:20 UTC");
    }

    #[test]
    fn rejects_non_pe() {
        let err = parse(Path::new("x.txt"), Arc::from(&b"hello there"[..])).unwrap_err();
        assert!(err.to_string().contains("no MZ header"));
    }

    #[cfg(windows)]
    fn system(dir: &str, name: &str) -> Option<std::path::PathBuf> {
        // The real System32, also from a 32-bit build.
        let p = match dir {
            "System32" => crate::pe::deps::system_dir(true),
            _ => crate::pe::deps::windows_dir().join(dir),
        }
        .join(name);
        p.exists().then_some(p)
    }

    #[cfg(windows)]
    #[test]
    fn header_fields_sit_where_they_say() {
        for dir in ["System32", "SysWOW64"] {
            let Some(p) = system(dir, "kernel32.dll") else {
                continue;
            };
            let doc = load(&p).unwrap();
            for (g, grp) in doc.headers.iter().enumerate() {
                for (f, fl) in grp.fields.iter().enumerate() {
                    let at = doc.field_offset(g, f);
                    assert!(at.is_some(), "{dir}: no offset for {}", fl.name);
                    if fl.size == 0 {
                        continue;
                    }
                    let at = at.unwrap();
                    let mut v = [0u8; 8];
                    v[..fl.size as usize].copy_from_slice(&doc.bytes[at..at + fl.size as usize]);
                    assert_eq!(u64::from_le_bytes(v), fl.raw, "{dir}: {}", fl.name);
                }
            }
        }
    }
    #[cfg(windows)]
    #[test]
    fn kernel32_x64() {
        let Some(p) = system("System32", "kernel32.dll") else {
            return;
        };
        let doc = load(&p).unwrap();
        assert!(doc.is64);
        assert_eq!(doc.kind, Kind::Dll);
        assert!(doc.exports.len() > 1000, "{} exports", doc.exports.len());
        assert!(doc.exports.iter().any(|e| {
            e.forward
                .as_deref()
                .is_some_and(|f| f.starts_with("NTDLL."))
        }));
        assert!(
            doc.imports
                .iter()
                .any(|m| m.name.to_ascii_lowercase().starts_with("api-ms-"))
        );
        assert!(
            doc.version
                .as_ref()
                .is_some_and(|v| v.file_version.is_some())
        );
        assert_eq!(doc.checksum_stored, doc.checksum_computed);
        // The load leaves the strings to a scan.
        assert!(doc.strings.is_empty() && doc.scanning.is_some());
        let mut doc = doc;
        scan_now(&mut doc);
        assert!(!doc.strings.is_empty() && doc.scanning.is_none());
        assert!(
            doc.strings
                .iter()
                .any(|s| s.text.contains("KERNEL32") && s.section.is_some())
        );
        let text = doc.sections.iter().find(|s| s.name == ".text").unwrap();
        assert!(text.executable() && text.entropy > 4.0);
    }

    #[cfg(windows)]
    #[test]
    fn kernel32_x86() {
        let Some(p) = system("SysWOW64", "kernel32.dll") else {
            return;
        };
        let doc = load(&p).unwrap();
        assert!(!doc.is64);
        assert_eq!(doc.machine_name(), "x86");
        assert!(doc.headers[2].fields.iter().any(|f| f.name == "BaseOfData"));
    }

    #[cfg(windows)]
    #[test]
    fn truncated_file_does_not_panic() {
        let Some(p) = system("System32", "kernel32.dll") else {
            return;
        };
        let bytes = std::fs::read(&p).unwrap();
        for cut in [64, 0x200, 0x1000, bytes.len() / 2] {
            let _ = parse(&p, Arc::from(&bytes[..cut]));
        }
    }
}
