//! The Call window's side bar, as VS Code's: EXPORTS lists what the file
//! exports, filtered as you type. Each row has a dot for where its
//! declaration comes from and a mark for how its last run went. Picking
//! one opens it in the Form. Under it, PRESETS has the open export's kept
//! arguments and HISTORY the file's runs, newest first; either folds away.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use egui::{Color32, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use super::CallView;
use super::runs::when;
use super::store::Preset;
use crate::panels::{shown_name, thousands};
use crate::pe::PeDoc;
use crate::sigs::Source;
use crate::sigs::generate::declared_as;
use crate::tui::grid::{CH, CW, Ink, Term, truncate, width};
use crate::tui::input::input;
use crate::tui::list::{ListOpts, ListState, list};
use crate::tui::motion::{self, Ease};
use crate::tui::palette::score;
use crate::tui::theme::pal;
use crate::tui::tokens;
use crate::tui::tokens::Palette;
use crate::tui::widgets::{Level, spinner, tooltip};

/// An export as the list shows it.
struct Row {
    /// Its name as shown (demangled when that's on).
    label: String,
    /// The name it's declared by, when it has one.
    name: Option<String>,
    /// The key its runs are kept by.
    key: String,
    ordinal: u32,
}

type Rows = Arc<Vec<Row>>;

/// Rows that match a filter, best first: (row, the chars matched).
type Matches = Vec<(usize, Vec<usize>)>;

#[derive(Default)]
pub struct Sidebar {
    filter: String,
    list: ListState,
    /// For this file, demangled or not.
    rows: Option<(PathBuf, bool, Rows)>,
    job: Option<(PathBuf, bool, Receiver<Vec<Row>>)>,
    /// The rows that match the filter (by index), and the chars matched:
    /// for this filter over these rows.
    shown: Option<(String, usize, Matches)>,
    /// The filter takes focus next frame.
    focus: bool,
    /// The export the selection last followed.
    followed: Option<usize>,
    /// PRESETS and HISTORY are folded.
    presets_shut: bool,
    history_shut: bool,
    presets: ListState,
    history: ListState,
}

/// Rows a pane shows at most, open.
const PRESET_ROWS: usize = 5;
const HISTORY_ROWS: usize = 8;

impl Sidebar {
    /// Puts the cursor in the filter (ctrl+p).
    pub fn focus_filter(&mut self) {
        self.focus = true;
    }

    /// The rows for `doc`, made on a thread the first time (demangling
    /// and undecorating every export can take a while in a big DLL).
    fn rows(&mut self, doc: &PeDoc, demangle: bool) -> Option<Rows> {
        let want = (doc.path.clone(), demangle);
        if let Some((p, d, rx)) = &self.job {
            match rx.try_recv() {
                Ok(rows) => {
                    self.rows = Some((p.clone(), *d, Arc::new(rows)));
                    self.shown = None;
                    self.job = None;
                }
                Err(TryRecvError::Disconnected) => self.job = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let current = self
            .rows
            .as_ref()
            .filter(|(p, d, _)| (p, d) == (&want.0, &want.1));
        if current.is_none()
            && self
                .job
                .as_ref()
                .is_none_or(|(p, d, _)| (p, d) != (&want.0, &want.1))
        {
            let exports = doc.exports.clone();
            let (tx, rx) = mpsc::channel();
            let made = std::thread::Builder::new()
                .name("dlli-exports".into())
                .spawn(move || {
                    let rows = exports
                        .iter()
                        .map(|e| {
                            let n = shown_name(e.name.as_deref(), e.demangled.as_deref(), demangle);
                            Row {
                                label: if n.is_empty() {
                                    format!("#{}", e.ordinal)
                                } else {
                                    n.to_owned()
                                },
                                name: declared_as(e),
                                key: e.name.clone().unwrap_or_else(|| format!("#{}", e.ordinal)),
                                ordinal: e.ordinal,
                            }
                        })
                        .collect();
                    let _ = tx.send(rows);
                });
            if made.is_ok() {
                self.job = Some((want.0, want.1, rx));
            }
        }
        current.map(|(_, _, r)| r.clone())
    }
}

/// The dot for where a declaration comes from, and its colour.
fn dot(source: Option<Source>, p: &Palette) -> (&'static str, Color32) {
    match source {
        Some(Source::Decl) => ("●", p.accent),
        Some(Source::Pdb) => ("●", p.success),
        Some(Source::Winmd) => ("●", p.info),
        Some(Source::Mangled) => ("●", p.warning),
        Some(Source::Code) => ("◎", p.warning),
        Some(Source::Guess) => ("○", p.fg_muted),
        None => ("·", p.fg_faint),
    }
}

/// Draws the side bar in `rect`. Returns the export picked.
pub fn ui(
    ui: &mut Ui,
    rect: Rect,
    v: &mut CallView,
    doc: Option<&PeDoc>,
    demangle: bool,
    generation: u64,
) -> Option<usize> {
    let presets = doc.map(|d| v.presets(d)).unwrap_or_default();
    let runs = doc.and_then(|d| v.history.get(&d.path)).map_or(0, Vec::len);
    // Each pane is its title, and when open its rows (one for a note when
    // it has none).
    // A pane's rows glide open and shut under its title.
    let ctx = ui.ctx().clone();
    let pane = |name: &str, shut: bool, n: usize, most: usize| {
        let full = n.clamp(1, most) as f32 * CH;
        motion::reveal(
            &ctx,
            Id::unique(("call-side-pane-h", name)),
            full,
            !shut,
            f32::INFINITY,
        )
    };
    let heights = (
        pane("PRESETS", v.side.presets_shut, presets.len(), PRESET_ROWS),
        pane("HISTORY", v.side.history_shut, runs, HISTORY_ROWS),
    );
    let below = 2.0 * (CH + 4.0) + heights.0 + heights.1;
    // Exports keep at least a few rows.
    let split = (rect.max.y - below).max(rect.min.y + 6.0 * CH);
    let picked = exports(
        ui,
        Rect::from_min_max(rect.min, Pos2::new(rect.max.x, split)),
        v,
        doc,
        demangle,
    );
    if let Some(doc) = doc {
        panes(
            ui,
            Rect::from_min_max(Pos2::new(rect.min.x, split), rect.max),
            v,
            doc,
            generation,
            &presets,
            heights,
        );
    }
    picked
}

/// A pane's title row: ▾ or ▸, the name, and a count on the right that
/// makes way for actions while the pointer is on it.
fn title(ui: &mut Ui, r: Rect, name: &str, shut: bool, count: usize) -> egui::Response {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let t = Term::new(ui.painter_at(r));
    ui.painter().hline(
        r.x_range(),
        r.min.y.round() + 0.5,
        Stroke::new(1.0, p.border),
    );
    let resp = ui.interact(r, Id::unique(("call-side-pane", name)), Sense::click());
    let ink = if resp.hovered() { p.fg } else { p.fg_muted };
    let x = t.text(
        Pos2::new(r.min.x + CW, r.min.y + 2.0),
        if shut { "▸ " } else { "▾ " },
        Ink::new(ink),
    );
    t.text(Pos2::new(x, r.min.y + 2.0), name, Ink::new(ink).bold());
    if count > 0 && !resp.hovered() {
        t.text_right(
            Pos2::new(r.max.x - CW, r.min.y + 2.0),
            &thousands(count),
            Ink::new(p.fg_faint),
        );
    }
    if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// A link on the right of a hovered row or title; true when clicked.
fn action(ui: &mut Ui, right: Pos2, id: Id, label: &str, tip: &str) -> bool {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let w = width(label) as f32 * CW;
    let r = Rect::from_min_size(Pos2::new(right.x - w, right.y), Vec2::new(w, CH));
    let resp = ui.interact(r, id, Sense::click());
    Term::new(ui.painter().clone()).text(
        r.min,
        label,
        Ink::new(if resp.hovered() { p.accent } else { p.fg_muted }),
    );
    if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    tooltip(&ctx, &resp, tip);
    resp.clicked()
}

/// PRESETS and HISTORY, in `rect`.
fn panes(
    ui: &mut Ui,
    rect: Rect,
    v: &mut CallView,
    doc: &PeDoc,
    generation: u64,
    presets: &[Preset],
    (presets_h, history_h): (f32, f32),
) {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let x0 = rect.min.x + CW;
    let row = |y: f32| Rect::from_min_size(Pos2::new(rect.min.x, y), Vec2::new(rect.width(), CH));
    let hover_in = |r: Rect| ctx.pointer_hover_pos().is_some_and(|at| r.contains(at));

    // PRESETS: the open export's.
    let mut y = rect.min.y + 2.0;
    let head = row(y);
    let t = title(ui, head, "PRESETS", v.side.presets_shut, presets.len());
    if t.clicked() {
        v.side.presets_shut = !v.side.presets_shut;
    }
    tooltip(
        &ctx,
        &t,
        "the open export's kept arguments; click one to fill the form in",
    );
    y += CH;
    if presets_h > 0.0 {
        let n = presets.len().clamp(1, PRESET_ROWS);
        let body = Rect::from_min_size(
            Pos2::new(rect.min.x, y),
            Vec2::new(rect.width(), n as f32 * CH),
        );
        let mut clipped = ui.new_child(egui::UiBuilder::new().max_rect(body));
        clipped.set_clip_rect(Rect::from_min_size(
            body.min,
            Vec2::new(body.width(), presets_h),
        ));
        let ui = &mut clipped;
        if presets.is_empty() {
            let note = if v.target.is_some() {
                "none yet"
            } else {
                "no export picked"
            };
            Term::new(ui.painter_at(body)).text(
                Pos2::new(x0 + 2.0 * CW, y),
                note,
                Ink::new(p.fg_faint),
            );
        } else {
            let mut side = std::mem::take(&mut v.side);
            let mut forget = None;
            let out = list(
                ui,
                body,
                presets.len(),
                &mut side.presets,
                ListOpts::new(ui, Id::unique("call-side-presets"))
                    .no_stagger()
                    .bar(p.selection_bg, Color32::TRANSPARENT),
                |t, r, st| {
                    let pr = &presets[st.index];
                    let fg = if st.lit { p.selection_fg } else { p.fg };
                    t.text(
                        Pos2::new(r.min.x + 3.0 * CW, r.min.y),
                        &pr.name,
                        Ink::new(fg),
                    );
                    if !st.hovered {
                        let n = pr.args.len();
                        let s = format!("{n} arg{}", if n == 1 { "" } else { "s" });
                        t.text_right(Pos2::new(r.max.x - CW, r.min.y), &s, Ink::new(p.fg_faint));
                    }
                },
            );
            // The row under the pointer gets ✕ to forget it.
            for k in 0..presets.len() {
                let r = row(body.min.y + (k as f32 - side.presets.top as f32) * CH);
                if r.min.y >= body.min.y - 1.0
                    && r.max.y <= body.max.y + 1.0
                    && hover_in(r)
                    && action(
                        ui,
                        Pos2::new(r.max.x - CW, r.min.y),
                        Id::unique(("call-side-forget", k)),
                        "✕",
                        "forget this preset",
                    )
                {
                    forget = Some(k);
                }
            }
            v.side = side;
            if let Some(k) = forget {
                v.forget_preset(doc, &presets[k].name);
            } else if let Some(k) = out.clicked.or(out.activated) {
                v.apply_saved(&presets[k].args);
                v.tab = 0;
            }
        }
        y += presets_h;
    }

    // HISTORY: the file's runs, newest first.
    y += 4.0;
    let runs = v.history.get(&doc.path).map_or(0, Vec::len);
    let head = row(y);
    let t = title(ui, head, "HISTORY", v.side.history_shut, runs);
    if t.clicked() {
        v.side.history_shut = !v.side.history_shut;
    }
    if runs > 0
        && hover_in(head)
        && action(
            ui,
            Pos2::new(head.max.x - CW, head.min.y + 2.0),
            Id::unique("call-side-clear"),
            "Clear",
            "forget the runs of this file, here and in calls\\<file>.toml (presets stay)",
        )
    {
        v.clear_history(&doc.path);
        return;
    }
    y += CH;
    if history_h <= 0.0 {
        return;
    }
    let n = runs.clamp(1, HISTORY_ROWS);
    let body = Rect::from_min_size(
        Pos2::new(rect.min.x, y),
        Vec2::new(rect.width(), n as f32 * CH),
    );
    let mut clipped = ui.new_child(egui::UiBuilder::new().max_rect(body));
    clipped.set_clip_rect(Rect::from_min_size(
        body.min,
        Vec2::new(body.width(), history_h),
    ));
    let ui = &mut clipped;
    if runs == 0 {
        Term::new(ui.painter_at(body)).text(
            Pos2::new(x0 + 2.0 * CW, y),
            "no runs yet",
            Ink::new(p.fg_faint),
        );
        return;
    }
    let mut side = std::mem::take(&mut v.side);
    let out = {
        let h = &v.history[&doc.path];
        // A run just made: its ✓ lands with Snap, the one moment here; other
        // marks only fade in, as errors never bounce.
        let landed = super::form::arrived(&ctx, &doc.path, h.first().map(|r| r.at)).map(|t| {
            let ease = if h[0].level == Level::Success {
                Ease::Snap
            } else {
                Ease::Glide
            };
            motion::progress(&ctx, t, 0.0, tokens::DURATION_BASE, ease)
        });
        list(
            ui,
            body,
            runs,
            &mut side.history,
            ListOpts::new(ui, Id::unique("call-side-history"))
                .no_stagger()
                .bar(p.selection_bg, Color32::TRANSPARENT),
            |t, r, st| {
                let run = &h[st.index];
                let fg = if st.lit { p.selection_fg } else { p.fg };
                let (mut mark_t, mut dy) = (t.clone(), 0.0);
                if st.index == 0
                    && let Some(k) = landed.filter(|&k| k < 1.0)
                {
                    mark_t.painter.multiply_opacity(k.clamp(0.0, 1.0));
                    dy = -(1.0 - k) * CH / 2.0;
                }
                mark_t.text(
                    Pos2::new(r.min.x + CW, r.min.y + dy),
                    run.level.mark(),
                    Ink::new(run.level.color(&ctx)),
                );
                // The time, when there's room for it beside what it gave.
                let right = if r.width() >= 44.0 * CW {
                    t.text_right(
                        Pos2::new(r.max.x - CW, r.min.y),
                        &when(run.at),
                        Ink::new(p.fg_faint),
                    )
                } else {
                    r.max.x
                };
                // The run's first line without its time: the export and
                // what it gave back.
                let summary: String = run
                    .lines
                    .first()
                    .map(|l| l.iter().skip(1).map(|(s, _)| s.as_str()).collect())
                    .unwrap_or_default();
                let summary = summary.split_whitespace().collect::<Vec<_>>().join(" ");
                let room = (((right - r.min.x) / CW) as usize).saturating_sub(4);
                t.text(
                    Pos2::new(r.min.x + 3.0 * CW, r.min.y),
                    &truncate(&summary, room),
                    Ink::new(fg),
                );
            },
        )
    };
    v.side = side;
    if let Some(k) = out.clicked.or(out.activated) {
        v.reuse(doc, generation, k);
        v.tab = 0;
    }
}

/// EXPORTS, in `rect`. Returns the export picked.
fn exports(
    ui: &mut Ui,
    rect: Rect,
    v: &mut CallView,
    doc: Option<&PeDoc>,
    demangle: bool,
) -> Option<usize> {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let term = Term::new(ui.painter_at(rect));
    term.fill(rect, p.bg);
    let x0 = rect.min.x + CW;
    let cols = ((rect.width() / CW) as usize).saturating_sub(2);
    let mut side = std::mem::take(&mut v.side);
    let rows = doc.and_then(|d| side.rows(d, demangle));

    // The pane's title, as VS Code writes them.
    let y = rect.min.y;
    term.text(Pos2::new(x0, y), "EXPORTS", Ink::new(p.fg_muted).bold());
    let count = match (&rows, &side.shown) {
        (Some(r), Some((q, _, s))) if !q.is_empty() => {
            format!("{} of {}", thousands(s.len()), thousands(r.len()))
        }
        (Some(r), _) => thousands(r.len()),
        (None, _) if side.job.is_some() => {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            spinner(&ctx).to_string()
        }
        (None, _) => String::new(),
    };
    term.text_right(Pos2::new(rect.max.x - CW, y), &count, Ink::new(p.fg_faint));

    let Some(rows) = rows else {
        v.side = side;
        return None;
    };

    // The filter.
    let fid = Id::unique("call-side-filter");
    let focus = std::mem::take(&mut side.focus);
    let f_r = Rect::from_min_size(Pos2::new(x0, y + CH), Vec2::new(cols as f32 * CW, CH));
    term.fill(f_r.expand2(Vec2::new(CW, 0.0)), p.bg_control);
    let typed = input(ui, f_r, fid, &mut side.filter, "filter", "› ", focus);
    let filtering = typed.response.has_focus();
    if typed.cancelled {
        side.filter.clear();
    }

    // Matches, best first, worked out again when the filter changes.
    let q = side.filter.trim().to_owned();
    let stale = side
        .shown
        .as_ref()
        .is_none_or(|(sq, n, _)| *sq != q || *n != Arc::as_ptr(&rows) as usize);
    if stale {
        let mut found: Vec<(i32, usize, Vec<usize>)> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| score(&q, &r.label).map(|(s, m)| (s, i, m)))
            .collect();
        if !q.is_empty() {
            found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        }
        side.shown = Some((
            q.clone(),
            Arc::as_ptr(&rows) as usize,
            found.into_iter().map(|(_, i, m)| (i, m)).collect(),
        ));
        side.list = ListState::default();
        side.followed = None;
    }
    let shown = &side.shown.as_ref().expect("just made").2;
    let visible = ((rect.max.y - y - 2.0 * CH - 4.0) / CH) as usize;
    // The selection follows the export picked, wherever it was picked.
    if v.export != side.followed {
        side.followed = v.export;
        if let Some(k) = v
            .export
            .and_then(|i| shown.iter().position(|(j, _)| *j == i))
        {
            side.list.center_on(k, shown.len(), visible);
        }
    }

    // How each export's last run went.
    let mut last: HashMap<&str, Level> = HashMap::new();
    if let Some(h) = doc.and_then(|d| v.history.get(&d.path)) {
        // Newest first: the first one seen is the last run.
        for r in h {
            last.entry(r.export.as_str()).or_insert(r.level);
        }
    }
    let sources = v.sources.as_ref().map(|(_, s)| s.clone());

    let list_r = Rect::from_min_max(Pos2::new(rect.min.x, y + 2.0 * CH + 4.0), rect.max);
    // Typing in the filter, the arrows move through the list.
    if filtering {
        let n = shown.len();
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                side.list.select(side.list.selected + 1, n, visible);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                side.list
                    .select(side.list.selected.saturating_sub(1), n, visible);
            }
        });
    }
    let current = v.export;
    // No bar while nothing's picked and nothing's being looked for.
    let bar_off = if current.is_some() || filtering || !q.is_empty() {
        p.bg_control
    } else {
        Color32::TRANSPARENT
    };
    let out = list(
        ui,
        list_r,
        shown.len(),
        &mut side.list,
        ListOpts::new(ui, Id::unique("call-side-list"))
            .no_stagger()
            .bar(p.selection_bg, bar_off),
        |t, r, st| {
            let (i, marks) = &shown[st.index];
            let row = &rows[*i];
            let on = current == Some(*i);
            let fg = if st.lit { p.selection_fg } else { p.fg };
            let source = row
                .name
                .as_deref()
                .and_then(|n| sources.as_ref().and_then(|s| s.source_of(n)));
            let (glyph, c) = dot(source, &p);
            t.text(Pos2::new(r.min.x + CW, r.min.y), glyph, Ink::new(c));
            // Right: the last run's mark, then where the declaration is from.
            let mut right = r.max.x - CW;
            if let Some(l) = last.get(row.key.as_str()) {
                right =
                    t.text_right(Pos2::new(right, r.min.y), l.mark(), Ink::new(l.color(&ctx))) - CW;
            }
            let tag = source.map_or_else(|| format!("@{}", row.ordinal), |s| s.label().to_owned());
            if cols > 24 {
                right = t.text_right(Pos2::new(right, r.min.y), &tag, Ink::new(p.fg_faint)) - CW;
            }
            let room = (((right - r.min.x) / CW) as usize).saturating_sub(4);
            let label = truncate(&row.label, room);
            let lx = r.min.x + 3.0 * CW;
            let ink = if on {
                Ink::new(fg).bold()
            } else {
                Ink::new(fg)
            };
            t.text(Pos2::new(lx, r.min.y), &label, ink);
            // The chars the filter matched.
            for &m in marks.iter().filter(|&&m| m < width(&label)) {
                let ch: String = label.chars().skip(m).take(1).collect();
                t.text(
                    Pos2::new(lx + m as f32 * CW, r.min.y),
                    &ch,
                    Ink::new(if st.lit { fg } else { p.highlight }).bold(),
                );
            }
        },
    );
    // Enter in the filter picks the one selected.
    let entered = (typed.submitted && !shown.is_empty()).then_some(side.list.selected);
    if entered.is_some() {
        // Or the Form's list, drawn after, takes it as Enter on a row.
        ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    }
    let picked = out
        .clicked
        .or(out.activated)
        .or(entered)
        .map(|k| shown[k].0);
    v.side = side;
    picked
}
