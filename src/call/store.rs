//! What the Call window keeps between sessions, a file per module beside
//! dlli.exe: `calls/<file name>.toml`, with each export's last runs (their
//! arguments and what came back, as text) and its named presets.
//!
//! Arguments are kept with their C types spelled out. One goes back into
//! the form only while its type is still spelled the same and its value
//! still fits: the declarations may have changed since.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::args::{self, Args};
use crate::ctype::encode::Value;
use crate::ctype::{Sig, TypeDb};

/// Runs kept for each export.
pub const HISTORY_MAX: usize = 50;

/// One argument as it was given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    #[serde(default)]
    pub args: Vec<Saved>,
}

/// One run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub at: jiff::Timestamp,
    /// "success", "warning" or "error": how it went.
    pub level: String,
    /// What came back, as the results list shows it (without the time).
    pub result: String,
    #[serde(default)]
    pub args: Vec<Saved>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ForExport {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<Preset>,
    /// Newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct File {
    /// By export name, or `#ordinal` for one without a name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    export: BTreeMap<String, ForExport>,
}

/// One module's file, as read.
#[derive(Debug)]
pub struct Store {
    path: Option<PathBuf>,
    file: File,
    /// It was there and didn't read: it's left as it is, never overwritten.
    broken: bool,
}

/// `calls/<file name>.toml` beside dlli.exe.
pub fn path_for(module: &Path) -> Option<PathBuf> {
    let name = module.file_name()?;
    let dir = std::env::current_exe().ok()?.parent()?.join("calls");
    Some(dir.join(format!("{}.toml", name.to_string_lossy())))
}

impl Store {
    /// Reads the module's file. A missing file is an empty store; one that
    /// doesn't parse comes back with why, and won't be written.
    pub fn load(module: &Path) -> (Self, Option<String>) {
        Self::load_from(path_for(module))
    }

    fn load_from(path: Option<PathBuf>) -> (Self, Option<String>) {
        let mut store = Store {
            path,
            file: File::default(),
            broken: false,
        };
        let Some(p) = store.path.clone() else {
            return (store, None);
        };
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (store, None),
            Err(e) => {
                store.broken = true;
                return (store, Some(format!("can't read {}: {e}", p.display())));
            }
        };
        match toml::from_str::<File>(&text) {
            Ok(f) => {
                store.file = f;
                (store, None)
            }
            Err(e) => {
                store.broken = true;
                let why = format!(
                    "{} doesn't read, so runs and presets won't be saved to it: {}",
                    p.display(),
                    e.message()
                );
                (store, Some(why))
            }
        }
    }

    pub fn exports(&self) -> impl Iterator<Item = (&String, &ForExport)> {
        self.file.export.iter()
    }

    pub fn presets(&self, export: &str) -> &[Preset] {
        self.file
            .export
            .get(export)
            .map_or(&[], |e| e.presets.as_slice())
    }

    /// Adds a run, newest first, keeping the last [`HISTORY_MAX`].
    pub fn record(&mut self, export: &str, entry: Entry) {
        let h = &mut self
            .file
            .export
            .entry(export.to_owned())
            .or_default()
            .history;
        h.insert(0, entry);
        h.truncate(HISTORY_MAX);
    }

    /// Forgets every export's runs; presets stay.
    pub fn clear_history(&mut self) {
        for e in self.file.export.values_mut() {
            e.history.clear();
        }
        self.file
            .export
            .retain(|_, e| !e.presets.is_empty() || !e.history.is_empty());
    }

    /// Keeps `args` as preset `name`, in place of one of that name.
    pub fn set_preset(&mut self, export: &str, name: &str, args: Vec<Saved>) {
        let ps = &mut self
            .file
            .export
            .entry(export.to_owned())
            .or_default()
            .presets;
        let p = Preset {
            name: name.to_owned(),
            args,
        };
        match ps.iter_mut().find(|p| p.name == name) {
            Some(old) => *old = p,
            None => ps.push(p),
        }
    }

    pub fn forget_preset(&mut self, export: &str, name: &str) {
        if let Some(e) = self.file.export.get_mut(export) {
            e.presets.retain(|p| p.name != name);
            if e.presets.is_empty() && e.history.is_empty() {
                self.file.export.remove(export);
            }
        }
    }

    /// Writes the file (and its folder). Nothing is written for a file that
    /// didn't read.
    pub fn save(&self) -> Result<(), String> {
        let Some(p) = &self.path else {
            return Err("can't find dlli.exe's folder".into());
        };
        if self.broken {
            return Err(format!(
                "{} didn't read, so it's left as it was",
                p.display()
            ));
        }
        // Nothing left to keep: no file rather than an empty one.
        if self.file.export.is_empty() {
            return match std::fs::remove_file(p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    Err(format!("can't remove {}: {e}", p.display()))
                }
                _ => Ok(()),
            };
        }
        let text = render(&self.file)?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("can't make {}: {e}", dir.display()))?;
        }
        std::fs::write(p, text).map_err(|e| format!("can't write {}: {e}", p.display()))
    }
}

/// The file as TOML: a section per run and preset, and in it an argument a
/// line, `{ name = "flags", type = "Uint32", value = { Int = 32 } }`,
/// rather than a section for each argument and each part of its value.
fn render(file: &File) -> Result<String, String> {
    use toml_edit::{DocumentMut, Item};
    let pretty = toml_edit::ser::to_string_pretty(file).map_err(|e| e.to_string())?;
    let mut doc: DocumentMut = pretty.parse().map_err(|e| format!("{e}"))?;
    let exports = doc
        .get_mut("export")
        .and_then(Item::as_table_like_mut)
        .into_iter()
        .flat_map(|t| t.iter_mut().map(|(_, e)| e));
    for e in exports {
        let Some(e) = e.as_table_like_mut() else {
            continue;
        };
        for key in ["presets", "history"] {
            let Some(runs) = e.get_mut(key).and_then(Item::as_array_of_tables_mut) else {
                continue;
            };
            for run in runs.iter_mut() {
                // Inserted again, so the key is spaced as a key, not a header.
                let Some(args) = run.remove("args") else {
                    continue;
                };
                let mut v = match args.into_value() {
                    Ok(v) => v,
                    Err(item) => {
                        run.insert("args", item);
                        continue;
                    }
                };
                if let Some(a) = v.as_array_mut() {
                    a.fmt();
                    for el in a.iter_mut() {
                        el.decor_mut().set_prefix("\n    ");
                    }
                    a.set_trailing("\n");
                    a.set_trailing_comma(true);
                }
                run.insert("args", Item::Value(v));
            }
        }
    }
    Ok(doc.to_string())
}

/// The arguments as they're kept: name, C type, value.
pub fn to_saved(db: &TypeDb, names: &[String], args: &Args) -> Vec<Saved> {
    args.iter()
        .enumerate()
        .map(|(k, (ty, v))| Saved {
            name: names
                .get(k)
                .cloned()
                .unwrap_or_else(|| format!("arg{}", k + 1)),
            ty: db.spell(ty, ""),
            value: v.clone(),
        })
        .collect()
}

/// Puts kept arguments back into `args`: each declared one whose type is
/// spelled the same and whose value fits, then any extra `...` arguments a
/// variadic function can take. Says how many of those kept didn't fit.
pub fn restore(db: &mut Arc<TypeDb>, sig: &Sig, args: &mut Args, saved: &[Saved]) -> usize {
    let declared = sig.params.len().min(args.len());
    args.truncate(declared);
    let mut missed = 0;
    for (k, s) in saved.iter().enumerate() {
        if k < declared {
            let (ty, v) = &mut args[k];
            if db.spell(ty, "") == s.ty && args::fits(db, ty, &s.value) {
                *v = s.value.clone();
            } else {
                missed += 1;
            }
            continue;
        }
        if !sig.variadic {
            missed += 1;
            continue;
        }
        match super::extra_type(db, &s.ty) {
            Ok(ty) if args::fits(db, &ty, &s.value) => args.push((ty, s.value.clone())),
            _ => missed += 1,
        }
    }
    missed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctype::encode::Pointer;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dlli-calls-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("calls").join("x.dll.toml")
    }

    fn entry(n: i64) -> Entry {
        Entry {
            at: jiff::Timestamp::from_second(1_765_000_000 + n).unwrap(),
            level: "success".into(),
            result: format!("f → {n}\n  GetLastError  0"),
            args: vec![
                Saved {
                    name: "n".into(),
                    ty: "int".into(),
                    value: Value::Int(n),
                },
                Saved {
                    name: "p".into(),
                    ty: "void *".into(),
                    value: Value::Ptr(Pointer::Addr(u64::MAX - 1)),
                },
                Saved {
                    name: "r".into(),
                    ty: "RECT *".into(),
                    value: Value::Ptr(Pointer::To(Box::new(Value::Record(vec![
                        Value::Int(-1),
                        Value::Float(0.5),
                        Value::Text("hi \"there\"".into()),
                    ])))),
                },
            ],
        }
    }

    #[test]
    fn saves_and_reads_back() {
        let path = temp("round");
        let (mut s, err) = Store::load_from(Some(path.clone()));
        assert!(err.is_none());
        for n in 0..(HISTORY_MAX as i64 + 5) {
            s.record("f", entry(n));
        }
        s.set_preset("f", "big", entry(7).args);
        s.set_preset("#3", "none", vec![]);
        s.save().unwrap();
        let (back, err) = Store::load_from(Some(path.clone()));
        assert!(err.is_none(), "{err:?}");
        assert_eq!(back.file, s.file);
        // An argument a line.
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(
                "\nargs = [\n    { name = \"n\", type = \"int\", value = { Int = 54 } },\n"
            ),
            "{text}"
        );
        let h = &back.file.export["f"].history;
        assert_eq!(h.len(), HISTORY_MAX);
        // Newest first.
        assert_eq!(h[0].args[0].value, Value::Int(HISTORY_MAX as i64 + 4));
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn a_file_that_does_not_read_is_left_alone() {
        let path = temp("broken");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "this is [not toml").unwrap();
        let (mut s, err) = Store::load_from(Some(path.clone()));
        assert!(err.is_some());
        s.record("f", entry(1));
        assert!(s.save().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "this is [not toml");
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn presets_replace_and_go() {
        let (mut s, _) = Store::load_from(None);
        s.set_preset("f", "a", entry(1).args);
        s.set_preset("f", "a", entry(2).args);
        s.set_preset("f", "b", vec![]);
        assert_eq!(s.presets("f").len(), 2);
        assert_eq!(s.presets("f")[0].args[0].value, Value::Int(2));
        s.forget_preset("f", "a");
        s.forget_preset("f", "b");
        assert!(s.file.export.is_empty());
        assert!(s.save().is_err(), "no folder to save in");
    }

    #[test]
    fn an_emptied_store_leaves_no_file() {
        let path = temp("emptied");
        let (mut s, _) = Store::load_from(Some(path.clone()));
        s.record("f", entry(1));
        s.save().unwrap();
        assert!(path.exists());
        s.clear_history();
        s.save().unwrap();
        assert!(!path.exists());
        // And again, with no file there.
        s.save().unwrap();
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }
}
