//! Microsoft's docs for the Win32 API (the `Microsoft.Windows.SDK.Win32Docs`
//! package): what a function does, each parameter, what it returns, and a
//! link to its page. dlli puts them in the headers it writes for Windows'
//! own DLLs, and shows them where a header has none.
//!
//! The build bundles the newest package, converted (`apidocs/convert.rs`).
//! When NuGet has a newer one later, dlli offers to download it; it goes
//! beside dlli.exe, converted the same way, and wins from then on.

mod convert;

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub use convert::Doc;
use convert::Index;

const PACKAGE: &str = "microsoft.windows.sdk.win32docs";
const FLAT: &str = "https://api.nuget.org/v3-flatcontainer";
const FILE: &str = "Win32Docs.bin";

/// The converted docs the build put in; empty when it had none.
static BUILT_IN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/apidocs.bin"));
static BUILT_IN_VERSION: &str = include_str!(concat!(env!("OUT_DIR"), "/apidocs.version"));

/// Downloaded docs beside dlli.exe, and their version.
fn path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(FILE)))
}

fn version_path() -> Option<PathBuf> {
    path().map(|p| p.with_extension("version"))
}

/// Numbers of `0.1.42-alpha`, for comparing.
fn key(v: &str) -> Vec<u64> {
    v.split(['.', '-']).map_while(|p| p.parse().ok()).collect()
}

fn downloaded() -> Option<(String, PathBuf)> {
    let p = path().filter(|p| p.is_file())?;
    let v = version_path()
        .and_then(|v| std::fs::read_to_string(v).ok())
        .unwrap_or_default();
    Some((v.trim().to_owned(), p))
}

/// The version dlli would use, newest first, and whether it's downloaded.
fn pick() -> Option<(String, bool)> {
    let built_in = (!BUILT_IN.is_empty()).then(|| BUILT_IN_VERSION.trim().to_owned());
    match (downloaded(), built_in) {
        (Some((d, _)), Some(b)) if key(&d) < key(&b) => Some((b, false)),
        (Some((d, _)), _) => Some((d, true)),
        (None, b) => b.map(|b| (b, false)),
    }
}

/// The version in use, if there are any docs.
pub fn version() -> Option<String> {
    pick().map(|(v, dl)| {
        if dl {
            format!("{v} (downloaded)")
        } else {
            format!("{v} (built in)")
        }
    })
}

/// The docs file in use, read: its bytes, index, where its blocks start,
/// and the blocks unpacked so far.
struct Loaded {
    file: Cow<'static, [u8]>,
    index: Index,
    start: usize,
    blocks: HashMap<usize, Arc<Vec<(String, Doc)>>>,
}

/// None until first asked; Some(None) when there are no docs.
static LOADED: Mutex<Option<Option<Loaded>>> = Mutex::new(None);

/// Blocks kept unpacked; past this they're dropped and unpacked again.
const KEEP: usize = 64;

fn load() -> Option<Loaded> {
    let (_, dl) = pick()?;
    let file = if dl {
        Cow::Owned(std::fs::read(downloaded()?.1).ok()?)
    } else {
        Cow::Borrowed(BUILT_IN)
    };
    let (index, start) = convert::index(&file).ok()?;
    Some(Loaded {
        file,
        index,
        start,
        blocks: HashMap::new(),
    })
}

/// The docs for `name` (a function, struct or constant), exactly as named.
/// Unpacks one small block the first time a name in it is asked for.
pub fn get(name: &str) -> Option<Doc> {
    let mut slot = LOADED.lock().unwrap();
    let l = slot.get_or_insert_with(load).as_mut()?;
    let i = l
        .index
        .firsts
        .partition_point(|f| f.as_str() <= name)
        .checked_sub(1)?;
    let block = match l.blocks.get(&i) {
        Some(b) => b.clone(),
        None => {
            let b = Arc::new(convert::block(&l.file, &l.index, l.start, i).ok()?);
            if l.blocks.len() >= KEEP {
                l.blocks.clear();
            }
            l.blocks.insert(i, b.clone());
            b
        }
    };
    let at = block.binary_search_by(|(n, _)| n.as_str().cmp(name)).ok()?;
    Some(block[at].1.clone())
}

/// The first paragraph of `s`.
fn first_para(s: &str) -> &str {
    s.split("\n\n").next().unwrap_or_default().trim()
}

/// A doc comment for a header, for function `name` with these parameters:
/// the description, a line for each parameter and the return value (their
/// first paragraph; the page has the rest) and the link. None when the
/// docs don't know it.
pub fn comment(name: &str, params: &[Option<String>]) -> Option<String> {
    let d = get(name)?;
    if d.desc.is_empty() && d.params.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = Vec::new();
    lines.extend(d.desc.split("\n\n").map(|p| p.replace('\n', " ")));
    let mut tagged = Vec::new();
    for p in params.iter().flatten() {
        if let Some((_, what)) = d.params.iter().find(|(n, _)| n == p) {
            let what = first_para(what).replace('\n', " ");
            if !what.is_empty() {
                tagged.push(format!("@param {p} {what}"));
            }
        }
    }
    let ret = first_para(&d.ret).replace('\n', " ");
    if !ret.is_empty() {
        tagged.push(format!("@return {ret}"));
    }
    if !d.link.is_empty() {
        tagged.push(format!("@see {}", d.link));
    }
    if !tagged.is_empty() {
        lines.push(String::new());
        lines.extend(tagged);
    }
    let mut out = String::from("/**\n");
    for l in lines {
        // The comment mustn't end early.
        let l = l.replace("*/", "* /");
        if l.is_empty() {
            out.push_str(" *\n");
        } else {
            out.push_str(&format!(" * {l}\n"));
        }
    }
    out.push_str(" */\n");
    Some(out)
}

// ---------------------------------------------------------------- updates

pub use super::winmd::Download;

static DOWNLOAD: Mutex<Download> = Mutex::new(Download::Idle);
static LATEST: Mutex<Option<Result<String, String>>> = Mutex::new(None);
static ASKED: std::sync::Once = std::sync::Once::new();

pub fn download_state() -> Download {
    DOWNLOAD.lock().unwrap().clone()
}

/// Asks NuGet, once per run and in the background, for its newest version.
pub fn check_for_update() {
    ASKED.call_once(|| {
        std::thread::spawn(|| {
            let r = super::winmd::latest_of(PACKAGE);
            *LATEST.lock().unwrap() = Some(r);
        });
    });
}

/// A version on NuGet newer than the docs in use, once `check_for_update`
/// has heard back.
pub fn update() -> Option<String> {
    let latest = LATEST.lock().unwrap().clone()?.ok()?;
    let have = pick().map(|(v, _)| v).unwrap_or_default();
    (key(&latest) > key(&have)).then_some(latest)
}

/// Downloads and converts `version` beside dlli.exe on a background
/// thread; it is used from the next lookup on. Watch `download_state`.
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
        *DOWNLOAD.lock().unwrap() = match r {
            Ok(()) => {
                *LOADED.lock().unwrap() = None;
                Download::Done
            }
            Err(e) => Download::Failed(e),
        };
    });
}

fn fetch(version: &str) -> Result<(), String> {
    let dest = path().ok_or("can't tell where dlli.exe is")?;
    let url = format!("{FLAT}/{PACKAGE}/{version}/{PACKAGE}.{version}.nupkg");
    let pkg = super::winmd::get_counted(&url, &DOWNLOAD)?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(pkg)).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    zip.by_name("apidocs.msgpack")
        .map_err(|e| e.to_string())?
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    let out = convert::convert(&raw)?;
    let tmp = dest.with_extension("part");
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

    #[test]
    fn windows_functions_have_their_docs() {
        if BUILT_IN.is_empty() {
            eprintln!("built without Win32 docs; skipped");
            return;
        }
        let d = get("CreateFileW").expect("CreateFileW");
        assert!(
            d.desc.starts_with("Creates or opens a file or I/O device."),
            "{}",
            d.desc
        );
        assert!(d.link.ends_with("nf-fileapi-createfilew"), "{}", d.link);
        let share = &d.params.iter().find(|(n, _)| n == "dwShareMode").unwrap().1;
        // Tags and the source's line breaks are gone.
        assert!(
            share.contains("CreateFile would fail and the GetLastError function would return ERROR_SHARING_VIOLATION."),
            "{share}"
        );
        assert!(get("NoSuchFunctionAnywhere").is_none());
        // The first and last names, at the edges of the index.
        let (ix, _) = convert::index(BUILT_IN).unwrap();
        assert!(get(&ix.firsts[0]).is_some());

        let c = comment("GetSystemMetrics", &[Some("nIndex".into())]).unwrap();
        assert!(
            c.starts_with("/**\n * Retrieves the specified system metric"),
            "{c}"
        );
        // Its only parameter doc gives the type, so it has no line.
        assert!(!c.contains("@param"), "{c}");
        assert!(c.contains(" * @return If the function succeeds"), "{c}");
        assert!(c.contains("@see https://learn.microsoft.com/"), "{c}");
        // As a header has it, the docs read back.
        let c = comment(
            "CreateFileW",
            &[Some("lpFileName".into()), Some("dwShareMode".into())],
        )
        .unwrap();
        let mut db = crate::ctype::TypeDb::with_prelude(8);
        let text = format!("{c}HANDLE CreateFileW(LPCWSTR lpFileName, DWORD dwShareMode);\n");
        crate::ctype::cparse::parse(&mut db, &text, crate::ctype::cparse::Mode::C).unwrap();
        let parsed = crate::ctype::doxy::split(&db.docs["CreateFileW"]);
        assert!(
            parsed.text.starts_with("Creates or opens a file"),
            "{}",
            parsed.text
        );
        assert!(parsed.param("dwShareMode").is_some(), "{parsed:?}");
        assert!(parsed.returns.is_some(), "{parsed:?}");
    }
}
