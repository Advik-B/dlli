//! Resources: type → name/language on the left, a preview of the selected one on
//! the right (the manifest as XML, version strings, or the first bytes).

use egui::{Pos2, Rect, Stroke, Ui, Vec2};

use super::{Cx, Nav, PanelId, RowAct, Sel, preview, size};
use crate::pe::PeDoc;
use crate::tui::codeblock::{code_view, xml};
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CH, CW, Ink, STROKE_LIGHT, Term, fit_cols};
use crate::tui::icons;
use crate::tui::list::ListOpts;
use crate::tui::theme::pal;
use crate::tui::tree::{TreeRow, tree};

/// The icon for a resource type, in a tone of its own.
fn kind_icon(kind: &str, p: &crate::tui::tokens::Palette) -> (char, egui::Color32) {
    match kind {
        "ICON" | "GROUP_ICON" | "CURSOR" | "GROUP_CURSOR" | "BITMAP" | "ANICURSOR" | "ANIICON" => {
            (icons::IMAGE, p.chart_3)
        }
        "DIALOG" | "DLGINIT" => (icons::WINDOW, p.accent),
        "MENU" | "TOOLBAR" => (icons::THREE_BARS, p.accent),
        "STRING" | "MESSAGETABLE" => (icons::TAG, p.success),
        "VERSION" => (icons::INFO, p.info),
        "MANIFEST" | "HTML" => (icons::FILE_CODE, p.warning),
        "ACCELERATOR" => (icons::KEYBOARD, p.info),
        "MUI" => (icons::CONFIG, p.fg_muted),
        _ => (icons::FILE, p.fg_muted),
    }
}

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

    // A click on either side, or Tab, says whether the tree or the preview
    // has the keys; esc gives them back to the tree.
    let st = &mut cx.views.previews;
    if let Some(pos) = ui
        .input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()))
        .flatten()
    {
        if right.contains(pos) {
            st.keys = true;
        } else if left.contains(pos) {
            st.keys = false;
        }
    }
    let tab = cx.tab;
    if cx.focused && !ui.ctx().egui_wants_keyboard_input() {
        ui.input_mut(|i| {
            if tab {
                st.keys = !st.keys;
            }
            if st.keys && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                st.keys = false;
            }
        });
    }
    let preview_keys = cx.focused && st.keys;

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
            icon: Some(kind_icon(k, &p)),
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
                    label: format!("{} • {}", r.name, r.lang),
                    ink: Ink::new(p.fg),
                    suffix: Some((size(r.size as usize), Ink::new(p.fg_muted))),
                });
            }
        }
    }
    let opts = ListOpts::new(ui, id)
        .focused(cx.focused && !preview_keys && !super::row_menu_open(ui, id))
        .appear(cx.generation)
        .seek(cx.seek);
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
    super::row_menu(
        ui,
        id.with("menu"),
        out.list.secondary,
        |i| {
            let Some(Row::Item(ri)) = rows.get(i) else {
                return Vec::new();
            };
            let r = &doc.resources[*ri];
            let mut items = Vec::new();
            // Icons and cursors as .ico and .cur, bitmaps as .bmp.
            if let Ok(f) = crate::pe::res::file(doc, *ri) {
                let stem = doc.path.file_stem().unwrap_or_default().to_string_lossy();
                let name = format!(
                    "{stem} {} {}.{}",
                    r.kind.to_lowercase().replace('_', " "),
                    r.name.trim_start_matches('#'),
                    f.ext
                )
                .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
                items.push((
                    format!("Save to file ({})…", f.ext),
                    RowAct::Nav(Nav::Save {
                        name,
                        bytes: f.bytes,
                    }),
                ));
            }
            if let Some(off) = r.offset {
                items.push(("Show in Hex".into(), RowAct::Hex(off)));
            }
            items.push(("Copy name".into(), RowAct::Copy(r.name.clone())));
            items
        },
        cx.nav,
        None,
    );

    // The divider and the preview.
    let term = Term::new(ui.painter().clone());
    let s = Stroke::new(STROKE_LIGHT, if preview_keys { p.accent } else { p.border });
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
                ListOpts::new(ui, id.with("preview"))
                    .appear(ri as u64)
                    .focused(preview_keys),
            );
        }
        "VERSION" => {
            let mut lines: Vec<Vec<(String, Ink)>> = Vec::new();
            if let Some(vi) = &doc.version {
                let fixed = [
                    ("FileVersion (fixed)", vi.file_version.clone()),
                    ("ProductVersion (fixed)", vi.product_version.clone()),
                    ("Language", vi.language.clone()),
                ];
                let w = vi
                    .strings
                    .iter()
                    .map(|(k, _)| k.len())
                    .chain(fixed.iter().map(|(k, _)| k.len()))
                    .max()
                    .unwrap_or(10);
                for (k, val) in vi
                    .strings
                    .iter()
                    .map(|(k, v)| (k.as_str(), Some(v.clone())))
                    .chain(fixed.iter().map(|(k, v)| (*k, v.clone())))
                {
                    let Some(val) = val else { continue };
                    lines.push(vec![
                        (format!("{k:<w$}  "), Ink::new(p.info)),
                        (val, Ink::new(p.fg)),
                    ]);
                }
            }
            if lines.is_empty() {
                lines.push(vec![(
                    "No version data could be read.".into(),
                    Ink::new(p.fg_muted),
                )]);
            }
            code_view(
                ui,
                body,
                &lines,
                &mut cx.views.resource_preview,
                ListOpts::new(ui, id.with("preview"))
                    .appear(ri as u64)
                    .focused(preview_keys),
            );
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
            // 16 bytes a row (4 columns each, with the text), fewer when narrow.
            let cols = fit_cols(body.width()).saturating_sub(2);
            let per = [16, 8, 4].into_iter().find(|&n| n * 4 < cols).unwrap_or(4);
            for (i, chunk) in data.chunks(per).take(rows_fit).enumerate() {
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
                    &format!("{hex:<w$}", w = per * 3),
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
