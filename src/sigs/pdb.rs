//! Signatures and struct layouts from the module's PDB.
//!
//! A private PDB (one with types) has a procedure symbol for each function,
//! with its type: return, parameters, calling convention, and every struct
//! behind them with the compiler's own offsets. A public PDB, like the ones
//! Microsoft's symbol server hands out, has names only, which is no help here.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};

use pdb2::{FallibleIterator, ItemFinder, PDB, SymbolData, TypeData, TypeIndex, TypeInformation};

use crate::ctype::{Conv, Enum, Field, Param, Record, RecordKind, Sig, Type, TypeDb};
use crate::pe::{PdbId, PeDoc};

/// A procedure the exports point at.
struct Proc {
    ty: TypeIndex,
    /// Parameter names in order, when the PDB lists them.
    names: Vec<String>,
}

pub struct Symbols {
    pub path: PathBuf,
    modified: Option<std::time::SystemTime>,
    types: TypeInformation<'static>,
    /// Exported RVA → procedure.
    procs: HashMap<u32, Proc>,
    /// An export that is an incremental-linking jump → where it jumps.
    jumps: HashMap<u32, u32>,
    /// Complete struct, union and enum definitions by name, for forward references.
    defs: HashMap<String, TypeIndex>,
}

fn err(e: pdb2::Error) -> String {
    e.to_string()
}

/// Where the PDB may be: the path the linker wrote, beside the module, and
/// in local symbol caches.
fn candidates(doc: &PeDoc) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let dir = doc.path.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = doc
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned());
    let name = doc
        .pdb
        .as_deref()
        .and_then(|p| p.rsplit(['\\', '/']).next())
        .map(str::to_owned);
    if let Some(p) = &doc.pdb {
        out.push(PathBuf::from(p));
    }
    if let Some(n) = &name {
        out.push(dir.join(n));
    }
    if let Some(s) = &stem {
        out.push(dir.join(format!("{s}.pdb")));
    }
    if let (Some(n), Some(id)) = (&name, &doc.pdb_id) {
        for cache in caches() {
            out.push(cache.join(n).join(id.key()).join(n));
        }
    }
    // Beside a module in System32: the real folder, also from a 32-bit build.
    let mut out: Vec<PathBuf> = out.iter().map(|p| crate::pe::deps::native(p)).collect();
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// Local directories in `_NT_SYMBOL_PATH` (`srv*C:\symbols*https://...`,
/// `cache*C:\x`, `C:\y`), and the usual defaults.
fn caches() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(sp) = std::env::var("_NT_SYMBOL_PATH") {
        for entry in sp.split(';') {
            for part in entry.split('*') {
                let p = part.trim();
                let lower = p.to_ascii_lowercase();
                if p.is_empty() || lower == "srv" || lower == "cache" || lower == "symsrv" {
                    continue;
                }
                if lower.starts_with("http") || lower.ends_with(".dll") {
                    continue;
                }
                out.push(PathBuf::from(p));
            }
        }
    }
    out.push(PathBuf::from(r"C:\symbols"));
    out.push(PathBuf::from(r"C:\ProgramData\dbg\sym"));
    out
}

/// The RVA an `E9 rel32` jump at `rva` goes to.
fn jump_target(doc: &PeDoc, rva: u32) -> Option<u32> {
    let off = doc.rva_to_offset(rva)?;
    let b = doc.bytes.get(off..off + 5)?;
    (b[0] == 0xE9).then(|| {
        let rel = i32::from_le_bytes([b[1], b[2], b[3], b[4]]);
        rva.wrapping_add(5).wrapping_add(rel as u32)
    })
}

fn matches(pdb: &mut PDB<'static, File>, id: &PdbId) -> Result<bool, String> {
    let info = pdb.pdb_information().map_err(err)?;
    let (a, b, c, d) = info.guid.as_fields();
    if (a, b, c, *d) != id.guid {
        return Ok(false);
    }
    // The age the DBI stream records is the one the image carries.
    let age = pdb
        .debug_information()
        .ok()
        .and_then(|d| d.age())
        .unwrap_or(info.age);
    Ok(age >= id.age)
}

/// What it takes to find and read a module's PDB, gathered from the open
/// file so the reading can happen on another thread.
pub struct Lookup {
    id: Option<PdbId>,
    candidates: Vec<PathBuf>,
    /// Only the procedures the exports reach are kept.
    wanted: HashSet<u32>,
    jumps: HashMap<u32, u32>,
}

impl Lookup {
    pub fn new(doc: &PeDoc) -> Self {
        let mut jumps = HashMap::new();
        let mut wanted = HashSet::new();
        for e in &doc.exports {
            let Some(rva) = e.rva else { continue };
            wanted.insert(rva);
            if let Some(t) = jump_target(doc, rva) {
                jumps.insert(rva, t);
                wanted.insert(t);
            }
        }
        Self {
            id: doc.pdb_id,
            candidates: candidates(doc),
            wanted,
            jumps,
        }
    }

    /// The PDB that belongs to the module, if one can be found. A PDB from
    /// another build is an error: its addresses would name the wrong functions.
    pub fn open(self) -> Result<Option<Symbols>, String> {
        let Some(id) = self.id else {
            return Ok(None);
        };
        let mut other = None;
        for path in self.candidates {
            let Ok(file) = File::open(&path) else {
                continue;
            };
            let mut pdb = match PDB::open(file) {
                Ok(p) => p,
                Err(e) => {
                    other = Some(format!("{}: {e}", path.display()));
                    continue;
                }
            };
            match matches(&mut pdb, &id) {
                Ok(true) => return Symbols::read(path, pdb, self.wanted, self.jumps).map(Some),
                Ok(false) => other = Some(format!("{} is from another build", path.display())),
                Err(e) => other = Some(format!("{}: {e}", path.display())),
            }
        }
        match other {
            Some(o) => Err(o),
            None => Ok(None),
        }
    }
}

impl Symbols {
    /// Reads the procedures at the `wanted` RVAs, and the type definitions.
    fn read(
        path: PathBuf,
        mut pdb: PDB<'static, File>,
        wanted: HashSet<u32>,
        jumps: HashMap<u32, u32>,
    ) -> Result<Self, String> {
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();

        let dbi = pdb.debug_information().map_err(err)?;
        let map = pdb.address_map().map_err(err)?;
        let mut procs = HashMap::new();
        let mut modules = dbi.modules().map_err(err)?;
        while let Some(m) = modules.next().map_err(err)? {
            let Ok(Some(info)) = pdb.module_info(&m) else {
                continue;
            };
            let Ok(mut syms) = info.symbols() else {
                continue;
            };
            // The procedure whose parameters are being read.
            let mut cur: Option<u32> = None;
            while let Ok(Some(s)) = syms.next() {
                let Ok(data) = s.parse() else { continue };
                match data {
                    SymbolData::Procedure(p) => {
                        cur = None;
                        if let Some(rva) = p.offset.to_rva(&map)
                            && wanted.contains(&rva.0)
                        {
                            procs.insert(
                                rva.0,
                                Proc {
                                    ty: p.type_index,
                                    names: Vec::new(),
                                },
                            );
                            cur = Some(rva.0);
                        }
                    }
                    // Parameters come first, before any inner block.
                    SymbolData::Local(l) if l.flags.isparam => {
                        if let Some(p) = cur.and_then(|r| procs.get_mut(&r)) {
                            p.names.push(l.name.to_string().into_owned());
                        }
                    }
                    SymbolData::RegisterRelative(r) => {
                        if let Some(p) = cur.and_then(|c| procs.get_mut(&c)) {
                            p.names.push(r.name.to_string().into_owned());
                        }
                    }
                    SymbolData::BasePointerRelative(r) => {
                        if let Some(p) = cur.and_then(|c| procs.get_mut(&c)) {
                            p.names.push(r.name.to_string().into_owned());
                        }
                    }
                    SymbolData::Block(_) | SymbolData::ScopeEnd => cur = None,
                    _ => {}
                }
            }
        }
        if procs.is_empty() {
            return Err("its PDB has no function types (public symbols only)".into());
        }

        let types = pdb.type_information().map_err(err)?;
        let mut defs = HashMap::new();
        let mut it = types.iter();
        while let Some(item) = it.next().map_err(err)? {
            let Ok(d) = item.parse() else { continue };
            let (fwd, name, unique) = match &d {
                TypeData::Class(c) => (c.properties.forward_reference(), c.name, c.unique_name),
                TypeData::Union(u) => (u.properties.forward_reference(), u.name, u.unique_name),
                TypeData::Enumeration(e) => {
                    (e.properties.forward_reference(), e.name, e.unique_name)
                }
                _ => continue,
            };
            if fwd {
                continue;
            }
            for n in unique.into_iter().chain([name]) {
                defs.entry(n.to_string().into_owned())
                    .or_insert(item.index());
            }
        }
        Ok(Self {
            path,
            modified,
            types,
            procs,
            jumps,
            defs,
        })
    }

    /// Whether the file on disk is still the one that was read.
    pub fn current(&self) -> bool {
        std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok()
            == self.modified
    }

    /// The function at `rva`, its types added to `db`.
    pub fn function(&self, db: &mut TypeDb, rva: u32) -> Result<Option<Sig>, String> {
        let proc = self
            .procs
            .get(&rva)
            .or_else(|| self.jumps.get(&rva).and_then(|t| self.procs.get(t)));
        let Some(proc) = proc else {
            return Ok(None);
        };
        let mut finder = self.types.finder();
        let mut it = self.types.iter();
        while it.next().map_err(err)?.is_some() {
            finder.update(&it);
        }
        let mut cv = Convert {
            finder: &finder,
            defs: &self.defs,
            db,
            memo: HashMap::new(),
        };
        let Type::Fn(sig) = cv.ty(proc.ty)? else {
            return Err("its PDB type for this address is not a function".into());
        };
        let mut sig = *sig;
        // Parameters come first in the list; any it misses stay unnamed.
        for (p, n) in sig.params.iter_mut().zip(&proc.names) {
            p.name = Some(n.clone());
        }
        Ok(Some(sig))
    }
}

struct Convert<'a, 't> {
    finder: &'a ItemFinder<'t, TypeIndex>,
    defs: &'a HashMap<String, TypeIndex>,
    db: &'a mut TypeDb,
    memo: HashMap<u32, Type>,
}

fn anonymous(name: &str) -> bool {
    name.is_empty()
        || name.starts_with('<')
        || name.contains("<unnamed")
        || name.contains("__unnamed")
}

fn conv(cc: u8) -> Conv {
    match cc {
        0x04 => Conv::Fastcall,
        0x07 => Conv::Stdcall,
        0x0b => Conv::Thiscall,
        _ => Conv::Cdecl,
    }
}

impl<'t> Convert<'_, 't> {
    fn data(&self, i: TypeIndex) -> Result<TypeData<'t>, String> {
        self.finder.find(i).and_then(|x| x.parse()).map_err(err)
    }

    /// A typedef or tag the prelude or your declarations already have.
    fn known(&self, name: &str) -> Option<Type> {
        self.db
            .tags
            .get(name)
            .or_else(|| self.db.typedefs.get(name))
            .filter(|t| self.db.complete(t))
            .cloned()
    }

    fn ty(&mut self, i: TypeIndex) -> Result<Type, String> {
        if let Some(t) = self.memo.get(&i.0) {
            return Ok(t.clone());
        }
        let t = match self.data(i)? {
            TypeData::Primitive(p) => self.primitive(p)?,
            TypeData::Pointer(p) => {
                if p.containing_class.is_some() {
                    // A pointer to member: an offset or a code address.
                    Type::int(self.db.ptr as u8, true)
                } else {
                    Type::ptr(self.ty(p.underlying_type)?)
                }
            }
            TypeData::Modifier(m) => {
                let t = self.ty(m.underlying_type)?;
                if m.constant {
                    Type::Const(Box::new(t))
                } else {
                    t
                }
            }
            TypeData::Class(c) => {
                let fwd = c.properties.forward_reference();
                self.record(
                    i,
                    RecordKind::Struct,
                    fwd,
                    c.fields,
                    c.size,
                    c.name,
                    c.unique_name,
                )?
            }
            TypeData::Union(u) => {
                let fwd = u.properties.forward_reference();
                self.record(
                    i,
                    RecordKind::Union,
                    fwd,
                    Some(u.fields),
                    u.size,
                    u.name,
                    u.unique_name,
                )?
            }
            TypeData::Enumeration(e) => self.enumeration(i, e)?,
            TypeData::Array(a) => {
                let elem = self.ty(a.element_type)?;
                let mut size = self.db.size_of(&elem).max(1);
                let mut t = elem;
                // Each dimension is the byte size at that level.
                for d in &a.dimensions {
                    t = Type::Array(Box::new(t), d / size);
                    size = (*d).max(1);
                }
                t
            }
            TypeData::Procedure(p) => {
                let sig = self.sig(
                    p.return_type,
                    p.attributes.calling_convention(),
                    p.argument_list,
                    None,
                )?;
                Type::Fn(Box::new(sig))
            }
            TypeData::MemberFunction(m) => {
                let sig = self.sig(
                    Some(m.return_type),
                    0x0b,
                    m.argument_list,
                    m.this_pointer_type,
                )?;
                Type::Fn(Box::new(sig))
            }
            TypeData::Bitfield(b) => self.ty(b.underlying_type)?,
            other => Type::Opaque(
                other
                    .name()
                    .map(|n| n.to_string().into_owned())
                    .unwrap_or_else(|| "?".into()),
            ),
        };
        self.memo.insert(i.0, t.clone());
        Ok(t)
    }

    fn primitive(&self, p: pdb2::PrimitiveType) -> Result<Type, String> {
        use pdb2::PrimitiveKind as K;
        let named = |n: &str, t: Type| self.db.typedefs.get(n).cloned().unwrap_or(t);
        let t = match p.kind {
            K::NoType | K::Void => Type::Void,
            K::Char | K::RChar => Type::Char8,
            K::UChar => Type::int(1, false),
            K::WChar | K::RChar16 => Type::Char16,
            K::RChar32 => Type::int(4, false),
            K::I8 => Type::int(1, true),
            K::U8 => Type::int(1, false),
            K::Short | K::I16 => Type::int(2, true),
            K::UShort | K::U16 => Type::int(2, false),
            K::Long | K::I32 => Type::int(4, true),
            K::ULong | K::U32 => Type::int(4, false),
            K::Quad | K::I64 => Type::int(8, true),
            K::UQuad | K::U64 => Type::int(8, false),
            K::F32 | K::F32PP => Type::Float,
            K::F64 => Type::Double,
            K::Bool8 => Type::Bool,
            K::Bool16 => Type::int(2, false),
            K::Bool32 => named("BOOL", Type::int(4, true)),
            K::Bool64 => Type::int(8, false),
            K::HRESULT => named("HRESULT", Type::int(4, true)),
            k => return Err(format!("its PDB uses {k:?}, which dlli can't pass")),
        };
        Ok(match p.indirection {
            None => t,
            Some(_) => Type::ptr(t),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        i: TypeIndex,
        kind: RecordKind,
        fwd: bool,
        fields: Option<TypeIndex>,
        size: u64,
        name: pdb2::RawString<'t>,
        unique: Option<pdb2::RawString<'t>>,
    ) -> Result<Type, String> {
        let name = name.to_string().into_owned();
        let anon = anonymous(&name);
        if !anon && let Some(t) = self.known(&name) {
            return Ok(t);
        }
        if fwd {
            let def = unique
                .and_then(|u| self.defs.get(u.to_string().as_ref()))
                .or_else(|| self.defs.get(&name))
                .copied();
            return match def {
                Some(d) if d != i => self.ty(d),
                _ => Ok(Type::Opaque(name)),
            };
        }
        // Reserve the record first: it may point at itself.
        let idx = self.db.records.len();
        self.db.records.push(Record {
            kind,
            name: (!anon).then(|| name.clone()),
            fields: Vec::new(),
            size: size as u32,
            align: 1,
            complete: false,
        });
        let t = Type::Record(idx);
        self.memo.insert(i.0, t.clone());
        if !anon {
            self.db.tags.entry(name.clone()).or_insert(t.clone());
        }

        let mut out = Vec::new();
        let mut list = fields;
        while let Some(l) = list {
            let TypeData::FieldList(fl) = self.data(l)? else {
                break;
            };
            for f in fl.fields {
                match f {
                    TypeData::Member(m) => {
                        let (ty, bits) = match self.data(m.field_type)? {
                            TypeData::Bitfield(b) => {
                                (self.ty(b.underlying_type)?, Some((b.position, b.length)))
                            }
                            _ => (self.ty(m.field_type)?, None),
                        };
                        out.push(Field {
                            name: Some(m.name.to_string().into_owned()),
                            ty,
                            offset: m.offset as u32,
                            bits,
                        });
                    }
                    TypeData::BaseClass(b) => {
                        let ty = self.ty(b.base_class)?;
                        let n = match ty.bare() {
                            Type::Record(r) => self.db.records[*r].name.clone(),
                            _ => None,
                        };
                        out.push(Field {
                            name: Some(format!("base {}", n.unwrap_or_default()).trim().to_owned()),
                            ty,
                            offset: b.offset,
                            bits: None,
                        });
                    }
                    TypeData::VirtualFunctionTablePointer(_) => out.push(Field {
                        name: Some("vfptr".into()),
                        ty: Type::ptr(Type::Void),
                        offset: 0,
                        bits: None,
                    }),
                    _ => {}
                }
            }
            list = fl.continuation;
        }
        out.sort_by_key(|f| f.offset);
        let align = out
            .iter()
            .map(|f| self.db.align_of(&f.ty))
            .max()
            .unwrap_or(1);
        let r = &mut self.db.records[idx];
        r.fields = out;
        r.align = align;
        r.complete = size > 0;
        Ok(t)
    }

    fn enumeration(&mut self, i: TypeIndex, e: pdb2::EnumerationType<'t>) -> Result<Type, String> {
        let name = e.name.to_string().into_owned();
        let anon = anonymous(&name);
        if !anon && let Some(t) = self.db.tags.get(&name) {
            return Ok(t.clone());
        }
        if e.properties.forward_reference() {
            let def = e
                .unique_name
                .and_then(|u| self.defs.get(u.to_string().as_ref()))
                .or_else(|| self.defs.get(&name))
                .copied();
            return match def {
                Some(d) if d != i => self.ty(d),
                _ => Ok(Type::int(4, true)),
            };
        }
        let base = self.ty(e.underlying_type)?;
        let mut consts = Vec::new();
        let mut list = Some(e.fields);
        while let Some(l) = list {
            let TypeData::FieldList(fl) = self.data(l)? else {
                break;
            };
            for f in fl.fields {
                if let TypeData::Enumerate(c) = f {
                    use pdb2::Variant as V;
                    let v = match c.value {
                        V::U8(x) => x as i64,
                        V::U16(x) => x as i64,
                        V::U32(x) => x as i64,
                        V::U64(x) => x as i64,
                        V::I8(x) => x as i64,
                        V::I16(x) => x as i64,
                        V::I32(x) => x as i64,
                        V::I64(x) => x,
                    };
                    consts.push((c.name.to_string().into_owned(), v));
                }
            }
            list = fl.continuation;
        }
        for (n, v) in &consts {
            self.db.consts.entry(n.clone()).or_insert(*v);
        }
        let idx = self.db.enums.len();
        self.db.enums.push(Enum {
            name: (!anon).then(|| name.clone()),
            base,
            consts,
        });
        let t = Type::Enum(idx);
        if !anon {
            self.db.tags.entry(name).or_insert(t.clone());
        }
        Ok(t)
    }

    fn sig(
        &mut self,
        ret: Option<TypeIndex>,
        cc: u8,
        args: TypeIndex,
        this: Option<TypeIndex>,
    ) -> Result<Sig, String> {
        let mut params = Vec::new();
        if let Some(t) = this {
            params.push(Param {
                name: Some("this".into()),
                ty: self.ty(t)?,
            });
        }
        let mut variadic = false;
        if let TypeData::ArgumentList(a) = self.data(args)? {
            for t in a.arguments {
                // A trailing "no type" is `...`.
                if t.0 == 0 {
                    variadic = true;
                    continue;
                }
                params.push(Param {
                    name: None,
                    ty: self.ty(t)?,
                });
            }
        }
        let ret = match ret {
            Some(r) => self.ty(r)?,
            None => Type::Void,
        };
        Ok(Sig {
            name: String::new(),
            conv: if this.is_some() {
                Conv::Thiscall
            } else {
                conv(cc)
            },
            ret,
            params,
            variadic,
        })
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[repr(C)]
    pub struct Node {
        next: *mut Node,
        value: i32,
        tag: Pair,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Pair {
        a: u16,
        b: f64,
    }

    #[inline(never)]
    extern "system" fn pdb_probe(node: *mut Node, count: i32, pair: Pair) -> u32 {
        // Something the optimiser can't fold away.
        unsafe { std::ptr::read_volatile(&count) as u32 + node.is_null() as u32 + pair.a as u32 }
    }

    /// The RVA of `f` in this test executable, past an incremental-linking jump.
    fn rva_of(f: usize) -> u32 {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
        let mut at = f;
        let b = unsafe { std::slice::from_raw_parts(at as *const u8, 5) };
        if b[0] == 0xE9 {
            let rel = i32::from_le_bytes([b[1], b[2], b[3], b[4]]);
            at = (at as isize + 5 + rel as isize) as usize;
        }
        (at - base) as u32
    }

    #[test]
    fn reads_a_function_from_our_own_pdb() {
        let exe = std::env::current_exe().unwrap();
        let pdb_path = exe.with_extension("pdb");
        let Ok(file) = File::open(&pdb_path) else {
            eprintln!("no PDB beside the test executable; skipped");
            return;
        };
        let rva = rva_of(pdb_probe as extern "system" fn(*mut Node, i32, Pair) -> u32 as usize);
        let pdb = PDB::open(file).unwrap();
        let s = Symbols::read(pdb_path, pdb, HashSet::from([rva]), HashMap::new()).unwrap();
        let mut db = TypeDb::with_prelude(size_of::<usize>() as u32);
        let sig = s
            .function(&mut db, rva)
            .unwrap()
            .expect("the probe is in the PDB");

        assert_eq!(sig.ret, Type::int(4, false));
        assert_eq!(sig.params.len(), 3);
        let names: Vec<_> = sig
            .params
            .iter()
            .map(|p| p.name.as_deref().unwrap_or(""))
            .collect();
        // LLVM doesn't mark a struct passed by reference as a parameter.
        assert_eq!(names[..2], ["node", "count"]);
        assert_eq!(sig.params[1].ty, Type::int(4, true));

        // The struct comes with the compiler's offsets, and its pointer to
        // itself resolves to the same record.
        let node = sig.params[0].ty.pointee().unwrap();
        let r = db.record(node).unwrap().clone();
        assert!(r.complete);
        assert_eq!(r.size as usize, size_of::<Node>());
        let offs: Vec<_> = r
            .fields
            .iter()
            .map(|f| (f.name.clone().unwrap(), f.offset))
            .collect();
        let at = |o: usize| o as u32;
        assert_eq!(
            offs,
            [
                ("next".into(), at(std::mem::offset_of!(Node, next))),
                ("value".into(), at(std::mem::offset_of!(Node, value))),
                ("tag".into(), at(std::mem::offset_of!(Node, tag))),
            ]
        );
        assert_eq!(r.fields[0].ty.pointee(), Some(node));
        let pair = db.record(&sig.params[2].ty).unwrap();
        assert_eq!(pair.size as usize, size_of::<Pair>());
    }
}
