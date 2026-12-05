//! Overview: the file's name as the one headline, facts, security flags,
//! version strings and an entropy heatmap of the whole file.

use egui::{Pos2, Rect, Sense, Ui};

use super::{Cx, PanelId, size, thousands};
use crate::pe::PeDoc;
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CH, CW, Ink, Term, fit_rows, truncate, width};
use crate::tui::motion::{self, Ease};
use crate::tui::theme::pal;
use crate::tui::tokens;
use crate::tui::widgets::{Tone, badge, heat};

/// Draws top to bottom, a row at a time, fading each block in as it prints.
struct Page<'a> {
    term: Term,
    x: f32,
    y: f32,
    right: f32,
    ctx: &'a egui::Context,
    since: f32,
    step: usize,
}

impl Page<'_> {
    fn block(&mut self) -> Term {
        let mut t = self.term.clone();
        let k = motion::progress(
            self.ctx,
            self.since,
            motion::stagger_delay(self.step, 0.06),
            tokens::DURATION_BASE,
            Ease::Glide,
        );
        t.painter.multiply_opacity(k);
        self.step += 1;
        t
    }
    fn cols(&self) -> usize {
        ((self.right - self.x) / CW) as usize
    }
}

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let id = cx.id(PanelId::Overview);
    let since = motion::since(&ctx, id.with("appear"), cx.generation);

    // Scrolls by whole rows.
    let resp = ui.interact(rect, id, Sense::hover());
    let top = cx.views.overview_top;
    let shown_top = motion::tween(
        &ctx,
        id.with("top"),
        top as f32,
        tokens::DURATION_FAST,
        Ease::Glide,
    );
    let term = Term::new(ui.painter_at(rect));
    let mut pg = Page {
        term,
        x: rect.min.x + 2.0 * CW,
        y: rect.min.y + CH - shown_top * CH,
        right: rect.max.x - 2.0 * CW,
        ctx: &ctx,
        since,
        step: 0,
    };

    // Headline: the file name at scale-2, then the path as-is.
    let t = pg.block();
    let name = truncate(&doc.file_name, pg.cols() / 2);
    t.spans_scaled(
        Pos2::new(pg.x, pg.y),
        &[(&name, Ink::new(p.accent).bold())],
        2.0,
    );
    pg.y += 2.0 * CH;
    // The path types itself in under the name.
    let path = truncate(&doc.path.to_string_lossy(), pg.cols());
    let typed = motion::typed(&ctx, since, tokens::DURATION_BASE, path.chars().count());
    let shown: String = path.chars().take(typed).collect();
    let x = t.text(Pos2::new(pg.x, pg.y), &shown, Ink::new(p.fg));
    if typed < path.chars().count() {
        t.text(Pos2::new(x, pg.y), "█", Ink::new(p.success));
    }
    pg.y += 2.0 * CH;

    let t = pg.block();
    let mut x = pg.x;
    for (label, tone) in [
        (doc.kind.name(), Tone::Highlight),
        (doc.machine_name(), Tone::Badge),
        (doc.format_name(), Tone::Badge),
        (doc.subsystem_name(), Tone::Muted),
    ] {
        x = badge(&t, &ctx, Pos2::new(x, pg.y), label, tone) + CW;
    }
    pg.y += 2.0 * CH;

    // Facts, in two columns when there's room.
    let checksum = if doc.checksum_stored == 0 {
        ("not set".to_owned(), p.fg_muted)
    } else if doc.checksum_stored == doc.checksum_computed {
        (format!("✓ {:08X} matches", doc.checksum_stored), p.success)
    } else {
        (
            format!(
                "* {:08X}, computed {:08X}",
                doc.checksum_stored, doc.checksum_computed
            ),
            p.error,
        )
    };
    let timestamp = doc
        .headers
        .get(1)
        .and_then(|g| g.fields.iter().find(|f| f.name == "TimeDateStamp"))
        .map(|f| f.note.clone())
        .unwrap_or_default();
    let mut facts: Vec<(&str, String, egui::Color32)> = Vec::new();
    // The name the export table gives itself, when it differs from the file's.
    if let Some(n) = doc
        .export_name
        .as_deref()
        .filter(|n| !n.eq_ignore_ascii_case(&doc.file_name))
    {
        facts.push(("Module name", n.to_owned(), p.warning));
    }
    if let Some(v) = doc.version.as_ref().and_then(|v| v.file_version.clone()) {
        facts.push(("File version", v, p.fg));
    }
    if let Some(v) = doc.version.as_ref().and_then(|v| v.product_version.clone()) {
        facts.push(("Product version", v, p.fg));
    }
    facts.extend([
        (
            "File size",
            format!(
                "{} ({} bytes)",
                size(doc.bytes.len()),
                thousands(doc.bytes.len())
            ),
            p.fg,
        ),
        ("Image size", size(doc.size_of_image as usize), p.fg),
        ("Image base", format!("{:X}", doc.image_base), p.fg),
        (
            "Entry point",
            if doc.entry_rva == 0 {
                "none".into()
            } else {
                format!("RVA {:08X}", doc.entry_rva)
            },
            p.fg,
        ),
        ("Built", timestamp, p.fg),
        ("Linker", doc.linker.clone(), p.fg),
        ("OS version", doc.os_version.clone(), p.fg),
        ("Checksum", checksum.0, checksum.1),
        ("Exports", thousands(doc.exports.len()), p.fg),
        (
            "Imports",
            format!(
                "{} from {} modules",
                thousands(doc.import_count()),
                doc.imports.len()
            ),
            p.fg,
        ),
        ("Sections", doc.sections.len().to_string(), p.fg),
        ("Resources", doc.resources.len().to_string(), p.fg),
        (
            "Strings",
            match doc.scanning {
                Some(f) => format!(
                    "{} so far, scanning {:.0}%",
                    thousands(doc.strings.len()),
                    f * 100.0
                ),
                None => thousands(doc.strings.len()),
            },
            if doc.scanning.is_some() {
                p.fg_muted
            } else {
                p.fg
            },
        ),
        (
            "PDB",
            doc.pdb.clone().unwrap_or_else(|| "none".into()),
            if doc.pdb.is_some() { p.fg } else { p.fg_muted },
        ),
    ]);
    let two = pg.cols() >= 96;
    let col_w = if two { pg.cols() / 2 } else { pg.cols() };
    let per_col = if two {
        facts.len().div_ceil(2)
    } else {
        facts.len()
    };
    let t = pg.block();
    for (i, (k, val, c)) in facts.iter().enumerate() {
        let (col, row) = (i / per_col, i % per_col);
        let fx = pg.x + (col * col_w) as f32 * CW;
        let fy = pg.y + row as f32 * CH;
        t.text(Pos2::new(fx, fy), k, Ink::new(p.fg_muted));
        t.text(
            Pos2::new(fx + 17.0 * CW, fy),
            &truncate(val, col_w.saturating_sub(19)),
            Ink::new(*c),
        );
    }
    pg.y += (per_col + 1) as f32 * CH;

    // Security flags: the word carries the state, colour repeats it.
    let t = pg.block();
    t.text(Pos2::new(pg.x, pg.y), "Security", Ink::new(p.fg).bold());
    pg.y += CH;
    let name_w = doc.flags.iter().map(|f| width(f.name)).max().unwrap_or(10) + 2;
    for f in &doc.flags {
        let (mark, word, c) = if f.on {
            ("✓", "on ", p.success)
        } else {
            ("•", "off", p.fg_muted)
        };
        let mut x = t.text(Pos2::new(pg.x, pg.y), mark, Ink::new(c).bold());
        x = t.text(
            Pos2::new(x + CW, pg.y),
            &format!("{:<name_w$}", f.name),
            Ink::new(if f.on { p.fg } else { p.fg_muted }),
        );
        x = t.text(Pos2::new(x, pg.y), word, Ink::new(c));
        let room = ((pg.right - x) / CW) as usize;
        t.text(
            Pos2::new(x + 2.0 * CW, pg.y),
            &truncate(f.about, room.saturating_sub(2)),
            Ink::new(p.fg_muted),
        );
        pg.y += CH;
    }
    pg.y += CH;

    if let Some(v) = &doc.version {
        let t = pg.block();
        t.text(Pos2::new(pg.x, pg.y), "Version", Ink::new(p.fg).bold());
        if let Some(lang) = &v.language {
            t.text(
                Pos2::new(pg.x + 9.0 * CW, pg.y),
                lang,
                Ink::new(p.fg_muted).fine(),
            );
        }
        pg.y += CH;
        let kw = v.strings.iter().map(|(k, _)| width(k)).max().unwrap_or(10) + 2;
        for (k, val) in &v.strings {
            t.text(Pos2::new(pg.x, pg.y), k, Ink::new(p.fg_muted));
            t.text(
                Pos2::new(pg.x + kw as f32 * CW, pg.y),
                &truncate(val, pg.cols().saturating_sub(kw)),
                Ink::new(p.fg),
            );
            pg.y += CH;
        }
        pg.y += CH;
    }

    // Entropy over the whole file: one cell per run of 256-byte blocks.
    let t = pg.block();
    t.text(Pos2::new(pg.x, pg.y), "Entropy", Ink::new(p.fg).bold());
    t.text(
        Pos2::new(pg.x + 9.0 * CW, pg.y),
        "bits per byte, 256-byte blocks",
        Ink::new(p.fg_muted).fine(),
    );
    pg.y += CH;
    let cols = pg.cols().max(8);
    let rows = 4usize;
    let cells = cols * rows;
    let blocks = &doc.block_entropy;
    // Spread over the whole file, so a scan still going fills it from the left.
    let total = doc.bytes.len().div_ceil(crate::pe::scan::BLOCK).max(1);
    if total > 0 {
        let per = total as f32 / cells as f32;
        for r in 0..rows {
            let mut line = String::with_capacity(cols * 3);
            for c in 0..cols {
                let i = r * cols + c;
                let a = (i as f32 * per) as usize;
                let b = (((i + 1) as f32 * per) as usize)
                    .max(a + 1)
                    .min(blocks.len());
                if b > blocks.len() || a >= blocks.len() {
                    line.push(' ');
                    continue;
                }
                let avg = blocks[a..b].iter().sum::<f32>() / (b - a) as f32;
                line.push(heat(avg / 8.0));
            }
            t.text(Pos2::new(pg.x, pg.y), &line, Ink::new(p.chart_2).plain());
            pg.y += CH;
        }
        let legend = match doc.scanning {
            Some(f) => format!("low ░▒▓█ high  •  scanning {:.0}%", f * 100.0),
            None => format!("low ░▒▓█ high  •  {} blocks", thousands(blocks.len())),
        };
        t.text(Pos2::new(pg.x, pg.y), &legend, Ink::new(p.fg_muted).fine());
        pg.y += CH;
    }

    // Clamp and wheel-scroll in whole rows.
    let content_rows = ((pg.y - (rect.min.y - shown_top * CH)) / CH).ceil() as usize + 1;
    let visible = fit_rows(rect.height());
    let max_top = content_rows.saturating_sub(visible);
    if resp.hovered() {
        let step = crate::tui::list::wheel_rows(ui.ctx(), resp.id);
        if step != 0 {
            let t = (top as i64 + step).clamp(0, max_top as i64) as usize;
            cx.views.overview_top = t;
        }
    }
    if cx.focused && !ui.ctx().egui_wants_keyboard_input() {
        ui.input_mut(|i| {
            use egui::{Key, Modifiers};
            if i.consume_key(Modifiers::NONE, Key::ArrowDown)
                || i.consume_key(Modifiers::NONE, Key::J)
            {
                cx.views.overview_top = (cx.views.overview_top + 1).min(max_top);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp)
                || i.consume_key(Modifiers::NONE, Key::K)
            {
                cx.views.overview_top = cx.views.overview_top.saturating_sub(1);
            }
            let page = visible.saturating_sub(1).max(1);
            if i.consume_key(Modifiers::NONE, Key::PageDown) {
                cx.views.overview_top = (cx.views.overview_top + page).min(max_top);
            }
            if i.consume_key(Modifiers::NONE, Key::PageUp) {
                cx.views.overview_top = cx.views.overview_top.saturating_sub(page);
            }
        });
    }
    cx.views.overview_top = cx.views.overview_top.min(max_top);
    let len = (visible as f32 / content_rows.max(1) as f32).min(1.0);
    BodyOut {
        thumb: Some((shown_top / content_rows.max(1) as f32, len)),
    }
}
