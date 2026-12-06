//! Headers: DOS, file and optional header fields, then the data directories.

use egui::{Pos2, Rect, Ui};

use super::sheet::Sheet;
use super::{Cx, Nav, PanelId, RowAct, Sel, hex_sized, hex32};
use crate::pe::PeDoc;
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CW, Ink, fit, fit_cols};
use crate::tui::list::{ListOpts, list};
use crate::tui::table::{Col, layout};
use crate::tui::theme::pal;

#[derive(Clone, Copy)]
enum Row {
    Group(usize),
    Field(usize, usize),
    DirTitle,
    Dir(usize),
}

fn rows(doc: &PeDoc) -> Vec<Row> {
    let mut out = Vec::new();
    for (g, group) in doc.headers.iter().enumerate() {
        out.push(Row::Group(g));
        out.extend((0..group.fields.len()).map(|f| Row::Field(g, f)));
    }
    out.push(Row::DirTitle);
    out.extend(
        doc.data_dirs
            .iter()
            .enumerate()
            .filter(|(_, d)| d.size != 0)
            .map(|(i, _)| Row::Dir(i)),
    );
    out
}

/// Columns of the table Copy and Save give.
const SHEET: [Col; 4] = [
    Col::new("Structure", 16),
    Col::new("Field", 24),
    Col::num("Value", 16),
    Col::grow("Meaning", 10),
];

const COLS: [Col; 3] = [
    Col::new("Field", 24),
    Col::num("Value", 16),
    Col::grow("Meaning", 10),
];

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Headers);
    let rows = rows(doc);
    let widths = layout(&COLS, fit_cols(rect.width()));
    let opts = ListOpts::new(ui, id)
        .focused(cx.focused && !super::row_menu_open(ui, id))
        .appear(cx.generation)
        .seek(cx.seek);
    let state = &mut cx.views.headers;
    let out = list(ui, rect, rows.len(), state, opts, |t, r, st| {
        let fg = if st.lit { p.selection_fg } else { p.fg };
        let muted = if st.lit { p.selection_fg } else { p.fg_muted };
        let y = r.min.y;
        let cell =
            |i: usize| r.min.x + CW + widths[..i].iter().map(|w| (w + 2) as f32 * CW).sum::<f32>();
        match rows[st.index] {
            Row::Group(g) => {
                let grp = &doc.headers[g];
                let x = t.text(
                    Pos2::new(r.min.x + CW, y),
                    grp.title,
                    Ink::new(if st.lit { fg } else { p.accent }).bold(),
                );
                t.text(
                    Pos2::new(x + CW, y),
                    &format!("@ {:X}", grp.offset),
                    Ink::new(muted).plain(),
                );
            }
            Row::Field(g, f) => {
                let fl = &doc.headers[g].fields[f];
                t.text(
                    Pos2::new(cell(0) + 2.0 * CW, y),
                    &fit(fl.name, widths[0] - 2, false),
                    Ink::new(fg),
                );
                if fl.size > 0 {
                    t.text(
                        Pos2::new(cell(1), y),
                        &fit(&hex_sized(fl.raw, fl.size), widths[1], true),
                        Ink::new(fg).plain(),
                    );
                }
                t.text(
                    Pos2::new(cell(2), y),
                    &fit(&fl.note, widths[2], false),
                    Ink::new(muted),
                );
            }
            Row::DirTitle => {
                t.text(
                    Pos2::new(r.min.x + CW, y),
                    "Data directories",
                    Ink::new(if st.lit { fg } else { p.accent }).bold(),
                );
            }
            Row::Dir(i) => {
                let d = &doc.data_dirs[i];
                t.text(
                    Pos2::new(cell(0) + 2.0 * CW, y),
                    &fit(d.name, widths[0] - 2, false),
                    Ink::new(fg),
                );
                t.text(
                    Pos2::new(cell(1), y),
                    &fit(&format!("{} +{:X}", hex32(d.rva), d.size), widths[1], true),
                    Ink::new(fg).plain(),
                );
                let sec = d
                    .section
                    .map(|s| format!("in {}", doc.sections[s].name))
                    .unwrap_or_else(|| "outside any section".into());
                t.text(
                    Pos2::new(cell(2), y),
                    &fit(&sec, widths[2], false),
                    Ink::new(muted),
                );
            }
        }
    });
    if out.changed || out.clicked.is_some() {
        *cx.sel = match rows.get(state.selected) {
            Some(Row::Field(g, f)) => Sel::Field(*g, *f),
            Some(Row::Dir(i)) => Sel::DataDir(*i),
            _ => Sel::None,
        };
    }
    if let Some(i) = out.activated {
        let off = match rows[i] {
            Row::Group(g) => Some(doc.headers[g].offset),
            Row::Dir(d) => doc.rva_to_offset(doc.data_dirs[d].rva),
            _ => None,
        };
        if let Some(off) = off {
            cx.nav.push(Nav::Hex(off));
        }
    }
    // A row's cells as the table Copy and Save give: titles have none.
    let cells = |row: Row| -> Option<[String; 4]> {
        match row {
            Row::Field(g, f) => {
                let grp = &doc.headers[g];
                let fl = &grp.fields[f];
                let value = if fl.size > 0 {
                    hex_sized(fl.raw, fl.size)
                } else {
                    String::new()
                };
                Some([
                    grp.title.to_owned(),
                    fl.name.to_owned(),
                    value,
                    fl.note.clone(),
                ])
            }
            Row::Dir(i) => {
                let d = &doc.data_dirs[i];
                let sec = d
                    .section
                    .map(|s| format!("in {}", doc.sections[s].name))
                    .unwrap_or_else(|| "outside any section".into());
                Some([
                    "Data directories".to_owned(),
                    d.name.to_owned(),
                    format!("{} +{:X}", hex32(d.rva), d.size),
                    sec,
                ])
            }
            Row::Group(_) | Row::DirTitle => None,
        }
    };
    let all: Vec<Row> = rows
        .iter()
        .copied()
        .filter(|r| cells(*r).is_some())
        .collect();
    let act = super::row_menu(
        ui,
        id.with("menu"),
        out.secondary,
        |i| match rows.get(i) {
            Some(Row::Field(g, f)) => {
                let fl = &doc.headers[*g].fields[*f];
                let mut items = Vec::new();
                if fl.size > 0 {
                    items.push((
                        "Copy value".into(),
                        RowAct::Copy(hex_sized(fl.raw, fl.size)),
                    ));
                }
                if !fl.note.is_empty() {
                    items.push(("Copy meaning".into(), RowAct::Copy(fl.note.clone())));
                }
                items
            }
            Some(Row::Dir(d)) => {
                let d = &doc.data_dirs[*d];
                let mut items = vec![("Copy RVA".into(), RowAct::Copy(hex32(d.rva)))];
                if let Some(off) = doc.rva_to_offset(d.rva) {
                    items.push(("Show in Hex".into(), RowAct::Hex(off)));
                }
                items
            }
            Some(Row::Group(g)) => {
                vec![("Show in Hex".into(), RowAct::Hex(doc.headers[*g].offset))]
            }
            _ => Vec::new(),
        },
        cx.nav,
        Some(all.len()),
    );
    super::table_act(ui, act, doc, "headers", cx.nav, |only| {
        let pick: Vec<Row> = match only {
            Some(i) => rows.get(i).copied().into_iter().collect(),
            None => all.clone(),
        };
        let filled: Vec<[String; 4]> = pick.into_iter().filter_map(cells).collect();
        Sheet::new(&SHEET, 0..filled.len(), |r, c| filled[r][c].clone())
    });
    BodyOut {
        thumb: Some(out.thumb),
    }
}
