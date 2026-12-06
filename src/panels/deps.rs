//! Dependencies: what this module loads, resolved the way the loader would,
//! expanded lazily (each module's imports are read on a worker thread).

use std::path::{Path, PathBuf};

use egui::{Rect, Ui};

use super::{Cx, PanelId, Sel};
use crate::pe::PeDoc;
use crate::pe::deps::{Children, Dep, DepCache, Resolved, is_cycle};
use crate::tui::dock::BodyOut;
use crate::tui::grid::Ink;
use crate::tui::icons::{ALERT, FILE_BINARY, LINK};
use crate::tui::list::ListOpts;
use crate::tui::theme::pal;
use crate::tui::tokens::Palette;
use crate::tui::tree::{TreeRow, tree};
use crate::tui::widgets::spinner;

struct Ctx<'a> {
    cache: &'a DepCache,
    egui: egui::Context,
    p: Palette,
    open: &'a std::collections::HashSet<String>,
    rows: Vec<(String, Option<Dep>)>,
    trows: Vec<TreeRow>,
}

fn walk(c: &mut Ctx, path: &Path, key: &str, depth: usize, ancestors: &mut Vec<PathBuf>) {
    let wake = {
        let e = c.egui.clone();
        move || e.request_repaint()
    };
    match c.cache.children(path, wake) {
        Children::Loading => {
            c.rows.push((String::new(), None));
            c.trows.push(TreeRow {
                depth,
                open: None,
                icon: Some((spinner(&c.egui), c.p.accent)),
                label: "loading".into(),
                ink: Ink::new(c.p.fg_muted),
                suffix: None,
            });
        }
        Children::Failed(e) => {
            c.rows.push((String::new(), None));
            c.trows.push(TreeRow {
                depth,
                open: None,
                icon: Some((ALERT, c.p.error)),
                label: format!("error: {e}"),
                ink: Ink::new(c.p.error),
                suffix: None,
            });
        }
        Children::Ready(deps) => {
            for d in deps {
                let k = format!("{key}/{}", d.name.to_ascii_lowercase());
                let icon = match &d.resolved {
                    Resolved::File(p) if is_cycle(ancestors, p) => (FILE_BINARY, c.p.fg_muted),
                    Resolved::File(_) if d.delay => (FILE_BINARY, c.p.fg_muted),
                    Resolved::File(_) => (FILE_BINARY, c.p.highlight),
                    Resolved::ApiSet => (LINK, c.p.info),
                    Resolved::Missing => (ALERT, c.p.error),
                };
                let (open, ink, suffix) = match &d.resolved {
                    Resolved::File(p) if is_cycle(ancestors, p) => (
                        None,
                        Ink::new(c.p.fg_muted),
                        Some(("↺ cycle".to_owned(), Ink::new(c.p.fg_muted))),
                    ),
                    Resolved::File(_) => (
                        Some(c.open.contains(&k)),
                        Ink::new(c.p.fg),
                        d.delay
                            .then(|| ("delay".to_owned(), Ink::new(c.p.fg_muted))),
                    ),
                    Resolved::ApiSet => (
                        None,
                        Ink::new(c.p.fg_muted),
                        Some(("api set".to_owned(), Ink::new(c.p.info))),
                    ),
                    Resolved::Missing => (
                        None,
                        Ink::new(c.p.error),
                        Some(("error: not found".to_owned(), Ink::new(c.p.error))),
                    ),
                };
                c.rows.push((k.clone(), Some(d.clone())));
                c.trows.push(TreeRow {
                    depth,
                    open,
                    icon: Some(icon),
                    label: d.name.clone(),
                    ink,
                    suffix,
                });
                if open == Some(true)
                    && let Resolved::File(p) = &d.resolved
                {
                    ancestors.push(p.clone());
                    walk(c, p, &k, depth + 1, ancestors);
                    ancestors.pop();
                }
            }
        }
    }
}

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let id = cx.id(PanelId::Dependencies);
    let Some(cache) = cx.deps else {
        return BodyOut::default();
    };
    let v = &mut cx.views.deps;
    let mut c = Ctx {
        cache,
        egui: ui.ctx().clone(),
        p: pal(ui.ctx()),
        open: &v.open,
        rows: Vec::new(),
        trows: Vec::new(),
    };
    let mut ancestors = vec![doc.path.clone()];
    walk(&mut c, &doc.path, "", 0, &mut ancestors);
    let (rows, trows) = (c.rows, c.trows);

    let opts = ListOpts::new(ui, id)
        .focused(cx.focused)
        .appear(cx.generation)
        .seek(cx.seek);
    let out = tree(ui, rect, &trows, &mut v.list, opts);
    if let Some(i) = out.toggle {
        let key = rows[i].0.clone();
        if !v.open.remove(&key) {
            v.open.insert(key);
        }
    }
    if (out.list.changed || out.list.clicked.is_some())
        && let Some((_, Some(d))) = rows.get(v.list.selected)
    {
        *cx.sel = Sel::Dep(d.name.clone(), d.resolved.clone());
    }
    BodyOut {
        thumb: Some(out.list.thumb),
    }
}
