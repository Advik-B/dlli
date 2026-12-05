//! Call: runs an export of the open file, for real, in a process of its own,
//! and shows what came back. The module's own code runs (its DllMain, then
//! the export), so the first call into each file asks first.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use egui::{Color32, Context, Key, Modifiers, Pos2, Rect, Ui, Vec2};

use super::{Cx, PanelId};
use crate::ctype::decode::{self, Node};
use crate::ctype::cparse;
use crate::ctype::encode::{Encoded, default_value, encode, promote};
use crate::ctype::{Sig, Type, TypeDb};
use crate::pe::{Kind, PeDoc};
use crate::runner::wire::{self, Reply, Request, Stage};
use crate::runner::{self, End, Event, Outcome, Running};
use crate::sigs::{self, Resolved, Source, Sources};
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CH, CW, Ink, STROKE_LIGHT, Term, truncate, width};
use crate::tui::input::{input, select_all};
use crate::tui::list::{ListOpts, ListState, list};
use crate::tui::theme::pal;
use crate::tui::widgets::{Level, Tone, badge};

pub mod args;

use args::Args;

/// Runs kept for each file.
const HISTORY_MAX: usize = 50;
/// Lines of a node tree shown for one run.
const TREE_LINES_MAX: usize = 400;
/// Lines of output shown for one run, per stream.
const OUTPUT_LINES_MAX: usize = 40;

#[derive(Default)]
pub struct CallView {
    /// A newer Windows metadata on NuGet has been mentioned in the log.
    told_update: bool,
    /// The export to call (an index into the file's exports).
    pub export: Option<usize>,
    /// The `call_timeout` setting, set by the app each frame.
    pub timeout: Duration,
    /// Lines for the Log, taken by the app.
    pub log: Vec<(Level, String)>,
    sources: Option<(u64, Sources)>,
    checked: Option<Instant>,
    target: Option<Target>,
    edit: Option<Edit>,
    error: Option<String>,
    /// Waiting for a second F5 before running this file's code.
    confirm: bool,
    confirmed: HashSet<PathBuf>,
    running: Option<Pending>,
    history: HashMap<PathBuf, Vec<Run>>,
    /// Arguments as you left them, per (file, export).
    saved: HashMap<(PathBuf, String), (Args, Vec<String>)>,
    results: ListState,
    count: u64,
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
    sig: Sig,
    db: Arc<TypeDb>,
    args: Args,
    enc: Encoded,
    loaded: bool,
    n: u64,
}

#[derive(Clone, Copy)]
enum Role {
    Fg,
    Muted,
    Faint,
    Accent,
    Good,
    Warn,
    Bad,
    Changed,
}

type Line = Vec<(String, Role)>;

struct Run {
    lines: Vec<Line>,
}

impl CallView {
    /// Picks the export to call.
    pub fn target_export(&mut self, i: usize) {
        if self.export != Some(i) {
            self.export = Some(i);
            self.edit = None;
            self.error = None;
            self.confirm = false;
        }
    }

    /// Takes what the running call has said; called by the app every frame.
    pub fn poll(&mut self, ctx: &Context) {
        if !self.told_update
            && let Some(v) = sigs::winmd::update()
        {
            self.told_update = true;
            self.log.push((
                Level::Info,
                format!("Windows API metadata {v} is on NuGet: Settings › Windows metadata gets it"),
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
        let gone = done.is_some() || matches!(p.running.rx.try_recv(), Err(TryRecvError::Disconnected));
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
        let reload = match &self.sources {
            Some((g, s)) => *g != generation || (check && s.stale(doc)),
            None => true,
        };
        if check {
            self.checked = Some(now);
        }
        if reload {
            self.keep_args(doc);
            let s = Sources::load(doc, ptr, self.sources.as_ref().map(|(_, s)| s));
            if self.sources.as_ref().is_some_and(|(g, _)| *g == generation) {
                self.log.push((Level::Info, format!("reread declarations for {}", doc.file_name)));
            }
            for e in &s.errors {
                self.log.push((Level::Warning, format!("declarations: {e}")));
            }
            self.sources = Some((generation, s));
            self.target = None;
        }
        // The PDB or the Windows metadata has been read since: resolve again.
        let changed = self.target.as_ref().is_some_and(|t| {
            (t.pdb_pending && self.sources.as_ref().is_some_and(|(_, s)| !s.pdb_pending()))
                || ((check || t.pdb_pending) && sigs::winmd::status(ptr) != t.winmd)
        });
        if changed {
            self.keep_args(doc);
            self.target = None;
        }
        if self.target.as_ref().is_some_and(|t| t.generation != generation) {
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
        let Some((_, sources)) = &self.sources else { return };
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
                        let v = if args::fits(&res.db, &ty, v) { v.clone() } else { default_value(&res.db, &ty) };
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
            Some(format!("forwarded to {f}: open that module and call it there"))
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
            self.saved
                .insert((doc.path.clone(), t.res.sig.name.clone()), (t.args.clone(), extras));
        }
    }

    fn start(&mut self, doc: &PeDoc) {
        self.error = None;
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
        self.count += 1;
        let name = t.res.sig.name.clone();
        self.log
            .push((Level::Info, format!("calling {name} in {}", doc.file_name)));
        self.running = Some(Pending {
            running: runner::start(helper, req, self.timeout),
            file: doc.path.clone(),
            export: name,
            sig: t.res.sig.clone(),
            db: t.res.db.clone(),
            args: t.args.clone(),
            enc,
            loaded: false,
            n: self.count,
        });
        self.results = ListState::default();
    }

    fn finish(&mut self, p: Pending, o: Outcome) {
        let (lines, level, summary) = run_lines(&p, &o);
        self.log.push((level, summary));
        let h = self.history.entry(p.file.clone()).or_default();
        h.insert(0, Run { lines });
        h.truncate(HISTORY_MAX);
    }

    /// Writes `decls/<file>.h` with this export in it (if it isn't) and opens it.
    fn declare(&mut self, doc: &PeDoc) {
        let Some(t) = &self.target else { return };
        let Some(path) = sigs::decl_path(doc) else {
            self.error = Some("can't find dlli.exe's folder".into());
            return;
        };
        let e = &doc.exports[t.export];
        let raw = e.name.clone().unwrap_or_else(|| format!("Ordinal{}", e.ordinal));
        let names = sigs::candidates(&raw, e.demangled.as_deref());
        let short = names.last().cloned().unwrap_or(raw);
        let existing = std::fs::read_to_string(&path).ok();
        let text = sigs::template(doc, existing.as_deref(), &t.res.db, &t.res.sig, &short);
        if existing.as_deref() != Some(text.as_str()) {
            let wrote = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| std::fs::write(&path, &text));
            if let Err(err) = wrote {
                self.error = Some(format!("can't write {}: {err}", path.display()));
                return;
            }
        }
        // Whatever opens .h files here; dlli rereads it when it's saved.
        if let Err(err) = std::process::Command::new("explorer").arg(&path).spawn() {
            self.error = Some(format!("can't open {}: {err}", path.display()));
        } else {
            self.log
                .push((Level::Info, format!("editing {}", path.display())));
        }
    }
}

// --- the panel ---------------------------------------------------------------

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let id = cx.id(PanelId::Call);
    let focused = cx.focused;
    let generation = cx.generation;
    let v = &mut cx.views.call;
    v.sync(doc, generation);
    let term = Term::new(ui.painter().clone());
    let x0 = rect.min.x + CW;
    let cols = ((rect.width() / CW) as usize).saturating_sub(2);

    if runner::ptr_size(doc.machine).is_none() {
        term.text_center(
            rect,
            &format!("Can't call {} code: only x64 and x86.", doc.machine_name()),
            Ink::new(p.fg_muted),
        );
        return BodyOut::default();
    }
    let Some(t) = &mut v.target else {
        let msg = if doc.exports.is_empty() {
            "This file exports nothing to call."
        } else {
            "Pick an export and press r to call it."
        };
        term.text_center(rect, msg, Ink::new(p.fg_muted));
        return BodyOut::default();
    };

    // Keys, before the list takes its own.
    let typing = ctx.egui_wants_keyboard_input();
    let mut run = false;
    let mut stop = false;
    let mut declare = false;
    let mut cycle_dir = 0;
    let mut fold: Option<bool> = None;
    let (mut add, mut remove, mut retype) = (false, false, false);
    if focused {
        ui.input_mut(|i| {
            run = i.consume_key(Modifiers::NONE, Key::F5)
                || i.consume_key(Modifiers::COMMAND, Key::Enter);
            if !typing && v.edit.is_none() {
                stop = i.consume_key(Modifiers::NONE, Key::S)
                    || (v.running.is_some() || v.confirm) && i.consume_key(Modifiers::NONE, Key::Escape);
                declare = i.consume_key(Modifiers::NONE, Key::E);
                if i.consume_key(Modifiers::NONE, Key::CloseBracket)
                    || i.consume_key(Modifiers::NONE, Key::Space)
                {
                    cycle_dir = 1;
                }
                if i.consume_key(Modifiers::NONE, Key::OpenBracket) {
                    cycle_dir = -1;
                }
                if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
                    fold = Some(true);
                }
                if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                    fold = Some(false);
                }
                if t.res.sig.variadic {
                    add = i.consume_key(Modifiers::NONE, Key::Plus)
                        || i.consume_key(Modifiers::NONE, Key::Equals)
                        || i.consume_key(Modifiers::NONE, Key::Insert);
                    remove = i.consume_key(Modifiers::NONE, Key::Minus)
                        || i.consume_key(Modifiers::NONE, Key::Delete);
                    retype = i.consume_key(Modifiers::NONE, Key::T);
                }
            }
        });
    }

    // Header: name, where its signature came from, convention, helper.
    let e = &doc.exports[t.export];
    let mut y = rect.min.y;
    let mut x = term.text(
        Pos2::new(x0, y),
        &truncate(&t.res.sig.name, cols.saturating_sub(30).max(8)),
        Ink::new(p.accent).bold(),
    ) + CW;
    let tone = match t.res.source {
        Source::Guess => Tone::Muted,
        _ => Tone::Badge,
    };
    x = badge(&term, &ctx, Pos2::new(x, y), t.res.source.label(), tone) + CW;
    let conv = if t.res.db.ptr == 8 { "x64" } else { t.res.sig.conv.keyword().trim_start_matches('_') };
    x = badge(&term, &ctx, Pos2::new(x, y), conv, Tone::Muted) + CW;
    if e.name.is_none() {
        term.text(Pos2::new(x, y), &format!("ordinal {}", e.ordinal), Ink::new(p.fg_muted));
    }
    term.text_right(
        Pos2::new(rect.max.x - CW, y),
        "runs this module's code",
        Ink::new(p.warning),
    );
    y += CH;

    // The declaration, then anything worth knowing about it.
    let proto = t.res.db.prototype(&t.res.sig);
    term.text(Pos2::new(x0, y), &truncate(&proto, cols), Ink::new(p.fg_muted).plain());
    y += CH;
    let mut notes: Vec<(String, Color32)> = Vec::new();
    if let Some(r) = &t.refusal {
        notes.push((r.clone(), p.error));
    }
    if let Err(h) = runner::helper(doc.machine) {
        notes.push((h, p.error));
    }
    if let Some(n) = &t.res.note {
        notes.push((n.clone(), p.fg_muted));
    }
    if let Some((_, s)) = &v.sources
        && let Some(first) = s.errors.first()
    {
        let more = if s.errors.len() > 1 { format!(" (+{} more in the Log)", s.errors.len() - 1) } else { String::new() };
        notes.push((format!("{first}{more}"), p.warning));
    }
    if doc.kind == Kind::Exe {
        notes.push(("an EXE: its entry point and C runtime start-up don't run".into(), p.fg_muted));
    }
    if t.res.sig.variadic {
        notes.push(("takes `...`: + adds an argument, t sets its type, - removes it".into(), p.fg_muted));
    }
    for (n, c) in notes.iter().take(3) {
        term.text(Pos2::new(x0, y), &truncate(n, cols), Ink::new(*c));
        y += CH;
    }

    // Extra `...` arguments: + adds one and asks its type, t asks again, - drops it.
    let declared = t.res.sig.params.len();
    let variadic = t.res.sig.variadic;
    let extra_at = |t: &Target| {
        let rows = args::rows(&t.res.db, &t.names, &t.args, &t.open);
        rows.get(t.list.selected).map(|r| r.path[0]).filter(|&k| k >= declared)
    };
    if add {
        let ty = Type::int(4, true);
        t.args.push((ty.clone(), default_value(&t.res.db, &ty)));
        t.names = arg_names(&t.res.sig, t.args.len());
        let k = t.args.len() - 1;
        t.list.selected = args::rows(&t.res.db, &t.names, &t.args, &t.open)
            .iter()
            .position(|r| r.path == [k])
            .unwrap_or(0);
        v.edit = Some(Edit { path: vec![k], text: "int".into(), focus: true, ty: true });
        v.error = None;
    } else if retype && let Some(k) = extra_at(t) {
        let text = t.res.db.spell(&t.args[k].0, "");
        v.edit = Some(Edit { path: vec![k], text, focus: true, ty: true });
        v.error = None;
    } else if remove && let Some(k) = extra_at(t) {
        t.args.remove(k);
        t.open.retain(|p| p[0] < k);
        t.names = arg_names(&t.res.sig, t.args.len());
        v.edit = None;
        v.error = None;
    }

    // Arguments.
    let rows = args::rows(&t.res.db, &t.names, &t.args, &t.open);
    let avail = ((rect.max.y - y) / CH).floor() as usize;
    let arg_rows = if rows.is_empty() { 1 } else { rows.len().min((avail / 2).max(3)) };
    let args_r = Rect::from_min_size(Pos2::new(rect.min.x, y), Vec2::new(rect.width(), arg_rows as f32 * CH));
    if rows.is_empty() {
        term.text(Pos2::new(x0, y), "(no arguments)", Ink::new(p.fg_faint));
    } else {
        let sel = t.list.selected.min(rows.len() - 1);
        // ←/→ open and close, or step a value with no fields.
        if let Some(open) = fold {
            let r = &rows[sel];
            match r.open {
                Some(o) if o != open => {
                    if open {
                        t.open.insert(r.path.clone());
                    } else {
                        t.open.remove(&r.path);
                    }
                }
                None if r.choices => cycle_dir = if open { 1 } else { -1 },
                None if !open && r.depth > 0 => {
                    if let Some(pi) = (0..sel).rev().find(|&j| rows[j].depth < r.depth) {
                        t.list.selected = pi;
                    }
                }
                _ => {}
            }
        }
        if cycle_dir != 0 {
            let path = rows[sel].path.clone();
            if args::cycle(&t.res.db, &mut t.args, &path, cycle_dir) {
                v.error = None;
            }
        }
    }
    let rows = args::rows(&t.res.db, &t.names, &t.args, &t.open);
    let label_w = (cols / 2).clamp(16, 44);
    let opts = ListOpts::new(ui, id.with("args"))
        .focused(focused && v.edit.is_none())
        .no_stagger();
    let editing_row = v.edit.as_ref().and_then(|e| rows.iter().position(|r| r.path == e.path));
    let lo = list(ui, args_r, rows.len(), &mut t.list, opts, |term, r, st| {
        let row = &rows[st.index];
        let (fg, muted) = if st.lit { (p.selection_fg, p.selection_fg) } else { (p.fg, p.fg_muted) };
        let marker = match row.open {
            Some(true) => "▾ ",
            Some(false) => "▸ ",
            None => "  ",
        };
        let indent = "  ".repeat(row.depth);
        let head = format!("{indent}{marker}{}", row.name);
        let mut x = term.text(Pos2::new(r.min.x + CW, r.min.y), &truncate(&head, label_w), Ink::new(fg));
        let room = label_w.saturating_sub(width(&head) + 1);
        if room > 3 {
            x = term.text(Pos2::new(x + CW, r.min.y), &truncate(&row.ty, room), Ink::new(muted).plain());
        }
        let _ = x;
        if editing_row == Some(st.index) {
            return;
        }
        let vx = r.min.x + (label_w + 2) as f32 * CW;
        let vroom = ((r.max.x - vx) / CW) as usize;
        let mut value = row.value.clone();
        if row.choices {
            value = format!("‹ {value} ›");
        }
        let ink = if row.editable || row.choices { Ink::new(fg).bold() } else { Ink::new(muted) };
        term.text(Pos2::new(vx, r.min.y), &truncate(&value, vroom.saturating_sub(1)), ink);
    });

    // Enter or a double click: edit the value, or open what it holds.
    if let Some(i) = lo.activated
        && let Some(r) = rows.get(i)
    {
        if r.editable {
            let (ty, val) = args::at(&t.res.db, &mut t.args, &r.path).unwrap();
            v.edit = Some(Edit {
                path: r.path.clone(),
                text: args::edit_text(&t.res.db, &ty, val).unwrap_or_default(),
                focus: true,
                ty: false,
            });
            v.error = None;
        } else if let Some(o) = r.open {
            if o {
                t.open.remove(&r.path);
            } else {
                t.open.insert(r.path.clone());
            }
        } else if r.choices {
            args::cycle(&t.res.db, &mut t.args, &r.path, 1);
        }
    }
    // The editor sits over the value.
    if let Some(ed) = &mut v.edit {
        match rows.iter().position(|r| r.path == ed.path) {
            Some(i) if i >= t.list.top && i < t.list.top + arg_rows => {
                let vx = rect.min.x + (label_w + 2) as f32 * CW;
                let ry = args_r.min.y + (i - t.list.top) as f32 * CH;
                let field = Rect::from_min_max(Pos2::new(vx, ry), Pos2::new(rect.max.x - CW, ry + CH));
                let prompt = if ed.ty { "type " } else { "" };
                // Opened with its value selected: typing replaces it.
                if ed.focus {
                    select_all(ui.ctx(), id.with("edit"), &ed.text);
                }
                let out = input(ui, field, id.with("edit"), &mut ed.text, "", prompt, std::mem::take(&mut ed.focus));
                if out.submitted || run {
                    let done = if ed.ty {
                        extra_type(&mut t.res.db, &ed.text).map(|ty| {
                            let k = ed.path[0];
                            t.args[k] = (ty.clone(), default_value(&t.res.db, &ty));
                            t.open.retain(|p| p[0] != k);
                        })
                    } else {
                        args::apply(&t.res.db, &mut t.args, &ed.path, &ed.text)
                    };
                    match done {
                        Ok(()) => {
                            v.edit = None;
                            v.error = None;
                        }
                        Err(err) => {
                            v.error = Some(err);
                            ed.focus = true;
                            run = false;
                        }
                    }
                } else if out.cancelled {
                    v.edit = None;
                    v.error = None;
                } else if out.changed {
                    v.error = None;
                }
            }
            _ => v.edit = None,
        }
    }
    y = args_r.max.y;

    if declare {
        v.declare(doc);
    }
    if stop {
        if let Some(r) = &v.running {
            r.running.stop();
        } else {
            v.confirm = false;
        }
    }
    if run {
        v.start(doc);
    }

    // The status line: an error, the question, or the run under way.
    term.hline(rect.min.x, rect.max.x, y, egui::Stroke::new(STROKE_LIGHT, p.border));
    y += CH;
    let status: Option<(String, Color32)> = if let Some(err) = &v.error {
        Some((format!("error: {err}"), p.error))
    } else if v.confirm {
        Some((
            format!("This runs {}'s own code (DllMain, then the export) in a new process. F5 again to run, Esc not to.", doc.file_name),
            p.warning,
        ))
    } else if let Some(r) = &v.running {
        let secs = r.running.started.elapsed().as_secs_f32();
        let what = if r.loaded { "running" } else { "loading" };
        Some((format!("{what} {} … {secs:.1} s  (s stops it)", r.export), p.info))
    } else {
        None
    };
    if let Some((s, c)) = status {
        term.text(Pos2::new(x0, y), &truncate(&s, cols), Ink::new(c));
        y += CH;
    }

    // Results, newest first.
    let res_r = Rect::from_min_max(Pos2::new(rect.min.x, y), rect.max);
    let empty: Vec<Run> = Vec::new();
    let runs = v.history.get(&doc.path).unwrap_or(&empty);
    let lines: Vec<&Line> = runs
        .iter()
        .enumerate()
        .flat_map(|(k, r)| {
            let gap: Option<&Line> = (k > 0).then_some(&BLANK);
            gap.into_iter().chain(r.lines.iter())
        })
        .collect();
    if lines.is_empty() && v.running.is_none() && !v.confirm && v.error.is_none() {
        let hint = if rows.is_empty() {
            "F5 runs it."
        } else {
            "enter edits · [ ] choose · ←/→ open · F5 runs · e declares it"
        };
        let hint = if variadic { "enter edits · + adds a `...` argument · t its type · F5 runs" } else { hint };
        term.text(Pos2::new(x0, y), hint, Ink::new(p.fg_faint));
        return BodyOut::default();
    }
    let ink = |r: Role| match r {
        Role::Fg => Ink::new(p.fg),
        Role::Muted => Ink::new(p.fg_muted),
        Role::Faint => Ink::new(p.fg_faint),
        Role::Accent => Ink::new(p.accent).bold(),
        Role::Good => Ink::new(p.success).bold(),
        Role::Warn => Ink::new(p.warning),
        Role::Bad => Ink::new(p.error).bold(),
        Role::Changed => Ink::new(p.highlight),
    };
    let opts = ListOpts::new(ui, id.with("results"))
        .focused(false)
        .no_stagger()
        .bar(Color32::TRANSPARENT, Color32::TRANSPARENT);
    let out = list(ui, res_r, lines.len(), &mut v.results, opts, |term, r, st| {
        let mut x = r.min.x + CW;
        let mut room = ((r.max.x - x) / CW) as usize;
        for (s, role) in lines[st.index] {
            if room == 0 {
                break;
            }
            let s = truncate(s, room);
            room -= width(&s);
            x = term.text(Pos2::new(x, r.min.y), &s, ink(*role));
        }
    });
    BodyOut {
        thumb: Some(out.thumb),
    }
}

static BLANK: Line = Vec::new();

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
        return Err(format!("{} can't be passed: declare it first", d.spell(&ty, "")));
    }
    *db = Arc::new(d);
    Ok(ty)
}

// --- what a run said -----------------------------------------------------------

fn exception_name(code: u32) -> &'static str {
    match code {
        0xC000_0005 => "access violation",
        0xC000_0094 => "integer divide by zero",
        0xC000_0095 => "integer overflow",
        0xC000_00FD => "stack overflow",
        0xC000_001D => "illegal instruction",
        0xC000_0096 => "privileged instruction",
        0xC000_0409 => "fail fast (stack buffer overrun)",
        0xC000_0374 => "heap corruption",
        0xC000_008E => "float divide by zero",
        0xC000_0090 => "float invalid operation",
        0x8000_0003 => "breakpoint",
        0x8000_0002 => "misaligned data",
        0xE06D_7363 => "C++ exception",
        _ => "exception",
    }
}

fn node_lines(n: &Node, depth: usize, out: &mut Vec<Line>) {
    if out.len() >= TREE_LINES_MAX {
        return;
    }
    let mark = if n.changed { "* " } else { "  " };
    let mut line: Line = vec![
        (format!("{}{mark}", "  ".repeat(depth)), Role::Changed),
        (n.name.clone(), Role::Fg),
    ];
    if !n.ty.is_empty() {
        line.push((format!(" {}", n.ty), Role::Faint));
    }
    if !n.value.is_empty() {
        line.push(("  ".into(), Role::Fg));
        line.push((n.value.clone(), if n.changed { Role::Changed } else { Role::Fg }));
    }
    out.push(line);
    for k in &n.kids {
        node_lines(k, depth + 1, out);
    }
}

fn output_lines(label: &str, bytes: &[u8], out: &mut Vec<Line>) {
    if bytes.is_empty() {
        return;
    }
    let text = String::from_utf8_lossy(bytes);
    let all: Vec<&str> = text.lines().collect();
    for l in all.iter().take(OUTPUT_LINES_MAX) {
        out.push(vec![
            (format!("  {label} │ "), Role::Faint),
            (l.replace('\t', "    "), Role::Fg),
        ]);
    }
    if all.len() > OUTPUT_LINES_MAX {
        out.push(vec![(
            format!("  {label} │ … {} more lines", all.len() - OUTPUT_LINES_MAX),
            Role::Faint,
        )]);
    }
}

fn duration(d: Duration) -> String {
    let us = d.as_micros();
    if us < 1000 {
        format!("{us} µs")
    } else if us < 1_000_000 {
        format!("{:.1} ms", us as f64 / 1000.0)
    } else {
        format!("{:.2} s", d.as_secs_f64())
    }
}

/// The lines a run shows, and its line for the Log.
fn run_lines(p: &Pending, o: &Outcome) -> (Vec<Line>, Level, String) {
    let mut lines: Vec<Line> = Vec::new();
    let mut head: Line = vec![
        (format!("#{} ", p.n), Role::Faint),
        (p.export.clone(), Role::Accent),
    ];
    let name = &p.export;
    let (level, summary);
    match &o.end {
        End::Reply(Reply::Done {
            regs,
            last_error,
            micros,
            addrs,
            blocks,
            follows,
        }) => {
            let d = decode::decode(
                &p.db,
                &p.sig,
                &p.args,
                &p.enc,
                decode::Reply {
                    regs,
                    addrs,
                    blocks,
                    follows,
                },
            );
            let void = matches!(p.sig.ret.bare(), Type::Void);
            if void {
                head.push(("  returned".into(), Role::Muted));
            } else {
                head.push(("  → ".into(), Role::Muted));
                head.push((d.ret.value.clone(), Role::Good));
            }
            head.push((format!("   {}", duration(Duration::from_micros(*micros))), Role::Faint));
            lines.push(head);
            for k in &d.ret.kids {
                node_lines(k, 1, &mut lines);
            }
            let le = if *last_error == 0 {
                vec![("  GetLastError  0".into(), Role::Faint)]
            } else {
                vec![
                    ("  GetLastError  ".into(), Role::Muted),
                    (format!("{last_error} (0x{last_error:X})"), Role::Warn),
                    (format!("  {}", runner::error_text(*last_error)), Role::Muted),
                ]
            };
            lines.push(le);
            for n in &d.params {
                node_lines(n, 0, &mut lines);
            }
            for n in &d.notes {
                lines.push(vec![(format!("  note: {n}"), Role::Warn)]);
            }
            level = Level::Success;
            summary = if void {
                format!("{name} returned")
            } else {
                format!("{name} returned {}", d.ret.value)
            };
        }
        End::Reply(Reply::Crashed {
            code,
            addr,
            module,
            access,
        }) => {
            let what = format!("crashed: {} (0x{code:08X})", exception_name(*code));
            head.push((format!("  {what}"), Role::Bad));
            lines.push(head);
            let at = match module {
                Some((m, off)) => format!("{m}+0x{off:X}"),
                None => format!("0x{addr:X}"),
            };
            lines.push(vec![("  at ".into(), Role::Muted), (at.clone(), Role::Fg)]);
            if let Some((kind, target)) = access {
                let verb = match kind {
                    0 => "reading",
                    1 => "writing",
                    8 => "executing",
                    _ => "touching",
                };
                lines.push(vec![(format!("  {verb} 0x{target:X}"), Role::Muted)]);
            }
            level = Level::Error;
            summary = format!("{name} {what} at {at}");
        }
        End::Reply(Reply::Failed {
            stage,
            code,
            message,
        }) => {
            let what = match stage {
                Stage::Load => "couldn't load the module",
                Stage::Lookup => "couldn't find the export",
                Stage::Request => "the helper refused the call",
            };
            head.push((format!("  {what}"), Role::Bad));
            lines.push(head);
            let mut detail = message.trim().to_owned();
            if *code != 0 {
                detail = format!("{detail} ({code})");
            }
            lines.push(vec![(format!("  {detail}"), Role::Muted)]);
            level = Level::Error;
            summary = format!("{name}: {what}: {detail}");
        }
        End::Reply(Reply::Loaded { .. }) => {
            lines.push(head);
            level = Level::Warning;
            summary = format!("{name}: no answer after loading");
        }
        End::TimedOut(t) => {
            let what = format!("timed out after {}: stopped it", duration(*t));
            head.push((format!("  {what}"), Role::Bad));
            lines.push(head);
            level = Level::Warning;
            summary = format!("{name} {what}");
        }
        End::Stopped => {
            head.push(("  stopped".into(), Role::Warn));
            lines.push(head);
            level = Level::Warning;
            summary = format!("{name} stopped");
        }
        End::Vanished(code) => {
            let what = if *code >= 0xC000_0000 {
                format!("crashed: {} (0x{code:08X})", exception_name(*code))
            } else {
                format!("the process exited with code {code} before answering")
            };
            head.push((format!("  {what}"), Role::Bad));
            lines.push(head);
            level = Level::Error;
            summary = format!("{name}: {what}");
        }
        End::NoStart(msg) => {
            head.push((format!("  {msg}"), Role::Bad));
            lines.push(head);
            level = Level::Error;
            summary = format!("{name}: {msg}");
        }
    }
    if !matches!(&o.end, End::Reply(Reply::Done { .. }))
        && let Some(l) = lines.first_mut() {
            l.push((format!("   {}", duration(o.wall)), Role::Faint));
        }
    output_lines("out", &o.stdout, &mut lines);
    output_lines("err", &o.stderr, &mut lines);
    (lines, level, summary)
}
