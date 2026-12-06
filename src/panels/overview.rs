//! Overview: the file's name as the one headline, facts, what identifies
//! the build (imphash, Rich header, TLS callbacks), security flags, version
//! strings and an entropy heatmap of the whole file.

use egui::{CursorIcon, Id, Pos2, Rect, Response, Sense, Ui, Vec2};

use super::{Cx, Nav, PanelId, size, thousands};
use crate::pe::PeDoc;
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CH, CW, Ink, Term, fit_rows, truncate, width};
use crate::tui::motion::{self, Ease};
use crate::tui::theme::pal;
use crate::tui::tokens;
use crate::tui::widgets::{Tone, badge, heat, spinner, tooltip};

/// Something on the page that does something when clicked: `cols` cells
/// of text at `pos`. The caller draws it, underlined while hovered.
fn link(ui: &Ui, pos: Pos2, cols: usize, id: Id, tip: &str) -> Response {
    let r = Rect::from_min_size(pos, Vec2::new(cols as f32 * CW, CH));
    let resp = ui.interact(r, id, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    tooltip(ui.ctx(), &resp, tip);
    resp
}

/// How long "copied" shows after a click copies something.
const COPIED_FOR: f64 = 1.5;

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
    ]);
    // The exception directory, and in an ARM64X or ARM64EC file the other
    // architecture's table beside it, the code by kind and the metadata.
    // An x86 CHPE file's table covers its ARM64 code.
    let unwind_machine = crate::pe::hybrid::unwind_machine(doc);
    if crate::pe::hybrid::unwind_entry_size(unwind_machine).is_some() {
        let n = doc.unwind.unwrap_or(0);
        let own = crate::pe::model::machine_name(unwind_machine);
        let other = doc.hybrid.as_ref().map(|h| (h, h.kind.other_unwind()));
        let (val, c) = match other {
            Some((h, Some((_, other)))) => {
                let val = format!(
                    "{} {own} + {} {other}",
                    thousands(n),
                    thousands(h.extra_unwind)
                );
                (val, p.fg)
            }
            _ if n == 0 => ("none".into(), p.fg_muted),
            // Say whose they are when the header doesn't.
            Some(_) => (format!("{} {own}", thousands(n)), p.fg),
            None => (thousands(n), p.fg),
        };
        facts.push(("Unwind entries", val, c));
    }
    if let Some(h) = &doc.hybrid {
        let total = h.code.iter().sum::<u64>().max(1);
        let parts: Vec<String> = h
            .code
            .iter()
            .zip(h.kind.code_kinds())
            .filter(|(c, _)| **c > 0)
            .map(|(c, name)| match (c * 100 + total / 2) / total {
                0 => format!("<1% {name}"),
                pct => format!("{pct}% {name}"),
            })
            .collect();
        facts.push(("Code", parts.join(" · "), p.fg));
        let meta = match h.entry_points {
            Some(n) => format!("v{} · {} entry points", h.version, thousands(n as usize)),
            None => format!("v{}", h.version),
        };
        facts.push(("CHPE metadata", meta, p.fg));
    }
    // Past the image: a link to it in Hex.
    let overlay_at = facts.len();
    facts.push(match &doc.overlay {
        None => ("Overlay", "none".into(), p.fg_muted),
        Some(o) => (
            "Overlay",
            match o.entropy {
                Some(e) => format!("{} · {e:.2} bits/byte", size(o.len)),
                None => format!("{} · entropy…", size(o.len)),
            },
            p.info,
        ),
    });
    facts.extend([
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
    let at = |i: usize| {
        let (col, row) = (i / per_col, i % per_col);
        Pos2::new(pg.x + (col * col_w) as f32 * CW, pg.y + row as f32 * CH)
    };
    let overlay_hovered = doc.overlay.as_ref().is_some_and(|o| {
        let val = &facts[overlay_at].1;
        let cols = width(val).min(col_w.saturating_sub(19));
        let tip = format!(
            "{} bytes from file offset {:X}. Click to show them in Hex.",
            thousands(o.len),
            o.at
        );
        let resp = link(
            ui,
            at(overlay_at) + Vec2::new(17.0 * CW, 0.0),
            cols,
            id.with("overlay"),
            &tip,
        );
        if resp.clicked() {
            cx.nav.push(Nav::Hex(o.at));
        }
        resp.hovered()
    });
    for (i, (k, val, c)) in facts.iter().enumerate() {
        let pos = at(i);
        t.text(pos, k, Ink::new(p.fg_muted));
        let mut ink = Ink::new(*c);
        if i == overlay_at && overlay_hovered {
            ink = ink.underline();
        }
        t.text(
            pos + Vec2::new(17.0 * CW, 0.0),
            &truncate(val, col_w.saturating_sub(19)),
            ink,
        );
    }
    pg.y += (per_col + 1) as f32 * CH;

    identity(ui, &mut pg, doc, cx, id);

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
    if let Some(s) = cx.seek {
        cx.views.overview_top = s.row(content_rows, visible);
        if s.snap {
            motion::jump(&ctx, id.with("top"), cx.views.overview_top as f32);
        }
    }
    cx.views.overview_top = cx.views.overview_top.min(max_top);
    let len = (visible as f32 / content_rows.max(1) as f32).min(1.0);
    BodyOut {
        thumb: Some((shown_top / content_rows.max(1) as f32, len)),
    }
}

/// What identifies the build: its imphash, the Rich header and TLS
/// callbacks, then the Rich header's tools as a table.
fn identity(ui: &Ui, pg: &mut Page, doc: &PeDoc, cx: &mut Cx, id: Id) {
    let ctx = pg.ctx;
    let p = pal(ctx);
    let t = pg.block();
    t.text(Pos2::new(pg.x, pg.y), "Identity", Ink::new(p.fg).bold());
    pg.y += CH;
    let vx = pg.x + 17.0 * CW;
    let room = pg.cols().saturating_sub(17);
    let label = |y: f32, k: &str| t.text(Pos2::new(pg.x, y), k, Ink::new(p.fg_muted));

    // Signature: Windows' verdict, which comes in after loading.
    label(pg.y, "Signature");
    {
        use crate::pe::sign::Signature;
        let (text, color, tip) = match &doc.signature {
            Signature::Checking => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                (
                    format!("{} checking", spinner(ctx)),
                    p.fg_muted,
                    "Windows is checking the signature.".to_owned(),
                )
            }
            Signature::Signed {
                by,
                issuer,
                thumbprint,
                catalog,
            } => (
                format!(
                    "✓ signed by {by} ({})",
                    if *catalog { "catalog" } else { "embedded" }
                ),
                p.success,
                format!(
                    "{}{}Certificate thumbprint (SHA-1) {thumbprint}. Revocation isn't checked.",
                    if *catalog {
                        "Listed in a Windows catalog, as System32's files are. "
                    } else {
                        "Signed in the file. "
                    },
                    issuer
                        .as_ref()
                        .map(|i| format!("Issued by {i}. "))
                        .unwrap_or_default(),
                ),
            ),
            Signature::Unsigned => (
                "• unsigned".to_owned(),
                p.fg_muted,
                "No signature in the file, and no Windows catalog lists it.".to_owned(),
            ),
            Signature::Invalid(why) => (
                format!("* error: {why}"),
                p.error,
                "Windows refuses this signature.".to_owned(),
            ),
        };
        let shown = truncate(&text, room);
        let resp = ui.interact(
            Rect::from_min_size(
                Pos2::new(vx, pg.y),
                Vec2::new(width(&shown) as f32 * CW, CH),
            ),
            id.with("signature"),
            Sense::hover(),
        );
        tooltip(ctx, &resp, &tip);
        t.text(Pos2::new(vx, pg.y), &shown, Ink::new(color));
    }
    pg.y += CH;

    // imphash: click copies it.
    label(pg.y, "imphash");
    match &doc.imphash {
        None => {
            t.text(
                Pos2::new(vx, pg.y),
                "none: imports nothing",
                Ink::new(p.fg_muted),
            );
        }
        Some(h) => {
            let resp = link(
                ui,
                Pos2::new(vx, pg.y),
                width(h),
                id.with("imphash"),
                "The import hash, as pefile, YARA and VirusTotal work it out. Click to copy it.",
            );
            let key = id.with("imphash-copied");
            let now = ctx.input(|i| i.time);
            if resp.clicked() {
                ctx.copy_text(h.clone());
                ctx.data_mut(|d| d.insert_temp(key, now));
            }
            let mut ink = Ink::new(p.fg);
            if resp.hovered() {
                ink = ink.underline();
            }
            let x = t.text(Pos2::new(vx, pg.y), h, ink);
            if let Some(when) = ctx.data(|d| d.get_temp::<f64>(key))
                && now - when < COPIED_FOR
            {
                t.text(
                    Pos2::new(x + 2.0 * CW, pg.y),
                    "✓ copied",
                    Ink::new(p.success),
                );
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                    COPIED_FOR - (now - when),
                ));
            }
        }
    }
    pg.y += CH;

    label(pg.y, "Rich header");
    let (text, color) = match &doc.rich {
        None => ("none".to_owned(), p.fg_muted),
        Some(r) => {
            let objects: u64 = r.tools.iter().map(|t| t.count as u64).sum();
            let what = format!(
                "{} tools, {} objects",
                r.tools.len(),
                thousands(objects as usize)
            );
            if r.checksum_ok {
                (format!("✓ checksum matches · {what}"), p.success)
            } else {
                (
                    format!("* checksum differs: edited after linking · {what}"),
                    p.error,
                )
            }
        }
    };
    t.text(Pos2::new(vx, pg.y), &truncate(&text, room), Ink::new(color));
    pg.y += CH;

    // TLS callbacks run before the entry point: each one links to its code.
    label(pg.y, "TLS callbacks");
    match &doc.tls {
        None => {
            t.text(Pos2::new(vx, pg.y), "none", Ink::new(p.fg_muted));
            pg.y += CH;
        }
        Some(tls) if tls.callbacks.is_empty() => {
            t.text(
                Pos2::new(vx, pg.y),
                "a TLS directory, no callbacks",
                Ink::new(p.fg_muted),
            );
            pg.y += CH;
        }
        Some(tls) => {
            const SHOWN: usize = 8;
            for (i, cb) in tls.callbacks.iter().take(SHOWN).enumerate() {
                let rva = format!("RVA {:08X}", cb.rva);
                let x = match cb.offset {
                    Some(off) => {
                        let tip = format!(
                            "Runs before the entry point. At file offset {off:X}: click to show it in Hex."
                        );
                        let resp = link(
                            ui,
                            Pos2::new(vx, pg.y),
                            width(&rva),
                            id.with(("tls", i)),
                            &tip,
                        );
                        if resp.clicked() {
                            cx.nav.push(Nav::Hex(off));
                        }
                        let mut ink = Ink::new(p.info);
                        if resp.hovered() {
                            ink = ink.underline();
                        }
                        t.text(Pos2::new(vx, pg.y), &rva, ink)
                    }
                    // Outside the file's bytes: an odd thing to find, so say so.
                    None => t.text(Pos2::new(vx, pg.y), &rva, Ink::new(p.warning)),
                };
                let place = match doc.section_of_rva(cb.rva) {
                    Some(s) => format!("in {}", doc.sections[s].name),
                    None => "outside every section".into(),
                };
                t.text(Pos2::new(x + 2.0 * CW, pg.y), &place, Ink::new(p.fg_muted));
                pg.y += CH;
            }
            if tls.callbacks.len() > SHOWN {
                t.text(
                    Pos2::new(vx, pg.y),
                    &format!("and {} more", tls.callbacks.len() - SHOWN),
                    Ink::new(p.fg_muted),
                );
                pg.y += CH;
            }
        }
    }
    pg.y += CH;

    // The Rich header's tools: what built how many of the objects linked in.
    let Some(rich) = doc.rich.as_ref().filter(|r| !r.tools.is_empty()) else {
        return;
    };
    let t = pg.block();
    t.text(Pos2::new(pg.x, pg.y), "Rich header", Ink::new(p.fg).bold());
    t.text(
        Pos2::new(pg.x + 13.0 * CW, pg.y),
        "the tools that built the objects linked in",
        Ink::new(p.fg_muted).fine(),
    );
    pg.y += CH;
    let (build_r, count_r) = (pg.x + 34.0 * CW, pg.x + 44.0 * CW);
    t.text(Pos2::new(pg.x, pg.y), "Tool", Ink::new(p.fg_muted));
    t.text_right(Pos2::new(build_r, pg.y), "Build", Ink::new(p.fg_muted));
    t.text_right(Pos2::new(count_r, pg.y), "Objects", Ink::new(p.fg_muted));
    pg.y += CH;
    for tool in &rich.tools {
        let (name, c) = match tool.name() {
            Some(n) => (n.to_owned(), p.fg),
            None => (format!("product {:04X}", tool.product), p.fg_muted),
        };
        t.text(Pos2::new(pg.x, pg.y), &truncate(&name, 24), Ink::new(c));
        t.text_right(
            Pos2::new(build_r, pg.y),
            &tool.build.to_string(),
            Ink::new(p.fg),
        );
        t.text_right(
            Pos2::new(count_r, pg.y),
            &thousands(tool.count as usize),
            Ink::new(p.fg),
        );
        pg.y += CH;
    }
    pg.y += CH;
}
