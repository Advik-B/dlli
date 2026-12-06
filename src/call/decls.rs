//! The Declarations tab: `decls/<file>.h` (or `decls/common.h`) in the
//! editor, answered by dlli's own C service. Saving rereads them, so the
//! form and scripts see the change at once.

use std::path::{Path, PathBuf};

use egui::{CursorIcon, Id, Pos2, Rect, Sense, Ui, Vec2};

use super::{CallView, Hints, lens};
use crate::editor::c::CService;
use crate::editor::view::Editor;
use crate::panels::thousands;
use crate::pe::PeDoc;
use crate::runner;
use crate::sigs::{self, generate};
use crate::tui::grid::{CH, CW, Ink, Term, truncate};
use crate::tui::theme::pal;
use crate::tui::widgets::{bar, button, spinner, tooltip};

/// What the file row says while the exports are being declared.
enum Busy {
    /// (what, done, of)
    Job(&'static str, usize, usize),
    /// What's still being read before it starts.
    Wait(&'static str),
}

/// The C service for `path`: a module's file sees `common.h` first, and is
/// offered the module's exports.
fn service(
    doc: &PeDoc,
    path: &Path,
    editors: &std::collections::HashMap<PathBuf, Editor>,
) -> CService {
    let ptr = runner::ptr_size(doc.machine).unwrap_or(8);
    let common = sigs::decls_dir().map(|d| d.join("common.h"));
    let is_common = common.as_deref() == Some(path);
    let with = common.filter(|_| !is_common).map(|c| {
        let text = match editors.get(&c) {
            Some(e) => e.text().to_owned(),
            None => std::fs::read_to_string(&c).unwrap_or_default(),
        };
        (c, text)
    });
    let exports = if is_common {
        Vec::new()
    } else {
        doc.exports
            .iter()
            .filter_map(|e| e.name.as_ref())
            .map(|n| {
                sigs::candidates(n, None)
                    .last()
                    .cloned()
                    .unwrap_or_else(|| n.clone())
            })
            .collect()
    };
    CService::new(ptr, with, exports)
}

/// `path` was saved: the form and scripts read the declarations again now,
/// not at the next second's check, and after common.h the services of the
/// module's files hear the new one (they read it first).
pub(super) fn saved(v: &mut CallView, doc: &PeDoc, path: &Path) {
    v.checked = None;
    let common = sigs::decls_dir().map(|d| d.join("common.h"));
    if common.as_deref() == Some(path) {
        let paths: Vec<PathBuf> = v
            .decl_editors
            .keys()
            .filter(|k| k.as_path() != path)
            .cloned()
            .collect();
        for k in paths {
            let s = service(doc, &k, &v.decl_editors);
            if let Some(e) = v.decl_editors.get_mut(&k) {
                e.set_service(Box::new(s));
            }
        }
    }
}

/// The file shown: the module's own, or common.h.
fn shown_path(v: &CallView, doc: &PeDoc) -> Option<PathBuf> {
    if v.decls_common {
        sigs::decls_dir().map(|d| d.join("common.h"))
    } else {
        sigs::decl_path(doc)
    }
}

/// The editor for the file shown, opened if it isn't.
pub(super) fn editor<'a>(v: &'a mut CallView, doc: &PeDoc) -> Option<&'a mut Editor> {
    let path = shown_path(v, doc)?;
    if !v.decl_editors.contains_key(&path) {
        let s = service(doc, &path, &v.decl_editors);
        let mut e = Editor::open(&path, Box::new(s));
        if e.text().is_empty() && !path.exists() && !v.decls_common {
            // Filled in once the PDB and Windows metadata are read (`prefill`).
            let mut t = sigs::template_header(doc);
            t.push_str(
                "\n/* Reading its PDB and Windows metadata. Every export is declared\n   \
                 here when that's done. */\n",
            );
            e.start_with(t);
        }
        v.decl_editors.insert(path.clone(), e);
    }
    v.decl_editors.get_mut(&path)
}

/// The lenses for the file shown: none over common.h. True while they're
/// being worked out.
fn update_lenses(ed: &mut Editor, lenses: &mut lens::Lenses, doc: &PeDoc, runs: &[String]) -> bool {
    if sigs::decls_dir().is_some_and(|d| ed.path() == d.join("common.h")) {
        ed.set_lenses(Vec::new());
        return false;
    }
    let runs: Vec<&str> = runs.iter().map(String::as_str).collect();
    lenses.update(ed, doc, &runs)
}

pub(super) fn ui(ui: &mut Ui, rect: Rect, v: &mut CallView, doc: Option<&PeDoc>) -> Hints {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let term = Term::new(ui.painter().clone());
    let x0 = rect.min.x + CW;
    let Some(doc) = doc else {
        term.text_center(
            rect,
            "Open a DLL in dlli to declare what it exports.",
            Ink::new(p.fg_muted),
        );
        return Vec::new();
    };

    // The file row: which file, and how it stands.
    let y = rect.min.y;
    let mut x = term.text(Pos2::new(x0, y), "file ", Ink::new(p.fg_muted));
    let own = format!("{}.h", doc.file_name);
    for (k, label) in [own.as_str(), "common.h"].into_iter().enumerate() {
        let on = v.decls_common == (k == 1);
        let w = (label.chars().count() + 2) as f32 * CW;
        let r = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, CH));
        let resp = ui.interact(r, Id::unique(("decls-file", k)), Sense::click());
        term.fill(
            r,
            if on {
                p.selection_bg
            } else if resp.hovered() {
                p.bg_raised
            } else {
                p.bg_control
            },
        );
        term.text(
            r.min + Vec2::new(CW, 0.0),
            label,
            Ink::new(if on { p.selection_fg } else { p.fg }),
        );
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if k == 1 {
            tooltip(&ctx, &resp, "read before every file's own declarations");
        }
        if resp.clicked() && v.decls_common != (k == 1) {
            v.save_all();
            v.decls_common = k == 1;
        }
        x = r.max.x + CW;
    }
    // Exports nothing declares, once what declares them is all read.
    let undeclared = match &v.sources {
        Some((_, s)) if !v.decls_common && s.settled() && v.loading.is_none() => *v
            .undeclared
            .get_or_insert_with(|| generate::undeclared(doc, &s.db).len()),
        _ => 0,
    };
    // Declaring on another thread, or waiting to.
    let busy = if v.decls_common {
        None
    } else if let Some(j) = &v.job {
        let (done, total) = j.progress.get();
        Some(Busy::Job(j.label(), done, total))
    } else {
        match &v.sources {
            Some((_, s)) if !s.settled() => Some(Busy::Wait(if s.pdb_pending() {
                "reading its PDB"
            } else {
                "indexing Windows metadata"
            })),
            _ => None,
        }
    };
    let editor_cmd = v.editor_cmd.clone();
    let runs: Vec<String> = v
        .history
        .get(&doc.path)
        .map(|h| h.iter().map(|r| r.export.clone()).collect())
        .unwrap_or_default();
    let mut lenses = std::mem::take(&mut v.lenses);
    let Some(ed) = editor(v, doc) else {
        v.lenses = lenses;
        term.text(
            Pos2::new(x, y),
            "can't find dlli.exe's folder",
            Ink::new(p.error),
        );
        return Vec::new();
    };
    if update_lenses(ed, &mut lenses, doc, &runs) {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
    let mut reload = false;
    let mut keep = false;
    if ed.disk_changed {
        x = term.text(
            Pos2::new(x + CW, y),
            "changed on disk ",
            Ink::new(p.warning),
        );
        let r = button(ui, Pos2::new(x, y), "Reload", false);
        let k = button(ui, r.rect.max + Vec2::new(CW, -CH), "Keep mine", false);
        reload = r.clicked();
        keep = k.clicked();
    } else if ed.save_pending() {
        // Autosave writes it in a moment.
        term.text(Pos2::new(x + CW, y), "● unsaved", Ink::new(p.fg_muted));
    }
    let ext = button(ui, Pos2::new(rect.max.x - 10.0 * CW, y), "Open ↗", false);
    tooltip(
        &ctx,
        &ext,
        "open the file in your editor (the `editor` setting in dlli.toml)",
    );
    let mut right = ext.rect.min.x;
    let mut add = false;
    if let Some(Busy::Job(label, _, 0)) = busy {
        // Still finding what to declare.
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let text = format!("{} {label}", spinner(&ctx));
        right -= (text.chars().count() + 2) as f32 * CW;
        term.text(Pos2::new(right, y), &text, Ink::new(p.fg_muted));
    } else if let Some(Busy::Job(label, done, total)) = busy {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let frac = if total == 0 {
            0.0
        } else {
            done as f32 / total as f32
        };
        let (full, empty) = bar(frac, 16);
        let count = format!(" {} of {}", thousands(done), thousands(total));
        let cols = label.chars().count() + 1 + 16 + count.chars().count();
        let mut at = Pos2::new(right - (cols + 2) as f32 * CW, y);
        right = at.x;
        at.x = term.text(at, label, Ink::new(p.fg_muted)) + CW;
        at.x = term.text(at, &full, Ink::new(p.accent));
        at.x = term.text(at, &empty, Ink::new(p.fg_faint));
        term.text(at, &count, Ink::new(p.fg_muted));
    } else if let Some(Busy::Wait(what)) = busy {
        let text = format!("{} {what}, then declaring its exports", spinner(&ctx));
        let w = (text.chars().count() + 2) as f32 * CW;
        right -= w;
        term.text(Pos2::new(right, y), &text, Ink::new(p.fg_muted));
    } else if undeclared > 0 {
        let label = format!("+ Add {undeclared} undeclared");
        let w = (label.chars().count() + 4) as f32 * CW;
        let b = button(ui, Pos2::new(right - w, y), &label, false);
        tooltip(
            &ctx,
            &b,
            "declare the exports this file doesn't yet, at its end; your lines stay as they are",
        );
        add = b.clicked();
        right = b.rect.min.x;
    }
    let end = ed
        .problems_badge(ui, Pos2::new(right - 2.0 * CW, y))
        .unwrap_or(right);
    // The path, or what happens to a common.h that isn't there yet.
    let missing = !ed.path().exists() && ed.text().is_empty();
    let shown = if missing {
        format!("new: what you write is saved to {}", ed.path().display())
    } else {
        ed.path().display().to_string()
    };
    let cols = ((end - x) / CW) as usize;
    if !ed.dirty() && !ed.disk_changed && cols > 20 {
        term.text_right(
            Pos2::new(end - 2.0 * CW, y),
            &truncate(&shown, cols - 4),
            Ink::new(p.fg_muted),
        );
    }
    if ext.clicked() {
        // Saved first, so the other editor sees what's here.
        let saved = if ed.dirty() {
            ed.save()
                .map_err(|e| format!("can't save {}: {e}", ed.path().display()))
        } else {
            Ok(())
        };
        let (line, col) = ed.cursor_line_col();
        let opened =
            saved.and_then(|()| crate::config::open_in_editor(&editor_cmd, ed.path(), line, col));
        if let Err(e) = opened {
            ed.problem = Some(e);
        }
    }
    if reload {
        ed.reload();
    }
    if keep {
        ed.keep_mine();
    }
    let mut problem = ed.problem.clone();

    // The editor, under a blank row.
    let body = Rect::from_min_max(
        Pos2::new(rect.min.x, y + 2.0 * CH),
        Pos2::new(rect.max.x, rect.max.y - CH),
    );
    let out = ed.show(ui, body);
    if let Some(t) = out.open {
        // Into the prelude or common.h: show that file.
        if sigs::decls_dir().is_some_and(|d| t.path == d.join("common.h")) {
            v.decls_common = true;
            if let Some(e) = editor(v, doc) {
                e.goto(t.pos.line, t.pos.col);
            }
        } else if let Err(e) =
            crate::config::open_in_editor(&editor_cmd, &t.path, t.pos.line + 1, t.pos.col + 1)
        {
            if let Some(ed) = editor(v, doc) {
                ed.problem = Some(e.clone());
            }
            problem = Some(e);
        }
    }
    if out.saved {
        let path = shown_path(v, doc);
        if let Some(path) = path {
            saved(v, doc, &path);
        }
    }
    if add {
        v.add_undeclared(doc);
    }
    if let Some((line, k)) = out.lens {
        match lenses.act(line, k) {
            Some(lens::Act::Call(i)) => {
                v.save_all();
                v.pick_export(i);
                v.tab = 0;
            }
            Some(lens::Act::Doc(line)) => {
                let name = lenses.at_line(line).map(|f| f.name.clone());
                let sig = name.and_then(|n| {
                    let (_, s) = v.sources.as_ref()?;
                    s.db.funcs.get(&n).cloned()
                });
                if let Some(ed) = editor(v, doc) {
                    let indent: String = ed
                        .text()
                        .lines()
                        .nth(line)
                        .unwrap_or_default()
                        .chars()
                        .take_while(|c| c.is_whitespace())
                        .collect();
                    let (text, at) = match &sig {
                        Some(s) => lens::skeleton(s, &indent),
                        None => (
                            format!("{indent}/**\n{indent} * \n{indent} */\n"),
                            indent.chars().count() + 7,
                        ),
                    };
                    ed.insert_above(line, &text, at);
                    ed.focus(&ctx);
                }
            }
            None => {}
        }
    }
    v.lenses = lenses;
    if let Some(e) = problem {
        term.text(
            Pos2::new(x0, rect.max.y - CH),
            &truncate(
                &format!("error: {e}"),
                ((rect.width() / CW) as usize).saturating_sub(2),
            ),
            Ink::new(p.error),
        );
    }
    vec![
        ("ctrl+s", "save"),
        ("ctrl+space", "complete"),
        ("F12", "definition"),
        ("F8", "next problem"),
        ("ctrl+f", "find"),
        ("ctrl+/", "comment"),
    ]
}
