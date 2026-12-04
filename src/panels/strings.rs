//! Strings: printable ASCII and UTF-16 runs. Enter or double-click jumps the hex view.

use egui::{Rect, Ui};

use super::{Cx, Nav, PanelId, Sel, filter_row, thousands};
use crate::pe::{Encoding, PeDoc};
use crate::tui::dock::BodyOut;
use crate::tui::grid::Ink;
use crate::tui::list::ListOpts;
use crate::tui::table::{Col, table};
use crate::tui::theme::pal;

const COLS: [Col; 4] = [
    Col::num("Offset", 8),
    Col::new("Section", 8),
    Col::new("Enc", 5),
    Col::grow("String", 20),
];

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Strings);
    let v = &mut cx.views.strings;
    v.refresh(cx.generation, false, doc.strings.len(), |i, q| {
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
        .focused(cx.focused)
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
                    .unwrap_or_else(|| "-".into()),
                Some(Ink::new(p.fg_muted)),
            ),
            2 => (
                match s.encoding {
                    Encoding::Ascii => "ascii".into(),
                    Encoding::Utf16 => "utf16".into(),
                },
                Some(Ink::new(p.fg_muted)),
            ),
            _ => (s.text.clone(), Some(Ink::new(p.success).plain())),
        }
    });
    if (out.changed || out.clicked.is_some()) && !rows.is_empty() {
        *cx.sel = Sel::Str(rows[v.list.selected]);
    }
    if let Some(i) = out.activated {
        cx.nav.push(Nav::Hex(doc.strings[rows[i]].offset));
    }
    BodyOut {
        thumb: Some(out.thumb),
    }
}
