//! Strings: printable ASCII and UTF-16 runs. Enter or double-click jumps the hex view.

use egui::{Rect, Ui};

use super::{Cx, Nav, PanelId, RowAct, Sel, filter_row, thousands};
use crate::pe::{Encoding, PeDoc};
use crate::tui::dock::BodyOut;
use crate::tui::grid::Ink;
use crate::tui::list::ListOpts;
use crate::tui::table::{Col, table};
use crate::tui::theme::pal;

const COLS: [Col; 4] = [
    Col::num("Offset", 8),
    Col::new("Section", 8),
    Col::new("Enc", 8),
    Col::grow("String", 20),
];

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Strings);
    let v = &mut cx.views.strings;
    let refiltered = v.refresh(cx.generation, false, doc.strings.len(), |i, q| {
        doc.strings[i].text.to_lowercase().contains(q)
    });
    let count = format!(
        "{} of {}",
        thousands(v.rows.len()),
        thousands(doc.strings.len())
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
        .appear(cx.generation);
    let out = table(ui, body, &COLS, rows.len(), &mut v.list, opts, |r, c| {
        let s = &doc.strings[rows[r]];
        match c {
            0 => (
                format!("{:08X}", s.offset),
                Some(Ink::new(p.fg_muted).plain()),
            ),
            1 => (
                s.section
                    .map(|i| doc.sections[i].name.clone())
                    .unwrap_or_else(|| "none".into()),
                Some(Ink::new(p.fg_muted)),
            ),
            2 => (
                match s.encoding {
                    Encoding::Ascii => "ASCII".into(),
                    Encoding::Utf16 => "UTF-16LE".into(),
                },
                Some(Ink::new(p.fg_muted)),
            ),
            _ => (s.text.clone(), Some(Ink::new(p.success).plain())),
        }
    });
    if (refiltered || out.changed || out.clicked.is_some()) && !rows.is_empty() {
        *cx.sel = Sel::Str(rows[v.list.selected]);
    }
    if let Some(i) = out.activated {
        cx.nav.push(Nav::Hex(doc.strings[rows[i]].offset));
    }
    super::row_menu(
        ui,
        id.with("menu"),
        out.secondary,
        |i| {
            let s = &doc.strings[rows[i]];
            vec![
                ("Copy string".into(), RowAct::Copy(s.text.clone())),
                (
                    "Copy offset".into(),
                    RowAct::Copy(format!("{:08X}", s.offset)),
                ),
                ("Show in Hex".into(), RowAct::Hex(s.offset)),
            ]
        },
        cx.nav,
    );
    if rows.is_empty() {
        super::no_rows(ui, body, &v.filter, "strings");
    }
    BodyOut {
        thumb: Some(out.thumb),
    }
}
