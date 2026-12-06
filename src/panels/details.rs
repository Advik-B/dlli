//! Details: whatever is selected anywhere, described in full (wrapped, never cut),
//! with RVA ↔ file offset worked out and the first bytes it points at.

use egui::{Color32, Pos2, Rect, Sense, Ui};

use super::{Cx, PanelId, Sel, hex_sized, hex32, size};
use crate::pe::deps::Resolved;
use crate::pe::{Encoding, PeDoc};
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CH, CW, Ink, Term, fit_rows, width};
use crate::tui::motion::{self, Ease};
use crate::tui::theme::pal;
use crate::tui::tokens;

/// (key, value, colour) lines plus an optional location to preview bytes from.
struct Card {
    title: String,
    rows: Vec<(String, String, Option<Color32>)>,
    bytes_at: Option<usize>,
}

fn location(
    doc: &PeDoc,
    rva: Option<u32>,
    rows: &mut Vec<(String, String, Option<Color32>)>,
) -> Option<usize> {
    let rva = rva?;
    rows.push(("RVA".into(), hex32(rva), None));
    rows.push((
        "VA".into(),
        format!("{:X}", doc.image_base + rva as u64),
        None,
    ));
    let off = doc.rva_to_offset(rva);
    rows.push((
        "File offset".into(),
        off.map(|o| format!("{o:08X}"))
            .unwrap_or_else(|| "not in the file".into()),
        None,
    ));
    let sec = doc
        .section_of_rva(rva)
        .map(|s| doc.sections[s].name.clone())
        .unwrap_or_else(|| "none".into());
    rows.push(("Section".into(), sec, None));
    off
}

fn card(doc: &PeDoc, sel: &Sel, demangle: bool) -> Option<Card> {
    let mut rows = Vec::new();
    let mut bytes_at = None;
    let title = match sel {
        Sel::None => return None,
        Sel::Field(g, f) => {
            let grp = &doc.headers[*g];
            let fl = &grp.fields[*f];
            rows.push(("Header".into(), grp.title.into(), None));
            if let Some(o) = doc.field_offset(*g, *f) {
                rows.push(("File offset".into(), format!("{o:08X}"), None));
            }
            if fl.size > 0 {
                rows.push(("Hex".into(), hex_sized(fl.raw, fl.size), None));
                rows.push(("Decimal".into(), fl.raw.to_string(), None));
                rows.push(("Width".into(), format!("{} bytes", fl.size), None));
            }
            if !fl.note.is_empty() {
                rows.push(("Meaning".into(), fl.note.clone(), None));
            }
            bytes_at = doc.field_offset(*g, *f).or(Some(grp.offset));
            fl.name.to_owned()
        }
        Sel::DataDir(i) => {
            let d = &doc.data_dirs[*i];
            rows.push(("Index".into(), d.index.to_string(), None));
            rows.push((
                "Size".into(),
                format!("{} ({:X})", size(d.size as usize), d.size),
                None,
            ));
            bytes_at = location(doc, Some(d.rva), &mut rows);
            format!("{} directory", d.name)
        }
        Sel::Section(i) => {
            let s = &doc.sections[*i];
            rows.push(("Virtual address".into(), hex32(s.va), None));
            rows.push((
                "Virtual size".into(),
                format!("{} ({:X})", size(s.vsize as usize), s.vsize),
                None,
            ));
            rows.push(("Raw offset".into(), hex32(s.raw_offset), None));
            rows.push((
                "Raw size".into(),
                format!("{} ({:X})", size(s.raw_size as usize), s.raw_size),
                None,
            ));
            rows.push(("Access".into(), s.rwx(), None));
            rows.push(("Characteristics".into(), hex32(s.characteristics), None));
            let ent_c = if s.entropy > 7.2 {
                Some(Color32::PLACEHOLDER)
            } else {
                None
            };
            let note = if s.entropy > 7.2 {
                " warning: packed or compressed?"
            } else {
                ""
            };
            rows.push((
                "Entropy".into(),
                format!("{:.3} bits/byte{note}", s.entropy),
                ent_c,
            ));
            if s.raw_size == 0 {
                rows.push(("In the file".into(), "no data: memory only".into(), None));
            } else {
                bytes_at = Some(s.raw_offset as usize);
            }
            s.name.clone()
        }
        Sel::Export(i) => {
            let e = &doc.exports[*i];
            rows.push(("Ordinal".into(), e.ordinal.to_string(), None));
            if let Some(n) = &e.name {
                rows.push(("Name".into(), n.clone(), None));
            }
            if let Some(d) = &e.demangled {
                rows.push(("Demangled".into(), d.clone(), None));
            }
            if let Some(f) = &e.forward {
                rows.push(("Forwarded to".into(), f.clone(), None));
            }
            bytes_at = location(doc, e.rva, &mut rows);
            super::shown_name(e.name.as_deref(), e.demangled.as_deref(), demangle).to_owned()
        }
        Sel::Import(m, f) => {
            let module = &doc.imports[*m];
            rows.push(("Module".into(), module.name.clone(), None));
            rows.push((
                "Load".into(),
                if module.delay {
                    "delay-loaded".into()
                } else {
                    "at start".into()
                },
                None,
            ));
            match f {
                None => {
                    rows.push(("Functions".into(), module.functions.len().to_string(), None));
                    module.name.clone()
                }
                Some(f) => {
                    let func = &module.functions[*f];
                    if let Some(o) = func.ordinal {
                        rows.push(("Ordinal".into(), o.to_string(), None));
                    }
                    if let Some(h) = func.hint {
                        rows.push(("Hint".into(), h.to_string(), None));
                    }
                    if let Some(d) = &func.demangled {
                        rows.push(("Demangled".into(), d.clone(), None));
                    }
                    if let Some(n) = &func.name
                        && func.demangled.is_some()
                    {
                        rows.push(("Name".into(), n.clone(), None));
                    }
                    rows.push(("IAT slot".into(), hex32(func.iat_rva), None));
                    bytes_at = doc.rva_to_offset(func.iat_rva);
                    match (&func.name, func.ordinal) {
                        (Some(_), _) => super::shown_name(
                            func.name.as_deref(),
                            func.demangled.as_deref(),
                            demangle,
                        )
                        .to_owned(),
                        (None, Some(o)) => format!("#{o}"),
                        (None, None) => "<unreadable>".into(),
                    }
                }
            }
        }
        Sel::Resource(i) => {
            let r = &doc.resources[*i];
            rows.push(("Type".into(), r.kind.clone(), None));
            rows.push(("Language".into(), r.lang.clone(), None));
            rows.push(("Size".into(), size(r.size as usize), None));
            rows.push(("Code page".into(), r.code_page.to_string(), None));
            bytes_at = location(doc, Some(r.rva), &mut rows);
            format!("{} {}", r.kind, r.name)
        }
        Sel::Str(i) => {
            let s = &doc.strings[*i];
            rows.push(("Offset".into(), format!("{:08X}", s.offset), None));
            if let Some(rva) = doc.offset_to_rva(s.offset) {
                rows.push(("RVA".into(), hex32(rva), None));
            }
            let sec = s
                .section
                .map(|i| doc.sections[i].name.clone())
                .unwrap_or_else(|| "none".into());
            rows.push(("Section".into(), sec, None));
            let enc = match s.encoding {
                Encoding::Ascii => "ASCII",
                Encoding::Utf16 => "UTF-16LE",
            };
            rows.push(("Encoding".into(), enc.into(), None));
            rows.push((
                "Length".into(),
                format!("{} chars", s.text.chars().count()),
                None,
            ));
            rows.push(("Text".into(), s.text.clone(), None));
            bytes_at = Some(s.offset);
            "String".into()
        }
        Sel::Byte(off) => {
            let b = &doc.bytes;
            let read = |n: usize| -> Option<u64> {
                let s = b.get(*off..*off + n)?;
                let mut v = 0u64;
                for (i, &x) in s.iter().enumerate() {
                    v |= (x as u64) << (8 * i);
                }
                Some(v)
            };
            rows.push(("Offset".into(), format!("{off:08X} ({off})"), None));
            if let Some(rva) = doc.offset_to_rva(*off) {
                rows.push(("RVA".into(), hex32(rva), None));
            }
            let sec = doc
                .section_of_offset(*off)
                .map(|i| doc.sections[i].name.clone())
                .unwrap_or_else(|| "headers or overlay".into());
            rows.push(("Section".into(), sec, None));
            for (n, label) in [(1, "u8"), (2, "u16 le"), (4, "u32 le"), (8, "u64 le")] {
                if let Some(v) = read(n) {
                    rows.push((
                        label.into(),
                        format!("{} ({})", hex_sized(v, n as u8), v),
                        None,
                    ));
                }
            }
            bytes_at = Some(*off);
            "Byte".into()
        }
        Sel::Dep(name, res) => {
            let (state, c) = match res {
                Resolved::File(p) => (format!("✓ {}", p.display()), None),
                Resolved::ApiSet => (
                    "api set: the loader maps it through the API set schema".into(),
                    None,
                ),
                Resolved::Missing => (
                    "error: not found on the search path".into(),
                    Some(Color32::PLACEHOLDER),
                ),
            };
            rows.push(("Resolved".into(), state, c));
            name.clone()
        }
    };
    Some(Card {
        title,
        rows,
        bytes_at,
    })
}

/// Breaks `s` into lines of at most `w` columns, at spaces where it can.
fn wrap(s: &str, w: usize) -> Vec<String> {
    let w = w.max(4);
    let mut out = Vec::new();
    let mut line = String::new();
    for word in s.split_inclusive(' ') {
        if width(&line) + width(word) > w && !line.is_empty() {
            out.push(std::mem::take(&mut line).trim_end().to_owned());
        }
        let mut word = word.to_owned();
        while width(&word) > w {
            let head: String = word.chars().take(w).collect();
            out.push(head);
            word = word.chars().skip(w).collect();
        }
        line.push_str(&word);
    }
    if !line.is_empty() || out.is_empty() {
        out.push(line.trim_end().to_owned());
    }
    out
}

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let id = cx.id(PanelId::Details);
    let term = Term::new(ui.painter_at(rect));
    let Some(card) = card(doc, cx.sel, cx.demangle) else {
        term.text(
            rect.min + egui::vec2(CW, 0.0),
            "Select something",
            Ink::new(p.fg_muted),
        );
        term.text(
            rect.min + egui::vec2(CW, CH),
            "to see it here.",
            Ink::new(p.fg_muted),
        );
        return BodyOut::default();
    };

    // A new selection prints in again.
    let key = format!("{:?}", cx.sel)
        .bytes()
        .fold(0u64, |h, b| h.wrapping_mul(131).wrapping_add(b as u64));
    let since = motion::since(&ctx, id.with("sel"), key);
    if cx.views.details_key != key {
        cx.views.details_key = key;
        cx.views.details_top = 0;
    }
    let top = cx.views.details_top as f32;
    let x = rect.min.x + CW;
    let cols = ((rect.width() - 2.0 * CW) / CW) as usize;
    let mut y = rect.min.y - top * CH;
    let mut lines = 0usize;

    let mut line = |t: &Term, y: &mut f32, f: &dyn Fn(&Term, f32)| {
        f(t, *y);
        *y += CH;
        lines += 1;
    };

    let mut t = term.clone();
    t.painter.multiply_opacity(motion::progress(
        &ctx,
        since,
        0.0,
        tokens::DURATION_FAST,
        Ease::Glide,
    ));
    for l in wrap(&card.title, cols) {
        line(&t, &mut y, &|t, y| {
            t.text(Pos2::new(x, y), &l, Ink::new(p.accent).bold());
        });
    }
    line(&t, &mut y, &|_, _| {});

    let kw = card
        .rows
        .iter()
        .map(|(k, _, _)| width(k))
        .max()
        .unwrap_or(8)
        + 2;
    let stacked = cols < kw + 16;
    for (i, (k, v, c)) in card.rows.iter().enumerate() {
        let mut t = term.clone();
        t.painter.multiply_opacity(motion::progress(
            &ctx,
            since,
            motion::stagger_delay(i + 1, motion::STAGGER_LIST),
            tokens::DURATION_BASE,
            Ease::Glide,
        ));
        let color = match c {
            Some(c) if *c == Color32::PLACEHOLDER => {
                if v.starts_with("error") {
                    p.error
                } else {
                    p.warning
                }
            }
            Some(c) => *c,
            None => p.fg,
        };
        let (vx, vw) = if stacked {
            (x + 2.0 * CW, cols.saturating_sub(2))
        } else {
            (x + kw as f32 * CW, cols.saturating_sub(kw))
        };
        if stacked {
            line(&t, &mut y, &|t, y| {
                t.text(Pos2::new(x, y), k, Ink::new(p.fg_muted));
            });
        }
        for (j, l) in wrap(v, vw).into_iter().enumerate() {
            let key = (!stacked && j == 0).then_some(k);
            line(&t, &mut y, &|t, y| {
                if let Some(k) = key {
                    t.text(Pos2::new(x, y), k, Ink::new(p.fg_muted));
                }
                t.text(Pos2::new(vx, y), &l, Ink::new(color));
            });
        }
    }

    if let Some(off) = card.bytes_at.filter(|&o| o < doc.bytes.len()) {
        line(&term, &mut y, &|_, _| {});
        line(&term, &mut y, &|t, y| {
            t.text(Pos2::new(x, y), "Bytes", Ink::new(p.fg).bold());
            t.text(
                Pos2::new(x + 6.0 * CW, y),
                &format!("at {off:08X}"),
                Ink::new(p.fg_muted).fine(),
            );
        });
        let per = ((cols + 1) / 3).clamp(4, 16) / 4 * 4;
        let data = &doc.bytes[off..(off + per * 4).min(doc.bytes.len())];
        for chunk in data.chunks(per) {
            let hex: String = chunk.iter().map(|b| format!("{b:02X} ")).collect();
            line(&term, &mut y, &|t, y| {
                t.text(Pos2::new(x, y), hex.trim_end(), Ink::new(p.fg).plain());
            });
        }
    }

    // Scroll in whole rows.
    let visible = fit_rows(rect.height());
    let max_top = lines.saturating_sub(visible);
    let resp = ui.interact(rect, id, Sense::hover());
    let mut step = 0;
    if resp.hovered() {
        step += crate::tui::list::wheel_rows(ui.ctx(), id);
    }
    // Keys too, when Details has focus.
    if cx.focused && !ui.ctx().egui_wants_keyboard_input() {
        use egui::{Key, Modifiers};
        let page = visible.saturating_sub(1).max(1) as i64;
        ui.input_mut(|i| {
            let mut k = |key, d: i64| {
                if i.consume_key(Modifiers::NONE, key) {
                    step += d;
                }
            };
            k(Key::ArrowDown, 1);
            k(Key::J, 1);
            k(Key::ArrowUp, -1);
            k(Key::K, -1);
            k(Key::PageDown, page);
            k(Key::PageUp, -page);
            k(Key::Home, -(lines as i64));
            k(Key::End, lines as i64);
        });
    }
    if step != 0 {
        cx.views.details_top =
            (cx.views.details_top as i64 + step).clamp(0, max_top as i64) as usize;
    }
    if let Some(s) = cx.seek {
        cx.views.details_top = s.row(lines, visible);
    }
    cx.views.details_top = cx.views.details_top.min(max_top);
    BodyOut {
        thumb: Some((
            top / lines.max(1) as f32,
            (visible as f32 / lines.max(1) as f32).min(1.0),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn wraps_at_spaces_and_splits_long_words() {
        assert_eq!(wrap("alpha beta gamma", 11), vec!["alpha beta", "gamma"]);
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
        assert_eq!(wrap("", 10), vec![""]);
    }
}
