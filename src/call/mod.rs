//! Call: runs an export of the open file, for real, in a process of its own,
//! and shows what came back. The module's own code runs (its DllMain, then
//! the export), so the first call into each file asks first.
//!
//! It lives in a window of its own ([`window`]), which draws the form
//! ([`form`]); what's here is the state behind it and the running of calls.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use egui::{Context, Rect};

use crate::ctype::cparse;
use crate::ctype::encode::{Encoded, default_value, encode, promote};
use crate::ctype::{Sig, Type, TypeDb};
use crate::pe::{Kind, PeDoc};
use crate::runner::wire::{self, Request};
use crate::runner::{self, Event, Outcome, Running};
use crate::sigs::{self, Resolved, Sources};
use crate::tui::list::ListState;
use crate::tui::pick::PickState;
use crate::tui::widgets::Level;

pub mod args;
mod decls;
mod form;
mod glyphs;
mod panel;
mod prefill;
pub(crate) mod runs;
mod script;
mod sidebar;
mod store;
pub mod window;

use args::Args;
use form::Hints;
use runs::Run;

/// Runs kept in the window for each file (`calls/*.toml` keeps the last
/// [`store::HISTORY_MAX`] of each export).
const HISTORY_MAX: usize = 200;

#[derive(Default)]
pub struct CallView {
    /// The window is up.
    pub open: bool,
    /// Bring the window to the front on its next frame.
    raise: bool,
    /// A newer Windows metadata on NuGet has been mentioned in the log.
    told_update: bool,
    /// The export to call (an index into the file's exports).
    pub export: Option<usize>,
    /// The `call_timeout` setting, set by the app each frame.
    pub timeout: Duration,
    /// The `script_timeout` setting, likewise (zero: no limit).
    pub script_timeout: Duration,
    /// Lines for the Log, taken by the app.
    pub log: Vec<(Level, String)>,
    sources: Option<(u64, Arc<Sources>)>,
    checked: Option<Instant>,
    target: Option<Target>,
    edit: Option<Edit>,
    /// The dropdown that's open, if any.
    pick: Option<Pick>,
    /// What went wrong, for the line under the buttons.
    error: Option<String>,
    /// A value that was typed and didn't fit, shown under its row.
    field_error: Option<FieldError>,
    /// Asking before the first run of this file's code.
    confirm: bool,
    confirmed: HashSet<PathBuf>,
    running: Option<Pending>,
    history: HashMap<PathBuf, Vec<Run>>,
    /// Each file's `calls/*.toml`, read when it's first wanted.
    stores: HashMap<PathBuf, store::Store>,
    /// A preset's name being typed, to save the arguments under.
    naming: Option<String>,
    /// Arguments as you left them, per (file, export).
    saved: HashMap<(PathBuf, String), (Args, Vec<String>)>,
    results: ListState,
    /// The tab shown: the form, the declarations or the script.
    pub tab: usize,
    /// Declarations shows common.h rather than the file's own.
    decls_common: bool,
    decl_editors: HashMap<PathBuf, crate::editor::view::Editor>,
    script: Option<script::ScriptTab>,
    /// The `editor` setting, set by the app each frame.
    pub editor_cmd: String,
    /// A line of Lua for the script, from the form.
    to_script: Option<String>,
    /// The file (by generation) whose declarations have been written or
    /// brought up to date once its PDB and metadata were read.
    prefilled: Option<u64>,
    /// How many exports nothing declares yet, worked out once per reread.
    undeclared: Option<usize>,
    /// Declaring exports on another thread.
    job: Option<prefill::Job>,
    /// The declarations being read on another thread, for this generation.
    loading: Option<(u64, std::sync::mpsc::Receiver<Sources>)>,
    /// The gutter's `▷` by the prototypes in the Declarations tab.
    glyphs: glyphs::Glyphs,
    /// The side bar's state.
    side: sidebar::Sidebar,
    /// The bottom panel's state.
    panel: panel::Panel,
    /// An export to show in dlli's Exports, for the app to take.
    pub reveal: Option<usize>,
    /// A page of the user guide to open (Help › User guide), for the app
    /// to take.
    pub guide: Option<&'static str>,
    /// Run or Stop picked from the menu this frame, for the tab shown.
    asked: Option<Ask>,
}

/// What the Run menu asked the tab shown to do, as its keys would.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Run,
    Stop,
}

enum Pick {
    /// The choices of the value at this path, dropped from that rect.
    Choice(Vec<usize>, Rect, PickState),
    /// The export's presets, dropped from the Presets button.
    Presets(Rect, PickState),
}

struct Target {
    generation: u64,
    export: usize,
    res: Resolved,
    names: Vec<String>,
    args: Args,
    list: ListState,
    open: HashSet<Vec<usize>>,
    /// Resolved while the PDB or the Windows metadata was still being read.
    pdb_pending: bool,
    /// The Windows metadata as it was when this was resolved.
    winmd: sigs::winmd::Status,
    /// Why it can't be called.
    refusal: Option<String>,
}

struct FieldError {
    path: Vec<usize>,
    /// About the type of a `...` argument, not its value.
    ty: bool,
    text: String,
}

struct Edit {
    path: Vec<usize>,
    text: String,
    focus: bool,
    /// Editing the type of an extra `...` argument, not its value.
    ty: bool,
}

/// What each argument is called: its declared name, or `argN`.
fn arg_names(sig: &Sig, n: usize) -> Vec<String> {
    (0..n)
        .map(|k| {
            sig.params
                .get(k)
                .and_then(|p| p.name.clone())
                .unwrap_or_else(|| format!("arg{}", k + 1))
        })
        .collect()
}

struct Pending {
    running: Running,
    file: PathBuf,
    export: String,
    /// The export's name in `calls/*.toml`.
    key: String,
    /// The arguments as they're kept there.
    saved: Vec<store::Saved>,
    sig: Sig,
    db: Arc<TypeDb>,
    args: Args,
    enc: Encoded,
    loaded: bool,
}

impl CallView {
    /// Opens the window (or brings it up) on export `i`.
    pub fn open_on(&mut self, i: usize) {
        self.pick_export(i);
        self.show();
    }

    /// Opens the window, or brings it to the front.
    pub fn show(&mut self) {
        self.open = true;
        self.raise = true;
    }

    /// Picks the export to call.
    fn pick_export(&mut self, i: usize) {
        if self.export != Some(i) {
            self.export = Some(i);
            self.edit = None;
            self.pick = None;
            self.error = None;
            self.field_error = None;
            self.confirm = false;
            self.naming = None;
        }
    }

    /// Saves what was edited, ends a script under way and lets the Lua
    /// language server go: the Call window closed, or dlli is quitting.
    /// The next window starts afresh.
    /// Saves every editor with edits now (the tab or the file shown changed).
    pub fn save_all(&mut self) {
        let mut editors: Vec<&mut crate::editor::view::Editor> =
            self.decl_editors.values_mut().collect();
        if let Some(s) = &mut self.script {
            editors.push(&mut s.editor);
        }
        for e in editors {
            if e.dirty()
                && !e.disk_changed
                && let Err(err) = e.save()
            {
                e.problem = Some(format!("can't save {}: {err}", e.path().display()));
            }
        }
    }

    pub fn shut(&mut self, why: &str) {
        let mut editors: Vec<&mut crate::editor::view::Editor> =
            self.decl_editors.values_mut().collect();
        if let Some(s) = &mut self.script {
            s.end(why);
            editors.push(&mut s.editor);
        }
        for e in editors {
            if e.dirty()
                && let Err(err) = e.save()
            {
                self.log.push((
                    Level::Error,
                    format!("can't save {}: {err}", e.path().display()),
                ));
            }
        }
        self.script = None;
    }

    /// Takes what the running call, the script and the language services
    /// have said; called by the app every frame, whether the window is up
    /// or not.
    pub fn poll(&mut self, ctx: &Context, doc: Option<&PeDoc>) {
        let mut saved = Vec::new();
        for (path, e) in &mut self.decl_editors {
            if e.poll() {
                saved.push(path.clone());
            }
            if e.save_pending() {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        if let Some(doc) = doc {
            for path in saved {
                decls::saved(self, doc, &path);
            }
        }
        // Frames to see the declaring thread through, and to start it once
        // the PDB and metadata are read.
        let waiting =
            self.loading.is_some() || self.sources.as_ref().is_some_and(|(_, s)| !s.settled());
        if self.job.is_some() || waiting {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        if let Some(s) = &mut self.script {
            if let (Some(doc), Some((_, src))) = (doc, &self.sources) {
                s.follow(doc, src);
            }
            s.editor.poll();
            if s.editor.save_pending() {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
            s.poll(self.script_timeout);
            // The timer by Run, the time-out and Stop's grace need frames.
            if s.is_running() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        if !self.told_update
            && let Some(v) = sigs::winmd::update()
        {
            self.told_update = true;
            self.log.push((
                Level::Info,
                format!(
                    "Windows API metadata {v} is on NuGet: Settings › Windows metadata gets it"
                ),
            ));
        }
        if self.target.as_ref().is_some_and(|t| t.pdb_pending) {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let Some(p) = &mut self.running else { return };
        let mut done = None;
        loop {
            match p.running.rx.try_recv() {
                Ok(Event::Loaded) => p.loaded = true,
                Ok(Event::Finished(o)) => {
                    done = Some(*o);
                    break;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50));
                    break;
                }
                Err(TryRecvError::Disconnected) => break,
            }
        }
        let gone =
            done.is_some() || matches!(p.running.rx.try_recv(), Err(TryRecvError::Disconnected));
        if gone && let Some(p) = self.running.take() {
            if let Some(o) = done {
                self.finish(p, o);
            }
            ctx.request_repaint();
        }
    }

    /// Keeps the sources and the target in step with the open file.
    fn sync(&mut self, doc: &PeDoc, generation: u64) {
        let Some(ptr) = runner::ptr_size(doc.machine) else {
            self.sources = None;
            self.target = None;
            return;
        };
        let now = Instant::now();
        let check = self
            .checked
            .is_none_or(|t| now.duration_since(t) > Duration::from_secs(1));
        if self.sources.as_ref().is_some_and(|(g, _)| *g != generation) {
            // Another file: what was read for the last one is no use.
            self.keep_args(doc);
            self.sources = None;
            self.target = None;
        }
        let reload = match &self.sources {
            Some((_, s)) => check && s.stale(doc),
            None => true,
        };
        if check {
            self.checked = Some(now);
        }
        // Read on a thread (a header dlli wrote can be thousands of lines);
        // what was read before stays in use until it's done.
        if reload && self.loading.as_ref().is_none_or(|(g, _)| *g != generation) {
            let (tx, rx) = std::sync::mpsc::channel();
            let doc = doc.clone();
            let prev = self.sources.as_ref().map(|(_, s)| s.clone());
            std::thread::Builder::new()
                .name("dlli-declarations".into())
                .spawn(move || {
                    let _ = tx.send(Sources::load(&doc, ptr, prev.as_deref()));
                })
                .expect("a thread starts");
            self.loading = Some((generation, rx));
        }
        let loaded = match &self.loading {
            Some((g, rx)) if *g == generation => match rx.try_recv() {
                Ok(s) => Some(Some(s)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(None),
            },
            Some(_) => Some(None),
            None => None,
        };
        if let Some(s) = loaded {
            self.loading = None;
            if let Some(s) = s {
                self.keep_args(doc);
                if self.sources.is_some() {
                    self.log.push((
                        Level::Info,
                        format!("reread declarations for {}", doc.file_name),
                    ));
                }
                for e in &s.errors {
                    self.log
                        .push((Level::Warning, format!("declarations: {e}")));
                }
                self.undeclared = None;
                self.sources = Some((generation, Arc::new(s)));
                self.target = None;
            }
        }
        if self.prefilled != Some(generation)
            && self.sources.as_ref().is_some_and(|(_, s)| s.settled())
        {
            self.prefilled = Some(generation);
            self.prefill(doc, generation);
        }
        self.finish_job(doc, generation);
        // The PDB or the Windows metadata has been read since: resolve again.
        let changed = self.target.as_ref().is_some_and(|t| {
            (t.pdb_pending && self.sources.as_ref().is_some_and(|(_, s)| !s.pdb_pending()))
                || ((check || t.pdb_pending) && sigs::winmd::status(ptr) != t.winmd)
        });
        if changed {
            self.keep_args(doc);
            self.target = None;
        }
        if self
            .target
            .as_ref()
            .is_some_and(|t| t.generation != generation)
        {
            self.target = None;
            self.export = None;
        }
        let Some(i) = self.export.filter(|&i| i < doc.exports.len()) else {
            self.target = None;
            return;
        };
        if self.target.as_ref().is_some_and(|t| t.export == i) {
            return;
        }
        self.keep_args(doc);
        let Some((_, sources)) = &self.sources else {
            return;
        };
        let e = &doc.exports[i];
        let mut res = sources.resolve(doc, e);
        let winmd = sigs::winmd::status(ptr);
        sigs::winmd::check_for_update();
        let pdb_pending = sources.pdb_pending() || winmd == sigs::winmd::Status::Loading;
        let fresh: Args = res
            .sig
            .params
            .iter()
            .map(|p| (p.ty.clone(), default_value(&res.db, &p.ty)))
            .collect();
        let key = (doc.path.clone(), res.sig.name.clone());
        let args = match self.saved.get(&key) {
            // Extra `...` arguments stay while the declared ones still fit.
            Some((a, extras))
                if a.len() == fresh.len() + extras.len()
                    && (extras.is_empty() || res.sig.variadic)
                    && a.iter()
                        .zip(&fresh)
                        .all(|((t, v), (ft, _))| t == ft && args::fits(&res.db, ft, v)) =>
            {
                // Extra `...` arguments: their types read again into this TypeDb.
                let mut out = a[..fresh.len()].to_vec();
                for ((_, v), text) in a[fresh.len()..].iter().zip(extras) {
                    if let Ok(ty) = extra_type(&mut res.db, text) {
                        let v = if args::fits(&res.db, &ty, v) {
                            v.clone()
                        } else {
                            default_value(&res.db, &ty)
                        };
                        out.push((ty, v));
                    }
                }
                out
            }
            _ => fresh,
        };
        let refusal = if doc.kind == Kind::Driver {
            Some("a driver runs in the kernel: it can't be called from here".into())
        } else if let Some(f) = &e.forward {
            Some(format!(
                "forwarded to {f}: open that module and call it there"
            ))
        } else if e.rva.is_none() {
            Some("an empty slot in the export table".into())
        } else {
            None
        };
        let names = arg_names(&res.sig, args.len());
        self.target = Some(Target {
            generation,
            export: i,
            res,
            names,
            args,
            list: ListState::default(),
            open: HashSet::new(),
            refusal,
            pdb_pending,
            winmd,
        });
        self.edit = None;
    }

    fn keep_args(&mut self, doc: &PeDoc) {
        if let Some(t) = &self.target {
            // Extra arguments' types as C: a type's index means nothing in
            // the next resolve's TypeDb.
            let extras = t.args[t.res.sig.params.len().min(t.args.len())..]
                .iter()
                .map(|(ty, _)| t.res.db.spell(ty, ""))
                .collect();
            self.saved.insert(
                (doc.path.clone(), t.res.sig.name.clone()),
                (t.args.clone(), extras),
            );
        }
    }

    fn start(&mut self, doc: &PeDoc) {
        self.error = None;
        self.field_error = None;
        if self.running.is_some() {
            return;
        }
        let Some(t) = &self.target else { return };
        if let Some(r) = &t.refusal {
            self.error = Some(r.clone());
            return;
        }
        if !self.confirmed.contains(&doc.path) && !self.confirm {
            self.confirm = true;
            return;
        }
        let helper = match runner::helper(doc.machine) {
            Ok(h) => h,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        let enc = match encode(&t.res.db, &t.res.sig, &t.args) {
            Ok(e) => e,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        self.confirm = false;
        self.confirmed.insert(doc.path.clone());
        let e = &doc.exports[t.export];
        let export = match &e.name {
            Some(n) => wire::Export::Name(n.clone()),
            None => wire::Export::Ordinal(e.ordinal as u16),
        };
        let req = Request {
            module: doc.path.clone(),
            export,
            pipe: String::new(),
            plan: enc.plan.clone(),
        };
        let name = t.res.sig.name.clone();
        let saved = store::to_saved(&t.res.db, &t.names, &t.args);
        let key = export_key(doc, t.export);
        self.log
            .push((Level::Info, format!("calling {name} in {}", doc.file_name)));
        self.running = Some(Pending {
            running: runner::start(helper, req, self.timeout),
            file: doc.path.clone(),
            export: name,
            key,
            saved,
            sig: t.res.sig.clone(),
            db: t.res.db.clone(),
            args: t.args.clone(),
            enc,
            loaded: false,
        });
        self.results = ListState::default();
    }

    fn finish(&mut self, p: Pending, o: Outcome) {
        let at = jiff::Timestamp::now();
        let (lines, level, summary) = runs::run_lines(&p, &o, at);
        self.log.push((level, summary));
        let run = Run {
            lines,
            open: true,
            export: p.key.clone(),
            args: p.saved.clone(),
            at,
            level,
        };
        let entry = store::Entry {
            at,
            level: match level {
                Level::Error => "error",
                Level::Warning => "warning",
                _ => "success",
            }
            .into(),
            result: run.result_text(),
            args: p.saved,
        };
        self.store(&p.file).record(&p.key, entry);
        self.save_store(&p.file);
        let h = self.history.entry(p.file.clone()).or_default();
        // The newest run shows its detail; the ones before fold away.
        for r in h.iter_mut() {
            r.open = false;
        }
        h.insert(0, run);
        h.truncate(HISTORY_MAX);
        self.results = ListState::default();
    }

    /// The file's `calls/*.toml`, read the first time it's wanted, when
    /// its runs join the history (after any of this session's).
    fn store(&mut self, file: &std::path::Path) -> &mut store::Store {
        if !self.stores.contains_key(file) {
            let (s, err) = store::Store::load(file);
            if let Some(e) = err {
                self.log.push((Level::Warning, e));
            }
            let mut old: Vec<Run> = s
                .exports()
                .flat_map(|(k, e)| e.history.iter().map(move |h| Run::from_entry(k, h)))
                .collect();
            old.sort_by_key(|r| std::cmp::Reverse(r.at));
            let h = self.history.entry(file.to_owned()).or_default();
            h.extend(old);
            h.truncate(HISTORY_MAX);
            self.stores.insert(file.to_owned(), s);
        }
        self.stores.get_mut(file).expect("just read")
    }

    fn save_store(&mut self, file: &std::path::Path) {
        if let Some(Err(e)) = self.stores.get(file).map(store::Store::save) {
            self.log.push((Level::Warning, format!("calls: {e}")));
        }
    }

    /// Forgets the file's runs, here and in `calls/*.toml`; presets stay.
    fn clear_history(&mut self, file: &std::path::Path) {
        self.store(file).clear_history();
        self.save_store(file);
        if let Some(h) = self.history.get_mut(file) {
            h.clear();
        }
        self.results = ListState::default();
    }

    /// Fills the form in with run `k`'s export and arguments.
    fn reuse(&mut self, doc: &PeDoc, generation: u64, k: usize) {
        let Some(r) = self.history.get(&doc.path).and_then(|h| h.get(k)) else {
            return;
        };
        let (key, saved) = (r.export.clone(), r.args.clone());
        let Some(i) = (0..doc.exports.len()).find(|&i| export_key(doc, i) == key) else {
            self.error = Some(format!("{key} isn't exported any more"));
            return;
        };
        self.pick_export(i);
        self.sync(doc, generation);
        self.apply_saved(&saved);
    }

    /// Puts kept arguments in the form, those that still fit.
    fn apply_saved(&mut self, saved: &[store::Saved]) {
        let Some(t) = &mut self.target else { return };
        let missed = store::restore(&mut t.res.db, &t.res.sig, &mut t.args, saved);
        t.names = arg_names(&t.res.sig, t.args.len());
        t.open.clear();
        self.edit = None;
        self.field_error = None;
        self.error = (missed > 0).then(|| {
            format!(
                "{missed} of the arguments no longer fit their declared types and were left as they were"
            )
        });
    }

    /// The open export's presets.
    fn presets(&mut self, doc: &PeDoc) -> Vec<store::Preset> {
        let Some(t) = &self.target else {
            return Vec::new();
        };
        let key = export_key(doc, t.export);
        self.store(&doc.path).presets(&key).to_vec()
    }

    /// The form's arguments as they'd be kept.
    fn saved_args(&self) -> Option<Vec<store::Saved>> {
        let t = self.target.as_ref()?;
        Some(store::to_saved(&t.res.db, &t.names, &t.args))
    }

    /// Keeps the form's arguments as preset `name` of the open export.
    fn save_preset(&mut self, doc: &PeDoc, name: &str) {
        let (Some(t), Some(args)) = (&self.target, self.saved_args()) else {
            return;
        };
        let key = export_key(doc, t.export);
        self.store(&doc.path).set_preset(&key, name, args);
        self.save_store(&doc.path);
        self.log.push((
            Level::Info,
            format!("saved preset {name} of {key} in {}", doc.file_name),
        ));
    }

    fn forget_preset(&mut self, doc: &PeDoc, name: &str) {
        let Some(t) = &self.target else { return };
        let key = export_key(doc, t.export);
        self.store(&doc.path).forget_preset(&key, name);
        self.save_store(&doc.path);
        self.log.push((
            Level::Info,
            format!("forgot preset {name} of {key} in {}", doc.file_name),
        ));
    }

    /// Once the PDB and Windows metadata have been read: starts writing
    /// `decls\<file>.h` if there isn't one, every export declared, or
    /// bringing the lines dlli wrote there (and nobody changed) up to date.
    fn prefill(&mut self, doc: &PeDoc, generation: u64) {
        let Some(path) = sigs::decl_path(doc) else {
            return;
        };
        let Some((_, s)) = &self.sources else { return };
        if self.decl_editors.get(&path).is_some_and(|e| e.dirty()) {
            // Yours to save first; refreshing under it would lose an edit.
            return;
        }
        let s = s.clone();
        self.job = Some(if path.exists() {
            let Ok(old) = std::fs::read_to_string(&path) else {
                return;
            };
            prefill::Job::refresh(generation, path, old, doc.clone(), s)
        } else {
            prefill::Job::new_file(generation, path, doc.clone(), s)
        });
    }

    /// Starts declaring the exports nothing declares yet, for the end of
    /// the file's own declarations.
    pub(super) fn add_undeclared(&mut self, doc: &PeDoc) {
        let Some(generation) = self.sources.as_ref().map(|(g, _)| *g) else {
            return;
        };
        if self.job.is_some() {
            return;
        }
        self.decls_common = false;
        let Some(ed) = decls::editor(self, doc) else {
            return;
        };
        // What's typed and not saved yet counts too.
        let (text, path) = (ed.text().to_owned(), ed.path().to_owned());
        let Some((_, s)) = &self.sources else { return };
        self.job = Some(prefill::Job::add(
            generation,
            path,
            text,
            doc.clone(),
            s.clone(),
        ));
    }

    /// Takes what the declaring thread made, once it's done.
    fn finish_job(&mut self, doc: &PeDoc, generation: u64) {
        let Some(job) = &self.job else { return };
        if job.generation != generation {
            // Another file now: dropping it stops it.
            self.job = None;
            return;
        }
        let done = match job.poll() {
            prefill::Poll::Running => return,
            prefill::Poll::Failed => {
                self.log.push((
                    Level::Warning,
                    format!("declaring {}'s exports stopped short", doc.file_name),
                ));
                self.job = None;
                return;
            }
            prefill::Poll::Done(d) => d,
        };
        let Some(job) = self.job.take() else { return };
        match done {
            prefill::Done::Nothing => {
                if job.kind == prefill::Kind::Add {
                    self.undeclared = Some(0);
                }
            }
            prefill::Done::Append { text, n } => {
                self.decls_common = false;
                if let Some(ed) = decls::editor(self, doc) {
                    ed.append(text.trim_start_matches('\n'));
                }
                self.undeclared = Some(0);
                self.log.push((
                    Level::Info,
                    format!("added {n} undeclared exports to the declarations"),
                ));
            }
            prefill::Done::Write { text, msg } => {
                // Only over what it started from: not over a file you've
                // begun since, or edits not saved yet.
                let now = std::fs::read_to_string(&job.path).ok();
                let dirty = self.decl_editors.get(&job.path).is_some_and(|e| e.dirty());
                if now != job.was || dirty {
                    self.log.push((
                        Level::Info,
                        format!(
                            "{} changed while dlli was declaring its exports, so it's \
                             left as it is: + Add N undeclared fills in the rest",
                            job.path.display()
                        ),
                    ));
                    return;
                }
                let wrote = job
                    .path
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::write(&job.path, text));
                match wrote {
                    Ok(()) => {
                        self.log.push((Level::Info, msg));
                        // Opened again from the file, and the form reads it at once.
                        self.decl_editors.remove(&job.path);
                        self.checked = None;
                        if job.kind == prefill::Kind::New {
                            // Every export is in it; the count comes back with
                            // the reread.
                            self.undeclared = Some(0);
                        }
                    }
                    Err(e) => self.log.push((
                        Level::Warning,
                        format!("can't write {}: {e}", job.path.display()),
                    )),
                }
            }
        }
    }

    /// The name an export is declared by: undecorated, as `sigs::template`
    /// writes it.
    fn short_name(doc: &PeDoc, i: usize) -> String {
        let e = &doc.exports[i];
        let raw = e
            .name
            .clone()
            .unwrap_or_else(|| format!("Ordinal{}", e.ordinal));
        let names = sigs::candidates(&raw, e.demangled.as_deref());
        names.last().cloned().unwrap_or(raw)
    }

    /// Adds this export's declaration to `decls/<file>.h` in the
    /// Declarations tab (if it isn't there) and shows it, ready to fix up
    /// and save.
    fn declare(&mut self, doc: &PeDoc) {
        let Some(t) = &self.target else { return };
        let short = Self::short_name(doc, t.export);
        let (db, sig) = (t.res.db.clone(), t.res.sig.clone());
        self.decls_common = false;
        self.tab = 1;
        let Some(ed) = decls::editor(self, doc) else {
            self.error = Some("can't find dlli.exe's folder".into());
            return;
        };
        let before = ed.text().to_owned();
        let (text, added) = sigs::template(doc, Some(&before), &db, &sig, &short);
        if let Some(range) = added {
            ed.set_text(text);
            // Just the new prototype, ready to fix up.
            ed.select(range);
        } else if let Some(at) = sigs::find_declaration(&before, &short) {
            let at = before[..at].chars().count();
            ed.select(at..at + short.chars().count());
        }
    }

    /// The form's call as a line of Lua for the script.
    fn script_line(&self, doc: &PeDoc) -> Option<String> {
        let t = self.target.as_ref()?;
        Some(script::call_line(
            &t.res.db,
            &Self::short_name(doc, t.export),
            &t.args,
        ))
    }
}

/// An export as `calls/*.toml` keys it: its name, or `#ordinal`.
fn export_key(doc: &PeDoc, i: usize) -> String {
    let e = &doc.exports[i];
    e.name.clone().unwrap_or_else(|| format!("#{}", e.ordinal))
}

/// Whether an extra `...` argument of this type can be passed.
fn extra_ok(db: &TypeDb, ty: &Type) -> bool {
    match ty.bare() {
        Type::Void | Type::Opaque(_) => false,
        Type::Ptr(_) => true,
        _ => db.complete(ty),
    }
}

/// The type of an extra `...` argument, from C (`double`, `LPCWSTR`,
/// `RECT*`), promoted as C promotes what it passes to `...`.
fn extra_type(db: &mut Arc<TypeDb>, text: &str) -> Result<Type, String> {
    let mut d = (**db).clone();
    let ty = cparse::parse_type(&mut d, text, cparse::Mode::C).map_err(|e| e.to_string())?;
    let ty = promote(&ty);
    if !extra_ok(&d, &ty) {
        return Err(format!(
            "{} can't be passed: declare it first",
            d.spell(&ty, "")
        ));
    }
    *db = Arc::new(d);
    Ok(ty)
}
