//! Finds the DLLs a module loads, the way the Windows loader would look for them,
//! and reads their imports lazily on worker threads.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    File(PathBuf),
    /// `api-ms-*` / `ext-ms-*`: a virtual name the loader maps through the API set schema.
    ApiSet,
    Missing,
}

#[derive(Clone, Debug)]
pub struct Dep {
    pub name: String,
    pub delay: bool,
    pub resolved: Resolved,
}

/// Where the loader looks, in order (SafeDllSearchMode, no manifest redirection).
#[derive(Clone, Debug)]
pub struct SearchPath {
    pub dirs: Vec<PathBuf>,
}

/// `%SystemRoot%`, usually `C:\Windows`.
pub fn windows_dir() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

/// Where Windows keeps its 64-bit (`is64`) or 32-bit DLLs, as this process
/// reaches them. A 32-bit process reaches the 64-bit folder by its alias,
/// Sysnative (see `native`); 32-bit Windows has only System32.
pub fn system_dir(is64: bool) -> PathBuf {
    let host64 = cfg!(target_pointer_width = "64");
    let sys = match (is64, host64) {
        (true, true) => "System32",
        (true, false) => "Sysnative",
        (false, true) => "SysWOW64",
        (false, false) if wow64() => "SysWOW64",
        (false, false) => "System32",
    };
    windows_dir().join(sys)
}

/// A 32-bit process on 64-bit Windows: the only kind that sees Sysnative.
fn wow64() -> bool {
    static WOW64: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WOW64.get_or_init(|| {
        cfg!(target_pointer_width = "32") && windows_dir().join("Sysnative").is_dir()
    })
}

/// The path this process should read `p` by. A 32-bit process asking for
/// anything in System32 is handed SysWOW64's copy instead; Sysnative reaches
/// the real one. `p` itself stays what the user opened: a 64-bit helper
/// needs it as it is. Outside System32 it's unchanged. A 64-bit build has
/// no Sysnative: a path through it (from a 32-bit dlli handing its call
/// over) means System32.
pub fn native(p: &Path) -> PathBuf {
    if cfg!(target_pointer_width = "64") {
        return shown(p);
    }
    let windows = windows_dir();
    let mut rest = p.components();
    for want in windows.join("System32").components() {
        match rest.next() {
            Some(c) if c.as_os_str().eq_ignore_ascii_case(want.as_os_str()) => {}
            _ => return p.to_owned(),
        }
    }
    if !wow64() {
        return p.to_owned();
    }
    windows.join("Sysnative").join(rest.as_path())
}

/// The name for a path `native` gave: Sysnative back to System32, the name
/// every other program (and a 64-bit helper) knows it by.
pub fn shown(p: &Path) -> PathBuf {
    let windows = windows_dir();
    let mut rest = p.components();
    for want in windows.join("Sysnative").components() {
        match rest.next() {
            Some(c) if c.as_os_str().eq_ignore_ascii_case(want.as_os_str()) => {}
            _ => return p.to_owned(),
        }
    }
    windows.join("System32").join(rest.as_path())
}

impl SearchPath {
    /// For a module at `path`, `is64` picks System32 or SysWOW64.
    pub fn for_module(path: &Path, is64: bool) -> Self {
        let mut dirs = Vec::new();
        if let Some(dir) = path.parent() {
            dirs.push(dir.to_owned());
        }
        let windows = windows_dir();
        dirs.push(system_dir(is64));
        dirs.push(windows.join("System"));
        dirs.push(windows.clone());
        if let Some(path_var) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&path_var));
        }
        dirs.dedup();
        Self { dirs }
    }

    pub fn resolve(&self, name: &str) -> Resolved {
        if is_api_set(name) {
            return Resolved::ApiSet;
        }
        for dir in &self.dirs {
            let p = dir.join(name);
            if native(&p).is_file() {
                return Resolved::File(p);
            }
        }
        Resolved::Missing
    }
}

pub fn is_api_set(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("api-ms-") || n.starts_with("ext-ms-")
}

/// True when `path` already appears among the ancestors (a cycle in the tree).
pub fn is_cycle(ancestors: &[PathBuf], path: &Path) -> bool {
    ancestors.iter().any(|a| same_file(a, path))
}

fn same_file(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

/// Reads only the import names of a module. Cheaper than a full parse.
pub fn imports_of(path: &Path, search: &SearchPath) -> Result<Vec<Dep>, String> {
    let bytes = std::fs::read(native(path)).map_err(|e| e.to_string())?;
    let doc = super::parse::parse(path, bytes.into()).map_err(|e| e.to_string())?;
    let mut seen = std::collections::HashSet::new();
    Ok(doc
        .imports
        .iter()
        .filter(|m| seen.insert(m.name.to_ascii_lowercase()))
        .map(|m| Dep {
            name: m.name.clone(),
            delay: m.delay,
            resolved: search.resolve(&m.name),
        })
        .collect())
}

#[derive(Clone, Debug)]
pub enum Children {
    Loading,
    Ready(Vec<Dep>),
    Failed(String),
}

/// Lazily loaded dependency lists, keyed by lowercased path.
#[derive(Clone)]
pub struct DepCache {
    search: Arc<SearchPath>,
    map: Arc<Mutex<HashMap<String, Children>>>,
}

impl DepCache {
    pub fn new(search: SearchPath) -> Self {
        Self {
            search: Arc::new(search),
            map: Default::default(),
        }
    }

    /// Children of `path`, starting a worker the first time it is asked.
    /// `wake` is called when the worker is done (repaint).
    pub fn children(&self, path: &Path, wake: impl FnOnce() + Send + 'static) -> Children {
        let key = path.to_string_lossy().to_ascii_lowercase();
        let mut map = self.map.lock().unwrap();
        if let Some(c) = map.get(&key) {
            return c.clone();
        }
        map.insert(key.clone(), Children::Loading);
        drop(map);

        let me = self.clone();
        let path = path.to_owned();
        std::thread::spawn(move || {
            let result = match imports_of(&path, &me.search) {
                Ok(deps) => Children::Ready(deps),
                Err(e) => Children::Failed(e),
            };
            me.map.lock().unwrap().insert(key, result);
            wake();
        });
        Children::Loading
    }

    /// Seeds the root's list from an already parsed document.
    pub fn seed(&self, path: &Path, deps: Vec<Dep>) {
        let key = path.to_string_lossy().to_ascii_lowercase();
        self.map.lock().unwrap().insert(key, Children::Ready(deps));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_sets() {
        assert!(is_api_set("api-ms-win-core-file-l1-1-0.dll"));
        assert!(is_api_set("EXT-MS-win-foo.dll"));
        assert!(!is_api_set("kernel32.dll"));
    }

    #[test]
    fn cycles() {
        let anc = vec![PathBuf::from(r"C:\Windows\System32\KERNEL32.dll")];
        assert!(is_cycle(
            &anc,
            Path::new(r"c:\windows\system32\kernel32.dll")
        ));
        assert!(!is_cycle(&anc, Path::new(r"c:\windows\system32\ntdll.dll")));
    }

    /// System32 means the real one, in a 32-bit build too.
    #[cfg(windows)]
    #[test]
    fn system32_is_the_real_one() {
        let k32 = windows_dir().join("system32").join("kernel32.dll");
        let n = native(&k32);
        if cfg!(target_pointer_width = "64") {
            assert_eq!(n, k32);
            // A 32-bit dlli's path, handed over to this one.
            assert_eq!(
                native(&windows_dir().join("Sysnative").join("kernel32.dll")),
                windows_dir().join("System32").join("kernel32.dll")
            );
        } else {
            assert_eq!(n, windows_dir().join("Sysnative").join("kernel32.dll"));
        }
        let elsewhere = Path::new(r"C:\elsewhere\System32\x.dll");
        assert_eq!(native(elsewhere), elsewhere);
        // And back, for what the Open dialog picks there.
        let real = windows_dir().join("System32").join("kernel32.dll");
        assert_eq!(shown(&native(&real)), real);
        assert_eq!(
            shown(&windows_dir().join("sysnative").join("x.dll")),
            windows_dir().join("System32").join("x.dll")
        );
        assert_eq!(shown(elsewhere), elsewhere);
        assert!(crate::pe::parse::load(&k32).unwrap().is64);
    }

    #[cfg(windows)]
    #[test]
    fn finds_system_dlls() {
        let search = SearchPath::for_module(Path::new(r"C:\nowhere\app.dll"), true);
        match search.resolve("kernel32.dll") {
            // The 64-bit one, also from a 32-bit build.
            Resolved::File(p) => assert_eq!(p, system_dir(true).join("kernel32.dll")),
            other => panic!("{other:?}"),
        }
        assert_eq!(search.resolve("no-such-module-1234.dll"), Resolved::Missing);
    }
}
