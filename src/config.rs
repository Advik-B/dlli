//! Portable settings: one human-readable `dlli.toml` next to the executable,
//! nothing in AppData or the registry. dlli writes it when a setting changes and
//! reads it again when you edit it by hand while dlli runs.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Deserializer, Serialize};
use toml_edit::{DocumentMut, Item, Table, Value};

use crate::panels::PanelId;
use crate::render::Renderer;
use crate::tui::dock::{Floating, Layout, Region};
use crate::tui::theme::Theme;

pub const FILE_NAME: &str = "dlli.toml";
pub const RECENT_MAX: usize = 8;

const HEADER: &str = "\
# dlli settings. dlli keeps this file next to dlli.exe and nowhere else.
# It updates only the values you change in the app (your comments and
# layout here stay), and picks up edits you make while it runs.
# Keys that are missing take their defaults.
#
# theme           \"dark\", \"light\" or \"phosphor\"
# renderer        what draws the windows: \"auto\", \"dx12\", \"vulkan\", \"gl\"
#                 or \"cpu\"; try another if text tears or flickers. Applies
#                 the next time dlli starts
# ligatures       join -> == != in names (hex, offsets and strings never do)
# menu_icons      icons beside menu items
# powerline       powerline arrows between the status bar's segments
# demangle        show C++ names as they were declared
# reduced_motion  no animation
# help            the key help line under the status bar
# tour_done       the first-run tour was seen; false shows it again
# isolate_previews
#                 open live dialog previews in a process of their own, so
#                 one that hangs or crashes can't take dlli down with it
# floats_stay     floating panels stay on screen when dlli is minimised
# call_timeout    seconds a called function may run before it is stopped
#                 (0: no limit)
# script_timeout  seconds a script may run before it is stopped (0: no limit)
# editor          how 'open ↗' opens a declarations file or script in another
#                 editor: a command with {file}, {line} and {col} in it, as
#                 \"code -g {file}:{line}:{col}\" or \"notepad++ -n{line} {file}\"
#                 (empty: whatever Windows opens the file with)
# recent          files opened lately, newest first (up to 8)
# [window]        where the window was: position and size in points
# [call_window]   where the Call window was, the same way
# [call_layout]   the Call window's side bar (`side`, in columns) and
#                 panel (`panel`, in rows), and whether each shows
# [layout.*]      the dock: panels in each region, the front tab (`active`,
#                 counting from 0) and the size in cells (columns or rows).
#                 Panels: structure dependencies overview headers sections
#                 exports imports resources hex details strings log
# [[layout.floating]]
#                 a floating panel: `panel`, where it is (`x`, `y`, in cells
#                 from the dock's top left; it may sit outside dlli's window),
#                 its size (`cols`, `rows`) and whether it's `collapsed`

";

/// The Call window's side bar and bottom panel: their size in cells, and
/// whether they show.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CallLayout {
    pub side: u16,
    pub side_shown: bool,
    pub panel: u16,
    pub panel_shown: bool,
}

impl Default for CallLayout {
    fn default() -> Self {
        Self {
            side: 34,
            side_shown: true,
            panel: 12,
            panel_shown: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    #[serde(default)]
    pub maximized: bool,
}

/// Plain values come first: TOML wants them before the tables.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// What draws the windows; read once, as dlli starts.
    pub renderer: Renderer,
    pub ligatures: bool,
    pub menu_icons: bool,
    pub powerline: bool,
    pub demangle: bool,
    pub reduced_motion: bool,
    pub help: bool,
    /// The first-run tour was seen (or skipped).
    pub tour_done: bool,
    /// Live dialog previews each run in a dlli process of their own.
    pub isolate_previews: bool,
    /// Floating panels stay on screen when dlli's window is minimised.
    pub floats_stay: bool,
    /// Seconds a called function may run; 0 for no limit.
    pub call_timeout: u64,
    /// Seconds a script may run; 0 for no limit.
    pub script_timeout: u64,
    /// The outside editor's command; empty for the Windows default.
    pub editor: String,
    pub recent: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
    /// Where the Call window was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_window: Option<Window>,
    pub call_layout: CallLayout,
    #[serde(deserialize_with = "partial_layout")]
    pub layout: Layout<PanelId>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            renderer: Renderer::Auto,
            ligatures: true,
            menu_icons: true,
            powerline: true,
            demangle: true,
            reduced_motion: false,
            help: true,
            tour_done: false,
            isolate_previews: true,
            floats_stay: true,
            call_timeout: 10,
            script_timeout: 0,
            editor: String::new(),
            recent: Vec::new(),
            window: None,
            call_window: None,
            call_layout: CallLayout::default(),
            layout: default_layout(),
        }
    }
}

/// The settings as TOML for System info: no header, and the recent files
/// only counted, since their paths are the user's business.
pub fn settings_text(s: &Settings) -> Option<String> {
    let mut s = s.clone();
    let n = std::mem::take(&mut s.recent).len();
    let text = toml::to_string_pretty(&s).ok()?;
    Some(text.replacen(
        "recent = []",
        &format!("recent = []  # {n} files, not listed"),
        1,
    ))
}

pub fn default_layout() -> Layout<PanelId> {
    use PanelId::*;
    Layout {
        left: Region::new(vec![Structure, Dependencies], 26),
        center: Region::new(
            vec![
                Overview, Headers, Sections, Exports, Imports, Resources, Hex,
            ],
            0,
        ),
        right: Region::new(vec![Details], 30),
        bottom: Region::new(vec![Strings, Log], 8),
        floating: Vec::new(),
    }
}

/// `dlli.toml` beside the running executable.
pub fn default_path() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join(FILE_NAME))
}

pub fn to_text(s: &Settings) -> String {
    let body = toml::to_string_pretty(s).unwrap_or_default();
    format!("{HEADER}{body}")
}

/// Writes `s` into an existing file's text, touching only values that changed:
/// comments, key order and formatting written by hand stay as they were.
/// Text that isn't TOML at all is replaced by a fresh file.
pub fn update_text(old: &str, s: &Settings) -> String {
    let (Ok(mut doc), Ok(new)) = (old.parse::<DocumentMut>(), toml_edit::ser::to_document(s))
    else {
        return to_text(s);
    };
    let mut new = new.as_table().clone();
    expand(&mut new);
    merge(doc.as_table_mut(), &new);
    doc.to_string()
}

/// The serializer writes structs as `{ inline }` tables; the file uses `[sections]`.
fn expand(t: &mut Table) {
    for (_, item) in t.iter_mut() {
        if let Item::Value(Value::InlineTable(it)) = item {
            let mut sub = std::mem::take(it).into_table();
            expand(&mut sub);
            // `[layout]` only holds other tables (and `floating`): no empty header for it.
            sub.set_implicit(true);
            *item = Item::Table(sub);
        }
    }
}

fn merge(old: &mut Table, new: &Table) {
    let gone: Vec<String> = old
        .iter()
        .map(|(k, _)| k.to_owned())
        .filter(|k| !new.contains_key(k))
        .collect();
    for k in gone {
        old.remove(&k);
    }
    for (k, nv) in new.iter() {
        match (old.get_mut(k), nv) {
            (Some(Item::Table(ot)), Item::Table(nt)) => merge(ot, nt),
            (Some(Item::Value(ov)), Item::Value(nv)) => {
                if !same(ov, nv) {
                    // Keep the comment and spacing around the value; replace the value.
                    let decor = ov.decor().clone();
                    *ov = nv.clone();
                    *ov.decor_mut() = decor;
                }
            }
            // An inline table where we write a table, or the other way round.
            (Some(Item::Value(Value::InlineTable(ot))), Item::Table(nt)) => {
                let mut t = ot.clone().into_table();
                merge(&mut t, nt);
                *old.get_mut(k).expect("just matched") =
                    Item::Value(Value::InlineTable(t.into_inline_table()));
            }
            (Some(slot), nv) => {
                if slot.to_string() != nv.to_string() {
                    *slot = nv.clone();
                }
            }
            (None, nv) => {
                old.insert(k, nv.clone());
            }
        }
    }
}

/// Equal as data, whatever the formatting (`[1,2]` and a multi-line `[ 1, 2, ]`).
fn same(a: &Value, b: &Value) -> bool {
    let parse = |v: &Value| {
        format!("v = {}", v.to_string().trim())
            .parse::<toml::Table>()
            .ok()
    };
    match (parse(a), parse(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

pub fn from_text(text: &str) -> Result<Settings, String> {
    toml::from_str::<Settings>(text)
        .map(sanitize)
        .map_err(|e| e.message().to_owned() + &line_of(text, e.span()))
}

fn line_of(text: &str, span: Option<std::ops::Range<usize>>) -> String {
    span.map(|r| {
        format!(
            " (line {})",
            text[..r.start.min(text.len())].lines().count().max(1)
        )
    })
    .unwrap_or_default()
}

/// Hand edits can say anything: keep every panel exactly once, and sizes sane.
fn sanitize(mut s: Settings) -> Settings {
    let mut seen = Vec::new();
    let l = &mut s.layout;
    for r in [&mut l.left, &mut l.center, &mut l.right, &mut l.bottom] {
        r.panels.retain(|p| {
            let fresh = !seen.contains(p);
            seen.push(*p);
            fresh
        });
        r.active = r.active.min(r.panels.len().saturating_sub(1));
    }
    l.floating.retain(|f| {
        let fresh = !seen.contains(&f.panel);
        seen.push(f.panel);
        fresh
    });
    if !seen.contains(&PanelId::Overview) {
        l.center.panels.insert(0, PanelId::Overview);
    }
    l.left.size = l.left.size.clamp(8, 200);
    l.right.size = l.right.size.clamp(8, 200);
    l.bottom.size = l.bottom.size.clamp(4, 100);
    // Floats of a size dlli would make, somewhere it could put them.
    for f in &mut l.floating {
        f.cols = f.cols.clamp(20, 400);
        f.rows = f.rows.clamp(4, 200);
        f.x = f.x.clamp(-2000, 2000);
        f.y = f.y.clamp(-1000, 1000);
    }
    s.recent.truncate(RECENT_MAX);
    s.window = s
        .window
        .filter(|w| w.width >= 200 && w.height >= 150 && w.x.abs() < 30_000 && w.y.abs() < 30_000);
    s
}

/// What happened to the file since the last look.
pub enum Event {
    /// Edited by hand: here are the new settings.
    Reloaded(Box<Settings>),
    /// A problem worth saying out loud (once).
    Problem(String),
}

pub struct Config {
    pub path: Option<PathBuf>,
    /// What the file says now, as settings: we write only when the app's differ.
    saved: Settings,
    mtime: Option<SystemTime>,
    /// The file on disk doesn't parse: keep it until the app has something to write.
    broken: bool,
    /// No file yet: write one on the first tick.
    dirty: bool,
    last_check: f64,
    pub error: Option<String>,
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

impl Config {
    /// Reads `dlli.toml` (or starts from defaults). The string is a problem to report.
    pub fn load() -> (Self, Settings, Option<String>) {
        let path = default_path();
        let mut problem = None;
        let mut broken = false;
        let s = match path.as_deref().map(std::fs::read_to_string) {
            Some(Ok(text)) => match from_text(&text) {
                Ok(s) => s,
                Err(e) => {
                    broken = true;
                    problem = Some(format!("{FILE_NAME} has an error, using defaults: {e}"));
                    Settings::default()
                }
            },
            Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Some(Err(e)) => {
                problem = Some(format!("can't read {FILE_NAME}: {e}"));
                Settings::default()
            }
            None => {
                problem = Some("can't tell where dlli.exe is, so settings won't be saved".into());
                Settings::default()
            }
        };
        let mtime = path.as_deref().and_then(mtime);
        // A missing file is written straight away, so a fresh copy shows its settings.
        let dirty = mtime.is_none();
        (
            Self {
                path,
                saved: s.clone(),
                dirty,
                mtime,
                broken,
                last_check: f64::NEG_INFINITY,
                error: None,
            },
            s,
            problem,
        )
    }

    /// Call every frame. At most once a second (or now, with `force`) it picks up
    /// hand edits and writes the app's settings if they changed.
    pub fn tick(&mut self, now: f64, s: &Settings, force: bool) -> Option<Event> {
        if !force && now - self.last_check < 1.0 {
            return None;
        }
        self.last_check = now;
        let path = self.path.clone()?;

        // Edited by hand?
        let m = mtime(&path);
        if m.is_some() && m != self.mtime {
            self.mtime = m;
            if let Ok(text) = std::fs::read_to_string(&path) {
                match from_text(&text) {
                    Ok(new) => {
                        self.broken = false;
                        self.saved = new.clone();
                        if new != *s {
                            return Some(Event::Reloaded(Box::new(new)));
                        }
                        return None;
                    }
                    Err(e) => {
                        self.broken = true;
                        return self.problem(format!(
                            "{FILE_NAME} has an error, keeping the current settings: {e}"
                        ));
                    }
                }
            }
        }

        if *s == self.saved && !self.dirty {
            return None;
        }
        if self.broken {
            // Don't lose a hand edit with a typo in it: set it aside first.
            let _ = std::fs::copy(&path, path.with_extension("toml.broken"));
            self.broken = false;
        }
        // Edit the file in place, so comments and layout written by hand survive.
        let text = match std::fs::read_to_string(&path) {
            Ok(old) => update_text(&old, s),
            Err(_) => to_text(s),
        };
        match std::fs::write(&path, text) {
            Ok(()) => {
                self.saved = s.clone();
                self.dirty = false;
                self.mtime = mtime(&path);
                self.error = None;
                None
            }
            Err(e) => self.problem(format!("can't save {}: {e}", path.display())),
        }
    }

    fn problem(&mut self, msg: String) -> Option<Event> {
        if self.error.as_ref() == Some(&msg) {
            return None;
        }
        self.error = Some(msg.clone());
        Some(Event::Problem(msg))
    }
}

/// A panel's name in the file. One this dlli doesn't have (`call`, from
/// before Call got a window of its own) reads as None and is dropped.
struct Known(Option<PanelId>);

impl<'de> Deserialize<'de> for Known {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::IntoDeserializer;
        let name = String::deserialize(d)?;
        let de: serde::de::value::StrDeserializer<'_, serde::de::value::Error> =
            name.as_str().into_deserializer();
        Ok(Known(PanelId::deserialize(de).ok()))
    }
}

/// `[layout]` in the file may name only some regions; the rest keep their defaults.
fn partial_layout<'de, D: Deserializer<'de>>(d: D) -> Result<Layout<PanelId>, D::Error> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Partial {
        left: Option<Region<Known>>,
        right: Option<Region<Known>>,
        bottom: Option<Region<Known>>,
        center: Option<Region<Known>>,
        floating: Option<Vec<Floating<Known>>>,
    }
    let known = |r: Region<Known>| Region {
        panels: r.panels.into_iter().filter_map(|k| k.0).collect(),
        active: r.active,
        size: r.size,
    };
    let p = Partial::deserialize(d)?;
    let def = default_layout();
    Ok(Layout {
        left: p.left.map_or(def.left, known),
        right: p.right.map_or(def.right, known),
        bottom: p.bottom.map_or(def.bottom, known),
        center: p.center.map_or(def.center, known),
        floating: p
            .floating
            .unwrap_or_default()
            .into_iter()
            .filter_map(|f| {
                Some(Floating {
                    panel: f.panel.0?,
                    x: f.x,
                    y: f.y,
                    cols: f.cols,
                    rows: f.rows,
                    collapsed: f.collapsed,
                })
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_toml() {
        let mut s = Settings {
            theme: Theme::Phosphor,
            ligatures: false,
            recent: vec![PathBuf::from(r"C:\x\y.dll")],
            ..Settings::default()
        };
        s.window = Some(Window {
            x: 10,
            y: -20,
            width: 1200,
            height: 700,
            maximized: true,
        });
        let text = to_text(&s);
        assert!(text.contains("theme = \"phosphor\""), "{text}");
        assert!(text.contains("[window]"), "{text}");
        assert_eq!(from_text(&text).unwrap(), s);
    }

    #[test]
    fn saving_keeps_hand_written_comments_and_order() {
        let old = "\
# my notes: keep phosphor for demos
help = true   # I like the help line
theme = \"phosphor\"

recent = [
    'C:\\a.dll',
]

[window] # moved by dlli
x = 1
y = 2
width = 900
height = 600
";
        let mut s = from_text(old).unwrap();
        s.window.as_mut().unwrap().x = 50;
        s.ligatures = false;
        let new = update_text(old, &s);
        assert!(new.contains("# my notes: keep phosphor for demos"), "{new}");
        assert!(
            new.contains("help = true   # I like the help line"),
            "{new}"
        );
        assert!(new.contains("[window] # moved by dlli"), "{new}");
        // Unchanged values keep their own formatting; changed ones are replaced.
        assert!(new.contains("    'C:\\a.dll',\n]"), "{new}");
        assert!(new.contains("x = 50"), "{new}");
        assert!(
            new.find("help").unwrap() < new.find("theme").unwrap(),
            "{new}"
        );
        assert_eq!(from_text(&new).unwrap(), s);
    }

    #[test]
    fn saving_over_a_fresh_file_round_trips() {
        let s = Settings::default();
        let mut t = s.clone();
        t.theme = Theme::Light;
        t.layout.left.size = 40;
        let new = update_text(&to_text(&s), &t);
        assert!(new.starts_with("# dlli settings."), "{new}");
        assert_eq!(from_text(&new).unwrap(), t);
    }

    #[test]
    fn partial_files_fill_in_defaults() {
        let s = from_text("theme = \"light\"\n").unwrap();
        assert_eq!(s.theme, Theme::Light);
        assert_eq!(s.layout, default_layout());
        assert!(s.ligatures);
        assert!(s.menu_icons);
    }

    #[test]
    fn errors_name_the_line() {
        let e = from_text("help = true\ntheme = \"purple\"\n").unwrap_err();
        assert!(e.contains("line 2"), "{e}");
    }

    #[test]
    fn renderer_reads_and_writes() {
        assert_eq!(from_text("").unwrap().renderer, Renderer::Auto);
        let s = from_text("renderer = \"dx12\"\n").unwrap();
        assert_eq!(s.renderer, Renderer::Dx12);
        assert_eq!(from_text(&to_text(&s)).unwrap().renderer, Renderer::Dx12);
        let e = from_text("help = true\nrenderer = \"opengl\"\n").unwrap_err();
        assert!(e.contains("line 2"), "{e}");
    }

    #[test]
    fn hand_edits_cannot_lose_or_duplicate_panels() {
        let s = from_text("[layout.left]\npanels = [\"hex\", \"hex\"]\nactive = 9\nsize = 1\n")
            .unwrap();
        assert_eq!(s.layout.left.panels, vec![PanelId::Hex]);
        assert_eq!(s.layout.left.active, 0);
        assert_eq!(s.layout.left.size, 8);
        // Hex appears in the default center too, but only the first stays.
        assert!(!s.layout.center.panels.contains(&PanelId::Hex));
    }

    #[test]
    fn old_call_panel_is_dropped_from_the_layout() {
        let s = from_text(
            "[layout.bottom]\npanels = [\"strings\"]\n\
             [layout.center]\npanels = [\"overview\", \"call\", \"hex\"]\nactive = 1\n\
             [[layout.floating]]\npanel = \"call\"\nx = 1\ny = 1\ncols = 40\nrows = 10\n\
             [[layout.floating]]\npanel = \"log\"\nx = 2\ny = 2\ncols = 40\nrows = 10\n",
        )
        .unwrap();
        assert_eq!(
            s.layout.center.panels,
            vec![PanelId::Overview, PanelId::Hex]
        );
        assert_eq!(s.layout.floating.len(), 1);
        assert_eq!(s.layout.floating[0].panel, PanelId::Log);
    }

    #[test]
    fn call_window_round_trips() {
        let s = Settings {
            call_window: Some(Window {
                x: 5,
                y: 6,
                width: 900,
                height: 600,
                maximized: false,
            }),
            call_layout: CallLayout {
                side: 40,
                side_shown: false,
                panel: 9,
                panel_shown: true,
            },
            ..Settings::default()
        };
        let back = from_text(&to_text(&s)).unwrap();
        assert_eq!(back.call_window, s.call_window);
        assert_eq!(back.call_layout, s.call_layout);
        // Older files without it get the default.
        assert_eq!(from_text("").unwrap().call_layout, CallLayout::default());
    }
}

/// The `editor` command for a file and place, as a program and its
/// arguments: split the way Windows splits a command line, then `{file}`,
/// `{line}` and `{col}` filled in within each argument (so a path with
/// spaces stays one). The file goes on the end when no argument names
/// `{file}`. None when the setting is empty.
pub fn editor_command(cmd: &str, path: &Path, line: u32, col: u32) -> Option<Vec<String>> {
    let mut argv = winsplit::split(cmd.trim());
    if argv.is_empty() {
        return None;
    }
    let file = path.display().to_string();
    let mut named = false;
    for a in &mut argv {
        named |= a.contains("{file}");
        *a = a
            .replace("{file}", &file)
            .replace("{line}", &line.to_string())
            .replace("{col}", &col.to_string());
    }
    if !named {
        argv.push(file);
    }
    Some(argv)
}

/// Opens `path` at `line`:`col` (from 1) in the `editor` setting's editor,
/// or whatever Windows opens it with when that's empty. The program is
/// looked for on PATH as a shell would (`code` is `code.cmd`) and started
/// directly, not through `cmd`.
pub fn open_in_editor(cmd: &str, path: &Path, line: u32, col: u32) -> Result<(), String> {
    let mut c = match editor_command(cmd, path, line, col) {
        Some(argv) => {
            let program = which::which(&argv[0])
                .map_err(|_| format!("can't start {}: it isn't on PATH", argv[0]))?;
            let mut c = std::process::Command::new(&program);
            c.args(&argv[1..]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                // A .cmd runs in a console: don't flash one up.
                let batch = program.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat")
                });
                if batch {
                    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                    c.creation_flags(CREATE_NO_WINDOW);
                }
            }
            c
        }
        None => {
            let mut c = std::process::Command::new("explorer");
            c.arg(path);
            c
        }
    };
    c.spawn()
        .map(drop)
        .map_err(|e| format!("can't start {}: {e}", c.get_program().to_string_lossy()))
}

#[cfg(test)]
mod editor_tests {
    use super::*;

    #[test]
    fn fills_in_the_editor_command() {
        let p = Path::new(r"C:\my files\SDL2.dll.h");
        let v = |a: &[&str]| Some(a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            editor_command("code -g {file}:{line}:{col}", p, 12, 3),
            v(&["code", "-g", r"C:\my files\SDL2.dll.h:12:3"])
        );
        assert_eq!(
            editor_command(
                r#""C:\Program Files\Notepad++\notepad++.exe" -n{line}"#,
                p,
                7,
                1
            ),
            v(&[
                r"C:\Program Files\Notepad++\notepad++.exe",
                "-n7",
                r"C:\my files\SDL2.dll.h"
            ])
        );
        // Backslashes in a bare path stay as they are.
        assert_eq!(
            editor_command(r"C:\tools\ed.exe", p, 1, 1),
            v(&[r"C:\tools\ed.exe", r"C:\my files\SDL2.dll.h"])
        );
        assert_eq!(editor_command("  ", p, 1, 1), None);
    }
}
