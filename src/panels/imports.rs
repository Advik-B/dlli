//! Imports: modules → functions. Filtering opens every module with a match.

use egui::{Rect, Ui};

use super::{Cx, PanelId, Sel, filter_row, shown_name, thousands};
use crate::pe::PeDoc;
use crate::tui::dock::BodyOut;
use crate::tui::grid::Ink;
use crate::tui::list::ListOpts;
use crate::tui::theme::pal;
use crate::tui::tree::{TreeRow, tree};

#[derive(Clone, Copy)]
enum Row {
    Module(usize),
    Func(usize, usize),
}

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Imports);
    let demangle = cx.demangle;
    let v = &mut cx.views.imports;
    let q = v.filter.to_lowercase();

    let fname = |m: usize, f: usize| {
        let func = &doc.imports[m].functions[f];
        match (func.name.as_deref(), func.ordinal) {
            (Some(_), _) => {
                shown_name(func.name.as_deref(), func.demangled.as_deref(), demangle).to_owned()
            }
            (None, Some(o)) => format!("#{o}"),
            _ => "<unreadable>".to_owned(),
        }
    };

    let mut rows = Vec::new();
    let mut tree_rows = Vec::new();
    for (mi, m) in doc.imports.iter().enumerate() {
        let hits: Vec<usize> = if q.is_empty() {
            (0..m.functions.len()).collect()
        } else {
            (0..m.functions.len())
                .filter(|&f| fname(mi, f).to_lowercase().contains(&q))
                .collect()
        };
        let module_hit = !q.is_empty() && m.name.to_lowercase().contains(&q);
        if !q.is_empty() && hits.is_empty() && !module_hit {
            continue;
        }
        let open = !q.is_empty() || v.open.contains(&m.name);
        let mut suffix = format!("{}", m.functions.len());
        if m.delay {
            suffix.push_str(" • delay");
        }
        rows.push(Row::Module(mi));
        tree_rows.push(TreeRow {
            depth: 0,
            open: Some(open),
            icon: None,
            label: m.name.clone(),
            ink: Ink::new(p.fg).bold(),
            suffix: Some((suffix, Ink::new(p.fg_muted))),
        });
        if open {
            let shown = if module_hit && hits.is_empty() {
                (0..m.functions.len()).collect()
            } else {
                hits
            };
            for f in shown {
                let func = &m.functions[f];
                rows.push(Row::Func(mi, f));
                let suffix = func
                    .hint
                    .map(|h| (format!("hint {h}"), Ink::new(p.fg_faint)));
                let ink = if func.name.is_none() {
                    Ink::new(p.fg_muted).italic()
                } else {
                    Ink::new(p.fg)
                };
                tree_rows.push(TreeRow {
                    depth: 1,
                    open: None,
                    icon: None,
                    label: fname(mi, f),
                    ink,
                    suffix,
                });
            }
        }
    }

    let total = doc.import_count();
    let count = format!("{} fns • {} modules", thousands(total), doc.imports.len());
    let body = filter_row(
        ui,
        rect,
        id.with("filter"),
        &mut v.filter,
        &mut v.focus_filter,
        cx.focused,
        &count,
    );
    let opts = ListOpts::new(ui, id)
        .focused(cx.focused)
        .appear(cx.generation);
    let out = tree(ui, body, &tree_rows, &mut v.list, opts);

    if let Some(i) = out.toggle
        && let Row::Module(m) = rows[i]
        && q.is_empty()
    {
        let name = doc.imports[m].name.clone();
        if !v.open.remove(&name) {
            v.open.insert(name);
        }
    }
    if (out.list.changed || out.list.clicked.is_some()) && !rows.is_empty() {
        *cx.sel = match rows[v.list.selected.min(rows.len() - 1)] {
            Row::Module(m) => Sel::Import(m, None),
            Row::Func(m, f) => Sel::Import(m, Some(f)),
        };
    }
    BodyOut {
        thumb: Some(out.list.thumb),
    }
}
