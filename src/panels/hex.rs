//! Hex: 16 bytes a row (8 when narrow), `offset  hex  ascii`, bytes tinted by
//! the section they belong to. No ligatures here: every byte keeps its cells.

use egui::{Color32, Key, Modifiers, Pos2, Rect, Stroke, Ui, Vec2};

use super::{Cx, PanelId, Sel};
use crate::pe::PeDoc;
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CH, CW, Ink, STROKE_LIGHT, Term, fit_cols};
use crate::tui::list::{ListOpts, list};
use crate::tui::theme::pal;
use crate::tui::tokens::Palette;

const HEX_COL: usize = 11;

/// How a row is laid out at a given width.
#[derive(Clone, Copy)]
struct Layout {
    per: usize,
    ascii: bool,
}

impl Layout {
    /// 16 bytes and their text, then 8 and their text, then 8 alone.
    fn fit(cols: usize) -> Self {
        let full = Layout {
            per: 16,
            ascii: true,
        };
        let half = Layout {
            per: 8,
            ascii: true,
        };
        if cols >= full.width() {
            full
        } else if cols >= half.width() {
            half
        } else {
            Layout {
                per: 8,
                ascii: false,
            }
        }
    }
    fn byte_col(self, i: usize) -> usize {
        HEX_COL + i * 3 + usize::from(self.per > 8 && i >= 8)
    }
    fn ascii_col(self) -> usize {
        self.byte_col(self.per - 1) + 4
    }
    fn width(self) -> usize {
        if self.ascii {
            self.ascii_col() + self.per + 1
        } else {
            self.byte_col(self.per - 1) + 3
        }
    }
    /// Which byte of the row a column falls on, in the hex or the text part.
    fn col_to_byte(self, col: usize) -> Option<usize> {
        let a = self.ascii_col();
        if self.ascii && (a..a + self.per).contains(&col) {
            return Some(col - a);
        }
        (0..self.per).find(|&i| col >= self.byte_col(i) && col < self.byte_col(i) + 2)
    }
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
    let lay = Layout::fit(fit_cols(rect.width()));
    let per = lay.per;
    let n_rows = bytes.len().div_ceil(per);
    let term = Term::new(ui.painter_at(rect));

    // A new width keeps the same byte under the cursor.
    let v = &mut cx.views.hex;
    let old = v.per();
    if old != per {
        let off = v.offset();
        v.per = per;
        v.col = off % per;
        v.list.selected = off / per;
        v.list.top = v.list.top * old / per;
    }

    // Header and rule.
    let y = rect.min.y;
    let head = Ink::new(p.fg_muted).plain();
    term.text(
        Pos2::new(rect.min.x + CW, y),
        "Offset",
        Ink::new(p.fg).bold(),
    );
    for i in 0..per {
        term.text(
            Pos2::new(rect.min.x + lay.byte_col(i) as f32 * CW, y),
            &format!("{i:02X}"),
            head,
        );
    }
    if lay.ascii {
        term.text(
            Pos2::new(rect.min.x + lay.ascii_col() as f32 * CW, y),
            "ASCII",
            Ink::new(p.fg).bold(),
        );
    }
    term.hline(
        rect.min.x,
        rect.max.x,
        y + CH,
        Stroke::new(STROKE_LIGHT, p.border),
    );
    let body = Rect::from_min_max(rect.min + Vec2::new(0.0, 2.0 * CH), rect.max);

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
            v.col = new % per;
            v.list.select(new / per, n_rows, visible);
            *cx.sel = Sel::Byte(new);
        }
    }

    let col = v.col;
    let sel_row = v.list.selected;
    let focused = cx.focused;
    let opts = ListOpts::new(ui, id)
        .focused(focused)
        .no_stagger()
        .bar(p.bg_raised, p.bg_raised)
        .seek(cx.seek);
    let cursor = |ink: Ink| {
        ink.with_color(if focused { p.selection_fg } else { p.fg })
            .bg(if focused {
                p.selection_bg
            } else {
                p.bg_control
            })
    };
    let out = list(ui, body, n_rows, &mut v.list, opts, |t, r, st| {
        let start = st.index * per;
        let end = (start + per).min(bytes.len());
        let row = &bytes[start..end];
        let mut spans: Vec<(String, Ink)> = Vec::with_capacity(2 * per + 4);
        spans.push((format!(" {start:08X}  "), Ink::new(p.fg_muted).plain()));
        for (i, &b) in row.iter().enumerate() {
            if i == 8 && per > 8 {
                spans.push((" ".into(), Ink::new(p.fg)));
            }
            let c = if b == 0 {
                p.fg_faint
            } else {
                region_color(doc, &p, start + i)
            };
            let mut ink = Ink::new(c).plain();
            if st.index == sel_row && i == col {
                ink = cursor(ink);
            }
            spans.push((format!("{b:02X}"), ink));
            spans.push((" ".into(), Ink::new(p.fg)));
        }
        if lay.ascii {
            // Short last row: pad out to where the text starts.
            let at = HEX_COL + row.len() * 3 + usize::from(per > 8 && row.len() > 8);
            spans.push((
                " ".repeat(lay.ascii_col().saturating_sub(at)),
                Ink::new(p.fg),
            ));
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
                    ink = cursor(ink);
                }
                spans.push((ch.to_string(), ink));
            }
        }
        let refs: Vec<(&str, Ink)> = spans.iter().map(|(s, i)| (s.as_str(), *i)).collect();
        t.spans(r.min, &refs);
    });

    // A click picks the byte under the pointer; Enter keeps the column.
    let pointer = ui.input(|i| i.pointer.any_click());
    if let (Some(row), Some(pos)) = (
        out.clicked.or(out.activated).filter(|_| pointer),
        ui.input(|i| i.pointer.interact_pos()),
    ) {
        let c = ((pos.x - body.min.x) / CW) as usize;
        if let Some(b) = lay.col_to_byte(c) {
            v.col = b;
        }
        let off = (row * per + v.col).min(bytes.len().saturating_sub(1));
        v.col = off % per;
        *cx.sel = Sel::Byte(off);
    } else if out.changed {
        let off = v.offset().min(bytes.len().saturating_sub(1));
        v.col = off % per;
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
        for cols in [200, 60, 40] {
            let lay = Layout::fit(cols);
            assert!(lay.width() <= cols, "{cols}");
            for i in 0..lay.per {
                assert_eq!(lay.col_to_byte(lay.byte_col(i)), Some(i));
                assert_eq!(lay.col_to_byte(lay.byte_col(i) + 1), Some(i));
                if lay.ascii {
                    assert_eq!(lay.col_to_byte(lay.ascii_col() + i), Some(i));
                }
            }
            assert_eq!(lay.col_to_byte(0), None);
        }
        // The full row is where it always was.
        assert_eq!(Layout::fit(200).ascii_col(), HEX_COL + 16 * 3 + 2);
    }
}
