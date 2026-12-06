//! Sections: addresses, sizes, rwx and an entropy bar.

use egui::{Rect, Ui};

use super::sheet::Sheet;
use super::{Cx, Nav, PanelId, RowAct, Sel, hex32};
use crate::pe::PeDoc;
use crate::tui::dock::BodyOut;
use crate::tui::grid::Ink;
use crate::tui::list::ListOpts;
use crate::tui::table::{Col, table};
use crate::tui::theme::pal;

const COLS: [Col; 8] = [
    Col::new("Name", 8),
    Col::num("VirtAddr", 8),
    Col::num("VirtSize", 8),
    Col::num("RawOff", 8),
    Col::num("RawSize", 8),
    Col::new("Flags", 5),
    Col::new("Entropy", 12),
    Col::num("Bits", 6),
];

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Sections);
    let opts = ListOpts::new(ui, id)
        .focused(cx.focused && !super::row_menu_open(ui, id))
        .appear(cx.generation)
        .seek(cx.seek);
    let state = &mut cx.views.sections;
    let cell = |r: usize, c: usize| {
        let s = &doc.sections[r];
        let mono = Some(Ink::new(p.fg).plain());
        match c {
            0 => (s.name.clone(), Some(Ink::new(p.fg).bold())),
            1 => (hex32(s.va), mono),
            2 => (hex32(s.vsize), mono),
            3 => (hex32(s.raw_offset), mono),
            4 => (hex32(s.raw_size), mono),
            5 => {
                let c = if s.writable() && s.executable() {
                    p.warning
                } else {
                    p.fg
                };
                // Writable code is a red flag: say so, not only in colour.
                let mark = if s.writable() && s.executable() {
                    " !"
                } else {
                    ""
                };
                (format!("{}{mark}", s.rwx()), Some(Ink::new(c)))
            }
            6 => {
                // A rule meter: heavy for the filled part, light for the rest.
                let filled = ((s.entropy / 8.0).clamp(0.0, 1.0) * 12.0).round() as usize;
                // High entropy usually means packed or compressed data.
                let c = if s.entropy > 7.2 {
                    p.warning
                } else {
                    p.chart_2
                };
                (
                    format!("{}{}", "━".repeat(filled), "─".repeat(12 - filled)),
                    Some(Ink::new(c)),
                )
            }
            _ if s.entropy > 7.2 => (format!("{:.2} !", s.entropy), Some(Ink::new(p.warning))),
            _ => (format!("{:.2}", s.entropy), None),
        }
    };
    let out = table(ui, rect, &COLS, doc.sections.len(), state, opts, &cell);
    if out.changed || out.clicked.is_some() {
        *cx.sel = Sel::Section(state.selected);
    }
    // A section with no bytes in the file has nowhere to jump to.
    if let Some(i) = out.activated.filter(|&i| doc.sections[i].raw_size > 0) {
        cx.nav.push(Nav::Hex(doc.sections[i].raw_offset as usize));
    }
    let act = super::row_menu(
        ui,
        id.with("menu"),
        out.secondary,
        |i| {
            let s = &doc.sections[i];
            let mut items = vec![
                ("Copy name".into(), RowAct::Copy(s.name.clone())),
                ("Copy address".into(), RowAct::Copy(hex32(s.va))),
                ("Copy file offset".into(), RowAct::Copy(hex32(s.raw_offset))),
            ];
            if s.raw_size > 0 {
                items.push(("Show in Hex".into(), RowAct::Hex(s.raw_offset as usize)));
            }
            items
        },
        cx.nav,
        Some(doc.sections.len()),
    );
    super::table_act(ui, act, doc, "sections", cx.nav, |only| {
        Sheet::new(
            &COLS,
            only.map_or(0..doc.sections.len(), |i| i..i + 1),
            |r, c| cell(r, c).0,
        )
        // The entropy meter is a picture; Bits has the number.
        .without(6)
    });
    if doc.sections.is_empty() {
        super::no_rows(ui, rect, "", "sections");
    }
    BodyOut {
        thumb: Some(out.thumb),
    }
}
