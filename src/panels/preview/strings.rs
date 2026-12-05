//! String tables: one block's strings, or every string in the block's
//! language in one list, opened at this block. The selected string is shown
//! in full under the table.

use egui::{Pos2, Rect, Stroke, Ui, Vec2};

use super::wireframe::wrap;
use super::{Pane, Previews, about, data, views};
use crate::panels::thousands;
use crate::pe::{PeDoc, res};
use crate::tui::grid::{CH, CW, Ink, STROKE_LIGHT, fit_cols, fit_rows, truncate};
use crate::tui::list::{ListOpts, ListState};
use crate::tui::table::{Col, table};

const VIEWS: &[&str] = &["block", "all"];

#[derive(Default)]
pub(super) struct State {
    view: usize,
    /// Every string in one language, by ID.
    all: Option<Merged>,
    /// The resource and view the table was last lined up for.
    synced: Option<(usize, usize)>,
}

/// Every string table in one language: (language, strings by ID, blocks read).
type Merged = (String, Vec<(u32, String)>, usize);

const COLS: [Col; 2] = [Col::num("ID", 6), Col::grow("String", 20)];

/// Rows of the full text under the table, the rule included.
const DETAIL: usize = 4;

pub(super) fn ui(ui: &mut Ui, pane: &Pane, block: &[(u32, String)], st: &mut Previews) {
    let p = &pane.p;
    views(ui, pane, VIEWS, &mut st.strings.view);
    let r = &pane.doc.resources[pane.i];
    let all = VIEWS[st.strings.view] == "all";
    if all
        && st
            .strings
            .all
            .as_ref()
            .is_none_or(|(lang, ..)| *lang != r.lang)
    {
        st.strings.all = Some(every(pane.doc, &r.lang));
    }
    // The block's first ID, from its number; parsing the block checked it.
    let first = r.name[1..].parse::<u32>().map_or(0, |n| (n - 1) * 16);
    let rows: &[(u32, String)] = match &st.strings.all {
        Some((_, v, blocks)) if all => {
            let line = format!(
                "{} strings in {} blocks • language {}",
                thousands(v.len()),
                thousands(*blocks),
                r.lang
            );
            about(pane, &line, Ink::new(p.fg_muted));
            v
        }
        _ => {
            let line = format!(
                "IDs {first}–{} • {} of 16 used • language {}",
                first + 15,
                block.len(),
                r.lang
            );
            about(pane, &line, Ink::new(p.fg_muted));
            block
        }
    };

    let view_r = Rect::from_min_max(pane.body.min + Vec2::new(0.0, 2.0 * CH), pane.body.max);
    let detail = if fit_rows(view_r.height()) > 12 {
        DETAIL
    } else {
        0
    };
    let table_r = Rect::from_min_max(
        view_r.min,
        Pos2::new(view_r.max.x, view_r.max.y - detail as f32 * CH),
    );
    // A new resource or view starts at the top of the block, which in `all`
    // is somewhere down the list.
    if st.strings.synced != Some((pane.i, st.strings.view)) {
        st.strings.synced = Some((pane.i, st.strings.view));
        st.table = ListState::default();
        if all {
            let at = rows.partition_point(|(id, _)| *id < first);
            let visible = fit_rows(table_r.height()).saturating_sub(2);
            st.table.center_on(at, rows.len(), visible);
        }
    }

    let mine = first..first + 16;
    let opts = ListOpts::new(ui, ui.scope_id().with("strings")).focused(pane.keys);
    table(
        ui,
        table_r,
        &COLS,
        rows.len(),
        &mut st.table,
        opts,
        |n, k| {
            let (id, s) = &rows[n];
            match k {
                0 => {
                    let c = if all && mine.contains(id) {
                        p.accent
                    } else {
                        p.fg_muted
                    };
                    (id.to_string(), Some(Ink::new(c).plain()))
                }
                _ => (escaped(s), Some(Ink::new(p.fg).plain())),
            }
        },
    );

    // The selected string in full: line breaks kept, cut after a few lines.
    if detail > 0
        && let Some((_, s)) = rows.get(st.table.selected)
    {
        let term = &pane.term;
        let y = table_r.max.y;
        term.hline(
            view_r.min.x,
            view_r.max.x,
            y,
            Stroke::new(STROKE_LIGHT, p.border),
        );
        let cols = fit_cols(view_r.width()).saturating_sub(2);
        let text = s
            .replace("\r\n", "\n")
            .replace('\r', "")
            .replace('\t', "    ");
        let lines = wrap(&text, cols);
        let shown = DETAIL - 1;
        for (n, line) in lines.iter().take(shown).enumerate() {
            let line = if n + 1 == shown && lines.len() > shown {
                truncate(&format!("{line} …"), cols)
            } else {
                line.clone()
            };
            term.text(
                Pos2::new(view_r.min.x + CW, y + (n + 1) as f32 * CH),
                &line,
                Ink::new(p.fg).plain(),
            );
        }
    }
}

/// Every string table in `lang`, merged and sorted by ID.
fn every(doc: &PeDoc, lang: &str) -> Merged {
    let mut out = Vec::new();
    let mut blocks = 0;
    for r in doc
        .resources
        .iter()
        .filter(|r| r.kind == "STRING" && r.lang == lang)
    {
        if let Some(b) = data(doc, r)
            && let Ok(s) = res::string_block(&r.name, b)
        {
            out.extend(s);
            blocks += 1;
        }
    }
    out.sort_by_key(|(id, _)| *id);
    (lang.to_owned(), out, blocks)
}

/// Line breaks, tabs and other control characters as escapes, so each
/// string stays on its row.
fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\x{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_become_escapes() {
        assert_eq!(escaped("a\r\nb\tc\u{1}"), "a\\r\\nb\\tc\\x01");
        assert_eq!(escaped("plain…"), "plain…");
    }
}
