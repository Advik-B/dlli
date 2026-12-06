//! Exports: ordinal, RVA, name (demangled if asked) and forwarders.

use egui::{Rect, Ui};

use super::sheet::Sheet;
use super::{Cx, Nav, PanelId, RowAct, Sel, filter_row, hex32, shown_name, thousands};
use crate::pe::PeDoc;
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CH, Ink};
use crate::tui::list::ListOpts;
use crate::tui::table::{Col, table};
use crate::tui::theme::pal;

const COLS: [Col; 4] = [
    Col::num("Ord", 5),
    Col::num("RVA", 8),
    Col::grow("Name", 20),
    Col::new("Section", 8),
];

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Exports);
    let demangle = cx.demangle;
    let v = &mut cx.views.exports;
    let refiltered = v.refresh(cx.generation, demangle, doc.exports.len(), |i, q| {
        let e = &doc.exports[i];
        let name = shown_name(e.name.as_deref(), e.demangled.as_deref(), demangle).to_lowercase();
        name.contains(q)
            || e.forward
                .as_deref()
                .is_some_and(|f| f.to_lowercase().contains(q))
            || e.ordinal.to_string() == q
    });
    let revealed = v.take_reveal((rect.height() / CH) as usize - 3, true);
    if doc.exports.is_empty() {
        crate::tui::grid::Term::new(ui.painter().clone()).text_center(
            rect,
            "No exports.",
            Ink::new(p.fg_muted),
        );
        return BodyOut::default();
    }
    let count = format!(
        "{} of {}",
        thousands(v.rows.len()),
        thousands(doc.exports.len())
    );
    let body = filter_row(
        ui,
        rect,
        id.with("filter"),
        &mut v.filter,
        &mut v.focus_filter,
        cx.focused,
        &count,
    );

    let rows = &v.rows;
    let opts = ListOpts::new(ui, id)
        .focused(cx.focused && !super::row_menu_open(ui, id))
        .appear(cx.generation)
        .seek(cx.seek);
    let cell = |r: usize, c: usize| {
        let e = &doc.exports[rows[r]];
        match c {
            0 => (e.ordinal.to_string(), None),
            1 => (
                e.rva.map(hex32).unwrap_or_default(),
                Some(Ink::new(p.fg_muted).plain()),
            ),
            2 => match &e.forward {
                Some(f) => {
                    let name = shown_name(e.name.as_deref(), e.demangled.as_deref(), demangle);
                    let name = if name.is_empty() {
                        "(by ordinal)"
                    } else {
                        name
                    };
                    (format!("{name} → {f}"), Some(Ink::new(p.info)))
                }
                None if e.name.is_none() => {
                    ("(by ordinal)".into(), Some(Ink::new(p.fg_muted).italic()))
                }
                None => (
                    shown_name(e.name.as_deref(), e.demangled.as_deref(), demangle).to_owned(),
                    None,
                ),
            },
            _ => {
                let s = e
                    .rva
                    .and_then(|r| doc.section_of_rva(r))
                    .map(|s| doc.sections[s].name.clone());
                (s.unwrap_or_default(), Some(Ink::new(p.fg_muted)))
            }
        }
    };
    let out = table(ui, body, &COLS, rows.len(), &mut v.list, opts, &cell);
    if (refiltered || revealed || out.changed || out.clicked.is_some()) && !rows.is_empty() {
        *cx.sel = Sel::Export(rows[v.list.selected]);
    }
    if let Some(i) = out.activated
        && let Some(off) = doc.exports[rows[i]].rva.and_then(|r| doc.rva_to_offset(r))
    {
        cx.nav.push(Nav::Hex(off));
    }
    let act = super::row_menu(
        ui,
        id.with("menu"),
        out.secondary,
        |i| {
            let e = &doc.exports[rows[i]];
            let name = shown_name(e.name.as_deref(), e.demangled.as_deref(), demangle);
            let mut items = Vec::new();
            if !name.is_empty() {
                items.push(("Copy name".into(), RowAct::Copy(name.to_owned())));
            }
            items.push(("Copy ordinal".into(), RowAct::Copy(e.ordinal.to_string())));
            if let Some(rva) = e.rva {
                items.push(("Copy RVA".into(), RowAct::Copy(hex32(rva))));
                if let Some(off) = doc.rva_to_offset(rva) {
                    items.push(("Show in Hex".into(), RowAct::Hex(off)));
                }
                items.push(("Call…".into(), RowAct::Nav(Nav::Call(rows[i]))));
            }
            items
        },
        cx.nav,
        Some(rows.len()),
    );
    super::table_act(ui, act, doc, "exports", cx.nav, |only| {
        Sheet::new(&COLS, only.map_or(0..rows.len(), |i| i..i + 1), |r, c| {
            cell(r, c).0
        })
    });
    // r: call it.
    let typing = ui.ctx().egui_wants_keyboard_input();
    if cx.focused
        && !typing
        && !rows.is_empty()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::R))
    {
        cx.nav
            .push(Nav::Call(rows[v.list.selected.min(rows.len() - 1)]));
    }
    if rows.is_empty() {
        super::no_rows(ui, body, &v.filter, "exports");
    }
    BodyOut {
        thumb: Some(out.thumb),
    }
}
