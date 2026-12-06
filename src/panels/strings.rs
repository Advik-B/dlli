//! Strings: printable ASCII and UTF-16 runs. Enter or double-click jumps the hex view.

use egui::{Rect, Ui};

use super::sheet::Sheet;
use super::{Cx, Nav, PanelId, RowAct, Sel, filter_row, thousands};
use crate::pe::{Encoding, PeDoc};
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CH, Ink};
use crate::tui::list::ListOpts;
use crate::tui::table::{Col, table};
use crate::tui::theme::pal;

const COLS: [Col; 4] = [
    Col::num("Offset", 8),
    Col::new("Section", 8),
    Col::new("Enc", 8),
    Col::grow("String", 20),
];

/// Whether `hay` has `q` (lowercase) in it, ignoring ASCII case: the
/// strings are ASCII, and this doesn't allocate for each of a million.
fn contains_ci(hay: &str, q: &str) -> bool {
    let (h, q) = (hay.as_bytes(), q.as_bytes());
    q.is_empty() || h.windows(q.len()).any(|w| w.eq_ignore_ascii_case(q))
}

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Strings);
    let v = &mut cx.views.strings;
    // The scan may still be finding them, and a filter over a million
    // takes a few frames: both go a slice at a time.
    let (refiltered, filtering) = v.refresh_more(cx.generation, doc.strings.len(), |i, q| {
        contains_ci(&doc.strings[i].text, q)
    });
    let revealed = v.take_reveal((rect.height() / CH) as usize - 3, !filtering);
    if filtering {
        ui.ctx().request_repaint();
    }
    let mut count = format!(
        "{} of {}",
        thousands(v.rows.len()),
        thousands(doc.strings.len())
    );
    if let Some(f) = doc.scanning {
        let (done, left) =
            crate::tui::widgets::bar_eased(ui.ctx(), egui::Id::unique("strings-bar"), f, 10);
        count = format!("{count}  {done}{left} {:.0}%", f * 100.0);
    } else if filtering {
        count.push_str("  filtering…");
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
    let rows = &v.rows;
    let opts = ListOpts::new(ui, id)
        .focused(cx.focused && !super::row_menu_open(ui, id))
        .appear(cx.generation)
        .seek(cx.seek);
    let cell = |r: usize, c: usize| {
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
    };
    let out = table(ui, body, &COLS, rows.len(), &mut v.list, opts, &cell);
    if (refiltered || revealed || out.changed || out.clicked.is_some()) && !rows.is_empty() {
        *cx.sel = Sel::Str(rows[v.list.selected]);
    }
    if let Some(i) = out.activated {
        cx.nav.push(Nav::Hex(doc.strings[rows[i]].offset));
    }
    let act = super::row_menu(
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
        Some(rows.len()),
    );
    super::table_act(ui, act, doc, "strings", cx.nav, |only| {
        Sheet::new(&COLS, only.map_or(0..rows.len(), |i| i..i + 1), |r, c| {
            cell(r, c).0
        })
    });
    if rows.is_empty() && !filtering && doc.scanning.is_none() {
        super::no_rows(ui, body, &v.filter, "strings");
    }
    BodyOut {
        thumb: Some(out.thumb),
    }
}
