//! Signatures from Windows' own API metadata, `Windows.Win32.winmd`: the file
//! the win32metadata project builds from the SDK headers, with every Win32
//! function, struct and enum in it.
//!
//! The build puts the newest one on NuGet (`Microsoft.Windows.SDK.Win32Metadata`)
//! into dlli. When NuGet has a newer one later, dlli offers to download it; it
//! goes beside dlli.exe and wins over the built-in one from then on.
//!
//! It is indexed once per pointer size on a background thread, since x86 and
//! x64 have their own versions of some structs.

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use windows_metadata::reader::{
    Index, MethodDef, MethodParam, ParamDirection, TypeCategory, TypeDef,
};
use windows_metadata::{
    FieldAttributes, HasAttributes, MethodCallAttributes, PInvokeAttributes, TypeAttributes,
    TypeName, Value,
};

use crate::ctype::layout::{Member, lay_out};
use crate::ctype::sal::{Count, Dir, Sal, Size};
use crate::ctype::{Conv, Enum, Param, Record, RecordKind, Sig, Type, TypeDb};

const FILE: &str = "Windows.Win32.winmd";
const PACKAGE: &str = "microsoft.windows.sdk.win32metadata";
const FLAT: &str = "https://api.nuget.org/v3-flatcontainer";

/// What the build put in: a format byte (0 plain, 1 raw deflate) and the
/// file; empty when the build had no metadata.
static BUILT_IN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/winmd.bin"));
static BUILT_IN_VERSION: &str = include_str!(concat!(env!("OUT_DIR"), "/winmd.version"));

/// A downloaded `Windows.Win32.winmd` beside dlli.exe.
pub fn path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(FILE)))
}

/// The version of the downloaded file, kept next to it.
fn version_path() -> Option<PathBuf> {
    path().map(|p| p.with_extension("winmd.version"))
}

/// Numbers of `71.0.45-preview`, for comparing.
fn key(v: &str) -> Vec<u64> {
    v.split(['.', '-']).map_while(|p| p.parse().ok()).collect()
}

/// The metadata dlli would use, newest first: (version, where it is).
fn pick() -> Option<(String, Option<PathBuf>)> {
    let downloaded = path().filter(|p| p.is_file()).map(|p| {
        let v = version_path()
            .and_then(|v| std::fs::read_to_string(v).ok())
            .unwrap_or_default();
        (v.trim().to_owned(), Some(p))
    });
    let built_in = (!BUILT_IN.is_empty()).then(|| (BUILT_IN_VERSION.trim().to_owned(), None));
    match (downloaded, built_in) {
        (Some(d), Some(b)) => Some(if key(&d.0) >= key(&b.0) { d } else { b }),
        (d, b) => d.or(b),
    }
}

/// The version in use (or about to be), if there is any metadata.
pub fn version() -> Option<String> {
    pick().map(|(v, at)| match at {
        Some(_) => format!("{v} (downloaded)"),
        None => format!("{v} (built in)"),
    })
}

fn bytes(at: Option<PathBuf>) -> Result<Vec<u8>, String> {
    match at {
        Some(p) => std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display())),
        None => match BUILT_IN.split_first() {
            Some((0, b)) => Ok(b.to_vec()),
            Some((1, b)) => {
                let mut out = Vec::with_capacity(b.len() * 4);
                flate2::read::DeflateDecoder::new(b)
                    .read_to_end(&mut out)
                    .map_err(|e| format!("built-in metadata: {e}"))?;
                Ok(out)
            }
            _ => Err("no metadata built in".into()),
        },
    }
}

/// Function name → (DLL it is imported from, lowercased; the method).
type Funcs<'a> = HashMap<String, Vec<(String, MethodDef<'a>)>>;

self_cell::self_cell!(
    /// The index and the functions found in it, which point into it.
    struct Indexed {
        owner: Index,
        #[covariant]
        dependent: Funcs,
    }
);

pub struct Winmd {
    cell: Indexed,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Not built in and not downloaded.
    Missing,
    Loading,
    Ready,
    Failed(String),
}

enum Slot {
    Loading,
    Ready(Arc<Winmd>),
    Failed(String),
}

/// One slot per pointer size: [x86, x64].
static SLOTS: Mutex<[Option<Slot>; 2]> = Mutex::new([None, None]);

fn slot_of(ptr: u32) -> usize {
    if ptr == 4 { 0 } else { 1 }
}

/// Where the metadata is for `ptr`-sized targets; starts indexing it when
/// there is some and nobody has yet.
pub fn status(ptr: u32) -> Status {
    let mut slots = SLOTS.lock().unwrap();
    let s = &mut slots[slot_of(ptr)];
    match s {
        Some(Slot::Loading) => Status::Loading,
        Some(Slot::Ready(_)) => Status::Ready,
        Some(Slot::Failed(e)) => Status::Failed(e.clone()),
        None => {
            let Some((_, at)) = pick() else {
                return Status::Missing;
            };
            *s = Some(Slot::Loading);
            std::thread::spawn(move || {
                // A metadata file that trips the reader up fails like a bad one.
                let r =
                    std::panic::catch_unwind(move || bytes(at).and_then(|b| Winmd::load(b, ptr)))
                        .unwrap_or_else(|p| {
                            let why = p
                                .downcast_ref::<&str>()
                                .map(|s| s.to_string())
                                .or_else(|| p.downcast_ref::<String>().cloned())
                                .unwrap_or_else(|| "it panicked".into());
                            Err(format!("couldn't read the metadata: {why}"))
                        });
                let mut slots = SLOTS.lock().unwrap();
                slots[slot_of(ptr)] = Some(match r {
                    Ok(w) => Slot::Ready(Arc::new(w)),
                    Err(e) => Slot::Failed(e),
                });
            });
            Status::Loading
        }
    }
}

/// The metadata, once it has been indexed.
pub fn global(ptr: u32) -> Option<Arc<Winmd>> {
    match &SLOTS.lock().unwrap()[slot_of(ptr)] {
        Some(Slot::Ready(w)) => Some(w.clone()),
        _ => None,
    }
}

impl Winmd {
    fn load(bytes: Vec<u8>, ptr: u32) -> Result<Self, String> {
        let file = windows_metadata::reader::File::new(bytes).ok_or("not a metadata file")?;
        // SupportedArchitecture: 1 x86, 2 x64.
        let arch = if ptr == 4 { 1 } else { 2 };
        let index = Index::new_for_architecture(vec![file], arch);
        let cell = Indexed::new(index, |index| {
            let mut funcs: Funcs = HashMap::new();
            for item in index.items() {
                if let windows_metadata::reader::Item::Fn(m) = item
                    && let Some(map) = m.impl_map()
                {
                    let module = map.import_scope().name().to_ascii_lowercase();
                    funcs
                        .entry(m.name().to_owned())
                        .or_default()
                        .push((module, m));
                }
            }
            funcs
        });
        Ok(Self { cell })
    }

    /// `name` as `file` exports it, its types added to `db`, and a note when
    /// the metadata files it under another DLL. `system`: the file is in the
    /// Windows folder, so it may host functions listed under another DLL.
    pub fn function(
        &self,
        db: &mut TypeDb,
        file: &str,
        system: bool,
        name: &str,
    ) -> Option<(Sig, Option<String>)> {
        self.cell
            .with_dependent(|index, funcs| function(index, funcs, db, file, system, name))
    }
}

fn function<'i>(
    index: &'i Index,
    funcs: &Funcs<'i>,
    db: &mut TypeDb,
    file: &str,
    system: bool,
    name: &str,
) -> Option<(Sig, Option<String>)> {
    {
        let found = funcs.get(name)?;
        let file = file.to_ascii_lowercase();
        let stem = file.rsplit_once('.').map_or(file.as_str(), |(s, _)| s);
        let exact = found
            .iter()
            .find(|(m, _)| m == &file || m.rsplit_once('.').map_or(m.as_str(), |(s, _)| s) == stem);
        let (method, note) = match exact {
            Some((_, method)) => (method, None),
            None => {
                // API sets (api-ms-win-core-…) and system DLLs that host
                // functions the metadata lists under another name, like
                // kernelbase.dll for kernel32's.
                let (m, method) = found
                    .iter()
                    .find(|(m, _)| m.starts_with("api-ms-") || m.starts_with("ext-ms-"))
                    .or_else(|| system.then(|| &found[0]))?;
                (method, Some(format!("the metadata lists it under {m}")))
            }
        };
        let mut cv = Convert {
            index,
            db,
            memo: HashMap::new(),
        };
        let sig = cv.sig(method)?;
        Some((sig, note))
    }
}

struct Convert<'i, 'a> {
    index: &'i Index,
    db: &'a mut TypeDb,
    memo: HashMap<String, Type>,
}

/// A parameter's buffer size, from `NativeArrayInfo` (elements) or
/// `MemorySize` (bytes), when it's a constant or another of the `n` parameters.
fn buffer_size(p: &MethodParam, n: usize) -> Option<Size> {
    p.attributes().find_map(|a| {
        let bytes = match a.name() {
            "NativeArrayInfoAttribute" => false,
            "MemorySizeAttribute" => true,
            _ => return None,
        };
        let count = a.value().iter().find_map(|(name, v)| {
            let x = int(v)?;
            match name.as_str() {
                "CountParamIndex" | "BytesParamIndex" => {
                    let k = usize::try_from(x).ok()?;
                    (k < n).then_some(Count::Param(k))
                }
                "CountConst" => u32::try_from(x).ok().filter(|&c| c > 0).map(Count::Const),
                _ => None,
            }
        })?;
        Some(Size { count, bytes })
    })
}

fn int(v: &Value) -> Option<i64> {
    Some(match v {
        Value::Bool(b) => *b as i64,
        Value::U8(x) => *x as i64,
        Value::I8(x) => *x as i64,
        Value::U16(x) => *x as i64,
        Value::I16(x) => *x as i64,
        Value::U32(x) => *x as i64,
        Value::I32(x) => *x as i64,
        Value::U64(x) => *x as i64,
        Value::I64(x) => *x,
        Value::USize(x) => *x as i64,
        Value::ISize(x) => *x,
        Value::EnumValue(_, inner) => return int(inner),
        _ => return None,
    })
}

impl<'i> Convert<'i, '_> {
    fn sig(&mut self, m: &MethodDef<'i>) -> Option<Sig> {
        let s = m.signature(&[]);
        // (sequence, name, input only, SAL): the metadata keeps `const` in
        // the parameter's attributes, not its type (AddAtomW takes a PWSTR).
        let rows: Vec<(u16, String, bool, Sal)> = m
            .params()
            .filter(|p| p.sequence() > 0)
            .map(|p| {
                let input =
                    p.direction() == ParamDirection::Input || p.has_attribute("ConstAttribute");
                let sal = Sal {
                    dir: match p.direction() {
                        ParamDirection::Input => Some(Dir::In),
                        ParamDirection::Output => Some(Dir::Out),
                        ParamDirection::InputOutput => Some(Dir::InOut),
                        ParamDirection::Unspecified => None,
                    },
                    opt: p.is_optional(),
                    size: buffer_size(&p, s.types.len()),
                };
                (p.sequence(), p.name().to_owned(), input, sal)
            })
            .collect();
        let mut params = Vec::new();
        for (i, t) in s.types.iter().enumerate() {
            let row = rows.iter().find(|(seq, ..)| *seq as usize == i + 1);
            let mut ty = self.ty(t)?;
            if row.is_some_and(|r| r.2) {
                ty = self.constant(ty);
            }
            let mut p = Param::new(row.map(|r| r.1.clone()), ty);
            // Only a pointer's data has a direction worth saying.
            if p.ty.pointee().is_some() {
                p.sal = row.map(|r| r.3).unwrap_or_default();
            }
            params.push(p);
        }
        let cdecl = m
            .impl_map()
            .is_some_and(|map| map.flags().contains(PInvokeAttributes::CallConvCdecl));
        Some(Sig {
            name: String::new(),
            conv: if cdecl { Conv::Cdecl } else { Conv::Stdcall },
            ret: self.ty(&s.return_type)?,
            params,
            variadic: s.flags.0 & 0x0f == MethodCallAttributes::VARARG.0,
        })
    }

    /// `t` as an input: a pointer to const, and PWSTR as PCWSTR.
    fn constant(&self, t: Type) -> Type {
        for (from, to) in [("PWSTR", "PCWSTR"), ("PSTR", "PCSTR")] {
            if t.is_alias(from)
                && let Some(c) = self.db.typedefs.get(to)
            {
                return c.clone();
            }
        }
        match t {
            Type::Ptr(inner) if !inner.is_const() => Type::Ptr(Box::new(Type::Const(inner))),
            t => t,
        }
    }

    fn ty(&mut self, t: &windows_metadata::Type) -> Option<Type> {
        use windows_metadata::Type as M;
        let ptr = self.db.ptr as u8;
        Some(match t {
            M::Void => Type::Void,
            M::Bool => Type::Bool,
            M::Char => Type::Char16,
            M::I8 => Type::int(1, true),
            M::U8 => Type::int(1, false),
            M::I16 => Type::int(2, true),
            M::U16 => Type::int(2, false),
            M::I32 => Type::int(4, true),
            M::U32 => Type::int(4, false),
            M::I64 => Type::int(8, true),
            M::U64 => Type::int(8, false),
            M::F32 => Type::Float,
            M::F64 => Type::Double,
            M::ISize => Type::int(ptr, true),
            M::USize => Type::int(ptr, false),
            M::PtrMut(inner, n) => {
                let mut t = self.ty(inner)?;
                for _ in 0..*n {
                    t = Type::ptr(t);
                }
                t
            }
            M::PtrConst(inner, n) => {
                let mut t = Type::Const(Box::new(self.ty(inner)?));
                for _ in 0..*n {
                    t = Type::ptr(t);
                }
                t
            }
            M::RefMut(inner) => Type::ptr(self.ty(inner)?),
            M::RefConst(inner) => Type::ptr(Type::Const(Box::new(self.ty(inner)?))),
            M::ArrayFixed(inner, n) => Type::Array(Box::new(self.ty(inner)?), *n as u32),
            M::FnPtr(_) => Type::ptr(Type::Void),
            // A pointer that stays 64 bits wide even in x86 code.
            M::Ptr64(..) => Type::int(8, false),
            M::ValueName(n) | M::ClassName(n) => self.named(n)?,
            _ => return None,
        })
    }

    /// The type definition `n` names, nested ones (`Outer/Inner`) included.
    fn def(&self, n: &TypeName) -> Option<TypeDef<'i>> {
        let mut parts = n.name.split('/');
        let mut def = self.index.get(&n.namespace, parts.next()?).next()?;
        for p in parts {
            def = self.index.nested(def).find(|d| d.name() == p)?;
        }
        Some(def)
    }

    /// A complete type the prelude or your declarations already have.
    fn known(&self, name: &str) -> Option<Type> {
        self.db
            .typedefs
            .get(name)
            .or_else(|| self.db.tags.get(name))
            .filter(|t| self.db.complete(t) || !matches!(t.bare(), Type::Record(_)))
            .cloned()
    }

    fn named(&mut self, n: &TypeName) -> Option<Type> {
        let key = format!("{}.{}", n.namespace, n.name);
        if let Some(t) = self.memo.get(&key) {
            return Some(t.clone());
        }
        if n.namespace == "System" && n.name == "Guid" {
            return self.known("GUID");
        }
        let short = n.name.rsplit('/').next().unwrap_or(&n.name).to_owned();
        let nested = n.name.contains('/');
        let def = self.def(n)?;
        let t = if def.has_attribute("NativeTypedefAttribute") {
            // HANDLE, BOOL, PWSTR...: one field under a name.
            match self.known(&short) {
                Some(t) => t,
                None => {
                    let f = def.fields().next()?;
                    Type::alias(&short, self.ty(&f.ty())?)
                }
            }
        } else {
            match def.category() {
                TypeCategory::Enum => match self.known(&short) {
                    Some(t) => t,
                    None => self.enumeration(def, &short)?,
                },
                TypeCategory::Struct if nested => {
                    // Named for the whole path: the metadata's names for
                    // nested types (`_u_e__Union`) repeat from one outer
                    // struct to the next, and C has one tag for each.
                    let anon = short.starts_with("_Anonymous");
                    let name = if anon {
                        short.clone()
                    } else {
                        n.name.replace('/', "_")
                    };
                    self.record(def, &key, &name)?
                }
                TypeCategory::Struct => match self.known(&short) {
                    Some(t) => t,
                    None => self.record(def, &key, &short)?,
                },
                // A callback, passed as a code address.
                TypeCategory::Delegate => Type::alias(&short, Type::ptr(Type::Void)),
                _ => Type::Opaque(short),
            }
        };
        self.memo.insert(key, t.clone());
        Some(t)
    }

    fn enumeration(&mut self, def: TypeDef<'i>, name: &str) -> Option<Type> {
        let base = match def.underlying_type() {
            Some(t) => self.ty(&t)?,
            None => Type::int(4, true),
        };
        let consts: Vec<(String, i64)> = def
            .fields()
            .filter_map(|f| Some((f.name().to_owned(), int(&f.constant()?.value())?)))
            .collect();
        for (n, v) in &consts {
            self.db.consts.entry(n.clone()).or_insert(*v);
        }
        let idx = self.db.enums.len();
        self.db.enums.push(Enum {
            name: Some(name.to_owned()),
            base,
            consts,
        });
        let t = Type::Enum(idx);
        self.db.tags.entry(name.to_owned()).or_insert(t.clone());
        Some(t)
    }

    fn record(&mut self, def: TypeDef<'i>, key: &str, name: &str) -> Option<Type> {
        let kind = if def.flags().contains(TypeAttributes::ExplicitLayout) {
            RecordKind::Union
        } else {
            RecordKind::Struct
        };
        let anon = name.starts_with("_Anonymous");
        // Reserve it first: it may point at itself (LIST_ENTRY).
        let idx = self.db.records.len();
        self.db.records.push(Record {
            kind,
            name: (!anon).then(|| name.to_owned()),
            fields: Vec::new(),
            size: 0,
            align: 1,
            complete: false,
        });
        let t = Type::Record(idx);
        self.memo.insert(key.to_owned(), t.clone());

        let mut members = Vec::new();
        for f in def.fields() {
            let flags = f.flags();
            if flags.contains(FieldAttributes::Static) || flags.contains(FieldAttributes::Literal) {
                continue;
            }
            let fname = f.name();
            members.push(Member {
                // `Anonymous` fields are C's unnamed struct and union members.
                name: (!fname.starts_with("Anonymous")).then(|| fname.to_owned()),
                ty: self.ty(&f.ty())?,
                width: None,
            });
        }
        let pack = def
            .class_layout()
            .map(|l| l.packing_size() as u32)
            .filter(|&p| p > 0)
            .unwrap_or(16);
        let (fields, size, align) = lay_out(self.db, kind, members, pack);
        let size = def
            .class_layout()
            .map(|l| l.class_size())
            .filter(|&s| s > size)
            .unwrap_or(size);
        let r = &mut self.db.records[idx];
        r.fields = fields;
        r.size = size;
        r.align = align;
        r.complete = true;
        if !anon {
            self.db.tags.entry(name.to_owned()).or_insert(t.clone());
        }
        Some(t)
    }
}

// ---------------------------------------------------------------- updates

#[derive(Clone, Debug, PartialEq)]
pub enum Download {
    Idle,
    /// Bytes so far, and the total when the server said.
    Running(u64, Option<u64>),
    Done,
    Failed(String),
}

static DOWNLOAD: Mutex<Download> = Mutex::new(Download::Idle);

/// The newest version on NuGet, once asked: None while asking.
static LATEST: Mutex<Option<Result<String, String>>> = Mutex::new(None);
static ASKED: std::sync::Once = std::sync::Once::new();

pub fn download_state() -> Download {
    DOWNLOAD.lock().unwrap().clone()
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("dlli")
        .build()
        .into()
}

/// Asks NuGet, once per run and in the background, for its newest version.
pub fn check_for_update() {
    ASKED.call_once(|| {
        std::thread::spawn(|| {
            let r = latest_of(PACKAGE);
            *LATEST.lock().unwrap() = Some(r);
        });
    });
}

/// The newest version of NuGet package `package`.
pub(super) fn latest_of(package: &str) -> Result<String, String> {
    let text = agent()
        .get(format!("{FLAT}/{package}/index.json"))
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| e.to_string())?;
    let index: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    index["versions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .max_by_key(|v| key(v))
        .map(str::to_owned)
        .ok_or_else(|| "NuGet lists no versions".into())
}

/// A version on NuGet newer than the metadata in use, once
/// `check_for_update` has heard back.
pub fn update() -> Option<String> {
    let latest = LATEST.lock().unwrap().clone()?.ok()?;
    let have = pick().map(|(v, _)| v).unwrap_or_default();
    (key(&latest) > key(&have)).then_some(latest)
}

/// Downloads `version` beside dlli.exe on a background thread; it is used
/// from the next lookup on. Watch `download_state`.
pub fn download(version: String) {
    {
        let mut d = DOWNLOAD.lock().unwrap();
        if matches!(*d, Download::Running(..)) {
            return;
        }
        *d = Download::Running(0, None);
    }
    std::thread::spawn(move || {
        let r = fetch(&version);
        let mut d = DOWNLOAD.lock().unwrap();
        *d = match r {
            Ok(()) => {
                // Index the new one on next use.
                *SLOTS.lock().unwrap() = [None, None];
                Download::Done
            }
            Err(e) => Download::Failed(e),
        };
    });
}

/// `url`'s body, counting the bytes in `state` as they come.
pub(super) fn get_counted(url: &str, state: &Mutex<Download>) -> Result<Vec<u8>, String> {
    let mut res = agent().get(url).call().map_err(|e| e.to_string())?;
    let total = res.body().content_length();
    let mut reader = res.body_mut().with_config().limit(200 << 20).reader();
    let mut pkg = Vec::with_capacity(total.unwrap_or(0) as usize);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        pkg.extend_from_slice(&buf[..n]);
        *state.lock().unwrap() = Download::Running(pkg.len() as u64, total);
    }
    Ok(pkg)
}

fn fetch(version: &str) -> Result<(), String> {
    let dest = path().ok_or("can't tell where dlli.exe is")?;
    let url = format!("{FLAT}/{PACKAGE}/{version}/{PACKAGE}.{version}.nupkg");
    let pkg = get_counted(&url, &DOWNLOAD)?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(pkg)).map_err(|e| e.to_string())?;
    let name = zip
        .file_names()
        .filter_map(Result::ok)
        .find(|n| n.ends_with(FILE))
        .map(|n| n.into_owned())
        .ok_or("the package has no Windows.Win32.winmd")?;
    let mut out = Vec::new();
    zip.by_name(&name)
        .map_err(|e| e.to_string())?
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    windows_metadata::reader::File::new(out.clone()).ok_or("the package's winmd doesn't read")?;
    // Written whole, then renamed, so a half-written file is never read.
    let tmp = dest.with_extension("winmd.part");
    std::fs::write(&tmp, &out).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    if let Some(v) = version_path() {
        std::fs::write(&v, version).map_err(|e| format!("{}: {e}", v.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built_in(ptr: u32) -> Option<Winmd> {
        if BUILT_IN.is_empty() {
            eprintln!("built without metadata; skipped");
            return None;
        }
        Some(Winmd::load(bytes(None).unwrap(), ptr).unwrap())
    }

    #[test]
    fn windows_functions_from_the_built_in_metadata() {
        let Some(w) = built_in(8) else { return };
        let mut db = TypeDb::with_prelude(8);

        let (s, note) = w
            .function(&mut db, "KERNEL32.dll", true, "GetComputerNameW")
            .expect("GetComputerNameW");
        assert_eq!(note, None);
        assert_eq!(s.conv, Conv::Stdcall);
        assert!(s.ret.is_alias("BOOL"));
        let names: Vec<_> = s.params.iter().map(|p| p.name.clone().unwrap()).collect();
        assert_eq!(names, ["lpBuffer", "nSize"]);
        // PWSTR is the prelude's, so it reads as a string buffer.
        assert!(s.params[0].ty.is_alias("PWSTR"));
        assert_eq!(s.params[1].ty, Type::ptr(Type::int(4, false)));
        // Directions, and the size the buffer's length is in.
        let s = Sig {
            name: "GetComputerNameW".into(),
            ..s
        };
        assert_eq!(
            db.prototype(&s),
            "BOOL __stdcall GetComputerNameW(_Out_writes_opt_(*nSize) PWSTR lpBuffer, _Inout_ unsigned int* nSize)"
        );
        let (s, _) = w
            .function(&mut db, "kernel32.dll", true, "ReadFile")
            .unwrap();
        let sal: Vec<String> = s.params.iter().map(|p| p.sal.spell(&s.params)).collect();
        assert_eq!(
            sal,
            [
                "_In_ ",
                "_Out_writes_bytes_opt_(nNumberOfBytesToRead) ",
                "",
                "_Out_opt_ ",
                "_Inout_opt_ "
            ]
        );

        // A struct the prelude already has is used as is.
        let (s, _) = w
            .function(&mut db, "kernel32.dll", true, "GetSystemTime")
            .unwrap();
        let st = s.params[0].ty.pointee().unwrap();
        assert_eq!(db.size_of(st), 16);

        // A struct only the metadata has, laid out from it.
        let (s, _) = w
            .function(&mut db, "user32.dll", true, "GetWindowPlacement")
            .unwrap();
        let wp = db.record(s.params[1].ty.pointee().unwrap()).unwrap();
        assert_eq!(wp.size, 44);

        // An input-only string is const, so it gets a text box, not a buffer.
        let (s, _) = w
            .function(&mut db, "kernel32.dll", true, "AddAtomW")
            .unwrap();
        assert!(s.params[0].ty.is_alias("PCWSTR"));
        let (s, _) = w
            .function(&mut db, "kernel32.dll", true, "GetSystemTime")
            .unwrap();
        assert!(!s.params[0].ty.pointee().unwrap().is_const());

        // wsprintfW is cdecl and variadic.
        let (s, _) = w
            .function(&mut db, "user32.dll", true, "wsprintfW")
            .unwrap();
        assert_eq!((s.conv, s.variadic), (Conv::Cdecl, true));

        // An API set entry counts for any DLL; another DLL's name only for
        // files in the Windows folder.
        assert!(
            w.function(&mut db, "mine.dll", false, "MessageBoxW")
                .is_none()
        );
        assert!(
            w.function(&mut db, "mine.dll", true, "MessageBoxW")
                .unwrap()
                .1
                .is_some()
        );
    }

    #[test]
    fn x86_structs_differ() {
        let Some(w) = built_in(4) else { return };
        let mut db = TypeDb::with_prelude(4);
        let (s, _) = w
            .function(&mut db, "user32.dll", true, "GetWindowPlacement")
            .unwrap();
        assert_eq!(db.size_of(s.params[1].ty.pointee().unwrap()), 44);
        let (s, _) = w
            .function(&mut db, "kernel32.dll", true, "CreateFileW")
            .unwrap();
        let sa = db.record(s.params[3].ty.pointee().unwrap()).unwrap();
        assert_eq!(sa.size, 12);
    }
}
