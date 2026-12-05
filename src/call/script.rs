//! The Script tab: `scripts/<file>.lua` beside dlli.exe in the editor, with
//! the embedded Lua language server behind it, and a session (one live
//! LuaJIT process on the open file) to run it in. State lasts from one run
//! to the next until Restart.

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
use crate::session::{Event, Session};
use crate::tui::grid::{CH, CW, Ink, Term, truncate};
use crate::tui::theme::pal;
use crate::tui::widgets::{Level, button, spinner, tooltip};

/// How long Stop waits for a script to notice before ending the session
/// (native code can't hear it).
const STOP_GRACE: Duration = Duration::from_secs(2);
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

struct RunNow {
    id: u64,
    /// The chunk started this many lines into the file.
    offset: u32,
    started: Instant,
    stop_at: Option<Instant>,
}

pub struct ScriptTab {
    pub editor: Editor,
    dir: PathBuf,
    session: Option<Session>,
    run: Option<RunNow>,
    out: Vec<(Out, String)>,
    confirm: bool,
    /// The library's declarations as last written for the language server
    /// and scripts: (module, the TypeDb they came from).
    stub_for: Option<(PathBuf, usize)>,
    cdef: String,
    consts: Vec<(String, i64)>,
}

fn starter(doc: &PeDoc) -> String {
    format!(
        "-- A script on {f}. ctrl+enter runs it (or what's selected); what it\n\
         -- returns shows below. The session keeps its state from run to run\n\
         -- until Restart, so set things up once and call into them after.\n\
         --\n\
         -- dlli.load() gives the library with decls\\{f}.h declared; ffi is\n\
         -- LuaJIT's. Hover anything for its docs.\n\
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
            session: None,
            run: None,
            out: Vec::new(),
            confirm: false,
            stub_for: None,
            cdef: String::new(),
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
    fn follow(&mut self, doc: &PeDoc, db: &Arc<TypeDb>) {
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
            // A session belongs to one module.
            if self.session.as_ref().is_some_and(|s| s.module != doc.path) {
                self.end_session("the open file changed");
            }
        }
    }

    fn end_session(&mut self, why: &str) {
        if let Some(mut s) = self.session.take() {
            s.kill();
            self.say(Out::Info, &format!("session ended: {why}"));
        }
        self.run = None;
    }

    /// Takes what the session has said; called every frame.
    pub fn poll(&mut self) {
        let mut events = Vec::new();
        if let Some(s) = &self.session {
            while let Ok(e) = s.rx.try_recv() {
                events.push(e);
            }
        }
        for e in events {
            match e {
                Event::Ready { pid } => {
                    self.say(Out::Info, &format!("session started (process {pid})"))
                }
                Event::Print { text, .. } => self.say(Out::Print, &text),
                Event::Output { err, text } => {
                    self.say(if err { Out::Stderr } else { Out::Stdout }, &text)
                }
                Event::Done { id, values, micros } => {
                    if self.run.as_ref().is_some_and(|r| r.id != id) {
                        continue;
                    }
                    let took = took(micros);
                    let line = if values.is_empty() {
                        format!("done  {took}")
                    } else {
                        format!("→ {}  {took}", values.join(", "))
                    };
                    self.say(Out::Result, &line);
                    self.run = None;
                }
                Event::Error {
                    id,
                    message,
                    traceback,
                    line,
                    micros,
                } => {
                    if self.run.as_ref().is_some_and(|r| r.id != id) {
                        continue;
                    }
                    self.say(Out::Error, &format!("{message}  {}", took(micros)));
                    // dlli's own frames (the runtime's xpcall) say nothing useful.
                    let trace: Vec<&str> = traceback
                        .lines()
                        .filter(|l| {
                            !l.contains("dlli/runtime.lua") && !l.contains("in function 'xpcall'")
                        })
                        .collect();
                    if trace.len() > 1 {
                        self.say(
                            Out::Trace,
                            &trace.join(
                                "
",
                            ),
                        );
                    }
                    if let (Some(l), Some(r)) = (line, &self.run) {
                        let at = r.offset + l.saturating_sub(1);
                        self.editor.mark(at, message.clone());
                        self.editor.goto(at, 0);
                    }
                    self.run = None;
                }
                Event::Ended(why) => {
                    self.say(Out::Error, &format!("session ended: {why}"));
                    self.session = None;
                    self.run = None;
                }
            }
        }
        // Stop wasn't heard: native code. End the session.
        if self
            .run
            .as_ref()
            .and_then(|r| r.stop_at)
            .is_some_and(|t| t.elapsed() > STOP_GRACE)
        {
            self.end_session("the script didn't stop within 2 s (stuck in native code?)");
        }
    }

    fn run(
        &mut self,
        ctx: &Context,
        doc: &PeDoc,
        confirmed: &mut std::collections::HashSet<PathBuf>,
    ) {
        if self.run.is_some() {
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
            self.say(Out::Error, &format!("couldn't save the script: {e}"));
        }
        if self.session.is_none() {
            let helper = match runner::helper(doc.machine) {
                Ok(h) => h,
                Err(e) => return self.say(Out::Error, &e),
            };
            let c = ctx.clone();
            match Session::start(
                helper,
                doc.path.clone(),
                self.cdef.clone(),
                self.consts.clone(),
                move || c.request_repaint(),
            ) {
                Ok(s) => self.session = Some(s),
                Err(e) => return self.say(Out::Error, &format!("the session didn't start: {e}")),
            }
        }
        // The selection, or all of it.
        let (chunk, offset) = match self.editor.selection(ctx) {
            Some(sel) => {
                let start = self.editor.text().find(&sel).unwrap_or(0);
                let offset = self.editor.text()[..start].matches('\n').count() as u32;
                (sel, offset)
            }
            None => (self.editor.text().to_owned(), 0),
        };
        let name = self
            .editor
            .path()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.editor.clear_mark();
        let what = if offset > 0 || chunk.len() < self.editor.text().len() {
            "the selection"
        } else {
            name.as_str()
        };
        self.say(Out::Info, &format!("── running {what}"));
        let Some(s) = &mut self.session else { return };
        let id = s.run(&name, &chunk);
        self.run = Some(RunNow {
            id,
            offset,
            started: Instant::now(),
            stop_at: None,
        });
    }

    fn stop(&mut self) {
        if let (Some(s), Some(r)) = (&mut self.session, &mut self.run)
            && r.stop_at.is_none()
        {
            s.stop();
            r.stop_at = Some(Instant::now());
        }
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
    let Some(db) = v.sources.as_ref().map(|(_, s)| s.db.clone()) else {
        term.text_center(rect, "Reading the declarations…", Ink::new(p.fg_muted));
        return Vec::new();
    };
    if v.script.is_none() {
        match ScriptTab::new(&ctx, doc, &db) {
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
    s.follow(doc, &db);
    s.poll();
    if let Some(line) = add {
        s.editor.append(&line);
    }

    // Keys first, so the editor doesn't take them.
    let (run_key, stop_key, restart_key) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND, Key::Enter),
            i.consume_key(Modifiers::COMMAND, Key::Period),
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::R),
        )
    });

    // The row of buttons, and how the session stands.
    let y = rect.min.y;
    let mut run = run_key;
    let mut stop = stop_key;
    let mut restart = restart_key;
    let mut x;
    if s.confirm {
        let msg = format!(
            "This runs {}'s own code (DllMain, then your script) in a new process.",
            doc.file_name
        );
        let w = term.text(
            Pos2::new(x0, y),
            &truncate(&msg, cols.saturating_sub(36)),
            Ink::new(p.warning),
        );
        let yes = button(ui, Pos2::new(w + CW, y), "Run it", true);
        let no = button(ui, yes.rect.max + Vec2::new(CW, -CH), "Cancel", false);
        run |= yes.clicked();
        if no.clicked() {
            s.confirm = false;
        }
        x = no.rect.max.x;
    } else {
        let main = if s.run.is_some() {
            let b = button(ui, Pos2::new(x0, y), "Stop", false);
            tooltip(
                &ctx,
                &b,
                "ctrl+. — ends the session if the script doesn't stop in 2 s",
            );
            stop |= b.clicked();
            b
        } else {
            let b = button(ui, Pos2::new(x0, y), "Run", true);
            tooltip(
                &ctx,
                &b,
                "ctrl+enter — runs the selection, or the whole script",
            );
            run |= b.clicked();
            b
        };
        let r = button(ui, main.rect.max + Vec2::new(CW, -CH), "Restart", false);
        tooltip(
            &ctx,
            &r,
            "ctrl+shift+r — a new session: state and declarations start over",
        );
        restart |= r.clicked();
        x = r.rect.max.x + 2.0 * CW;
        let (note, ink) = match (&s.session, &s.run) {
            (_, Some(r)) => {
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
            (Some(se), None) if se.cdef != s.cdef => (
                "declarations changed: Restart to use them".into(),
                Ink::new(p.warning),
            ),
            (Some(_), None) => ("● session live".into(), Ink::new(p.success)),
            (None, None) => ("no session yet".into(), Ink::new(p.fg_faint)),
        };
        x = term.text(Pos2::new(x, y), &note, ink);
    }
    let mut status = s.editor.status();
    if s.editor.dirty() {
        status = Some("● unsaved".into());
    }
    if let Some(st) = status {
        let room = ((rect.max.x - x) / CW) as usize;
        if room > 14 {
            term.text(
                Pos2::new(x + 2.0 * CW, y),
                &truncate(&st, room - 14),
                Ink::new(p.fg_muted),
            );
        }
    }
    let ext = button(ui, Pos2::new(rect.max.x - 10.0 * CW, y), "open ↗", false);
    tooltip(
        &ctx,
        &ext,
        "open the script in your editor (the `editor` setting in dlli.toml)",
    );
    if ext.clicked() {
        let _ = s.editor.save();
        let line = s.editor.text().lines().count() as u32;
        if let Err(e) = crate::config::open_in_editor(&editor_cmd, s.editor.path(), line.max(1), 1)
        {
            s.say(Out::Error, &e);
        }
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
    if !s.out.is_empty() {
        let cr = Rect::from_min_size(
            Pos2::new(rect.max.x - 8.0 * CW, sep),
            Vec2::new(7.0 * CW, CH),
        );
        let resp = ui.interact(cr, ui.scope_id().with("script-clear"), Sense::click());
        term.fill(cr, p.bg);
        term.text(
            cr.min + Vec2::new(CW, 0.0),
            "clear",
            Ink::new(if resp.hovered() { p.error } else { p.fg_muted }),
        );
        if resp.clicked() {
            s.out.clear();
        }
    }
    let out_r = Rect::from_min_max(Pos2::new(rect.min.x, split), rect.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(out_r).id_salt("script-out"));
    if s.out.is_empty() {
        term.text(
            Pos2::new(x0, split),
            "What runs print and return shows here.",
            Ink::new(p.fg_faint),
        );
    } else {
        let n = s.out.len();
        egui::ScrollArea::vertical()
            .id_salt("script-out-scroll")
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show_rows(&mut child, CH, n, |ui, range| {
                let t = Term::new(ui.painter().clone());
                for i in range {
                    let (r, _) =
                        ui.allocate_exact_size(Vec2::new(out_r.width(), CH), Sense::hover());
                    let (kind, text) = &s.out[i];
                    let ink = match kind {
                        Out::Info => Ink::new(p.fg_faint),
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
    }

    // --- what was asked for -------------------------------------------------------------
    if restart {
        s.end_session("restarted");
        s.editor.clear_mark();
    }
    if stop {
        s.stop();
    }
    if run {
        s.run(&ctx, doc, confirmed);
    }
    if eo.saved {
        v.log
            .push((Level::Info, format!("saved {}", s.editor.path().display())));
    }

    let mut hints: Hints = vec![("ctrl+enter", "run")];
    if s.run.is_some() {
        hints.push(("ctrl+.", "stop"));
    }
    hints.extend([
        ("ctrl+shift+r", "restart"),
        ("ctrl+space", "complete"),
        ("F12", "definition"),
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
        (Value::Ptr(Pointer::To(_)), Type::Ptr(to)) => format!("ffi.new('{}[1]')", spell(to)),
        _ => format!("ffi.new('{}')", spell(ty)),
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
            (p, Value::Record(vec![Value::Int(1), Value::Int(2)])),
        ];
        let line = call_line(&db, "F", &args);
        assert_eq!(
            line,
            "print(lib.F(32, \"hi \\\"you\\\"\\n\\195\\177\", nil --[[ L\"w\" : wide strings need ffi.new('wchar_t[?]', …) ]], nil, ffi.new('P')))"
        );
    }
}
