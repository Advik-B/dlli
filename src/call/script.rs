//! The Script tab: `scripts/<file>.lua` beside dlli.exe in the editor, with
//! the embedded Lua language server behind it. Run runs the script the way
//! `luajit` would: from the top, in a new process on the open file, which
//! ends with the script. Nothing lasts from one run to the next.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::{Context, Id, Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2};

use super::{Ask, CallView, Hints};
use crate::ctype::encode::{Pointer, Value};
use crate::ctype::{Type, TypeDb, cdef, luameta};
use crate::editor::lua::{self, LuaService};
use crate::editor::view::Editor;
use crate::pe::PeDoc;
use crate::runner;
use crate::session::libs::{self, Lib};
use crate::session::{Event, Run, Script};
use crate::sigs::generate::{self, Progress};
use crate::sigs::{self as sigs_mod, Sources};
use crate::tui::grid::{CH, CW, Ink, Term, truncate};
use crate::tui::select::Select;
use crate::tui::theme::pal;
use crate::tui::widgets::{button, spinner, tooltip};

/// How long a script has to notice Stop (native code can't), or its
/// process to exit after the script ended, before the process is ended.
const GRACE: Duration = Duration::from_secs(2);
/// Output lines kept.
const OUT_MAX: usize = 4000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Out {
    Info,
    Print,
    Stdout,
    Stderr,
    Result,
    Error,
    Trace,
}

/// The script running now.
struct Running {
    process: Run,
    started: Instant,
    /// When Stop was asked for, or the time-out reached.
    stop_at: Option<Instant>,
    /// When the script came to its end (its process is exiting).
    ended_at: Option<Instant>,
}

/// How the last run went, for the line by the buttons.
enum Last {
    Done(String),
    Failed(String),
}

pub struct ScriptTab {
    pub editor: Editor,
    dir: PathBuf,
    running: Option<Running>,
    last: Option<Last>,
    out: Vec<(Out, String)>,
    confirm: bool,
    /// The library's declarations as last written for the language server
    /// and scripts: (module, the TypeDb they came from).
    stub_for: Option<(PathBuf, usize)>,
    cdef: String,
    consts: Vec<(String, i64)>,
    /// Exports left out of `cdef`: their declaration is only a guess.
    unverified: Vec<String>,
    /// The declarations `cdef` was made from, for libraries' to be added to.
    db: Option<Arc<TypeDb>>,
    /// Reading the declarations of the libraries the script names, before
    /// it runs.
    preparing: Option<Preparing>,
    /// The open file's stub for the language server, as last written.
    stub: String,
    /// The names the script gives `dlli.load_from`, as of this edit, and
    /// whether their stubs need making again (a run wrote a header).
    lib_names: (Option<u64>, Vec<String>),
    libs_stale: bool,
    /// Their stubs (file stem, text) and `dlli.load_from`'s overloads, and
    /// the thread making them.
    lib_stubs: LibStubs,
    libs_job: Option<Receiver<LibStubs>>,
}

/// The libraries' stubs (file stem, text) and `dlli.load_from`'s overloads.
type LibStubs = (Vec<(String, String)>, String);

/// Stubs for the language server of the libraries `names`, from their
/// headers as they are (none is written here), and `---@overload` lines
/// that give each name its library's class.
fn lib_stubs(names: Vec<String>, script: &Path, module: &Path, machine: u16) -> LibStubs {
    let is64 = machine == 0x8664;
    let ptr = if is64 { 8 } else { 4 };
    let dir = sigs_mod::decls_dir();
    let mut stubs: Vec<(String, String)> = Vec::new();
    let mut overloads = String::new();
    for n in names {
        let Some(path) = libs::find(&n, script, module, is64) else {
            continue;
        };
        let file = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let class = luameta::lib_class(&file);
        if !n.contains(['"', '\\']) {
            overloads.push_str(&format!("---@overload fun(name: \"{n}\"): {class}\n"));
        }
        let stem = class.trim_start_matches("dlli.lib.").to_owned();
        if stubs.iter().any(|(s, _)| *s == stem) {
            continue;
        }
        let mut db = TypeDb::with_prelude(ptr);
        for f in dir
            .iter()
            .flat_map(|d| [d.join("common.h"), d.join(format!("{file}.h"))])
        {
            if let Ok(text) = std::fs::read_to_string(&f) {
                let _ = crate::ctype::cparse::parse(&mut db, &text, crate::ctype::cparse::Mode::C);
            }
        }
        stubs.push((stem, luameta::stub_as(&db, &file, &class)));
    }
    (stubs, overloads)
}

/// A run waiting on the declarations of the libraries its script names to
/// `dlli.load_from`.
struct Preparing {
    rx: Receiver<Result<Prepared, (u32, String)>>,
    cancel: Arc<AtomicBool>,
    ctx: Context,
    helper: PathBuf,
    module: PathBuf,
}

/// The run's declarations with the libraries', and what's worth saying.
struct Prepared {
    cdef: String,
    consts: Vec<(String, i64)>,
    libs: Vec<Lib>,
    notes: Vec<String>,
}

/// The declarations of the libraries `names` (with the line each is named
/// on) added to `main`'s. A library with no `decls\<name>.h` gets one
/// written, as the Call window does for a file the first time it's open.
/// Fails, with the line, on one LuaJIT couldn't load in this process.
fn prepare(
    main: &TypeDb,
    names: Vec<(String, u32)>,
    script: &Path,
    module: &Path,
    machine: u16,
    cancel: &AtomicBool,
) -> Result<Prepared, (u32, String)> {
    let is64 = machine == 0x8664;
    let ptr = if is64 { 8 } else { 4 };
    let mut db = main.clone();
    let mut libs = Vec::new();
    let mut notes = Vec::new();
    // Read once each, however many names it goes by.
    let mut read: HashMap<PathBuf, Vec<String>> = HashMap::new();
    for (name, line) in names {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Some(path) = libs::find(&name, script, module, is64) else {
            notes.push(format!(
                "{name}: not beside the script, the open file, in System32 or on PATH"
            ));
            continue;
        };
        if let Some(why) = libs::machine(&path).and_then(|m| libs::mismatch(&path, m, machine)) {
            return Err((line, why));
        }
        if let Some(unverified) = read.get(&path) {
            let unverified = unverified.clone();
            libs.push(Lib {
                name,
                path,
                unverified,
            });
            continue;
        }
        let doc = match crate::pe::parse::load(&path) {
            Ok(d) => d,
            Err(e) => {
                notes.push(format!("{name}: {e}"));
                continue;
            }
        };
        let mut s = Sources::load(&doc, ptr, None);
        if let Some(h) = sigs_mod::decl_path(&doc)
            && !h.exists()
        {
            // Its PDB and the metadata first, as long as that takes.
            let t0 = Instant::now();
            while !s.settled() && t0.elapsed() < Duration::from_secs(30) {
                if cancel.load(Ordering::Relaxed) {
                    return Err((u32::MAX, String::new()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if let Some(text) = generate::generate(&doc, &s, &Progress::default())
                && std::fs::write(&h, text).is_ok()
            {
                notes.push(format!(
                    "wrote decls\\{}.h with what {} exports",
                    doc.file_name, doc.file_name
                ));
                s = Sources::load(&doc, ptr, Some(&s));
            }
        }
        notes.extend(s.errors.iter().take(3).cloned());
        for f in db.absorb(&s.script) {
            notes.push(format!(
                "{f}: {} declares it differently from a library before it; the first is used",
                doc.file_name
            ));
        }
        read.insert(path.clone(), s.unverified.clone());
        libs.push(Lib {
            name,
            path,
            unverified: s.unverified.clone(),
        });
    }
    let mut consts: Vec<(String, i64)> = cdef::consts(&db).into_iter().collect();
    consts.sort();
    Ok(Prepared {
        cdef: cdef::cdef(&db),
        consts,
        libs,
        notes,
    })
}

fn starter(doc: &PeDoc) -> String {
    format!(
        "-- A script on {f}. ctrl+enter runs it from the top in a new process,\n\
         -- as luajit would, and the process ends with the script. What it\n\
         -- prints and returns shows in OUTPUT, below.\n\
         --\n\
         -- dlli.load() gives the library with decls\\{f}.h declared; ffi is\n\
         -- LuaJIT's. dlli.string, dlli.wstr, dlli.out, dlli.flags and the\n\
         -- rest help with C. Hover anything for its docs.\n\
         \n\
         local lib = dlli.load()\n\n",
        f = doc.file_name
    )
}

impl ScriptTab {
    fn new(ctx: &Context, doc: &PeDoc, db: &TypeDb) -> Result<Self, String> {
        let dir = lua::scripts_dir().ok_or("can't find dlli.exe's folder")?;
        // The server reads these as it starts.
        lua::set_up(&dir, &luameta::stub(db, &doc.file_name))
            .map_err(|e| format!("can't write {}: {e}", dir.display()))?;
        let path = dir.join(format!("{}.lua", doc.file_name));
        if !path.exists() {
            std::fs::write(&path, starter(doc))
                .map_err(|e| format!("can't write {}: {e}", path.display()))?;
        }
        let c = ctx.clone();
        let service = LuaService::start(&dir, move || c.request_repaint());
        Ok(Self {
            editor: Editor::open(&path, Box::new(service)),
            dir,
            running: None,
            last: None,
            out: Vec::new(),
            confirm: false,
            stub_for: None,
            cdef: String::new(),
            unverified: Vec::new(),
            consts: Vec::new(),
            db: None,
            preparing: None,
            stub: String::new(),
            lib_names: (None, Vec::new()),
            libs_stale: false,
            lib_stubs: (Vec::new(), String::new()),
            libs_job: None,
        })
    }

    fn say(&mut self, kind: Out, text: &str) {
        for l in text.trim_end_matches('\n').split('\n') {
            self.out.push((kind, l.trim_end_matches('\r').to_owned()));
        }
        let over = self.out.len().saturating_sub(OUT_MAX);
        self.out.drain(..over);
    }

    /// Keeps the stub, the cdef and the open file in step with the module
    /// and its declarations.
    pub(super) fn follow(&mut self, doc: &PeDoc, src: &Sources) {
        self.follow_libs(doc);
        let db = &src.script;
        let key = (doc.path.clone(), Arc::as_ptr(db) as usize);
        if self.stub_for.as_ref() == Some(&key) {
            return;
        }
        let module_changed = self.stub_for.as_ref().is_none_or(|(m, _)| *m != doc.path);
        self.stub_for = Some(key);
        self.stub = luameta::stub(db, &doc.file_name);
        self.write_stubs();
        self.cdef = cdef::cdef(db);
        self.db = Some(db.clone());
        self.unverified.clone_from(&src.unverified);
        self.consts = cdef::consts(db).into_iter().collect();
        self.consts.sort();
        if module_changed {
            let path = self.dir.join(format!("{}.lua", doc.file_name));
            if !path.exists() {
                let _ = std::fs::write(&path, starter(doc));
            }
            if self.editor.path() != path {
                if self.editor.dirty() {
                    let _ = self.editor.save();
                }
                self.editor.retarget(&path);
            }
            // A run belongs to one module.
            if self
                .running
                .as_ref()
                .is_some_and(|r| r.process.module != doc.path)
            {
                self.end("the open file changed");
            }
        }
    }

    /// Ends the script under way, if any, now.
    pub(super) fn end(&mut self, why: &str) {
        if let Some(mut r) = self.running.take() {
            r.process.kill();
            if r.ended_at.is_none() {
                self.say(Out::Error, &format!("error: {why}"));
                self.last = Some(Last::Failed(why.to_owned()));
            }
        }
    }

    /// Writes the stubs the language server reads.
    fn write_stubs(&mut self) {
        let (libs, overloads) = &self.lib_stubs;
        if let Ok(changed) = lua::set_up_with(&self.dir, &self.stub, libs, overloads) {
            self.editor.service().files_changed(&changed);
        }
    }

    /// Keeps the stubs of the libraries the script names to
    /// `dlli.load_from` in step with it: made again on a thread when the
    /// names change.
    fn follow_libs(&mut self, doc: &PeDoc) {
        if let Some(rx) = &self.libs_job {
            match rx.try_recv() {
                Ok(made) => {
                    self.lib_stubs = made;
                    self.libs_job = None;
                    self.write_stubs();
                }
                Err(TryRecvError::Disconnected) => self.libs_job = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let version = self.editor.version();
        if self.lib_names.0 == Some(version) && !self.libs_stale {
            return;
        }
        let mut names: Vec<String> = libs::literals(self.editor.text())
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        names.dedup();
        let same = names == self.lib_names.1;
        self.lib_names = (Some(version), names.clone());
        if same && !std::mem::take(&mut self.libs_stale) {
            return;
        }
        if names.is_empty() {
            self.lib_stubs = (Vec::new(), String::new());
            self.write_stubs();
            return;
        }
        let (tx, rx) = mpsc::channel();
        let (script, module, machine) = (
            self.editor.path().to_path_buf(),
            doc.path.clone(),
            doc.machine,
        );
        let made = std::thread::Builder::new()
            .name("dlli-lib-stubs".into())
            .spawn(move || {
                let _ = tx.send(lib_stubs(names, &script, &module, machine));
            });
        if made.is_ok() {
            self.libs_job = Some(rx);
        }
    }

    /// Takes what the script has said; called every frame. `timeout` is
    /// the `script_timeout` setting (zero: none).
    pub fn poll(&mut self, timeout: Duration) {
        // The libraries' declarations, read: now it can start.
        if let Some(p) = &self.preparing {
            let got = match p.rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err((
                    u32::MAX,
                    "reading the libraries' declarations failed".into(),
                ))),
            };
            if let Some(r) = got {
                let p = self.preparing.take().expect("just seen");
                match r {
                    Ok(prep) => {
                        for n in &prep.notes {
                            self.say(Out::Info, n);
                        }
                        // It may have written a header: their stubs again.
                        self.libs_stale = true;
                        self.launch(
                            &p.ctx,
                            p.helper,
                            &p.module,
                            &prep.cdef,
                            prep.consts,
                            prep.libs,
                        );
                    }
                    Err((line, why)) => {
                        self.say(Out::Error, &format!("error: {why}"));
                        if line != u32::MAX {
                            self.editor.mark(line, why.clone());
                            self.editor.goto(line, 0);
                        }
                        self.last = Some(Last::Failed(why));
                    }
                }
            }
        }
        let mut events = Vec::new();
        if let Some(r) = &self.running {
            while let Ok(e) = r.process.rx.try_recv() {
                events.push(e);
            }
        }
        for e in events {
            match e {
                Event::Ready { pid } => self.say(Out::Info, &format!("started in process {pid}")),
                Event::Print(text) => self.say(Out::Print, &text),
                Event::Output { err, text } => {
                    self.say(if err { Out::Stderr } else { Out::Stdout }, &text)
                }
                Event::Done { values, micros } => {
                    let took = took(micros);
                    let line = if values.is_empty() {
                        format!("✓ done  {took}")
                    } else {
                        format!("✓ returned {}  {took}", values.join(", "))
                    };
                    self.say(Out::Result, &line);
                    self.last = Some(Last::Done(format!("✓ done in {took}")));
                    if let Some(r) = &mut self.running {
                        r.ended_at = Some(Instant::now());
                    }
                }
                Event::Error {
                    message,
                    traceback,
                    line,
                    micros,
                } => {
                    self.say(Out::Error, &format!("error: {message}  {}", took(micros)));
                    // dlli's own frames (the runtime's xpcall) say nothing useful.
                    let trace: Vec<&str> = traceback
                        .lines()
                        .filter(|l| {
                            !l.contains("dlli/runtime.lua") && !l.contains("in function 'xpcall'")
                        })
                        .collect();
                    if trace.len() > 1 {
                        self.say(Out::Trace, &trace.join("\n"));
                    }
                    if let Some(l) = line {
                        let at = l.saturating_sub(1);
                        self.editor.mark(at, message.clone());
                        self.editor.goto(at, 0);
                    }
                    self.last = Some(Last::Failed(message));
                    if let Some(r) = &mut self.running {
                        r.ended_at = Some(Instant::now());
                    }
                }
                Event::Ended(why) => {
                    // A script that ended said so already; one that didn't
                    // was taken down (a crash, os.exit, the module).
                    if self.running.as_ref().is_some_and(|r| r.ended_at.is_none()) {
                        self.say(Out::Error, &format!("error: {why}"));
                        self.last = Some(Last::Failed(why));
                    }
                    self.running = None;
                }
            }
        }
        let Some(r) = &mut self.running else { return };
        let now = Instant::now();
        // The time-out: ask it to stop, as Stop does.
        if !timeout.is_zero()
            && r.stop_at.is_none()
            && r.ended_at.is_none()
            && r.started.elapsed() > timeout
        {
            r.process.stop();
            r.stop_at = Some(now);
            let s = timeout.as_secs();
            self.say(
                Out::Info,
                &format!("stopping: it ran past the {s} s time-out (Settings › Script time-out)"),
            );
            return;
        }
        if r.ended_at.is_some_and(|t| now - t > GRACE) {
            // The script is over but the process hangs on (the module's
            // clean-up, say): end it.
            self.say(
                Out::Info,
                "the process didn't exit after the script; ended it",
            );
            self.end("");
        } else if r.stop_at.is_some_and(|t| now - t > GRACE) {
            self.end("the script didn't stop within 2 s (stuck in native code?), so its process was ended");
        }
    }

    fn run(
        &mut self,
        ctx: &Context,
        doc: &PeDoc,
        confirmed: &mut std::collections::HashSet<PathBuf>,
    ) {
        if self.is_running() {
            return;
        }
        if !confirmed.contains(&doc.path) && !self.confirm {
            self.confirm = true;
            return;
        }
        self.confirm = false;
        confirmed.insert(doc.path.clone());
        if self.editor.dirty()
            && let Err(e) = self.editor.save()
        {
            self.say(Out::Error, &format!("error: couldn't save the script: {e}"));
        }
        let helper = match runner::helper(doc.machine) {
            Ok(h) => h,
            Err(e) => {
                self.say(Out::Error, &format!("error: {e}"));
                self.last = Some(Last::Failed(e));
                return;
            }
        };
        let name = self
            .editor
            .path()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.editor.clear_mark();
        self.say(Out::Info, &format!("── running {name}"));
        // Libraries it names to dlli.load_from are declared with the
        // module: read theirs first, on a thread (a header may need writing).
        let names = libs::literals(self.editor.text());
        if let (false, Some(db)) = (names.is_empty(), self.db.clone()) {
            let mut shown: Vec<&str> = names.iter().map(|(n, _)| n.as_str()).collect();
            shown.dedup();
            self.say(
                Out::Info,
                &format!("reading the declarations of {}", shown.join(", ")),
            );
            let (tx, rx) = mpsc::channel();
            let cancel = Arc::new(AtomicBool::new(false));
            let (stop, script, module, machine) = (
                cancel.clone(),
                self.editor.path().to_path_buf(),
                doc.path.clone(),
                doc.machine,
            );
            let c = ctx.clone();
            let made = std::thread::Builder::new()
                .name("dlli-libs".into())
                .spawn(move || {
                    let _ = tx.send(prepare(&db, names, &script, &module, machine, &stop));
                    c.request_repaint();
                });
            if made.is_ok() {
                self.preparing = Some(Preparing {
                    rx,
                    cancel,
                    ctx: ctx.clone(),
                    helper,
                    module: doc.path.clone(),
                });
                return;
            }
        }
        let (cdef, consts) = (self.cdef.clone(), self.consts.clone());
        self.launch(ctx, helper, &doc.path, &cdef, consts, Vec::new());
    }

    /// Starts the process.
    fn launch(
        &mut self,
        ctx: &Context,
        helper: PathBuf,
        module: &Path,
        cdef: &str,
        consts: Vec<(String, i64)>,
        libs: Vec<Lib>,
    ) {
        let c = ctx.clone();
        let started = Run::start(
            helper,
            Script {
                module,
                cdef,
                consts,
                path: self.editor.path(),
                chunk: self.editor.text(),
                unverified: self.unverified.clone(),
                libs,
            },
            move || c.request_repaint(),
        );
        match started {
            Ok(process) => {
                self.running = Some(Running {
                    process,
                    started: Instant::now(),
                    stop_at: None,
                    ended_at: None,
                });
                self.last = None;
            }
            Err(e) => {
                self.say(Out::Error, &format!("error: the script didn't start: {e}"));
                self.last = Some(Last::Failed(e));
            }
        }
    }

    fn stop(&mut self) {
        if let Some(p) = self.preparing.take() {
            p.cancel.store(true, Ordering::Relaxed);
            self.say(Out::Info, "stopped before it started");
            self.last = Some(Last::Failed("stopped".into()));
        }
        if let Some(r) = &mut self.running
            && r.stop_at.is_none()
            && r.ended_at.is_none()
        {
            r.process.stop();
            r.stop_at = Some(Instant::now());
        }
    }

    /// Whether a script is running (and its process is up).
    pub(super) fn is_running(&self) -> bool {
        self.running.is_some() || self.preparing.is_some()
    }
}

fn took(micros: u64) -> String {
    if micros < 1000 {
        format!("{micros} µs")
    } else if micros < 1_000_000 {
        format!("{:.1} ms", micros as f64 / 1000.0)
    } else {
        format!("{:.2} s", micros as f64 / 1e6)
    }
}

pub(super) fn ui(ui: &mut Ui, rect: Rect, v: &mut CallView, doc: Option<&PeDoc>) -> Hints {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let term = Term::new(ui.painter().clone());
    let x0 = rect.min.x + CW;
    let Some(doc) = doc else {
        term.text_center(
            rect,
            "Open a DLL in dlli to script it.",
            Ink::new(p.fg_muted),
        );
        return Vec::new();
    };
    if runner::ptr_size(doc.machine).is_none() {
        let msg = format!(
            "Can't run scripts against {} code: only x64 and x86.",
            doc.machine_name()
        );
        term.text_center(rect, &msg, Ink::new(p.fg_muted));
        return Vec::new();
    }
    let Some(src) = v.sources.as_ref().map(|(_, s)| s.clone()) else {
        term.text_center(rect, "Reading the declarations…", Ink::new(p.fg_muted));
        return Vec::new();
    };
    if v.script.is_none() {
        match ScriptTab::new(&ctx, doc, &src.script) {
            Ok(s) => v.script = Some(s),
            Err(e) => {
                term.text_center(rect, &e, Ink::new(p.error));
                return Vec::new();
            }
        }
    }
    let editor_cmd = v.editor_cmd.clone();
    let add = v.to_script.take();
    let asked = v.asked.take();
    let confirmed = &mut v.confirmed;
    let Some(s) = &mut v.script else {
        return Vec::new();
    };
    s.follow(doc, &src);
    if let Some(line) = add {
        s.editor.append(&line);
    }

    // Keys first, so the editor doesn't take them. While Run asks first,
    // enter answers yes and esc no, as in the form.
    let asking = s.confirm;
    let (run_key, stop_key, yes_key, no_key) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND, Key::Enter),
            i.consume_key(Modifiers::COMMAND, Key::Period),
            asking && i.consume_key(Modifiers::NONE, Key::Enter),
            asking && i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });

    // The row of buttons, and how the script stands. The problem count
    // sits at the right, by Open; the rest of the row fits before it.
    let y = rect.min.y;
    let end = s
        .editor
        .problems_badge(ui, Pos2::new(rect.max.x - 12.0 * CW, y))
        .unwrap_or(rect.max.x - 10.0 * CW);
    let mut run = run_key || yes_key || asked == Some(Ask::Run);
    let mut stop = stop_key || asked == Some(Ask::Stop);
    let mut x;
    if s.confirm {
        let msg = format!(
            "Runs {}'s DllMain, then your script, in a new process.",
            doc.file_name
        );
        // "Run it" and "Cancel" take 10 columns each, with a gap before
        // each and one before the count.
        let room = (((end - x0) / CW) as usize).saturating_sub(23);
        let w = term.text(Pos2::new(x0, y), &truncate(&msg, room), Ink::new(p.warning));
        let yes = button(ui, Pos2::new(w + CW, y), "Run it", true);
        let no = button(ui, yes.rect.max + Vec2::new(CW, -CH), "Cancel", false);
        run |= yes.clicked();
        if no.clicked() || no_key {
            s.confirm = false;
        }
        x = no.rect.max.x;
    } else {
        let main = if s.is_running() {
            let b = button(ui, Pos2::new(x0, y), "Stop", false);
            tooltip(
                &ctx,
                &b,
                "ctrl+. — its process is ended if the script doesn't stop within 2 s",
            );
            stop |= b.clicked();
            b
        } else {
            let b = button(ui, Pos2::new(x0, y), "Run", true);
            tooltip(
                &ctx,
                &b,
                "ctrl+enter — runs the script from the top in a new process",
            );
            run |= b.clicked();
            b
        };
        x = main.rect.max.x + 2.0 * CW;
        let (note, ink) = match (&s.running, &s.last) {
            (Some(r), _) => {
                let what = if r.stop_at.is_some() {
                    "stopping"
                } else {
                    "running"
                };
                ctx.request_repaint_after(Duration::from_millis(100));
                (
                    format!(
                        "{} {what} {:.1} s",
                        spinner(&ctx),
                        r.started.elapsed().as_secs_f32()
                    ),
                    Ink::new(p.info),
                )
            }
            (None, Some(Last::Done(t))) => (t.clone(), Ink::new(p.success)),
            (None, Some(Last::Failed(why))) => (
                truncate(&format!("error: {}", why.lines().next().unwrap_or("")), 48),
                Ink::new(p.error),
            ),
            (None, None) => ("not run yet".into(), Ink::new(p.fg_muted)),
        };
        x = term.text(Pos2::new(x, y), &note, ink);
    }
    // The file changed on disk under edits here: which one wins.
    let (mut reload, mut keep) = (false, false);
    if s.editor.disk_changed {
        let w = term.text(
            Pos2::new(x + 2.0 * CW, y),
            "changed on disk ",
            Ink::new(p.warning),
        );
        let r = button(ui, Pos2::new(w, y), "Reload", false);
        let k = button(ui, r.rect.max + Vec2::new(CW, -CH), "Keep mine", false);
        tooltip(
            &ctx,
            &r,
            "take the file as it is on disk, dropping the edits here",
        );
        tooltip(
            &ctx,
            &k,
            "keep the edits here; they are saved over the file",
        );
        (reload, keep) = (r.clicked(), k.clicked());
    }
    let status = if s.editor.disk_changed {
        None
    } else if let Some(e) = &s.editor.problem {
        Some(format!("error: {e}"))
    } else if s.editor.save_pending() {
        Some("● unsaved".into())
    } else {
        s.editor.status()
    };
    if let Some(st) = status {
        let room = ((end - x) / CW) as usize;
        if room > 4 {
            term.text(
                Pos2::new(x + 2.0 * CW, y),
                &truncate(&st, room - 4),
                Ink::new(if st.starts_with("error:") {
                    p.error
                } else {
                    p.fg_muted
                }),
            );
        }
    }
    let ext = button(ui, Pos2::new(rect.max.x - 10.0 * CW, y), "Open ↗", false);
    tooltip(
        &ctx,
        &ext,
        "open the script in your editor (the `editor` setting in dlli.toml)",
    );
    if ext.clicked() {
        // Saved first, so the other editor sees what's here.
        let saved = if s.editor.dirty() {
            s.editor
                .save()
                .map_err(|e| format!("can't save {}: {e}", s.editor.path().display()))
        } else {
            Ok(())
        };
        let (line, col) = s.editor.cursor_line_col();
        let opened = saved
            .and_then(|()| crate::config::open_in_editor(&editor_cmd, s.editor.path(), line, col));
        if let Err(e) = opened {
            s.say(Out::Error, &format!("error: {e}"));
        }
    }
    if reload {
        s.editor.reload();
    }
    if keep {
        s.editor.keep_mine();
    }

    // The editor; what it prints goes to the panel's OUTPUT.
    let body = Rect::from_min_max(Pos2::new(rect.min.x, y + 2.0 * CH), rect.max);
    let eo = s.editor.show(ui, body);
    if let Some(t) = eo.open {
        // Into the stubs: those are dlli's, shown in the outside editor.
        if let Err(e) =
            crate::config::open_in_editor(&editor_cmd, &t.path, t.pos.line + 1, t.pos.col + 1)
        {
            s.say(Out::Error, &e);
        }
    }

    // --- what was asked for -------------------------------------------------------------
    if stop {
        s.stop();
    }
    if run {
        s.run(&ctx, doc, confirmed);
    }

    let mut hints: Hints = vec![("ctrl+enter", "run")];
    if s.is_running() {
        hints.push(("ctrl+.", "stop"));
    }
    hints.extend([
        ("ctrl+space", "complete"),
        ("F12", "definition"),
        ("F8", "next problem"),
        ("ctrl+s", "save"),
    ]);
    hints
}

/// What the script printed and returned, in `rect`: the panel's OUTPUT.
/// It keeps to the end as lines come; drag over lines to copy them.
pub(super) fn output(ui: &mut Ui, rect: Rect, v: &mut CallView) {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let term = Term::new(ui.painter_at(rect));
    let x0 = rect.min.x + CW;
    let cols = ((rect.width() / CW) as usize).saturating_sub(2);
    let sel_id = Id::unique("script-out-sel");
    let empty = Vec::new();
    let out = v.script.as_ref().map_or(&empty, |s| &s.out);
    let _ = &ctx;
    let out_r = rect;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(out_r).id_salt("script-out"));
    if out.is_empty() {
        term.text(
            Pos2::new(x0, rect.min.y),
            "What a script prints and returns shows here.",
            Ink::new(p.fg_muted),
        );
    } else {
        let n = out.len();
        let mut sel = None;
        egui::ScrollArea::vertical()
            .id_salt("script-out-scroll")
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show_rows(&mut child, CH, n, |ui, range| {
                let t = Term::new(ui.painter().clone());
                let sel = sel.get_or_insert_with(|| Select::begin(ui.painter(), sel_id, out_r));
                for i in range {
                    let (r, _) =
                        ui.allocate_exact_size(Vec2::new(out_r.width(), CH), Sense::hover());
                    sel.row(i, r, r.min.x + CW);
                    let (kind, text) = &out[i];
                    let ink = match kind {
                        Out::Info => Ink::new(p.fg_muted),
                        Out::Print => Ink::new(p.fg),
                        Out::Stdout => Ink::new(p.fg_muted),
                        Out::Stderr => Ink::new(p.warning),
                        Out::Result => Ink::new(p.success),
                        Out::Error => Ink::new(p.error).bold(),
                        Out::Trace => Ink::new(p.fg_muted),
                    };
                    t.text(Pos2::new(r.min.x + CW, r.min.y), &truncate(text, cols), ink);
                }
            });
        if let Some(sel) = sel {
            sel.finish::<()>(ui, n, |i| out[i].1.clone(), |_| Vec::new());
        }
    }
}

/// Whether there's output to clear or copy.
pub(super) fn has_output(v: &CallView) -> bool {
    v.script.as_ref().is_some_and(|s| !s.out.is_empty())
}

/// Forgets the output (OUTPUT's Clear).
pub(super) fn clear_output(ui: &Ui, v: &mut CallView) {
    if let Some(s) = &mut v.script {
        s.out.clear();
    }
    Select::clear(ui, Id::unique("script-out-sel"));
}

/// All of the output, a line each (OUTPUT's Copy).
pub(super) fn output_text(v: &CallView) -> String {
    v.script.as_ref().map_or_else(String::new, |s| {
        s.out
            .iter()
            .map(|(_, t)| t.as_str())
            .collect::<Vec<_>>()
            .join(
                "
",
            )
    })
}

/// A Lua string literal: LuaJIT reads `\ddd` bytes, not `\u{…}`.
fn lua_string(s: &str) -> String {
    let mut out = String::from("\"");
    for b in s.bytes() {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{b}")),
        }
    }
    out.push('"');
    out
}

/// A form value as Lua, for the line the form adds to the script.
fn lua_value(db: &TypeDb, ty: &Type, v: &Value) -> String {
    let spell = |t: &Type| db.spell(t, "").replace('\'', "");
    match (v, ty.bare()) {
        // LuaJIT numbers are doubles: 64-bit values need its LL/ULL literals.
        (Value::Int(i), Type::Int { bytes: 8, signed }) => {
            if *signed {
                format!("{i}LL")
            } else {
                format!("0x{:X}ULL", *i as u64)
            }
        }
        (Value::Int(i), _) => i.to_string(),
        (Value::Float(f), _) => {
            let s = f.to_string();
            if s.contains(['.', 'e', 'n', 'i']) {
                s
            } else {
                format!("{s}.0")
            }
        }
        (Value::Ptr(Pointer::Null), _) => "nil".into(),
        (Value::Ptr(Pointer::Addr(a)), _) => format!("ffi.cast('void*', 0x{a:X})"),
        (Value::Ptr(Pointer::Str(s)), Type::Ptr(to)) if db.size_of(to) == 2 => {
            format!(
                "nil --[[ L{} : wide strings need ffi.new('wchar_t[?]', …) ]]",
                lua_string(s)
            )
        }
        (Value::Ptr(Pointer::Str(s)), _) => lua_string(s),
        (Value::Ptr(Pointer::Buf(n)), Type::Ptr(to)) => format!("ffi.new('{}[{n}]')", spell(to)),
        (Value::Ptr(Pointer::To(inner)), Type::Ptr(to)) => {
            format!(
                "ffi.new('{}[1]', {{{}}})",
                spell(to),
                lua_init(db, to, inner)
            )
        }
        (Value::Record(_) | Value::Union { .. } | Value::Array(_), _) => {
            format!("ffi.new('{}', {})", spell(ty), lua_init(db, ty, v))
        }
        _ => format!("ffi.new('{}')", spell(ty)),
    }
}

/// A value inside an `ffi.new` initializer: structs and arrays as tables,
/// a union by the name of the member that's set.
fn lua_init(db: &TypeDb, ty: &Type, v: &Value) -> String {
    match (v, ty.bare()) {
        (Value::Record(vs), Type::Record(i)) => {
            let fields = &db.records[*i].fields;
            let parts: Vec<String> = fields
                .iter()
                .zip(vs)
                .map(|(f, v)| lua_init(db, &f.ty, v))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
        (Value::Union { active, fields }, Type::Record(i)) => {
            match (db.records[*i].fields.get(*active), fields.get(*active)) {
                (Some(f), Some(v)) => match &f.name {
                    Some(name) => format!("{{{name} = {}}}", lua_init(db, &f.ty, v)),
                    None if *active == 0 => format!("{{{}}}", lua_init(db, &f.ty, v)),
                    None => "{}".into(),
                },
                _ => "{}".into(),
            }
        }
        (Value::Array(vs), Type::Array(e, _)) => {
            let parts: Vec<String> = vs.iter().map(|v| lua_init(db, e, v)).collect();
            format!("{{{}}}", parts.join(", "))
        }
        (Value::Text(s), _) => lua_string(s),
        _ => lua_value(db, ty, v),
    }
}

/// The form's call as a line of Lua.
pub(super) fn call_line(db: &TypeDb, name: &str, args: &[(Type, Value)]) -> String {
    let args: Vec<String> = args.iter().map(|(t, v)| lua_value(db, t, v)).collect();
    format!("print(lib.{name}({}))", args.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_calls_as_lua() {
        let mut db = TypeDb::with_prelude(8);
        crate::ctype::cparse::parse(
            &mut db,
            "typedef struct P { int x, y; } P;",
            crate::ctype::cparse::Mode::C,
        )
        .unwrap();
        let int = Type::int(4, true);
        let pc = Type::Ptr(Box::new(Type::int(1, true)));
        let pw = Type::Ptr(Box::new(Type::int(2, false)));
        let p = db.typedefs["P"].clone();
        let args = vec![
            (int.clone(), Value::Int(0x20)),
            (pc.clone(), Value::Ptr(Pointer::Str("hi \"you\"\nñ".into()))),
            (pw, Value::Ptr(Pointer::Str("w".into()))),
            (pc, Value::Ptr(Pointer::Null)),
            (p.clone(), Value::Record(vec![Value::Int(1), Value::Int(2)])),
            (Type::int(8, true), Value::Int(-5)),
            (Type::int(8, false), Value::Int(-1)),
            (
                Type::Ptr(Box::new(p)),
                Value::Ptr(Pointer::To(Box::new(Value::Record(vec![
                    Value::Int(3),
                    Value::Int(4),
                ])))),
            ),
        ];
        let line = call_line(&db, "F", &args);
        assert_eq!(
            line,
            "print(lib.F(32, \"hi \\\"you\\\"\\n\\195\\177\", nil --[[ L\"w\" : wide strings need ffi.new('wchar_t[?]', …) ]], nil, ffi.new('P', {1, 2}), -5LL, 0xFFFFFFFFFFFFFFFFULL, ffi.new('P[1]', {{3, 4}})))"
        );
    }
}
