//! The dialog drawn in dlli's own style, from its template: buttons as
//! `[ OK ]`, checkboxes, radios, group frames, fields and lists, placed by
//! converting dialog units to cells.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::pe::res::{self, Control, Dialog, NameOrId};
use crate::tui::frame::{self, Border, BoxStyle};
use crate::tui::grid::{CH, CW, Ink, STROKE_LIGHT, Term, truncate, width};
use crate::tui::tokens::Palette;

/// Dialog units to cells. One column per average character (4 dlu), since a
/// cell is wider than the dialog font's average; one row per 11 dlu, which
/// keeps a standard 14-dlu button on one row.
fn col(dlu: i32) -> f32 {
    (dlu as f32 / 4.0).round()
}
fn row(dlu: i32) -> f32 {
    (dlu as f32 / 11.0).round()
}

/// A control's cells, from its edges so neighbours don't overlap or gap.
fn cells(x: i16, y: i16, cx: i16, cy: i16) -> (f32, f32, f32, f32) {
    let (x, y) = (x as i32, y as i32);
    let (c0, r0) = (col(x), row(y));
    (
        c0,
        r0,
        (col(x + cx as i32) - c0).max(1.0),
        (row(y + cy as i32) - r0).max(1.0),
    )
}

pub(super) fn label(c: &Control) -> String {
    match &c.text {
        NameOrId::Name(s) => s.clone(),
        _ => String::new(),
    }
}

/// Text with its `&` mnemonic underlined, cut to `room` columns.
pub(super) fn mnemonic_text(term: &Term, pos: Pos2, s: &str, ink: Ink, room: usize) -> f32 {
    let (text, mark) = res::mnemonic(s);
    let text = truncate(&text, room);
    match mark.filter(|&m| m < text.chars().count()) {
        Some(m) => {
            let a: String = text.chars().take(m).collect();
            let b: String = text.chars().skip(m).take(1).collect();
            let c: String = text.chars().skip(m + 1).collect();
            term.spans(pos, &[(&a, ink), (&b, ink.underline()), (&c, ink)])
        }
        None => term.text(pos, &text, ink),
    }
}

/// Wraps `s` into lines of `w` columns.
pub(super) fn wrap(s: &str, w: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in s.split_inclusive([' ', '\n']) {
        let last = out.last_mut().unwrap();
        if width(last) + width(word.trim_end()) > w && !last.is_empty() {
            out.push(String::new());
        }
        out.last_mut()
            .unwrap()
            .push_str(word.trim_end_matches('\n'));
        if word.ends_with('\n') {
            out.push(String::new());
        }
    }
    out.into_iter().map(|l| l.trim_end().to_owned()).collect()
}

/// `scroll` is in cells and is clamped here; the wheel moves it.
pub(super) fn wireframe(
    ui: &Ui,
    area: Rect,
    d: &Dialog,
    selected: Option<usize>,
    scroll: &mut Vec2,
    p: &Palette,
) {
    let (_, _, w, h) = cells(0, 0, d.cx, d.cy);
    let size = Vec2::new((w.max(4.0) + 2.0) * CW, (h.max(2.0) + 2.0) * CH);
    let over = (size - area.size()).max(Vec2::ZERO);
    let resp = ui.interact(area, ui.scope_id().with("dlg-wire"), Sense::hover());
    if resp.hovered() {
        let wheel = ui.input(|i| i.smooth_scroll_delta);
        *scroll -= Vec2::new(wheel.x / CW, wheel.y / CH);
    }
    let max = Vec2::new((over.x / CW).ceil(), (over.y / CH).ceil());
    *scroll = scroll.clamp(Vec2::ZERO, max);
    let shift = Vec2::new(scroll.x.round() * CW, scroll.y.round() * CH);

    let term = Term::new(ui.painter_at(area));
    let frame_r = Rect::from_min_size(area.min - shift, size);
    frame::draw(&term, frame_r, &BoxStyle::new(Border::Normal, p.border));
    if d.style & res::WS_CAPTION == res::WS_CAPTION && !d.title.is_empty() {
        frame::title(&term, frame_r, &d.title, Ink::new(p.fg).bold(), p.bg);
    }
    let origin = frame_r.min + Vec2::new(CW, CH);

    for (n, c) in d.controls.iter().enumerate() {
        let (x, y, w, h) = cells(c.x, c.y, c.cx, c.cy);
        let r = Rect::from_min_size(
            origin + Vec2::new(x * CW, y * CH),
            Vec2::new(w * CW, h * CH),
        );
        let mut t = term.clone();
        if c.style & res::WS_VISIBLE == 0 {
            t.painter.multiply_opacity(0.35);
        }
        let fg = if c.style & res::WS_DISABLED != 0 {
            p.fg_faint
        } else {
            p.fg
        };
        control(&t, r, c, fg, p);
        if selected == Some(n) {
            t.painter.rect_stroke(
                r.expand(1.0),
                0.0,
                Stroke::new(STROKE_LIGHT, p.accent),
                egui::StrokeKind::Outside,
            );
        }
    }
    if max != Vec2::ZERO {
        let note = format!(" scroll for more · {:.0}/{:.0} ", scroll.y.round(), max.y);
        let note = if max.y == 0.0 {
            " shift+scroll for more ".to_owned()
        } else {
            note
        };
        term.text_right(
            Pos2::new(area.max.x, area.max.y - CH),
            &note,
            Ink::new(p.fg_faint).bg(p.bg),
        );
    }
}

fn control(t: &Term, r: Rect, c: &Control, fg: Color32, p: &Palette) {
    let class = res::class_name(&c.class).to_ascii_lowercase();
    let room = ((r.width() / CW) as usize).max(1);
    let text = label(c);
    let mid = Pos2::new(
        r.min.x,
        r.min.y + ((r.height() / CH / 2.0).floor().min((r.height() / CH) - 1.0)).max(0.0) * CH,
    );
    let boxed = |border: Border, color: Color32| {
        if r.height() >= 2.0 * CH && r.width() >= 2.0 * CW {
            frame::draw(t, r, &BoxStyle::new(border, color));
        } else {
            t.painter.rect_stroke(
                r.shrink(2.0),
                0.0,
                Stroke::new(STROKE_LIGHT, color),
                egui::StrokeKind::Inside,
            );
        }
    };
    let centered = |s: &str, ink: Ink| {
        let (plain, _) = res::mnemonic(s);
        let w = width(&plain).min(room);
        let x = r.min.x + (((room - w) / 2) as f32) * CW;
        mnemonic_text(t, Pos2::new(x, mid.y), s, ink, room);
    };
    match class.as_str() {
        "button" => match c.style & 0xF {
            // push, default push, split and command-link buttons
            0 | 1 | 0xC | 0xD | 0xE | 0xF => {
                let ink = if c.style & 0xF == 1 {
                    Ink::new(p.accent).bold()
                } else {
                    Ink::new(fg)
                };
                let (plain, _) = res::mnemonic(&text);
                let inner = room.saturating_sub(4);
                let shown = width(&plain).min(inner);
                let x = r.min.x + ((room.saturating_sub(shown + 4)) / 2) as f32 * CW;
                t.text(Pos2::new(x, mid.y), "[ ", Ink::new(p.fg_muted));
                let x2 = mnemonic_text(t, Pos2::new(x + 2.0 * CW, mid.y), &text, ink, inner);
                t.text(Pos2::new(x2, mid.y), " ]", Ink::new(p.fg_muted));
            }
            2 | 3 | 5 | 6 => {
                let x = t.text(mid, "[ ] ", Ink::new(p.fg_muted));
                mnemonic_text(
                    t,
                    Pos2::new(x, mid.y),
                    &text,
                    Ink::new(fg),
                    room.saturating_sub(4),
                );
            }
            4 | 9 => {
                let x = t.text(mid, "( ) ", Ink::new(p.fg_muted));
                mnemonic_text(
                    t,
                    Pos2::new(x, mid.y),
                    &text,
                    Ink::new(fg),
                    room.saturating_sub(4),
                );
            }
            7 => {
                // Group box: a frame with the caption in its top border.
                frame::draw(t, r, &BoxStyle::new(Border::Normal, p.border));
                if !text.is_empty() {
                    let (plain, _) = res::mnemonic(&text);
                    frame::title(
                        t,
                        r,
                        &truncate(&plain, room.saturating_sub(4)),
                        Ink::new(fg),
                        p.bg,
                    );
                }
            }
            _ => {
                boxed(Border::Dashed, p.fg_faint);
                centered(
                    if text.is_empty() {
                        "owner-drawn"
                    } else {
                        &text
                    },
                    Ink::new(p.fg_muted),
                );
            }
        },
        "edit" => {
            if c.style & 0x4 != 0 && r.height() >= 2.0 * CH {
                frame::draw(t, r, &BoxStyle::new(Border::Normal, p.border));
            } else {
                t.fill(
                    Rect::from_min_size(mid, Vec2::new(r.width(), CH)),
                    p.bg_control,
                );
            }
            if !text.is_empty() {
                t.text(
                    Pos2::new(r.min.x + CW, mid.y),
                    &truncate(&text, room.saturating_sub(2)),
                    Ink::new(fg),
                );
            }
        }
        "static" => match c.style & 0x1F {
            3 | 0xE | 0xF => {
                let what = match c.style & 0x1F {
                    3 => "icon",
                    0xE => "bitmap",
                    _ => "metafile",
                };
                boxed(Border::Dashed, p.fg_faint);
                centered(&format!("{what} {}", c.text.text()), Ink::new(p.fg_muted));
            }
            4..=6 => t.fill(r.shrink(2.0), p.bg_raised),
            7..=9 | 0x12 => boxed(Border::Normal, p.fg_faint),
            0x10 => t.hline(
                r.min.x,
                r.max.x,
                r.min.y,
                Stroke::new(STROKE_LIGHT, p.border),
            ),
            0x11 => t.vline(
                r.min.x,
                r.min.y,
                r.max.y,
                Stroke::new(STROKE_LIGHT, p.border),
            ),
            align => {
                let lines = wrap(&text, room);
                let rows = ((r.height() / CH) as usize).max(1);
                for (k, line) in lines.iter().take(rows).enumerate() {
                    let (plain, _) = res::mnemonic(line);
                    let w = width(&plain).min(room);
                    let x = match align {
                        1 => r.min.x + ((room - w) / 2) as f32 * CW,
                        2 => r.max.x - w as f32 * CW,
                        _ => r.min.x,
                    };
                    mnemonic_text(
                        t,
                        Pos2::new(x, r.min.y + k as f32 * CH),
                        line,
                        Ink::new(fg),
                        room,
                    );
                }
            }
        },
        "combobox" | "comboboxex32" => {
            let field = Rect::from_min_size(r.min, Vec2::new(r.width(), CH));
            t.fill(field, p.bg_control);
            t.text(
                Pos2::new(r.max.x - 2.0 * CW, r.min.y),
                "▾",
                Ink::new(p.fg_muted),
            );
            if !text.is_empty() {
                t.text(
                    Pos2::new(r.min.x + CW, r.min.y),
                    &truncate(&text, room.saturating_sub(4)),
                    Ink::new(fg),
                );
            }
        }
        "scrollbar" => {
            let s = Stroke::new(STROKE_LIGHT, p.border);
            if c.style & 1 != 0 {
                t.vline(r.min.x, r.min.y, r.max.y, s)
            } else {
                t.hline(r.min.x, r.max.x, r.min.y, s)
            }
        }
        "msctls_progress32" => {
            let half = room / 2;
            t.text(
                mid,
                &format!("{}{}", "━".repeat(half), "─".repeat(room - half)),
                Ink::new(p.chart_2),
            );
        }
        "msctls_trackbar32" => {
            let half = room.saturating_sub(1) / 2;
            t.text(
                mid,
                &format!(
                    "{}●{}",
                    "─".repeat(half),
                    "─".repeat(room.saturating_sub(half + 1))
                ),
                Ink::new(p.fg_muted),
            );
        }
        _ => {
            // List views, trees, tabs, custom classes: a box named after the class.
            let known = class.starts_with("sys")
                || class.starts_with("msctls")
                || class == "listbox"
                || class.starts_with("richedit");
            boxed(
                if known {
                    Border::Normal
                } else {
                    Border::Dashed
                },
                if known { p.border } else { p.fg_faint },
            );
            centered(&res::class_name(&c.class), Ink::new(p.fg_muted));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_static_text() {
        assert_eq!(wrap("one two three", 7), vec!["one two", "three"]);
        assert_eq!(wrap("a\nb", 10), vec!["a", "b"]);
    }

    #[test]
    fn dlu_to_cells() {
        // A standard 50 × 14 dlu button at 7,7: 12 columns, one row.
        assert_eq!(cells(7, 7, 50, 14), (2.0, 1.0, 12.0, 1.0));
        assert_eq!((col(0), row(0)), (0.0, 0.0));
    }
}
