//! Structure: the file as a tree. Enter or a double-click goes there.

use egui::{Rect, Ui};

use super::{Cx, Nav, PanelId, Sel, thousands};
use crate::pe::PeDoc;
use crate::tui::dock::BodyOut;
use crate::tui::grid::Ink;
use crate::tui::list::ListOpts;
use crate::tui::theme::pal;
use crate::tui::tree::{TreeRow, tree};

// Nerd Font codepoints, as named in TUI.icons.
const INFO: char = '\u{F449}';
const HASH: char = '\u{F4DF}';
const DATABASE: char = '\u{F472}';
const PACKAGE: char = '\u{F487}';
const LINK: char = '\u{F44C}';
const MEDIA: char = '\u{F40F}';
const TAG: char = '\u{F412}';
const CODE: char = '\u{F44F}';

#[derive(Clone)]
enum Go {
    Panel(PanelId),
    Sel(Sel),
    Hex(usize),
}

pub fn ui(ui: &mut Ui, rect: Rect, doc: &PeDoc, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Structure);
    let v = &mut cx.views.structure;

    let mut rows: Vec<(String, Go)> = Vec::new();
    let mut trows: Vec<TreeRow> = Vec::new();
    let node = |rows: &mut Vec<(String, Go)>,
                trows: &mut Vec<TreeRow>,
                key: &str,
                icon: char,
                color: egui::Color32,
                label: String,
                count: Option<usize>,
                has_kids: bool,
                go: Go| {
        let open = has_kids.then(|| v.open.contains(key));
        rows.push((key.to_owned(), go));
        trows.push(TreeRow {
            depth: 0,
            open,
            icon: Some((icon, color)),
            label,
            ink: Ink::new(p.fg).bold(),
            suffix: count.map(|c| (thousands(c), Ink::new(p.fg_muted))),
        });
        open == Some(true)
    };
    let leaf = |rows: &mut Vec<(String, Go)>,
                trows: &mut Vec<TreeRow>,
                label: String,
                suffix: Option<String>,
                go: Go| {
        rows.push((String::new(), go));
        trows.push(TreeRow {
            depth: 1,
            open: None,
            icon: None,
            label,
            ink: Ink::new(p.fg),
            suffix: suffix.map(|s| (s, Ink::new(p.fg_muted))),
        });
    };

    node(
        &mut rows,
        &mut trows,
        "overview",
        INFO,
        p.info,
        "Overview".into(),
        None,
        false,
        Go::Panel(PanelId::Overview),
    );
    if node(
        &mut rows,
        &mut trows,
        "headers",
        HASH,
        p.accent,
        "Headers".into(),
        Some(doc.headers.len()),
        true,
        Go::Panel(PanelId::Headers),
    ) {
        for g in &doc.headers {
            leaf(
                &mut rows,
                &mut trows,
                g.title.to_owned(),
                Some(format!("@ {:X}", g.offset)),
                Go::Hex(g.offset),
            );
        }
    }
    if node(
        &mut rows,
        &mut trows,
        "sections",
        DATABASE,
        p.chart_2,
        "Sections".into(),
        Some(doc.sections.len()),
        true,
        Go::Panel(PanelId::Sections),
    ) {
        for (i, s) in doc.sections.iter().enumerate() {
            leaf(
                &mut rows,
                &mut trows,
                s.name.clone(),
                Some(s.rwx()),
                Go::Sel(Sel::Section(i)),
            );
        }
    }
    node(
        &mut rows,
        &mut trows,
        "exports",
        PACKAGE,
        p.highlight,
        "Exports".into(),
        Some(doc.exports.len()),
        false,
        Go::Panel(PanelId::Exports),
    );
    if node(
        &mut rows,
        &mut trows,
        "imports",
        LINK,
        p.info,
        "Imports".into(),
        Some(doc.imports.len()),
        true,
        Go::Panel(PanelId::Imports),
    ) {
        for (i, m) in doc.imports.iter().enumerate() {
            leaf(
                &mut rows,
                &mut trows,
                m.name.clone(),
                Some(m.functions.len().to_string()),
                Go::Sel(Sel::Import(i, None)),
            );
        }
    }
    node(
        &mut rows,
        &mut trows,
        "resources",
        MEDIA,
        p.chart_3,
        "Resources".into(),
        Some(doc.resources.len()),
        false,
        Go::Panel(PanelId::Resources),
    );
    node(
        &mut rows,
        &mut trows,
        "strings",
        TAG,
        p.success,
        // The scan may still be finding them.
        if doc.scanning.is_some() {
            "Strings so far".into()
        } else {
            "Strings".into()
        },
        Some(doc.strings.len()),
        false,
        Go::Panel(PanelId::Strings),
    );
    node(
        &mut rows,
        &mut trows,
        "hex",
        CODE,
        p.fg_muted,
        "Hex".into(),
        None,
        false,
        Go::Panel(PanelId::Hex),
    );

    let opts = ListOpts::new(ui, id)
        .focused(cx.focused)
        .appear(cx.generation);
    let out = tree(ui, rect, &trows, &mut v.list, opts);
    // Enter and double-click go to the node; ←/→, space and the ▸ fold it.
    let toggle = out.toggle.filter(|&t| out.list.activated != Some(t));
    if let Some(i) = toggle {
        let key = rows[i].0.clone();
        if !v.open.remove(&key) {
            v.open.insert(key);
        }
    }
    // A single click on a leaf or a node without children goes there too.
    let go = out
        .list
        .activated
        .or(out.list.clicked.filter(|&i| trows[i].open.is_none()))
        .filter(|&i| toggle != Some(i));
    if let Some(i) = go {
        match rows[i].1.clone() {
            Go::Panel(pid) => cx.nav.push(Nav::Show(pid)),
            Go::Sel(s) => cx.nav.push(Nav::Reveal(s)),
            Go::Hex(off) => cx.nav.push(Nav::Hex(off)),
        }
    }
    BodyOut {
        thumb: Some(out.list.thumb),
    }
}
