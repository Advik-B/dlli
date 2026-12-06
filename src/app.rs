//! The app: one open file, the dock of panels around it, and the chrome.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use egui::{Context, Key, KeyboardShortcut, Modifiers, Pos2, Rect, Ui, Vec2, ViewportCommand};

use crate::call::{self, CallView};
use crate::config::{self, Config, Event, RECENT_MAX, Settings, default_layout};
use crate::panels::{self, Cx, LogLine, Nav, PanelId, Sel, Views};
use crate::pe::PeDoc;
use crate::pe::deps::{Dep, DepCache, SearchPath};
use crate::tui::dock::{self, BodyOut, Panel};
use crate::tui::grid::{CH, CW, Ink, Term, truncate};
use crate::tui::icons;
use crate::tui::input::input;
use crate::tui::list::{ListOpts, ListState, list};
use crate::tui::menubar::{Item, Menu};
use crate::tui::palette::{Command, PaletteState, palette};
use crate::tui::statusbar::{self, Seg, help, statusbar};
use crate::tui::theme::{self, Theme, pal};
use crate::tui::titlebar::{self, titlebar};
use crate::tui::widgets::{Level, Toasts, dialog, empty_state};
use crate::tui::{fonts, gridlint, motion};

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Open,
    OpenRecent(usize),
    ClearRecent,
    Close,
    Quit,
    Show(PanelId),
    ResetLayout,
    Theme(Theme),
    Ligatures,
    MenuIcons,
    Powerline,
    ReducedMotion,
    Demangle,
    HelpLine,
    IsolatePreviews,
    FloatsStay,
    Settings,
    ShowConfig,
    Goto,
    Palette,
    GridLint,
    FocusNext,
    Fullscreen,
    About,
    /// Help › User guide.
    Guide,
    RunExport,
    CallWindow,
    CallTimeout(u64),
    ScriptTimeout(u64),
    EditorCommand(String),
    /// Help › Keys: shows the help line (? toggles it).
    ShowHelp,
    Tour,
    Search,
    /// A command asked about first (clearing recent files, resetting the
    /// layout), now confirmed.
    Confirmed(Box<Cmd>),
}

enum Loaded {
    Doc(Box<PeDoc>, Vec<Dep>),
    Failed(PathBuf, String),
}

struct Goto {
    text: String,
    error: Option<String>,
    focus: bool,
}

pub struct App {
    s: Settings,
    config: Config,
    doc: Option<PeDoc>,
    deps: Option<DepCache>,
    loading: Option<(PathBuf, Receiver<Loaded>)>,
    /// The open file's strings and block entropy, still being found.
    scan: Option<crate::pe::scan::Scan>,
    /// The open file's signature check, until it answers.
    sign: Option<crate::pe::sign::Check>,
    failed: bool,
    generation: u64,
    focused: PanelId,
    views: Views,
    /// Rows each panel showed when last drawn, to centre a jump in it.
    panel_rows: std::collections::HashMap<PanelId, usize>,
    /// The Call window and what it's calling.
    call: CallView,
    sel: Sel,
    log: Vec<LogLine>,
    toasts: Toasts,
    palette: PaletteState,
    goto: Option<Goto>,
    settings: Option<ListState>,
    about: bool,
    guide: crate::guide::Guide,
    /// The first-run tour, at this step.
    tour: Option<usize>,
    search: crate::search::Search,
    /// A command waiting for a yes (see `Cmd::Confirmed`).
    confirm: Option<Cmd>,
    gridlint: bool,
    title_sent: String,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        path: Option<PathBuf>,
        s: Settings,
        config: Config,
        problem: Option<String>,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        ctx.set_fonts(fonts::definitions(s.ligatures));
        theme::apply(ctx, s.theme);
        motion::set_reduced(ctx, s.reduced_motion);
        crate::tui::presence::install(ctx);
        icons::set_menu_icons(ctx, s.menu_icons);
        icons::set_powerline(ctx, s.powerline);
        if let Some(h) = crate::win::hwnd(cc) {
            crate::win::install(h, ctx.clone());
        }
        let tour = (!s.tour_done).then_some(0);
        let mut app = Self {
            s,
            config,
            doc: None,
            deps: None,
            loading: None,
            scan: None,
            sign: None,
            failed: false,
            panel_rows: Default::default(),
            generation: 0,
            focused: PanelId::Overview,
            views: Views::default(),
            call: CallView::default(),
            sel: Sel::None,
            log: Vec::new(),
            toasts: Toasts::default(),
            palette: PaletteState::default(),
            goto: None,
            settings: None,
            about: false,
            guide: Default::default(),
            tour,
            search: Default::default(),
            confirm: None,
            gridlint: false,
            title_sent: String::new(),
        };
        app.log(
            Level::Info,
            "dlli ready. Open a DLL with ctrl+o or drop one on the window.",
        );
        if let Some(p) = &app.config.path {
            app.log(Level::Info, format!("settings: {}", p.display()));
        }
        if let Some(msg) = problem {
            app.log(Level::Warning, format!("warning: {msg}"));
            app.toasts
                .push(ctx, Level::Warning, format!("warning: {msg}"));
        }
        if let Some(p) = path {
            app.open(ctx, p);
        }
        app
    }

    /// Applies what changed between `old` and the current settings.
    fn apply(&mut self, ctx: &Context, old: &Settings) {
        if old.ligatures != self.s.ligatures {
            ctx.set_fonts(fonts::definitions(self.s.ligatures));
        }
        if old.theme != self.s.theme {
            theme::apply(ctx, self.s.theme);
        }
        motion::set_reduced(ctx, self.s.reduced_motion);
        icons::set_menu_icons(ctx, self.s.menu_icons);
        icons::set_powerline(ctx, self.s.powerline);
    }

    /// Writes changed settings and picks up hand edits of `dlli.toml`.
    fn sync_config(&mut self, ctx: &Context, force: bool) {
        let now = ctx.input(|i| i.time);
        // Look again in a second even when idle: a pending save, or a hand edit.
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        match self.config.tick(now, &self.s, force) {
            Some(Event::Reloaded(new)) => {
                let mut new = *new;
                // The window stays where it is; everything else follows the file.
                new.window = self.s.window;
                let old = std::mem::replace(&mut self.s, new);
                self.apply(ctx, &old);
                self.log(
                    Level::Success,
                    format!("picked up changes to {}", config::FILE_NAME),
                );
                self.toasts.push(
                    ctx,
                    Level::Success,
                    format!("Settings reloaded from {}", config::FILE_NAME),
                );
            }
            Some(Event::Problem(msg)) => {
                self.log(Level::Error, format!("error: {msg}"));
                self.toasts.push(ctx, Level::Error, format!("error: {msg}"));
            }
            None => {}
        }
    }

    /// Remembers where the window is, in whole points, unless it is maximised or minimised.
    fn track_window(&mut self, ctx: &Context) {
        track(ctx, &mut self.s.window);
    }

    /// A new file: fresh views. (The Call window keeps its runs: it's apart.)
    fn reset_views(&mut self) {
        self.views = Views::default();
    }

    fn log(&mut self, level: Level, text: impl Into<String>) {
        self.log.push(LogLine {
            level,
            text: text.into(),
        });
    }

    // --- opening -------------------------------------------------------------

    fn open(&mut self, ctx: &Context, path: PathBuf) {
        let (tx, rx) = channel();
        let wake = ctx.clone();
        let p = path.clone();
        std::thread::spawn(move || {
            let msg = match crate::pe::parse::load(&p) {
                Ok(doc) => {
                    // The first level of the dependency tree comes from the file we just read.
                    let search = SearchPath::for_module(&doc.path, doc.is64);
                    let deps = doc
                        .imports
                        .iter()
                        .map(|m| Dep {
                            name: m.name.clone(),
                            delay: m.delay,
                            resolved: search.resolve(&m.name),
                        })
                        .collect();
                    Loaded::Doc(Box::new(doc), deps)
                }
                Err(e) => Loaded::Failed(p, e.to_string()),
            };
            let _ = tx.send(msg);
            wake.request_repaint();
        });
        self.log(Level::Info, format!("opening {}", path.display()));
        self.loading = Some((path, rx));
        self.failed = false;
    }

    /// Takes in the signature check's answer, once there is one.
    fn poll_sign(&mut self) {
        let (Some(check), Some(doc)) = (&self.sign, &mut self.doc) else {
            return;
        };
        if let Some(s) = check.poll() {
            doc.signature = s;
            self.sign = None;
        }
    }

    /// Takes in what the background scan found since last frame.
    fn poll_scan(&mut self) {
        let (Some(job), Some(doc)) = (&mut self.scan, &mut self.doc) else {
            return;
        };
        let done = job.poll(|b| {
            doc.strings.extend(b.strings);
            doc.block_entropy.extend(b.blocks);
            if let (Some(e), Some(o)) = (b.overlay, &mut doc.overlay) {
                o.entropy = Some(e);
            }
        });
        doc.scanning = (!done).then(|| job.fraction());
        if done {
            self.scan = None;
        }
    }

    fn poll_loading(&mut self, ctx: &Context) {
        let Some((_, rx)) = &self.loading else { return };
        let Ok(msg) = rx.try_recv() else { return };
        self.loading = None;
        match msg {
            Loaded::Doc(doc, deps) => {
                let search = SearchPath::for_module(&doc.path, doc.is64);
                let cache = DepCache::new(search);
                cache.seed(&doc.path, deps);
                self.remember(&doc.path);
                let msg = format!(
                    "loaded {}: {} exports, {} imports from {} modules",
                    doc.file_name,
                    doc.exports.len(),
                    doc.import_count(),
                    doc.imports.len()
                );
                self.log(Level::Success, msg);
                let warnings = doc.warnings.clone();
                for w in &warnings {
                    self.log(Level::Warning, format!("warning: {w}"));
                }
                if let Some(w) = warnings.first() {
                    self.toasts
                        .push(ctx, Level::Warning, format!("warning: {w}"));
                } else {
                    self.toasts
                        .push(ctx, Level::Success, format!("Opened {}", doc.file_name));
                }
                // Strings and entropy take a while in a big file: they come in
                // behind the panels, which are usable now.
                let wake = ctx.clone();
                self.scan = Some(crate::pe::scan::Scan::start(
                    doc.bytes.clone(),
                    crate::pe::parse::raw_ranges(&doc),
                    doc.overlay.as_ref().map(|o| (o.at, o.len)),
                    move || wake.request_repaint(),
                ));
                let wake = ctx.clone();
                self.sign = Some(crate::pe::sign::Check::start(
                    doc.path.clone(),
                    crate::pe::insight::has_signature(&doc),
                    move || wake.request_repaint(),
                ));
                self.doc = Some(*doc);
                self.deps = Some(cache);
                self.generation += 1;
                self.reset_views();
                self.sel = Sel::None;
                self.failed = false;
            }
            Loaded::Failed(path, e) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.log(Level::Error, format!("error: {name}: {e}"));
                self.toasts.push(ctx, Level::Error, format!("error: {e}"));
                self.failed = true;
            }
        }
    }

    fn remember(&mut self, path: &Path) {
        self.s.recent.retain(|p| p != path);
        self.s.recent.insert(0, path.to_owned());
        self.s.recent.truncate(RECENT_MAX);
    }

    fn pick_file(&mut self, ctx: &Context) {
        let filters = [
            (
                "Portable executables",
                "*.dll;*.exe;*.sys;*.ocx;*.cpl;*.drv;*.efi;*.mui;*.mun;*.node;*.pyd",
            ),
            ("All files", "*.*"),
        ];
        let dir = self.doc.as_ref().and_then(|d| d.path.parent());
        match crate::opendlg::pick("Open a DLL", &filters, dir) {
            Ok(Some(p)) => self.open(ctx, p),
            Ok(None) => {}
            Err(e) => {
                self.log(Level::Error, format!("error: {e}"));
                self.toasts.push(ctx, Level::Error, format!("error: {e}"));
            }
        }
    }

    /// Asks where to save `bytes`, suggesting `name`, and saves them there.
    fn save_file(&mut self, ctx: &Context, name: &str, bytes: &[u8]) {
        let ext = Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin");
        let label = match ext {
            "csv" => "CSV",
            "ico" => "Icon",
            "cur" => "Cursor",
            "bmp" => "Bitmap",
            "manifest" => "Manifest",
            "html" => "HTML",
            _ => "Data",
        };
        let spec = format!("*.{ext}");
        let filters = [(label, spec.as_str()), ("All files", "*.*")];
        let done = match crate::opendlg::save("Save as", &filters, name) {
            Ok(Some(p)) => std::fs::write(&p, bytes)
                .map(|()| p.clone())
                .map_err(|e| format!("can't save {}: {e}", p.display())),
            Ok(None) => return,
            Err(e) => Err(e),
        };
        match done {
            Ok(p) => {
                // The toast has room for the name; the Log keeps the whole path.
                self.log(Level::Info, format!("Saved {}", p.display()));
                let file = p.file_name().unwrap_or_default().to_string_lossy();
                self.toasts
                    .push(ctx, Level::Success, format!("Saved {file}"));
            }
            Err(e) => {
                self.log(Level::Error, format!("error: {e}"));
                self.toasts.push(ctx, Level::Error, format!("error: {e}"));
            }
        }
    }

    // --- commands --------------------------------------------------------------

    fn menus(&self) -> Vec<Menu<Cmd>> {
        let has_doc = self.doc.is_some();
        let mut recent: Vec<Item<Cmd>> = self
            .s
            .recent
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.display().to_string());
                Item::new(format!("{} {name}", i + 1), Cmd::OpenRecent(i))
                    .icon(icons::for_file(&name).0)
            })
            .collect();
        if recent.is_empty() {
            recent.push(Item::new("No recent files", Cmd::ClearRecent).enabled(false));
        } else {
            recent.push(Item::Separator);
            recent.push(Item::new("Clear recent…", Cmd::ClearRecent));
        }
        let mut file = vec![
            Item::new("Open…", Cmd::Open)
                .key("ctrl+o")
                .icon(icons::FOLDER_OPEN),
            Item::Separator,
        ];
        file.extend(recent);
        file.extend([
            Item::Separator,
            Item::new("Close", Cmd::Close)
                .enabled(has_doc || self.loading.is_some())
                .icon(icons::X),
            Item::Separator,
            Item::new("Settings…", Cmd::Settings)
                .key("ctrl+,")
                .icon(icons::GEAR),
            Item::new("Show settings file", Cmd::ShowConfig).icon(icons::CONFIG),
            Item::Separator,
            Item::new("Quit", Cmd::Quit).key("ctrl+q"),
        ]);

        let mut view: Vec<Item<Cmd>> = PanelId::ALL
            .iter()
            .map(|&p| {
                let it = Item::new(p.title(), Cmd::Show(p))
                    .key(p.shortcut())
                    .checked(self.s.layout.is_open(p));
                match p.icon() {
                    Some(c) => it.icon(c),
                    None => it,
                }
            })
            .collect();
        // After Hex, where the Call panel was.
        let at = PanelId::ALL
            .iter()
            .position(|&p| p == PanelId::Hex)
            .map_or(view.len(), |i| i + 1);
        view.insert(
            at,
            Item::new("Call window", Cmd::CallWindow)
                .key("alt+8")
                .icon(icons::TERMINAL)
                .checked(self.call.open),
        );
        view.push(Item::Separator);
        view.extend(Theme::ALL.iter().map(|&t| {
            Item::new(format!("Theme: {}", t.name()), Cmd::Theme(t)).checked(self.s.theme == t)
        }));
        view.extend([
            Item::Separator,
            Item::new("Ligatures", Cmd::Ligatures).checked(self.s.ligatures),
            Item::new("Menu icons", Cmd::MenuIcons).checked(self.s.menu_icons),
            Item::new("Powerline status bar", Cmd::Powerline).checked(self.s.powerline),
            Item::new("Demangle names", Cmd::Demangle)
                .key("ctrl+d")
                .checked(self.s.demangle),
            Item::new("Reduced motion", Cmd::ReducedMotion).checked(self.s.reduced_motion),
            Item::new("Help line", Cmd::HelpLine)
                .key("?")
                .checked(self.s.help),
            Item::new("Isolate live previews", Cmd::IsolatePreviews)
                .checked(self.s.isolate_previews),
            Item::new("Floats stay when minimised", Cmd::FloatsStay).checked(self.s.floats_stay),
            Item::new(
                format!("Call time-out: {}", seconds(self.s.call_timeout)),
                Cmd::CallTimeout(next_timeout(self.s.call_timeout)),
            ),
            Item::new(
                format!("Script time-out: {}", seconds(self.s.script_timeout)),
                Cmd::ScriptTimeout(next_timeout(self.s.script_timeout)),
            ),
            Item::Separator,
            Item::new("Reset layout…", Cmd::ResetLayout),
            Item::new("Maximise", Cmd::Fullscreen).key("f11"),
            Item::new("Grid overlay", Cmd::GridLint)
                .key("f12")
                .checked(self.gridlint),
        ]);

        let go = vec![
            Item::new("Search everything…", Cmd::Search)
                .key("ctrl+shift+f")
                .enabled(has_doc)
                .icon(icons::SEARCH),
            Item::new("Go to offset…", Cmd::Goto)
                .key("ctrl+g")
                .enabled(has_doc)
                .icon(icons::HASH),
            Item::new("Run function…", Cmd::RunExport)
                .icon(icons::PLAY)
                // r is the Exports panel's key, so it's shown only there.
                .key(if self.focused == PanelId::Exports {
                    "r"
                } else {
                    ""
                })
                .enabled(has_doc),
            Item::new("Next panel", Cmd::FocusNext).key("f6"),
            Item::new("Commands…", Cmd::Palette)
                .key("ctrl+k")
                .icon(icons::COMMAND),
        ];
        let help = vec![
            Item::new("User guide", Cmd::Guide)
                .key("f1")
                .icon(icons::BOOK),
            Item::new("Keys", Cmd::ShowHelp)
                .key("?")
                .icon(icons::KEYBOARD),
            Item::new("Tour", Cmd::Tour).icon(icons::ROCKET),
            Item::new("About dlli", Cmd::About).icon(icons::INFO),
        ];
        vec![
            Menu {
                label: "&File",
                items: file,
            },
            Menu {
                label: "&View",
                items: view,
            },
            Menu {
                label: "&Go",
                items: go,
            },
            Menu {
                label: "&Help",
                items: help,
            },
        ]
    }

    /// Every menu item that can run, for the palette.
    fn commands(menus: &[Menu<Cmd>]) -> Vec<Command<Cmd>> {
        let mut out = Vec::new();
        for m in menus {
            let group = m.label.trim_start_matches('&');
            for it in &m.items {
                if let Item::Action {
                    label,
                    shortcut,
                    action,
                    enabled: true,
                    icon,
                    ..
                } = it
                {
                    let label = match action {
                        Cmd::Show(_) => format!("Show {label}"),
                        Cmd::CallWindow => "Open Call window".to_owned(),
                        Cmd::OpenRecent(_) => format!(
                            "Open recent: {}",
                            label.split_once(' ').map_or(label.as_str(), |x| x.1)
                        ),
                        _ => label.clone(),
                    };
                    out.push(Command {
                        label,
                        group,
                        shortcut: shortcut.clone(),
                        action: action.clone(),
                        icon: *icon,
                    });
                }
            }
        }
        out
    }

    fn run(&mut self, ctx: &Context, cmd: Cmd) {
        match cmd {
            Cmd::Open => self.pick_file(ctx),
            Cmd::OpenRecent(i) => {
                if let Some(p) = self.s.recent.get(i).cloned() {
                    self.open(ctx, p);
                }
            }
            Cmd::ClearRecent | Cmd::ResetLayout => self.confirm = Some(cmd),
            Cmd::Confirmed(c) => match *c {
                Cmd::ClearRecent => {
                    self.s.recent.clear();
                    self.toasts
                        .push(ctx, Level::Success, "Recent files cleared".to_owned());
                }
                Cmd::ResetLayout => {
                    self.s.layout = default_layout();
                    self.focused = PanelId::Overview;
                    self.toasts
                        .push(ctx, Level::Success, "Layout reset".to_owned());
                }
                other => self.run(ctx, other),
            },
            Cmd::Close => {
                // A file still loading is dropped too: its result goes nowhere.
                if let Some((path, _)) = self.loading.take() {
                    self.log(Level::Info, format!("stopped opening {}", path.display()));
                }
                if let Some(d) = self.doc.take() {
                    self.log(Level::Info, format!("closed {}", d.file_name));
                }
                self.scan = None;
                self.sign = None;
                self.deps = None;
                self.sel = Sel::None;
                self.reset_views();
                self.generation += 1;
            }
            Cmd::Quit => {
                self.sync_config(ctx, true);
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Cmd::Settings => self.settings = Some(ListState::default()),
            Cmd::ShowConfig => self.show_config(ctx),
            Cmd::Show(p) => self.show(p),
            Cmd::Theme(t) => {
                self.s.theme = t;
                theme::apply(ctx, t);
            }
            Cmd::Ligatures => {
                self.s.ligatures = !self.s.ligatures;
                ctx.set_fonts(fonts::definitions(self.s.ligatures));
            }
            Cmd::MenuIcons => {
                self.s.menu_icons = !self.s.menu_icons;
                icons::set_menu_icons(ctx, self.s.menu_icons);
            }
            Cmd::Powerline => {
                self.s.powerline = !self.s.powerline;
                icons::set_powerline(ctx, self.s.powerline);
            }
            Cmd::ReducedMotion => {
                self.s.reduced_motion = !self.s.reduced_motion;
                motion::set_reduced(ctx, self.s.reduced_motion);
            }
            Cmd::Demangle => self.s.demangle = !self.s.demangle,
            Cmd::HelpLine => self.s.help = !self.s.help,
            Cmd::IsolatePreviews => self.s.isolate_previews = !self.s.isolate_previews,
            Cmd::FloatsStay => self.s.floats_stay = !self.s.floats_stay,
            Cmd::Goto => {
                if self.doc.is_some() {
                    self.goto = Some(Goto {
                        text: String::new(),
                        error: None,
                        focus: true,
                    });
                }
            }
            Cmd::Palette => self.palette.open(),
            Cmd::GridLint => self.gridlint = !self.gridlint,
            Cmd::FocusNext => {
                let shown: Vec<PanelId> = PanelId::ALL
                    .into_iter()
                    .filter(|&p| self.s.layout.is_shown(p))
                    .collect();
                if let Some(i) = shown.iter().position(|&p| p == self.focused) {
                    self.focused = shown[(i + 1) % shown.len()];
                } else if let Some(&p) = shown.first() {
                    self.focused = p;
                }
            }
            Cmd::Fullscreen => {
                let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!max));
            }
            Cmd::About => self.about = true,
            Cmd::Guide => self.guide.open_at(crate::guide::PAGES[0].0),
            Cmd::RunExport => match self.sel {
                Sel::Export(i) => self.call.open_on(i),
                // Nothing picked: the Call window's own picker.
                _ => self.call.show(),
            },
            Cmd::CallWindow => {
                // On the export selected in dlli, if it's not on one yet.
                match self.sel {
                    Sel::Export(i) if self.call.export.is_none() => self.call.open_on(i),
                    _ => self.call.show(),
                }
            }
            Cmd::CallTimeout(s) => self.s.call_timeout = s,
            Cmd::ScriptTimeout(s) => self.s.script_timeout = s,
            Cmd::EditorCommand(c) => self.s.editor = c,
            Cmd::ShowHelp => self.s.help = true,
            Cmd::Tour => self.tour = Some(0),
            Cmd::Search => {
                if self.doc.is_some() {
                    self.search.show();
                }
            }
        }
    }

    /// Opens `p` where it lives (or where it belongs), brings it to front and focuses it.
    fn show(&mut self, p: PanelId) {
        if !self.s.layout.is_open(p) {
            self.s.layout.dock(p, p.home());
        }
        self.s.layout.show(p);
        self.focused = p;
    }

    fn navigate(&mut self, nav: Nav, fallback_rows: usize) {
        // Body rows less the header and rule a table draws.
        let rows_of = |p: PanelId| {
            self.panel_rows
                .get(&p)
                .map_or(fallback_rows, |r| r.saturating_sub(3).max(1))
        };
        let hex_rows = rows_of(PanelId::Hex);
        let section_rows = rows_of(PanelId::Sections);
        let import_rows = rows_of(PanelId::Imports);
        let Some(doc) = &self.doc else { return };
        match nav {
            Nav::Show(p) => self.show(p),
            Nav::Call(i) => self.call.open_on(i),
            // Handled where there's a Context, before this.
            Nav::Save { .. } => {}
            Nav::Hex(off) => {
                let off = off.min(doc.bytes.len().saturating_sub(1));
                let per = self.views.hex.per();
                let rows = doc.bytes.len().div_ceil(per);
                self.views.hex.col = off % per;
                self.views.hex.list.center_on(off / per, rows, hex_rows);
                self.sel = Sel::Byte(off);
                self.show(PanelId::Hex);
            }
            Nav::Reveal(sel) => {
                match &sel {
                    Sel::Section(i) => {
                        self.views
                            .sections
                            .center_on(*i, doc.sections.len(), section_rows);
                        self.show(PanelId::Sections);
                    }
                    Sel::Export(i) => {
                        self.views.exports.reveal(*i);
                        self.show(PanelId::Exports);
                    }
                    Sel::Str(i) => {
                        self.views.strings.reveal(*i);
                        self.show(PanelId::Strings);
                    }
                    Sel::Field(g, f) => {
                        // The rows Headers draws: each group's title, then its fields;
                        // then the directories' title and those that are set.
                        let above: usize =
                            doc.headers[..*g].iter().map(|x| 1 + x.fields.len()).sum();
                        let total = doc
                            .headers
                            .iter()
                            .map(|x| 1 + x.fields.len())
                            .sum::<usize>()
                            + 1
                            + doc.data_dirs.iter().filter(|d| d.size != 0).count();
                        self.views.headers.center_on(
                            above + 1 + f,
                            total,
                            rows_of(PanelId::Headers),
                        );
                        self.show(PanelId::Headers);
                    }
                    Sel::Resource(i) => {
                        let v = &mut self.views.resources;
                        v.open.insert(doc.resources[*i].kind.clone());
                        // The rows Resources draws: each kind in the order it first
                        // comes, and the resources of open ones under it.
                        let mut kinds: Vec<&str> = Vec::new();
                        for r in &doc.resources {
                            if !kinds.contains(&r.kind.as_str()) {
                                kinds.push(&r.kind);
                            }
                        }
                        let (mut row, mut total) = (0, 0);
                        for k in kinds {
                            total += 1;
                            if v.open.contains(k) {
                                for (j, r) in doc.resources.iter().enumerate() {
                                    if r.kind == k {
                                        if j == *i {
                                            row = total;
                                        }
                                        total += 1;
                                    }
                                }
                            }
                        }
                        v.list.center_on(row, total, rows_of(PanelId::Resources));
                        self.show(PanelId::Resources);
                    }
                    Sel::Import(m, f) => {
                        let f = *f;
                        let v = &mut self.views.imports;
                        v.filter.clear();
                        v.open.insert(doc.imports[*m].name.clone());
                        // Rows above it: each module, plus the functions of open ones.
                        let row: usize = doc.imports[..*m]
                            .iter()
                            .map(|x| {
                                1 + if v.open.contains(&x.name) {
                                    x.functions.len()
                                } else {
                                    0
                                }
                            })
                            .sum();
                        let total: usize = doc
                            .imports
                            .iter()
                            .map(|x| {
                                1 + if v.open.contains(&x.name) {
                                    x.functions.len()
                                } else {
                                    0
                                }
                            })
                            .sum();
                        let row = row + f.map_or(0, |f| f + 1);
                        v.list.center_on(row, total, import_rows);
                        self.show(PanelId::Imports);
                    }
                    _ => {}
                }
                self.sel = sel;
            }
        }
    }

    // --- keys ----------------------------------------------------------------------

    fn keys(&mut self, ctx: &Context) {
        let ctrl = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        let mut run = Vec::new();
        ctx.input_mut(|i| {
            for (sc, cmd) in [
                (
                    KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::F),
                    Cmd::Search,
                ),
                (ctrl(Key::O), Cmd::Open),
                (ctrl(Key::K), Cmd::Palette),
                (ctrl(Key::G), Cmd::Goto),
                (ctrl(Key::Q), Cmd::Quit),
                (ctrl(Key::D), Cmd::Demangle),
                (ctrl(Key::Comma), Cmd::Settings),
                (
                    KeyboardShortcut::new(Modifiers::NONE, Key::F11),
                    Cmd::Fullscreen,
                ),
                (
                    KeyboardShortcut::new(Modifiers::NONE, Key::F12),
                    Cmd::GridLint,
                ),
                (
                    KeyboardShortcut::new(Modifiers::NONE, Key::F6),
                    Cmd::FocusNext,
                ),
                (KeyboardShortcut::new(Modifiers::NONE, Key::F1), Cmd::Guide),
            ] {
                if i.consume_shortcut(&sc) {
                    run.push(cmd);
                }
            }
            let digits = [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
            ];
            for (k, p) in digits.into_iter().zip(PanelId::ALL) {
                if i.consume_key(Modifiers::ALT, k) {
                    run.push(Cmd::Show(p));
                }
            }
            // Where the Call panel's key was: the Call window.
            if i.consume_key(Modifiers::ALT, Key::Num8) {
                run.push(Cmd::CallWindow);
            }
        });
        for c in run {
            self.run(ctx, c);
        }
    }

    fn bindings(&self) -> Vec<(&'static str, &'static str)> {
        let mut b: Vec<(&str, &str)> = Vec::new();
        if self.doc.is_none() {
            b.push(("ctrl+o", "open"));
        }
        // What the focused panel answers to, as each one handles it.
        let lists = [("↑↓/jk", "move"), ("pgup/pgdn", "page"), ("g/G", "ends")];
        match self.focused {
            PanelId::Exports => {
                b.extend(lists);
                b.extend([("/", "filter"), ("enter", "hex"), ("r", "call")]);
            }
            PanelId::Strings => {
                b.extend(lists);
                b.extend([("/", "filter"), ("enter", "hex")]);
            }
            PanelId::Sections | PanelId::Headers => {
                b.extend(lists);
                b.push(("enter", "hex"));
            }
            PanelId::Imports => {
                b.extend(lists);
                b.extend([("←/→", "fold"), ("/", "filter"), ("enter", "hex")]);
            }
            PanelId::Structure => {
                b.extend(lists);
                b.extend([("←/→", "fold"), ("enter", "go")]);
            }
            PanelId::Dependencies => {
                b.extend(lists);
                b.push(("←/→", "fold"));
            }
            PanelId::Resources => {
                b.extend(lists);
                b.extend([
                    ("←/→", "fold"),
                    ("tab", "tree/preview"),
                    ("v", "view"),
                    ("o", "open live"),
                    ("enter", "hex"),
                ]);
            }
            PanelId::Hex => {
                b.extend([("↑↓←→", "move"), ("pgup/pgdn", "page"), ("ctrl+g", "go to")])
            }
            PanelId::Log => b.extend(lists),
            PanelId::Overview | PanelId::Details => {
                b.extend([("↑↓/jk", "scroll"), ("pgup/pgdn", "page")])
            }
        }
        b.extend([
            ("f6", "next panel"),
            ("ctrl+tab", "next tab"),
            ("alt+←→↑↓", "move panel"),
            ("alt+shift+f", "float"),
            ("alt+w", "close"),
            ("ctrl+k", "commands"),
            ("f10", "menu"),
        ]);
        if self
            .s
            .layout
            .floating
            .iter()
            .any(|f| f.panel == self.focused)
        {
            b.extend([
                ("alt+shift+←→↑↓", "move float"),
                ("ctrl+alt+←→↑↓", "size"),
                ("alt+shift+c", "fold"),
            ]);
        }
        b
    }

    // --- dialogs ---------------------------------------------------------------------

    fn goto_dialog(&mut self, ctx: &Context) -> Option<Nav> {
        let doc = self.doc.as_ref()?;
        let g = self.goto.as_mut()?;
        let mut nav = None;
        let mut done = false;
        let out = dialog(ctx, egui::Id::unique("goto"), "Go to", 46, 7, |ui, r| {
            let p = pal(ui.ctx());
            let term = Term::new(ui.painter().clone());
            term.text(
                r.min + Vec2::new(CW, 0.0),
                "A file offset, or an RVA with r or rva.",
                Ink::new(p.fg_muted),
            );
            let field = Rect::from_min_size(
                r.min + Vec2::new(CW, 2.0 * CH),
                Vec2::new(r.width() - 2.0 * CW, CH),
            );
            let res = input(
                ui,
                field,
                egui::Id::unique("goto-input"),
                &mut g.text,
                "1a2b0 or r 1000",
                "> ",
                std::mem::take(&mut g.focus),
            );
            if res.changed {
                g.error = None;
            }
            if res.submitted {
                match parse_goto(&g.text, doc) {
                    Ok(off) => {
                        nav = Some(Nav::Hex(off));
                        done = true;
                    }
                    Err(e) => {
                        g.error = Some(e);
                        g.focus = true;
                    }
                }
            }
            let (msg, c) = match &g.error {
                Some(e) => (format!("error: {e}"), p.error),
                None => (format!("file is {:X} bytes", doc.bytes.len()), p.fg_muted),
            };
            term.text(r.min + Vec2::new(CW, 4.0 * CH), &msg, Ink::new(c));
        });
        if out.close || done {
            self.goto = None;
        }
        nav
    }

    /// A dialog or the palette owns the keyboard while it is open.
    fn modal(&self) -> bool {
        self.palette.open
            || self.goto.is_some()
            || self.settings.is_some()
            || self.about
            || self.confirm.is_some()
            || self.tour.is_some()
            || self.search.open
    }

    /// Shows `dlli.toml` in Explorer, selected (writing it first, so it exists).
    fn show_config(&mut self, ctx: &Context) {
        self.sync_config(ctx, true);
        let Some(path) = self.config.path.clone() else {
            return;
        };
        #[cfg(windows)]
        let shown = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
        #[cfg(not(windows))]
        let shown = std::process::Command::new("xdg-open")
            .arg(path.parent().unwrap_or(&path))
            .spawn();
        if let Err(e) = shown {
            self.toasts.push(
                ctx,
                Level::Error,
                format!("error: can't open the folder: {e}"),
            );
        }
    }

    /// File › Settings: every setting in one list. Enter, space or a click changes
    /// the row; ←/→ step the theme. Changes apply and save straight away.
    fn settings_dialog(&mut self, ctx: &Context) {
        const ROWS: usize = 18;
        // Rows that step through values with ←/→ (and Enter).
        const STEPPED: [usize; 3] = [0, 9, 10];
        const EDITOR_ROW: usize = 11;
        let Some(mut state) = self.settings.take() else {
            return;
        };
        // The editor command being typed, while it is.
        let edit_id = egui::Id::unique("settings-editor-command");
        let mut editing: Option<String> = ctx.data(|d| d.get_temp(edit_id));
        let mut run: Vec<Cmd> = Vec::new();
        let s = self.s.clone();
        let path = self.config.path.clone();
        let error = self.config.error.clone();
        // The builds of dlli that call into modules this one can't: the other
        // bitness, or on ARM64 both.
        let (other_helper, other_about) = helpers_row();
        // Windows API metadata: the one in use, and a newer one on NuGet.
        // And Microsoft's docs for it.
        crate::sigs::winmd::check_for_update();
        crate::sigs::apidocs::check_for_update();
        let (winmd_value, winmd_about, winmd_update) = winmd_row();
        let (docs_value, docs_about, docs_update) = docs_row();
        let running = |d| matches!(d, crate::sigs::winmd::Download::Running(..));
        if running(crate::sigs::winmd::download_state())
            || running(crate::sigs::apidocs::download_state())
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let theme_step = |t: Theme, d: i32| {
            let i = Theme::ALL.iter().position(|&x| x == t).unwrap_or(0) as i32;
            Theme::ALL[(i + d).rem_euclid(Theme::ALL.len() as i32) as usize]
        };

        // Clearing recent files or the layout wants a second Enter.
        let armed_id = egui::Id::unique("settings-armed");
        let mut armed: Option<usize> = ctx.data(|d| d.get_temp(armed_id));
        let step_timeout = |now: u64, d: i32| {
            let i = TIMEOUTS.iter().position(|&t| t == now).unwrap_or(1) as i32;
            TIMEOUTS[(i + d).rem_euclid(TIMEOUTS.len() as i32) as usize]
        };

        let out = dialog(
            ctx,
            egui::Id::unique("settings"),
            "Settings",
            78,
            25,
            |ui, r| {
                let p = pal(ui.ctx());
                let list_r = Rect::from_min_size(r.min, Vec2::new(r.width(), ROWS as f32 * CH));
                // While the editor command is typed, the field has the keys:
                // enter keeps it, esc drops it (and not the dialog).
                let typing = editing.is_some();
                let esc = typing && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
                // ←/→ on stepped rows; space toggles like Enter.
                let (left, right, space) = if typing {
                    (false, false, false)
                } else {
                    ui.input_mut(|i| {
                        (
                            i.consume_key(Modifiers::NONE, Key::ArrowLeft),
                            i.consume_key(Modifiers::NONE, Key::ArrowRight),
                            i.consume_key(Modifiers::NONE, Key::Space),
                        )
                    })
                };
                let opts = ListOpts::new(ui, egui::Id::unique("settings-list"))
                    .focused(!typing)
                    .no_stagger();
                let check = |on: bool| if on { "[✓]" } else { "[ ]" };
                let x1_cols = 28.0;
                let lo = list(ui, list_r, ROWS, &mut state, opts, |t, row, st| {
                    let fg = if st.lit { p.selection_fg } else { p.fg };
                    let muted = if st.lit { p.selection_fg } else { p.fg_muted };
                    let y = row.min.y;
                    let x0 = row.min.x + CW;
                    let x1 = row.min.x + x1_cols * CW;
                    let x2 = row.min.x + 46.0 * CW;
                    let armed_here = armed == Some(st.index);
                    let (label, value, about): (&str, String, &str) = match st.index {
                        0 => ("Theme", format!("‹ {} ›", s.theme.name()), "←/→ to change"),
                        1 => (
                            "Ligatures",
                            check(s.ligatures).into(),
                            "join -> == in names",
                        ),
                        2 => (
                            "Menu icons",
                            check(s.menu_icons).into(),
                            "beside menu items",
                        ),
                        3 => (
                            "Powerline status bar",
                            check(s.powerline).into(),
                            "arrows between segments",
                        ),
                        4 => (
                            "Demangle names",
                            check(s.demangle).into(),
                            "C++ names as declared",
                        ),
                        5 => (
                            "Reduced motion",
                            check(s.reduced_motion).into(),
                            "no animation",
                        ),
                        6 => (
                            "Help line",
                            check(s.help).into(),
                            "keys under the status bar",
                        ),
                        7 => (
                            "Isolate live previews",
                            check(s.isolate_previews).into(),
                            "each in a process of its own",
                        ),
                        8 => (
                            "Floats stay when minimised",
                            check(s.floats_stay).into(),
                            "they stay on screen",
                        ),
                        9 => (
                            "Call time-out",
                            format!("‹ {} ›", seconds(s.call_timeout)),
                            "a called function is stopped",
                        ),
                        10 => (
                            "Script time-out",
                            format!("‹ {} ›", seconds(s.script_timeout)),
                            "a running script is stopped",
                        ),
                        EDITOR_ROW => (
                            "Editor command",
                            if s.editor.is_empty() {
                                "default".into()
                            } else {
                                truncate(&s.editor, 16)
                            },
                            "enter to edit",
                        ),
                        12 => ("Helpers", other_helper.clone(), other_about),
                        13 => (
                            "Windows metadata",
                            winmd_value.clone(),
                            winmd_about.as_str(),
                        ),
                        14 => ("Windows docs", docs_value.clone(), docs_about.as_str()),
                        15 => (
                            "Recent files",
                            format!("{} kept", s.recent.len()),
                            if armed_here {
                                "enter again to clear them"
                            } else {
                                "enter clears them"
                            },
                        ),
                        16 => (
                            "Layout",
                            "reset".into(),
                            if armed_here {
                                "enter again to reset it"
                            } else {
                                "enter puts panels back"
                            },
                        ),
                        _ => ("Settings file", config::FILE_NAME.into(), "enter shows it"),
                    };
                    t.text(Pos2::new(x0, y), label, Ink::new(fg));
                    let about_c = if armed_here { p.warning } else { muted };
                    if !(st.index == EDITOR_ROW && editing.is_some()) {
                        t.text(Pos2::new(x1, y), &value, Ink::new(fg).bold());
                        t.text(Pos2::new(x2, y), about, Ink::new(about_c));
                    }
                });

                // The editor command field sits over its row.
                if let Some(text) = editing.as_mut() {
                    let y = list_r.min.y + (EDITOR_ROW - state.top) as f32 * CH;
                    let field = Rect::from_min_max(
                        Pos2::new(list_r.min.x + x1_cols * CW, y),
                        Pos2::new(list_r.max.x - CW, y + CH),
                    );
                    let res = input(
                        ui,
                        field,
                        egui::Id::unique("settings-editor-input"),
                        text,
                        "code -g {file}:{line}:{col}",
                        "",
                        true,
                    );
                    if res.submitted {
                        run.push(Cmd::EditorCommand(text.trim().to_owned()));
                        editing = None;
                    } else if esc || res.cancelled {
                        editing = None;
                    }
                }

                let row = state.selected;
                let activated = lo.activated.or(lo.clicked).is_some();
                let changed = activated || (space && !STEPPED.contains(&row));
                let step = if right || (STEPPED.contains(&row) && (space || activated)) {
                    1
                } else if left {
                    -1
                } else {
                    0
                };
                if lo.changed {
                    armed = None;
                }
                match row {
                    0 if step != 0 => run.push(Cmd::Theme(theme_step(s.theme, step))),
                    1 if changed => run.push(Cmd::Ligatures),
                    2 if changed => run.push(Cmd::MenuIcons),
                    3 if changed => run.push(Cmd::Powerline),
                    4 if changed => run.push(Cmd::Demangle),
                    5 if changed => run.push(Cmd::ReducedMotion),
                    6 if changed => run.push(Cmd::HelpLine),
                    7 if changed => run.push(Cmd::IsolatePreviews),
                    8 if changed => run.push(Cmd::FloatsStay),
                    9 if step != 0 => {
                        run.push(Cmd::CallTimeout(step_timeout(s.call_timeout, step)))
                    }
                    10 if step != 0 => {
                        run.push(Cmd::ScriptTimeout(step_timeout(s.script_timeout, step)));
                    }
                    EDITOR_ROW if changed && editing.is_none() && !typing => {
                        editing = Some(s.editor.clone());
                    }
                    13 if changed => {
                        if let Some(v) = winmd_update.clone() {
                            crate::sigs::winmd::download(v);
                        }
                    }
                    14 if changed => {
                        if let Some(v) = docs_update.clone() {
                            crate::sigs::apidocs::download(v);
                        }
                    }
                    15 | 16 if changed => {
                        if armed == Some(row) {
                            let c = if row == 15 {
                                Cmd::ClearRecent
                            } else {
                                Cmd::ResetLayout
                            };
                            run.push(Cmd::Confirmed(Box::new(c)));
                            armed = None;
                        } else {
                            armed = Some(row);
                        }
                    }
                    17 if changed => run.push(Cmd::ShowConfig),
                    _ => {}
                }

                // Where it all lives, and whether saving works.
                let term = Term::new(ui.painter().clone());
                let mut y = list_r.max.y + CH;
                term.hline(
                    r.min.x,
                    r.max.x,
                    y - CH,
                    egui::Stroke::new(crate::tui::grid::STROKE_LIGHT, p.border),
                );
                let cols = (r.width() / CW) as usize - 2;
                let shown = path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "nowhere: dlli.exe's folder is unknown".into());
                // Keep the end of a long path: the file name matters most.
                let shown = if shown.chars().count() > cols {
                    format!(
                        "…{}",
                        shown
                            .chars()
                            .rev()
                            .take(cols - 1)
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .collect::<String>()
                    )
                } else {
                    shown
                };
                term.text(Pos2::new(r.min.x + CW, y), &shown, Ink::new(p.fg).plain());
                y += CH;
                let (msg, c) = match &error {
                    Some(e) => (format!("error: {e}"), p.error),
                    None => (
                        "Saved as you change things. Edits to the file apply live.".to_owned(),
                        p.fg_muted,
                    ),
                };
                term.text(
                    Pos2::new(r.min.x + CW, y),
                    &truncate(&msg, cols),
                    Ink::new(c),
                );
                y += 2.0 * CH;
                term.text(
                    Pos2::new(r.min.x + CW, y),
                    "↑↓ choose • enter/space change • ←/→ change value • esc close",
                    Ink::new(p.fg_muted),
                );
            },
        );
        for c in run {
            self.run(ctx, c);
        }
        let open = !out.close;
        ctx.data_mut(|d| {
            match editing.filter(|_| open) {
                Some(e) => {
                    d.insert_temp(edit_id, e);
                }
                None => d.remove::<String>(edit_id),
            }
            match armed.filter(|_| open) {
                Some(a) => {
                    d.insert_temp(armed_id, a);
                }
                None => d.remove::<usize>(armed_id),
            }
        });
        if open {
            self.settings = Some(state);
        }
    }

    /// Asks before a command that can't be undone.
    fn confirm_dialog(&mut self, ctx: &Context) {
        let Some(cmd) = self.confirm.take() else {
            return;
        };
        let question = match &cmd {
            Cmd::ClearRecent => format!("Forget the {} recent files?", self.s.recent.len()),
            Cmd::ResetLayout => "Put every panel back where it started?".to_owned(),
            _ => "Go ahead?".to_owned(),
        };
        let mut yes = false;
        let out = dialog(
            ctx,
            egui::Id::unique("confirm"),
            "Are you sure?",
            48,
            6,
            |ui, r| {
                let p = pal(ui.ctx());
                let t = Term::new(ui.painter().clone());
                t.text(r.min + Vec2::new(CW, 0.0), &question, Ink::new(p.fg));
                t.text(
                    r.min + Vec2::new(CW, 2.0 * CH),
                    "enter yes • esc no",
                    Ink::new(p.fg_muted),
                );
                yes = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            },
        );
        if yes {
            self.run(ctx, Cmd::Confirmed(Box::new(cmd)));
        } else if !out.close {
            self.confirm = Some(cmd);
        }
    }

    fn about_dialog(&mut self, ctx: &Context) {
        let out = dialog(ctx, egui::Id::unique("about"), "About", 50, 12, |ui, r| {
            let p = pal(ui.ctx());
            let t = Term::new(ui.painter().clone());
            let x = r.min.x + CW;
            let mut y = r.min.y;
            for (s, ink) in [
                (
                    format!("dlli {}", env!("CARGO_PKG_VERSION")),
                    Ink::new(p.accent).bold(),
                ),
                (String::new(), Ink::new(p.fg)),
                ("A PE / DLL inspector.".to_owned(), Ink::new(p.fg)),
                (
                    "Headers, sections, exports, imports,".to_owned(),
                    Ink::new(p.fg_muted),
                ),
                (
                    "resources, strings, hex and dependencies.".to_owned(),
                    Ink::new(p.fg_muted),
                ),
                (String::new(), Ink::new(p.fg)),
                (
                    "The Call window calls exports, from a form".to_owned(),
                    Ink::new(p.fg_muted),
                ),
                (
                    "or a Lua script, with your C declarations.".to_owned(),
                    Ink::new(p.fg_muted),
                ),
                (
                    "Dialogs and menus open live, safely apart.".to_owned(),
                    Ink::new(p.fg_muted),
                ),
                (String::new(), Ink::new(p.fg)),
                ("esc to close".to_owned(), Ink::new(p.fg_muted)),
            ] {
                t.text(Pos2::new(x, y), &s, ink);
                y += CH;
            }
        });
        if out.close {
            self.about = false;
        }
    }

    fn title(&self) -> String {
        match (&self.doc, &self.loading) {
            (_, Some((p, _))) => format!(
                "{} — loading",
                p.file_name()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default()
            ),
            (Some(d), _) => format!("{} — {}", d.file_name, d.machine_name()),
            _ => "dlli".to_owned(),
        }
    }
}

/// The Settings row for the helper builds: which are there, and what for.
fn helpers_row() -> (String, &'static str) {
    let needed: &[u16] = match crate::runner::own_machine() {
        0x8664 => &[0x014c],
        0x014c => &[0x8664],
        _ => &[0x8664, 0x014c],
    };
    let found: Vec<&str> = needed
        .iter()
        .filter(|m| crate::runner::helper(**m).is_ok())
        .map(|m| crate::pe::model::machine_name(*m))
        .collect();
    let value = if found.is_empty() {
        "missing".to_owned()
    } else if found.len() < needed.len() {
        format!("{} only", found.join(", "))
    } else {
        found.join(", ")
    };
    let about = if found.len() < needed.len() {
        "see build-helpers.ps1"
    } else if needed.len() > 1 {
        "call x64 and x86 modules"
    } else if needed[0] == 0x014c {
        "calls 32-bit modules"
    } else {
        "calls 64-bit modules"
    };
    (value, about)
}

/// The Settings row for Windows API metadata: (value, about, a newer version
/// Enter would download).
fn winmd_row() -> (String, String, Option<String>) {
    use crate::sigs::winmd;
    update_row(winmd::version(), winmd::update(), winmd::download_state())
}

/// The same for Microsoft's docs for the Windows API.
fn docs_row() -> (String, String, Option<String>) {
    use crate::sigs::apidocs;
    update_row(
        apidocs::version(),
        apidocs::update(),
        apidocs::download_state(),
    )
}

/// A Settings row for something built in that NuGet may have newer:
/// `version` in use (`71.0.45-preview (built in)`), the newer `update`, and
/// how downloading it is going.
fn update_row(
    version: Option<String>,
    update: Option<String>,
    state: crate::sigs::winmd::Download,
) -> (String, String, Option<String>) {
    use crate::sigs::winmd::Download;
    // `71.0.45-preview (built in)` → `71.0.45`, `built in`.
    let (value, from) = match version {
        Some(v) => {
            let (num, from) = v.split_once(' ').unwrap_or((&v, ""));
            let num = num.split('-').next().unwrap_or(num).to_owned();
            (num, from.trim_matches(['(', ')']).to_owned())
        }
        None => ("none".to_owned(), String::new()),
    };
    let running = matches!(state, Download::Running(..));
    let about = match (state, &update) {
        (Download::Running(got, Some(total)), _) if total > 0 => {
            format!("downloading {}%", got * 100 / total)
        }
        (Download::Running(got, _), _) => format!("downloading {} KB", got / 1024),
        (Download::Failed(e), _) => format!("download failed: {e}"),
        (Download::Done, _) => "downloaded; used from now on".into(),
        (Download::Idle, Some(v)) => format!(
            "{} on NuGet: enter gets it",
            v.split('-').next().unwrap_or(v)
        ),
        (Download::Idle, None) if from.is_empty() => "not built in".into(),
        (Download::Idle, None) => format!("{from}, newest known"),
    };
    let update = update.filter(|_| !running);
    // The about column is 30 cells wide.
    (value, crate::tui::grid::truncate(&about, 30), update)
}

/// `1a2b0`, `0x1a2b0`, `r 1000`, `rva 0x1000` → a file offset.
fn parse_goto(s: &str, doc: &PeDoc) -> Result<usize, String> {
    let s = s.trim().to_ascii_lowercase();
    let (rva, num) = if let Some(r) = s.strip_prefix("rva") {
        (true, r)
    } else if let Some(r) = s.strip_prefix('r') {
        (true, r)
    } else {
        (false, s.as_str())
    };
    let num = num.trim();
    let num = num.strip_prefix("0x").unwrap_or(num);
    let v = u64::from_str_radix(num, 16)
        .map_err(|_| format!("not a hex number: {}", crate::tui::grid::truncate(num, 16)))?;
    let off = if rva {
        let r = u32::try_from(v).map_err(|_| "the RVA is too large".to_owned())?;
        doc.rva_to_offset(r)
            .ok_or_else(|| format!("RVA {r:X} is not backed by the file"))?
    } else {
        v as usize
    };
    if off >= doc.bytes.len() {
        return Err(format!("{off:X} is past the end ({:X})", doc.bytes.len()));
    }
    Ok(off)
}

/// Keeps `slot` on where the current viewport's window is, in whole points.
/// Maximised, only that is noted (the size to restore to stays); minimised,
/// nothing changes.
pub fn track(ctx: &Context, slot: &mut Option<config::Window>) {
    let (outer, inner, max, min) = ctx.input(|i| {
        let v = i.viewport();
        (
            v.outer_rect,
            v.inner_rect,
            v.maximized.unwrap_or(false),
            v.minimized.unwrap_or(false),
        )
    });
    if min {
        return;
    }
    if max {
        if let Some(w) = slot {
            w.maximized = true;
        }
        return;
    }
    if let (Some(o), Some(i)) = (outer, inner) {
        *slot = Some(config::Window {
            x: o.min.x.round() as i32,
            y: o.min.y.round() as i32,
            width: i.width().round() as i32,
            height: i.height().round() as i32,
            maximized: false,
        });
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// Minimised, eframe skips the ui, so floating panels that should stay on
    /// screen would never get windows of their own: ask for it to run anyway.
    /// Once they have windows, eframe keeps it running for them.
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        // The Call window, likewise, keeps going while dlli is down.
        if ((self.s.floats_stay && !self.s.layout.floating.is_empty()) || self.call.open)
            && ctx.input(|i| i.viewport().minimized == Some(true))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        self.poll_loading(&ctx);
        self.poll_scan();
        self.poll_sign();
        self.call.timeout = std::time::Duration::from_secs(self.s.call_timeout);
        self.call.script_timeout = std::time::Duration::from_secs(self.s.script_timeout);
        self.call.editor_cmd.clone_from(&self.s.editor);
        self.call.poll(&ctx, self.doc.as_ref());
        for (level, text) in std::mem::take(&mut self.call.log) {
            self.log(level, text);
        }
        // Tab belongs to the panels. Left to egui it would focus the first
        // text field it meets, a filter in some panel, which then takes
        // every key that follows.
        let tab = !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab)
                    | i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)
            });
        if tab {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        self.track_window(&ctx);
        // Saved about once a second when something changed, and on the way out.
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing {
            self.call.shut("dlli was closed");
        }
        self.sync_config(&ctx, closing);

        // Files dropped on the window.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        let n = dropped.len();
        if let Some(path) = dropped.into_iter().next() {
            self.open(&ctx, path);
            if n > 1 {
                self.toasts.push(
                    &ctx,
                    Level::Info,
                    format!("opened the first of {n}: dlli shows one file at a time"),
                );
            }
        }
        if !self.modal() {
            self.keys(&ctx);
        }

        let screen = ctx.content_rect();
        ui.painter().rect_filled(screen, 0.0, p.bg);
        let rows = (screen.height() / CH).floor().max(5.0);
        let row = |i: f32| {
            Rect::from_min_size(
                Pos2::new(screen.min.x, screen.min.y + i * CH),
                Vec2::new(screen.width(), CH),
            )
        };
        let help_rows = if self.s.help { 1.0 } else { 0.0 };
        let title_r =
            Rect::from_min_size(screen.min, Vec2::new(screen.width(), titlebar::ROWS * CH));
        let status_r = row(rows - 1.0 - help_rows);
        let help_r = row(rows - 1.0);
        let dock_r = Rect::from_min_max(
            Pos2::new(screen.min.x, title_r.max.y),
            Pos2::new(screen.max.x, status_r.min.y),
        );
        // Below the last whole row: the bar colour, so the bottom edge reads as one band.
        ui.painter().rect_filled(
            Rect::from_min_max(
                Pos2::new(
                    screen.min.x,
                    (if self.s.help { help_r } else { status_r }).max.y,
                ),
                screen.max,
            ),
            0.0,
            p.bg_bar,
        );

        // Title bar with the menus.
        let menus = self.menus();
        let title = self.title();
        if title != self.title_sent {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title_sent = title.clone();
        }
        let shown_title = self
            .doc
            .as_ref()
            .map(|d| format!("{} — {}", d.file_name, d.machine_name()))
            .unwrap_or_default();
        let tout = titlebar(
            ui,
            title_r,
            crate::win::main_window(),
            "dlli",
            &menus,
            &shown_title,
            !self.modal(),
        );
        if let Some(c) = tout.action {
            self.run(&ctx, c);
        }

        // Keep focus on something that's on screen.
        if !self.s.layout.is_shown(self.focused) {
            self.focused = self
                .s
                .layout
                .side_of(self.focused)
                .and_then(|s| self.s.layout.region(s).active())
                .or(self.s.layout.center.active())
                .unwrap_or(PanelId::Overview);
        }

        // The dock.
        let mut nav: Vec<Nav> = Vec::new();
        let mut open_clicked = false;
        // A dialog or the palette owns the keyboard while it is open.
        let modal = self.modal();
        let loading = self.loading.is_some();
        let failed = self.failed;
        let generation = self.generation;
        let demangle = self.s.demangle;
        let isolate_previews = self.s.isolate_previews;
        let doc = self.doc.as_ref();
        let deps = self.deps.as_ref();
        let (views, sel, log) = (&mut self.views, &mut self.sel, &self.log[..]);
        // With nothing open, the front centre tab carries the empty state.
        let mut drawn = Vec::new();
        let center_tab = self.s.layout.center.active();
        // Where the panels the tour points at were drawn.
        let mut bodies: Vec<(PanelId, Rect)> = Vec::new();
        let dout = dock::dock(
            ui,
            dock_r,
            &mut self.s.layout,
            (!modal).then_some(self.focused),
            self.s.floats_stay,
            &mut |ui, panel, rect, bin| {
                let focused = bin.focused;
                bodies.push((panel, rect));
                if Some(panel) == center_tab && doc.is_none() && !loading {
                    let (title, help) = if failed {
                        (
                            "That file didn't open.",
                            "See the Log for why. Try another with ctrl+o.",
                        )
                    } else {
                        ("No DLL open.", "Drop one here, or press ctrl+o.")
                    };
                    if empty_state(ui, rect, title, help, Some("Open a file"), generation) {
                        open_clicked = true;
                    }
                    return BodyOut::default();
                }
                let mut cx = Cx {
                    doc,
                    loading,
                    generation,
                    focused,
                    views,
                    sel,
                    nav: &mut nav,
                    demangle,
                    isolate_previews,
                    tab: tab && focused,
                    deps,
                    log,
                    seek: bin.seek,
                };
                drawn.push((panel, (rect.height() / CH) as usize));
                panels::ui(ui, panel, rect, &mut cx)
            },
        );
        self.panel_rows.extend(drawn);
        if let Some(f) = dout.focus {
            self.focused = f;
        }
        if open_clicked {
            self.pick_file(&ctx);
        }
        let visible = (dock_r.height() / CH) as usize / 2;
        for n in nav {
            if let Nav::Save { name, bytes } = n {
                self.save_file(&ctx, &name, &bytes);
                continue;
            }
            self.navigate(n, visible);
        }

        // Status and help.
        let (mode, text) = match (&self.loading, &self.doc) {
            (Some((p, _)), _) => ("LOADING", p.display().to_string()),
            (None, _) if self.failed => {
                ("ERROR", "the last file didn't open: see the Log".to_owned())
            }
            (None, Some(d)) => (
                "READY",
                match d.scanning {
                    Some(f) => format!("scanning strings {:.0}% • {}", f * 100.0, d.path.display()),
                    None => d.path.display().to_string(),
                },
            ),
            (None, None) => ("READY", "no file".to_owned()),
        };
        let mut segs: Vec<statusbar::Item> = Vec::new();
        if let Sel::Byte(off) = self.sel {
            segs.push(statusbar::Item::new(
                None,
                format!("@ {off:08X}"),
                Seg::Selection,
            ));
        }
        if let Some(d) = &self.doc {
            segs.push(statusbar::Item::new(
                Some(icons::CPU),
                d.machine_name(),
                Seg::Badge,
            ));
            segs.push(statusbar::Item::new(
                Some(icons::FILE_BINARY),
                d.format_name(),
                Seg::Badge,
            ));
            segs.push(statusbar::Item::new(
                Some(icons::DATABASE),
                panels::size(d.bytes.len()),
                Seg::Accent,
            ));
        }
        const HINT_COLS: f32 = 8.0;
        let segs_x = statusbar(
            ui,
            status_r,
            mode,
            &text,
            &segs,
            if self.s.help { 0 } else { HINT_COLS as usize },
        );
        self.s.help = if self.s.help {
            help(ui, help_r, &self.bindings(), true, !modal)
        } else {
            // Hidden: the faint `? keys` hint sits just left of the status segments.
            let hint = Rect::from_min_max(
                Pos2::new(segs_x - HINT_COLS * CW, status_r.min.y),
                Pos2::new(segs_x, status_r.max.y),
            );
            help(ui, hint, &[], false, !modal)
        };

        // Overlays.
        if let Some(k) = self.tour {
            let body = |ps: &[PanelId]| {
                bodies
                    .iter()
                    .find(|(b, _)| ps.contains(b))
                    .map(|(_, r)| r.expand2(Vec2::new(CW, CH)))
            };
            let areas = crate::tour::Areas {
                center: center_tab.and_then(|c| body(&[c])),
                left: body(&[PanelId::Structure, PanelId::Dependencies]),
                bottom: body(&[PanelId::Strings, PanelId::Log]),
                top: title_r,
                status: Rect::from_min_max(status_r.min, screen.max),
            };
            match crate::tour::show(&ctx, k, &areas) {
                crate::tour::Out::Next if k + 1 < crate::tour::LEN => self.tour = Some(k + 1),
                crate::tour::Out::Back => self.tour = Some(k.saturating_sub(1)),
                crate::tour::Out::Next | crate::tour::Out::Close => {
                    self.tour = None;
                    self.s.tour_done = true;
                }
                crate::tour::Out::Stay => {}
            }
        }
        if self.palette.open {
            let cmds = Self::commands(&menus);
            if let Some(c) = palette(&ctx, &mut self.palette, &cmds) {
                self.run(&ctx, c);
            }
        }
        if let Some(n) = self.goto_dialog(&ctx) {
            self.navigate(n, visible);
        }
        if self.search.open {
            let nav = match &self.doc {
                Some(doc) => crate::search::show(
                    &ctx,
                    &mut self.search,
                    doc,
                    self.s.demangle,
                    self.generation,
                ),
                None => {
                    self.search.open = false;
                    None
                }
            };
            if let Some(n) = nav {
                self.navigate(n, visible);
            }
        }
        if self.settings.is_some() {
            self.settings_dialog(&ctx);
        }
        if self.about {
            self.about_dialog(&ctx);
        }
        self.confirm_dialog(&ctx);
        call::window::show(
            &ctx,
            &mut self.call,
            self.doc.as_ref(),
            self.generation,
            &mut self.s,
        );
        // Help › User guide in the Call window.
        if let Some(to) = self.call.guide.take() {
            self.guide.open_at(to);
        }
        crate::guide::show(&ctx, &mut self.guide);
        // "Show in dlli" in the Call window.
        if let Some(i) = self.call.reveal.take() {
            self.navigate(Nav::Reveal(Sel::Export(i)), visible);
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        }
        // A drop target while files hover over the window.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop"),
            ));
            painter.rect_filled(dock_r, 0.0, p.scrim);
            let t = Term::new(painter);
            t.text_center(dock_r, "Drop to open", Ink::new(p.accent).bold());
        }
        self.toasts.show(
            &ctx,
            Rect::from_min_max(dock_r.min, Pos2::new(dock_r.max.x, status_r.min.y)),
        );
        if self.gridlint {
            gridlint::overlay(&ctx);
        }
    }
}

/// The time-outs Settings and the View menu step through; 0 is none.
const TIMEOUTS: [u64; 6] = [5, 10, 30, 60, 300, 0];

fn next_timeout(now: u64) -> u64 {
    let i = TIMEOUTS.iter().position(|&t| t == now).unwrap_or(1);
    TIMEOUTS[(i + 1) % TIMEOUTS.len()]
}

fn seconds(s: u64) -> String {
    if s == 0 {
        "none".to_owned()
    } else {
        format!("{s} s")
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_has_every_panel_once() {
        let l = default_layout();
        for p in PanelId::ALL {
            assert!(l.is_open(p), "{p:?} missing");
        }
    }

    #[test]
    fn goto_parses_offsets_and_rvas() {
        let doc = crate::pe::parse::load(Path::new(r"C:\Windows\System32\kernel32.dll")).unwrap();
        assert_eq!(parse_goto("0x40", &doc), Ok(0x40));
        assert_eq!(parse_goto("40", &doc), Ok(0x40));
        let text = doc.sections.iter().find(|s| s.name == ".text").unwrap();
        assert_eq!(
            parse_goto(&format!("rva {:x}", text.va), &doc),
            Ok(text.raw_offset as usize)
        );
        assert!(parse_goto("zz", &doc).is_err());
        assert!(parse_goto("ffffffff", &doc).is_err());
    }
}
