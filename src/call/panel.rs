//! The Call window's bottom panel, as VS Code's: RESULTS (the Form's runs),
//! OUTPUT (what scripts print) and PROBLEMS (what the editors complain of),
//! with the tab's actions on the right of its header. It turns to RESULTS
//! when a call starts and to OUTPUT when a script does.

use egui::{CursorIcon, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use super::{CallView, form, script};
use crate::editor::service::Severity;
use crate::editor::view::{severity_color, severity_glyph};
use crate::pe::PeDoc;
use crate::sigs;
use crate::tui::grid::{CH, CW, Ink, Term, truncate, width};
use crate::tui::list::{ListOpts, ListState, list};
use crate::tui::theme::pal;
use crate::tui::widgets::tooltip;

const TABS: [&str; 3] = ["RESULTS", "OUTPUT", "PROBLEMS"];

#[derive(Default)]
pub struct Panel {
    pub tab: usize,
    /// A call, a script was running last frame.
    was: (bool, bool),
    problems: ListState,
}

/// Something wrong in a file, and where.
struct Problem {
    /// The file it's in, as shown.
    file: String,
    /// Where to go: the declarations file (None for the script), the line
    /// and column.
    at: Option<(Option<std::path::PathBuf>, u32, u32)>,
    severity: Severity,
    message: String,
}

/// Every problem the open editors know of; before the declarations file is
/// open, what reading it found.
fn problems(v: &CallView) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut paths: Vec<_> = v.decl_editors.keys().collect();
    paths.sort();
    for path in paths {
        let ed = &v.decl_editors[path];
        let file = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        for d in ed.diagnostics() {
            out.push(Problem {
                file: file.clone(),
                at: Some((Some(path.clone()), d.start.line, d.start.col)),
                severity: d.severity,
                message: d.message.clone(),
            });
        }
    }
    if v.decl_editors.is_empty()
        && let Some((_, s)) = &v.sources
    {
        for e in &s.errors {
            out.push(Problem {
                file: String::new(),
                at: None,
                severity: Severity::Error,
                message: e.clone(),
            });
        }
    }
    if let Some(s) = &v.script {
        let file = s
            .editor
            .path()
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        for d in s.editor.diagnostics() {
            out.push(Problem {
                file: file.clone(),
                at: Some((None, d.start.line, d.start.col)),
                severity: d.severity,
                message: d.message.clone(),
            });
        }
    }
    // Errors first, then by file and line, as VS Code sorts them.
    out.sort_by_key(|p| {
        (
            p.severity as u8,
            p.file.clone(),
            p.at.as_ref().map(|a| (a.1, a.2)),
        )
    });
    out
}

/// The panel's rows when it's up: its size, kept between 3 rows and what
/// leaves `room` some.
pub fn rows(want: u16, room: f32) -> u16 {
    let most = ((room / CH) as u16).saturating_sub(8).max(3);
    want.clamp(3, most)
}

/// Draws the panel in `rect` (its header is the first row). Returns the
/// rows it was dragged to, or 0 when it was hidden.
pub(super) fn ui(
    ui: &mut Ui,
    rect: Rect,
    v: &mut CallView,
    doc: Option<&PeDoc>,
    generation: u64,
    room: f32,
) -> Option<u16> {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let term = Term::new(ui.painter().clone());
    term.fill(rect, p.bg);

    // A run starting turns to where it shows.
    let now = (
        v.running.is_some(),
        v.script.as_ref().is_some_and(|s| s.is_running()),
    );
    if now.0 && !v.panel.was.0 {
        v.panel.tab = 0;
    }
    if now.1 && !v.panel.was.1 {
        v.panel.tab = 1;
    }
    v.panel.was = now;

    // The edge above it, dragged to size it.
    let edge = Rect::from_min_max(
        Pos2::new(rect.min.x, rect.min.y - 4.0),
        Pos2::new(rect.max.x, rect.min.y + 4.0),
    );
    let drag = ui.interact(edge, Id::unique("call-panel-edge"), Sense::drag());
    let lit = drag.hovered() || drag.dragged();
    if lit {
        ctx.set_cursor_icon(CursorIcon::ResizeVertical);
    }
    ui.painter().hline(
        rect.x_range(),
        rect.min.y.round() + 0.5,
        Stroke::new(
            if lit { 2.0 } else { 1.0 },
            if lit { p.accent } else { p.border },
        ),
    );
    let mut sized = None;
    if drag.dragged()
        && let Some(at) = drag.interact_pointer_pos()
    {
        sized = Some(rows(((rect.max.y - at.y) / CH).round() as u16, room));
    }

    // The header: the tabs, then the tab's actions on the right.
    let probs = problems(v);
    let y = rect.min.y + 2.0;
    let mut x = rect.min.x + CW;
    for (k, name) in TABS.iter().enumerate() {
        let label = match k {
            2 if !probs.is_empty() => format!("{name} {}", probs.len()),
            _ => (*name).to_owned(),
        };
        let r = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width(&label) as f32 * CW, CH));
        let resp = ui.interact(r, Id::unique(("call-panel-tab", k)), Sense::click());
        let on = v.panel.tab == k;
        let c = if on || resp.hovered() {
            p.fg
        } else {
            p.fg_muted
        };
        term.text(r.min, &label, Ink::new(c));
        if on {
            ui.painter()
                .hline(r.x_range(), r.max.y + 1.0, Stroke::new(1.0, p.accent));
        }
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            v.panel.tab = k;
        }
        x = r.max.x + 3.0 * CW;
    }
    let mut right = rect.max.x - CW;
    let mut action = |label: &str, tip: &str, danger: bool| -> bool {
        let w = width(label) as f32 * CW;
        let r = Rect::from_min_size(Pos2::new(right - w, y), Vec2::new(w, CH));
        let resp = ui.interact(r, Id::unique(("call-panel-act", label)), Sense::click());
        let c = match (resp.hovered(), danger) {
            (true, true) => p.error,
            (true, false) => p.accent,
            _ => p.fg_muted,
        };
        term.text(r.min, label, Ink::new(c));
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        tooltip(&ctx, &resp, tip);
        right = r.min.x - 2.0 * CW;
        resp.clicked()
    };
    let hide = action("⌄", "hide the panel (ctrl+j)", false);
    let body = Rect::from_min_max(Pos2::new(rect.min.x, y + CH + 4.0), rect.max);
    match v.panel.tab {
        0 => {
            let Some(doc) = doc else {
                term.text(
                    Pos2::new(rect.min.x + CW, body.min.y),
                    "No file is open.",
                    Ink::new(p.fg_faint),
                );
                return sized;
            };
            let any = v.history.get(&doc.path).is_some_and(|h| !h.is_empty());
            if any
                && action(
                    "Clear",
                    "forget the runs of this file, here and in calls\\<file>.toml (presets stay)",
                    true,
                )
            {
                form::clear_results(ui, v, doc);
            }
            form::results(ui, body, v, doc, generation);
        }
        1 => {
            if script::has_output(v) {
                if action("Clear", "forget the output", true) {
                    script::clear_output(ui, v);
                }
                if action(
                    "Copy",
                    "copy all of the output; drag over lines to copy some",
                    false,
                ) {
                    ctx.copy_text(script::output_text(v));
                }
            }
            script::output(ui, body, v);
        }
        _ => {
            if probs.is_empty() {
                term.text(
                    Pos2::new(rect.min.x + CW, body.min.y),
                    "No problems in the declarations or the script.",
                    Ink::new(p.fg_faint),
                );
            } else {
                let cols = ((body.width() / CW) as usize).saturating_sub(2);
                let out = list(
                    ui,
                    body,
                    probs.len(),
                    &mut v.panel.problems,
                    ListOpts::new(ui, Id::unique("call-problems")).no_stagger(),
                    |t, r, st| {
                        let pr = &probs[st.index];
                        let fg = if st.lit { p.selection_fg } else { p.fg };
                        let mut x = r.min.x + CW;
                        x = t.text(
                            Pos2::new(x, r.min.y),
                            severity_glyph(pr.severity),
                            Ink::new(severity_color(pr.severity, &p)),
                        ) + CW;
                        let place = match &pr.at {
                            Some((_, l, c)) => format!("{} [{}, {}]", pr.file, l + 1, c + 1),
                            None => pr.file.clone(),
                        };
                        let room = cols.saturating_sub(width(&place) + 4);
                        x = t.text(
                            Pos2::new(x, r.min.y),
                            &truncate(&pr.message, room),
                            Ink::new(fg),
                        );
                        t.text(
                            Pos2::new(x + 2.0 * CW, r.min.y),
                            &place,
                            Ink::new(p.fg_faint),
                        );
                    },
                );
                if let Some(k) = out.clicked.or(out.activated)
                    && let Some((file, line, col)) = probs[k].at.clone()
                {
                    match (file, doc) {
                        (Some(path), Some(d)) => {
                            v.decls_common =
                                sigs::decls_dir().is_some_and(|dir| path == dir.join("common.h"));
                            v.tab = 1;
                            if let Some(ed) = super::decls::editor(v, d) {
                                ed.goto(line, col);
                                ed.focus(&ctx);
                            }
                        }
                        (None, _) => {
                            v.tab = 2;
                            if let Some(s) = &mut v.script {
                                s.editor.goto(line, col);
                                s.editor.focus(&ctx);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    if hide {
        return Some(0);
    }
    sized
}
