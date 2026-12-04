//! Sections: addresses, sizes, rwx and an entropy bar.

use egui::{Rect, Ui};

use super::{Cx, Nav, PanelId, Sel, hex32};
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
    Col::num("bits", 4),
];

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Sections);
    let opts = ListOpts::new(ui, id)
        .focused(cx.focused)
        .appear(cx.generation);
    let state = &mut cx.views.sections;
    let out = table(ui, rect, &COLS, doc.sections.len(), state, opts, |r, c| {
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
                (s.rwx(), Some(Ink::new(c)))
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
            _ => (format!("{:.2}", s.entropy), None),
        }
    });
    if out.changed || out.clicked.is_some() {
        *cx.sel = Sel::Section(state.selected);
    }
    if let Some(i) = out.activated {
        cx.nav.push(Nav::Hex(doc.sections[i].raw_offset as usize));
    }
    BodyOut {
        thumb: Some(out.thumb),
    }
}
