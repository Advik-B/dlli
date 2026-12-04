//! Hex: 16 bytes a row, `offset  hex  ascii`, bytes tinted by the section they
//! belong to. No ligatures here: every byte keeps its cells.

use egui::{Color32, Key, Modifiers, Pos2, Rect, Stroke, Ui, Vec2};

use super::{Cx, PanelId, Sel};
use crate::pe::PeDoc;
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CH, CW, Ink, STROKE_LIGHT, Term};
use crate::tui::list::{ListOpts, list};
use crate::tui::theme::pal;
use crate::tui::tokens::Palette;

const HEX_COL: usize = 11;
const ASCII_COL: usize = HEX_COL + 16 * 3 + 2;

fn byte_col(i: usize) -> usize {
    HEX_COL + i * 3 + usize::from(i >= 8)
}

/// Which byte (0..16) a column falls on, in either the hex or the ASCII part.
fn col_to_byte(col: usize) -> Option<usize> {
    if (ASCII_COL..ASCII_COL + 16).contains(&col) {
        return Some(col - ASCII_COL);
    }
    (0..16).find(|&i| col >= byte_col(i) && col < byte_col(i) + 2)
}

fn region_color(doc: &PeDoc, p: &Palette, off: usize) -> Color32 {
    let first = doc
        .sections
        .iter()
        .map(|s| s.raw_offset as usize)
        .filter(|&o| o > 0)
        .min()
        .unwrap_or(usize::MAX);
    if off < first {
        return p.accent;
    }
    match doc.section_of_offset(off) {
        Some(i) => [
            p.chart_2, p.chart_3, p.chart_1, p.chart_4, p.chart_5, p.chart_6,
        ][i % 6],
        None => p.fg_muted,
    }
}

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Hex);
    let bytes = &doc.bytes;
    let n_rows = bytes.len().div_ceil(16);
    let term = Term::new(ui.painter_at(rect));

    // Header and rule.
    let y = rect.min.y;
    let head = Ink::new(p.fg_muted).plain();
    term.text(
        Pos2::new(rect.min.x + CW, y),
        "Offset",
        Ink::new(p.fg).bold(),
    );
    for i in 0..16 {
        term.text(
            Pos2::new(rect.min.x + byte_col(i) as f32 * CW, y),
            &format!("{i:02X}"),
            head,
        );
    }
    term.text(
        Pos2::new(rect.min.x + ASCII_COL as f32 * CW, y),
        "ASCII",
        Ink::new(p.fg).bold(),
    );
    term.hline(
        rect.min.x,
        rect.max.x,
        y + CH,
        Stroke::new(STROKE_LIGHT, p.border),
    );
    let body = Rect::from_min_max(rect.min + Vec2::new(0.0, 2.0 * CH), rect.max);

    let v = &mut cx.views.hex;
    let visible = (body.height() / CH) as usize;
    // ←/→ (h/l) move the byte cursor, wrapping between rows.
    if cx.focused {
        let typing = ui.ctx().egui_wants_keyboard_input();
        let (l, r) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowLeft)
                    || (!typing && i.consume_key(Modifiers::NONE, Key::H)),
                i.consume_key(Modifiers::NONE, Key::ArrowRight)
                    || (!typing && i.consume_key(Modifiers::NONE, Key::L)),
            )
        });
        let off = v.offset();
        let new = if l {
            off.saturating_sub(1)
        } else if r {
            (off + 1).min(bytes.len().saturating_sub(1))
        } else {
            off
        };
        if new != off {
            v.col = new % 16;
            v.list.select(new / 16, n_rows, visible);
            *cx.sel = Sel::Byte(new);
        }
    }

    let col = v.col;
    let sel_row = v.list.selected;
    let focused = cx.focused;
    let opts = ListOpts::new(ui, id)
        .focused(focused)
        .no_stagger()
        .bar(p.bg_raised, p.bg_raised);
    let out = list(ui, body, n_rows, &mut v.list, opts, |t, r, st| {
        let start = st.index * 16;
        let end = (start + 16).min(bytes.len());
        let row = &bytes[start..end];
        let mut spans: Vec<(String, Ink)> = Vec::with_capacity(40);
        spans.push((format!(" {start:08X}  "), Ink::new(p.fg_muted).plain()));
        for (i, &b) in row.iter().enumerate() {
            if i == 8 {
                spans.push((" ".into(), Ink::new(p.fg)));
            }
            let c = if b == 0 {
                p.fg_faint
            } else {
                region_color(doc, &p, start + i)
            };
            let mut ink = Ink::new(c).plain();
            if st.index == sel_row && i == col {
                ink = Ink::new(if focused { p.selection_fg } else { p.fg })
                    .plain()
                    .bg(if focused {
                        p.selection_bg
                    } else {
                        p.bg_control
                    });
            }
            spans.push((format!("{b:02X}"), ink));
            spans.push((" ".into(), Ink::new(p.fg)));
        }
        let pad = 16 - row.len();
        if pad > 0 {
            spans.push((
                " ".repeat(pad * 3 + usize::from(row.len() <= 8)),
                Ink::new(p.fg),
            ));
        }
        spans.push((" ".into(), Ink::new(p.fg)));
        for (i, &b) in row.iter().enumerate() {
            let ch = if (0x20..0x7f).contains(&b) {
                b as char
            } else {
                '.'
            };
            let c = if ch == '.' && b != b'.' {
                p.fg_faint
            } else {
                p.fg
            };
            let mut ink = Ink::new(c).plain();
            if st.index == sel_row && i == col {
                ink = Ink::new(if focused { p.selection_fg } else { p.fg })
                    .plain()
                    .bg(if focused {
                        p.selection_bg
                    } else {
                        p.bg_control
                    });
            }
            spans.push((ch.to_string(), ink));
        }
        let refs: Vec<(&str, Ink)> = spans.iter().map(|(s, i)| (s.as_str(), *i)).collect();
        t.spans(r.min, &refs);
    });

    // A click picks the byte under the pointer.
    if let (Some(row), Some(pos)) = (
        out.clicked.or(out.activated),
        ui.input(|i| i.pointer.interact_pos()),
    ) {
        let c = ((pos.x - body.min.x) / CW) as usize;
        if let Some(b) = col_to_byte(c) {
            v.col = b;
        }
        let off = (row * 16 + v.col).min(bytes.len().saturating_sub(1));
        v.col = off % 16;
        *cx.sel = Sel::Byte(off);
    } else if out.changed {
        let off = v.offset().min(bytes.len().saturating_sub(1));
        v.col = off % 16;
        *cx.sel = Sel::Byte(off);
    }
    BodyOut {
        thumb: Some(out.thumb),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_round_trip() {
        for i in 0..16 {
            assert_eq!(col_to_byte(byte_col(i)), Some(i));
            assert_eq!(col_to_byte(byte_col(i) + 1), Some(i));
            assert_eq!(col_to_byte(ASCII_COL + i), Some(i));
        }
        assert_eq!(col_to_byte(0), None);
    }
}
