//! Resources: type → name/language on the left, a preview of the selected one on
//! the right (the manifest as XML, version strings, or the first bytes).

use egui::{Pos2, Rect, Stroke, Ui, Vec2};

use super::{Cx, Nav, PanelId, Sel, preview, size};
use crate::pe::PeDoc;
use crate::tui::codeblock::{code_view, xml};
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CH, CW, Ink, STROKE_LIGHT, Term, fit_cols, truncate};
use crate::tui::list::ListOpts;
use crate::tui::theme::pal;
use crate::tui::tree::{TreeRow, tree};

#[derive(Clone)]
enum Row {
    Kind(String),
    Item(usize),
}

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Resources);
    if doc.resources.is_empty() {
        Term::new(ui.painter().clone()).text_center(rect, "No resources.", Ink::new(p.fg_muted));
        return BodyOut::default();
    }

    // Side by side when there's room, stacked otherwise.
    let wide = fit_cols(rect.width()) >= 90;
    let (left, right) = if wide {
        let w = ((rect.width() * 0.42) / CW).round() * CW;
        (
            Rect::from_min_size(rect.min, Vec2::new(w, rect.height())),
            Rect::from_min_max(Pos2::new(rect.min.x + w + CW, rect.min.y), rect.max),
        )
    } else {
        let h = ((rect.height() * 0.5) / CH).round() * CH;
        (
            Rect::from_min_size(rect.min, Vec2::new(rect.width(), h)),
            Rect::from_min_max(Pos2::new(rect.min.x, rect.min.y + h + CH), rect.max),
        )
    };

    let v = &mut cx.views.resources;
    let mut kinds: Vec<&str> = Vec::new();
    for r in &doc.resources {
        if !kinds.contains(&r.kind.as_str()) {
            kinds.push(&r.kind);
        }
    }
    let mut rows = Vec::new();
    let mut trows = Vec::new();
    for k in kinds {
        let items: Vec<usize> = (0..doc.resources.len())
            .filter(|&i| doc.resources[i].kind == k)
            .collect();
        let open = v.open.contains(k);
        rows.push(Row::Kind(k.to_owned()));
        trows.push(TreeRow {
            depth: 0,
            open: Some(open),
            icon: None,
            label: k.to_owned(),
            ink: Ink::new(p.fg).bold(),
            suffix: Some((items.len().to_string(), Ink::new(p.fg_muted))),
        });
        if open {
            for i in items {
                let r = &doc.resources[i];
                rows.push(Row::Item(i));
                trows.push(TreeRow {
                    depth: 1,
                    open: None,
                    icon: None,
                    label: format!("{} · {}", r.name, r.lang),
                    ink: Ink::new(p.fg),
                    suffix: Some((size(r.size as usize), Ink::new(p.fg_muted))),
                });
            }
        }
    }
    let opts = ListOpts::new(ui, id)
        .focused(cx.focused)
        .appear(cx.generation);
    let out = tree(ui, left, &trows, &mut v.list, opts);
    if let Some(i) = out.toggle
        && let Row::Kind(k) = &rows[i]
        && !v.open.remove(k)
    {
        v.open.insert(k.clone());
    }
    let selected = rows.get(v.list.selected).cloned();
    if out.list.changed || out.list.clicked.is_some() {
        *cx.sel = match &selected {
            Some(Row::Item(i)) => Sel::Resource(*i),
            _ => Sel::None,
        };
    }
    if let Some(i) = out.list.activated
        && let Row::Item(r) = rows[i]
        && let Some(off) = doc.resources[r].offset
    {
        cx.nav.push(Nav::Hex(off));
    }

    // The divider and the preview.
    let term = Term::new(ui.painter().clone());
    let s = Stroke::new(STROKE_LIGHT, p.border);
    if wide {
        term.vline(right.min.x - CW, rect.min.y, rect.max.y, s);
    } else {
        term.hline(rect.min.x, rect.max.x, right.min.y - CH, s);
    }
    let Some(Row::Item(ri)) = selected else {
        term.text(
            right.min + Vec2::new(CW, 0.0),
            "Select a resource to preview it.",
            Ink::new(p.fg_muted),
        );
        return BodyOut {
            thumb: Some(out.list.thumb),
        };
    };
    let r = &doc.resources[ri];
    term.text(
        right.min + Vec2::new(CW, 0.0),
        &format!("{} {}", r.kind, r.name),
        Ink::new(p.accent).bold(),
    );
    let body = Rect::from_min_max(right.min + Vec2::new(0.0, CH), right.max);
    if preview::handles(&r.kind) {
        let header = Rect::from_min_size(right.min, Vec2::new(right.width(), CH));
        let body = Rect::from_min_max(body.min + Vec2::new(0.0, CH), body.max);
        cx.views.previews.isolate = cx.isolate_previews;
        preview::ui(
            ui,
            header,
            body,
            doc,
            ri,
            &mut cx.views.previews,
            cx.focused,
        );
        return BodyOut {
            thumb: Some(out.list.thumb),
        };
    }
    match r.kind.as_str() {
        "MANIFEST" => {
            let text = doc.manifest.clone().or_else(|| {
                r.offset
                    .and_then(|o| doc.bytes.get(o..o + r.size as usize))
                    .map(|b| String::from_utf8_lossy(b).into_owned())
            });
            let lines = xml(text.as_deref().unwrap_or(""), &p);
            code_view(
                ui,
                body,
                &lines,
                &mut cx.views.resource_preview,
                ListOpts::new(ui, id.with("preview")).appear(ri as u64),
            );
        }
        "VERSION" => {
            let mut y = body.min.y;
            if let Some(vi) = &doc.version {
                let w = vi.strings.iter().map(|(k, _)| k.len()).max().unwrap_or(10);
                for (k, val) in &vi.strings {
                    if y + CH > body.max.y {
                        break;
                    }
                    let x = term.text(
                        Pos2::new(body.min.x + CW, y),
                        &format!("{k:<w$}  "),
                        Ink::new(p.info),
                    );
                    let room = ((body.max.x - x) / CW) as usize;
                    term.text(Pos2::new(x, y), &truncate(val, room), Ink::new(p.fg));
                    y += CH;
                }
            }
        }
        _ => {
            // The first bytes, 16 to a row.
            let Some(off) = r.offset else {
                term.text(
                    body.min + Vec2::new(CW, 0.0),
                    "error: data is outside the file",
                    Ink::new(p.error),
                );
                return BodyOut {
                    thumb: Some(out.list.thumb),
                };
            };
            let data = doc
                .bytes
                .get(off..(off + r.size as usize).min(doc.bytes.len()))
                .unwrap_or(&[]);
            let rows_fit = (body.height() / CH) as usize;
            for (i, chunk) in data.chunks(16).take(rows_fit).enumerate() {
                let hex: String = chunk.iter().map(|b| format!("{b:02X} ")).collect();
                let asc: String = chunk
                    .iter()
                    .map(|&b| {
                        if (0x20..0x7f).contains(&b) {
                            b as char
                        } else {
                            '.'
                        }
                    })
                    .collect();
                let y = body.min.y + i as f32 * CH;
                let x = term.text(
                    Pos2::new(body.min.x + CW, y),
                    &format!("{:<48}", hex),
                    Ink::new(p.fg).plain(),
                );
                term.text(Pos2::new(x + CW, y), &asc, Ink::new(p.fg_muted).plain());
            }
        }
    }
    BodyOut {
        thumb: Some(out.list.thumb),
    }
}
