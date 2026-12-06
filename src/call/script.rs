//! The Script tab: `scripts/<file>.lua` beside dlli.exe in the editor, with
//! the embedded Lua language server behind it. Run runs the script the way
//! `luajit` would: from the top, in a new process on the open file, which
//! ends with the script. Nothing lasts from one run to the next.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Context, Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2};

use super::{CallView, Hints};
use crate::ctype::encode::{Pointer, Value};
use crate::ctype::{Type, TypeDb, cdef, luameta};
use crate::editor::lua::{self, LuaService};
use crate::editor::view::Editor;
use crate::pe::PeDoc;
use crate::runner;
use crate::session::{Event, Run, Script};
use crate::sigs::Sources;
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
}

fn starter(doc: &PeDoc) -> String {
    format!(
        "-- A script on {f}. ctrl+enter runs it from the top in a new process,\n\
         -- as luajit would, and the process ends with the script. What it\n\
         -- prints and returns shows below.\n\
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
        let db = &src.script;
        let key = (doc.path.clone(), Arc::as_ptr(db) as usize);
        if self.stub_for.as_ref() == Some(&key) {
            return;
        }
        let module_changed = self.stub_for.as_ref().is_none_or(|(m, _)| *m != doc.path);
        self.stub_for = Some(key);
        if let Ok(changed) = lua::set_up(&self.dir, &luameta::stub(db, &doc.file_name)) {
            self.editor.service().files_changed(&changed);
        }
        self.cdef = cdef::cdef(db);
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

    /// Takes what the script has said; called every frame. `timeout` is
    /// the `script_timeout` setting (zero: none).
    pub fn poll(&mut self, timeout: Duration) {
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
        if self.running.is_some() {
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
        let c = ctx.clone();
        let started = Run::start(
            helper,
            Script {
                module: &doc.path,
                cdef: &self.cdef,
                consts: self.consts.clone(),
                path: self.editor.path(),
                chunk: self.editor.text(),
                unverified: self.unverified.clone(),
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
        self.running.is_some()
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
    let cols = ((rect.width() / CW) as usize).saturating_sub(2);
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
    let mut run = run_key || yes_key;
    let mut stop = stop_key;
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
        let main = if s.running.is_some() {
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

    // The editor above, the output below.
    let out_rows = ((rect.height() / CH) * 0.32).clamp(5.0, 16.0).floor();
    let split = rect.max.y - out_rows * CH;
    let body = Rect::from_min_max(
        Pos2::new(rect.min.x, y + 2.0 * CH),
        Pos2::new(rect.max.x, split - CH),
    );
    let eo = s.editor.show(ui, body);
    if let Some(t) = eo.open {
        // Into the stubs: those are dlli's, shown in the outside editor.
        if let Err(e) =
            crate::config::open_in_editor(&editor_cmd, &t.path, t.pos.line + 1, t.pos.col + 1)
        {
            s.say(Out::Error, &e);
        }
    }

    // --- output -----------------------------------------------------------------
    let sep = split - CH;
    term.hline(
        rect.min.x,
        rect.max.x,
        sep,
        egui::Stroke::new(1.0, p.border),
    );
    let label_r = Rect::from_min_size(Pos2::new(x0, sep), Vec2::new(8.0 * CW, CH));
    term.fill(label_r, p.bg);
    term.text(Pos2::new(x0 + CW, sep), "output", Ink::new(p.fg_muted));
    let sel_id = ui.scope_id().with("script-out-sel");
    if !s.out.is_empty() {
        let cr = Rect::from_min_size(
            Pos2::new(rect.max.x - 8.0 * CW, sep),
            Vec2::new(7.0 * CW, CH),
        );
        let resp = ui.interact(cr, ui.scope_id().with("script-clear"), Sense::click());
        term.fill(cr, p.bg);
        term.text(
            cr.min + Vec2::new(CW, 0.0),
            "Clear",
            Ink::new(if resp.hovered() { p.error } else { p.fg_muted }),
        );
        tooltip(&ctx, &resp, "forget the output");
        if resp.clicked() {
            s.out.clear();
            Select::clear(ui, sel_id);
        }
        // Copies the whole output; drag over it to copy a part.
        let now = ctx.input(|i| i.time);
        let copied: Option<f64> = ctx.data(|d| d.get_temp(sel_id.with("copied")));
        let just = copied.is_some_and(|t| now - t < 1.5);
        let label = if just { "✓ Copied" } else { "Copy" };
        let w = label.chars().count() as f32 + 2.0;
        let cp = Rect::from_min_size(Pos2::new(cr.min.x - w * CW, sep), Vec2::new(w * CW, CH));
        let resp = ui.interact(cp, ui.scope_id().with("script-copy"), Sense::click());
        term.fill(cp, p.bg);
        let c = if just {
            p.success
        } else if resp.hovered() {
            p.accent
        } else {
            p.fg_muted
        };
        term.text(cp.min + Vec2::new(CW, 0.0), label, Ink::new(c));
        tooltip(
            &ctx,
            &resp,
            "copy all of the output; drag over lines to copy some",
        );
        if resp.clicked() {
            let all: Vec<&str> = s.out.iter().map(|(_, t)| t.as_str()).collect();
            ctx.copy_text(all.join(
                "
",
            ));
            ctx.data_mut(|d| d.insert_temp(sel_id.with("copied"), now));
        }
    }
    let out_r = Rect::from_min_max(Pos2::new(rect.min.x, split), rect.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(out_r).id_salt("script-out"));
    if s.out.is_empty() {
        term.text(
            Pos2::new(x0, split),
            "What the script prints and returns shows here.",
            Ink::new(p.fg_muted),
        );
    } else {
        let n = s.out.len();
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
                    let (kind, text) = &s.out[i];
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
            sel.finish::<()>(ui, n, |i| s.out[i].1.clone(), |_| Vec::new());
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
    if s.running.is_some() {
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
