//! Imports: modules → functions. Filtering opens every module with a match.

use egui::{Rect, Ui};

use super::sheet::Sheet;
use super::{Cx, Nav, PanelId, RowAct, Sel, filter_row, shown_name, thousands};
use crate::pe::PeDoc;
use crate::tui::dock::BodyOut;
use crate::tui::grid::Ink;
use crate::tui::icons::FILE_BINARY;
use crate::tui::list::ListOpts;
use crate::tui::table::Col;
use crate::tui::theme::pal;
use crate::tui::tree::{TreeRow, tree};

/// Columns of the table Copy and Save give.
const SHEET: [Col; 5] = [
    Col::new("Module", 12),
    Col::new("Function", 20),
    Col::num("Ordinal", 7),
    Col::num("Hint", 5),
    Col::num("IAT RVA", 8),
];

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
            icon: Some((FILE_BINARY, if m.delay { p.fg_muted } else { p.highlight })),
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
                    .map(|h| (format!("hint {h}"), Ink::new(p.fg_muted)));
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
    let fns = rows.iter().filter(|r| matches!(r, Row::Func(..))).count();
    let modules = rows.len() - fns;
    let count = if q.is_empty() {
        format!("{} fns • {} modules", thousands(total), doc.imports.len())
    } else {
        format!(
            "{} fns • {} of {} modules",
            thousands(fns),
            modules,
            doc.imports.len()
        )
    };
    // A new filter moves the highlight to the top: select what it shows.
    let refiltered = v.seen_filter != q;
    if refiltered {
        v.seen_filter = q.clone();
        v.list.selected = 0;
    }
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
        .focused(cx.focused && !super::row_menu_open(ui, id))
        .appear(cx.generation)
        .seek(cx.seek);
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
    if (refiltered || out.list.changed || out.list.clicked.is_some()) && !rows.is_empty() {
        *cx.sel = match rows[v.list.selected.min(rows.len() - 1)] {
            Row::Module(m) => Sel::Import(m, None),
            Row::Func(m, f) => Sel::Import(m, Some(f)),
        };
    }
    // Enter on a function: its IAT slot in the hex view.
    if let Some(i) = out.list.activated
        && let Some(Row::Func(m, f)) = rows.get(i)
        && let Some(off) = doc.rva_to_offset(doc.imports[*m].functions[*f].iat_rva)
    {
        cx.nav.push(Nav::Hex(off));
    }
    let all: usize = doc.imports.iter().map(|m| m.functions.len()).sum();
    let act = super::row_menu(
        ui,
        id.with("menu"),
        out.list.secondary,
        |i| match rows.get(i) {
            Some(Row::Module(m)) => {
                vec![(
                    "Copy module".into(),
                    RowAct::Copy(doc.imports[*m].name.clone()),
                )]
            }
            Some(Row::Func(m, f)) => {
                let func = &doc.imports[*m].functions[*f];
                let mut items = vec![
                    ("Copy name".into(), RowAct::Copy(fname(*m, *f))),
                    (
                        "Copy IAT slot".into(),
                        RowAct::Copy(super::hex32(func.iat_rva)),
                    ),
                ];
                if let Some(off) = doc.rva_to_offset(func.iat_rva) {
                    items.push(("Show in Hex".into(), RowAct::Hex(off)));
                }
                items
            }
            None => Vec::new(),
        },
        cx.nav,
        Some(all),
    );
    // The table: every function, each with its module.
    super::table_act(ui, act, doc, "imports", cx.nav, |only| {
        let funcs: Vec<(usize, Option<usize>)> = match only.and_then(|i| rows.get(i)) {
            Some(Row::Module(m)) => vec![(*m, None)],
            Some(Row::Func(m, f)) => vec![(*m, Some(*f))],
            None => doc
                .imports
                .iter()
                .enumerate()
                .flat_map(|(m, x)| (0..x.functions.len()).map(move |f| (m, Some(f))))
                .collect(),
        };
        Sheet::new(&SHEET, 0..funcs.len(), |r, c| {
            let (m, f) = funcs[r];
            let func = f.map(|f| (f, &doc.imports[m].functions[f]));
            match (c, func) {
                (0, _) => doc.imports[m].name.clone(),
                (1, Some((f, _))) => fname(m, f),
                (2, Some((_, x))) => x.ordinal.map(|o| o.to_string()).unwrap_or_default(),
                (3, Some((_, x))) => x.hint.map(|h| h.to_string()).unwrap_or_default(),
                (4, Some((_, x))) => super::hex32(x.iat_rva),
                _ => String::new(),
            }
        })
    });
    if tree_rows.is_empty() {
        super::no_rows(ui, body, &v.filter, "imports");
    }
    BodyOut {
        thumb: Some(out.list.thumb),
    }
}
