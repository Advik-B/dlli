//! Previews for resources, drawn in the Resources panel: bitmaps and icons,
//! dialogs, menus and string tables.
//!
//! Each resource is parsed once and cached. Kinds with more than one view put
//! tabs at the right of the header row, and `v` steps through them.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::{
    Color32, ColorImage, Context, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::dlglive;
use crate::dlgrender;
use crate::pe::res::{self, Dialog, Image, Menu};
use crate::pe::{PeDoc, Resource};
use crate::tui::grid::{CH, CW, Ink, Term, truncate, width};
use crate::tui::list::ListState;
use crate::tui::theme::pal;
use crate::tui::tokens::Palette;

mod dialog;
mod menu;
mod strings;
mod wireframe;

/// How long a dialog must stay selected before Windows renders it.
const REST: Duration = Duration::from_millis(150);

struct Pic {
    tex: TextureHandle,
    w: usize,
    h: usize,
    label: String,
}

enum Cached {
    Pics(Vec<Pic>),
    Dialog(Box<Dialog>, Option<dialog::Native>),
    Menu(Box<Menu>),
    Strings(Vec<(u32, String)>),
    Failed(String),
}

#[derive(Default)]
pub struct Previews {
    cache: HashMap<usize, Cached>,
    shown: Option<usize>,
    shown_at: Option<Instant>,
    /// The preview has the keys, not the resource tree; set by the panel.
    pub keys: bool,
    /// The `isolate_previews` setting, set by the panel each frame.
    pub isolate: bool,
    /// Rows of whichever table is showing: controls, menu items or strings.
    table: ListState,
    /// The wireframe's and the menu's scroll, in cells.
    scroll: Vec2,
    dialog: dialog::State,
    /// A live popup being opened: which resource, and whether it worked.
    live: Option<(usize, Receiver<Result<(), String>>)>,
    live_error: Option<(usize, String)>,
    menu: menu::State,
    strings: strings::State,
}

/// Where a preview draws, and what it needs to know about the frame.
struct Pane<'a> {
    term: Term,
    /// The row with the resource's name; view tabs go at its right end.
    header: Rect,
    body: Rect,
    doc: &'a PeDoc,
    i: usize,
    focused: bool,
    /// The preview has the keys (not the resource tree): its tables move.
    keys: bool,
    /// `v` was pressed: step to the next view.
    next_view: bool,
    p: Palette,
}

/// Kinds this module can show.
pub fn handles(kind: &str) -> bool {
    matches!(
        kind,
        "BITMAP" | "ICON" | "CURSOR" | "GROUP_ICON" | "GROUP_CURSOR" | "DIALOG" | "MENU" | "STRING"
    )
}

fn data<'a>(doc: &'a PeDoc, r: &Resource) -> Option<&'a [u8]> {
    let at = r.offset?;
    doc.bytes.get(at..at.checked_add(r.size as usize)?)
}

fn texture(ctx: &Context, name: String, img: &Image, opts: TextureOptions) -> TextureHandle {
    ctx.load_texture(
        name,
        ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.rgba),
        opts,
    )
}

fn load(ctx: &Context, doc: &PeDoc, i: usize) -> Cached {
    let r = &doc.resources[i];
    let Some(b) = data(doc, r) else {
        return Cached::Failed("the data is outside the file".into());
    };
    let pic = |img: Image, label: String| Pic {
        tex: texture(
            ctx,
            format!("res-{i}-{label}"),
            &img,
            TextureOptions::NEAREST,
        ),
        w: img.width,
        h: img.height,
        label,
    };
    let one = |img: Result<Image, String>| match img {
        Ok(img) => {
            let label = format!("{}×{} • {}", img.width, img.height, img.about);
            Cached::Pics(vec![pic(img, label)])
        }
        Err(e) => Cached::Failed(e),
    };
    match r.kind.as_str() {
        "BITMAP" => one(res::bitmap(b)),
        "ICON" => one(res::icon(b)),
        "CURSOR" => one(res::cursor(b)),
        "GROUP_ICON" | "GROUP_CURSOR" => {
            let member = if r.kind == "GROUP_ICON" {
                "ICON"
            } else {
                "CURSOR"
            };
            let entries = match res::group(b) {
                Ok(e) => e,
                Err(e) => return Cached::Failed(e),
            };
            let mut pics = Vec::new();
            for e in entries {
                let name = format!("#{}", e.id);
                let Some(m) = doc
                    .resources
                    .iter()
                    .find(|x| x.kind == member && x.name == name)
                else {
                    continue;
                };
                let Some(mb) = data(doc, m) else { continue };
                let img = if member == "ICON" {
                    res::icon(mb)
                } else {
                    res::cursor(mb)
                };
                if let Ok(img) = img {
                    let label = format!("{name} {}×{}", img.width, img.height);
                    pics.push(pic(img, label));
                }
            }
            if pics.is_empty() {
                Cached::Failed("none of its images could be read".into())
            } else {
                Cached::Pics(pics)
            }
        }
        "DIALOG" => match res::dialog(b) {
            Ok(d) => Cached::Dialog(Box::new(d), None),
            Err(e) => Cached::Failed(e),
        },
        "MENU" => match res::menu(b) {
            Ok(m) => Cached::Menu(Box::new(m)),
            Err(e) => Cached::Failed(e),
        },
        "STRING" => match res::string_block(&r.name, b) {
            Ok(s) => Cached::Strings(s),
            Err(e) => Cached::Failed(e),
        },
        _ => Cached::Failed("no preview for this kind".into()),
    }
}
/// Draws the preview of resource `i`: its title and view tabs in `header`,
/// the preview in `body`. Keys switch views only while `focused`.
pub fn ui(
    ui: &mut Ui,
    header: Rect,
    body: Rect,
    doc: &PeDoc,
    i: usize,
    st: &mut Previews,
    focused: bool,
) {
    let ctx = ui.ctx().clone();
    // Another resource: its tables, outlines and scroll start afresh. Views
    // stay as they were, so stepping through dialogs keeps showing wireframes.
    if st.shown != Some(i) {
        st.shown = Some(i);
        st.shown_at = Some(Instant::now());
        st.table = ListState::default();
        st.scroll = Vec2::ZERO;
        st.dialog.picked = false;
        st.menu.open = None;
    }
    let pane = Pane {
        term: Term::new(ui.painter_at(header.union(body))),
        header,
        body,
        doc,
        i,
        focused,
        keys: focused && st.keys,
        next_view: focused
            && !ctx.egui_wants_keyboard_input()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::V)),
        p: pal(&ctx),
    };
    // Out of the cache while it's drawn, so the views can borrow `st` whole.
    let mut entry = st.cache.remove(&i).unwrap_or_else(|| load(&ctx, doc, i));
    match &mut entry {
        Cached::Failed(e) => {
            pane.term.text(
                body.min + Vec2::new(CW, 0.0),
                &format!("error: {e}"),
                Ink::new(pane.p.error),
            );
        }
        Cached::Pics(pics) => pictures(ui, &pane.term, body, pics, &pane.p),
        Cached::Dialog(d, native) => dialog::ui(ui, &pane, d, native, st),
        Cached::Menu(m) => menu::ui(ui, &pane, m, st),
        Cached::Strings(s) => strings::ui(ui, &pane, s, st),
    }
    st.cache.insert(i, entry);
    poll_live(&ctx, st);
}

/// View tabs at the right end of the header row, `a • b • c`, the current one
/// underlined; clicks and `v` change `view` (an index into `names`). Returns
/// the x the tabs start at, for anything drawn left of them.
fn views(ui: &Ui, pane: &Pane, names: &[&str], view: &mut usize) -> f32 {
    let p = &pane.p;
    if pane.next_view {
        *view = (*view + 1) % names.len();
    }
    *view = (*view).min(names.len() - 1);
    let y = pane.header.min.y;
    let mut x = pane.header.max.x - CW;
    let mut clicked = None;
    for (n, name) in names.iter().enumerate().rev() {
        let w = width(name) as f32 * CW;
        x -= w;
        let r = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, CH));
        let resp = ui.interact(r, ui.scope_id().with(("view", *name)), Sense::click());
        let ink = if n == *view {
            Ink::new(p.accent).bold().underline()
        } else if resp.hovered() {
            Ink::new(p.fg)
        } else {
            Ink::new(p.fg_muted)
        };
        pane.term.text(r.min, name, ink);
        if resp.clicked() {
            clicked = Some(n);
        }
        // A dot between tabs, none before the first.
        if n > 0 {
            x -= 3.0 * CW;
            pane.term
                .text(Pos2::new(x + CW, y), "•", Ink::new(p.fg_faint));
        }
    }
    if let Some(n) = clicked {
        *view = n;
    }
    x
}

/// `open ↗`, left of the view tabs that start at `x`: the resource, working,
/// in a window of its own. `o` does the same. Returns whether to open it.
fn open_button(ui: &mut Ui, pane: &Pane, x: f32, what: &str) -> bool {
    if !dlgrender::NATIVE {
        return false;
    }
    let p = &pane.p;
    let label = "open ↗";
    let x = x - (width(label) + 3) as f32 * CW;
    let r = Rect::from_min_size(
        Pos2::new(x, pane.header.min.y),
        Vec2::new(width(label) as f32 * CW, CH),
    );
    let resp = ui
        .interact(r, ui.scope_id().with("open-live"), Sense::click())
        .on_hover_text(format!("Open it in a window you can {what} (o)"));
    let ink = if resp.hovered() {
        Ink::new(p.accent).underline()
    } else {
        Ink::new(p.accent)
    };
    pane.term.text(r.min, label, ink);
    pane.term.text(
        Pos2::new(r.max.x + CW, pane.header.min.y),
        "│",
        Ink::new(p.fg_faint),
    );
    resp.clicked()
        || (pane.focused
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::O)))
}

/// Opens `content` live, centred on dlli's window.
fn launch(ctx: &Context, pane: &Pane, content: dlglive::Content, st: &mut Previews) {
    let r = &pane.doc.resources[pane.i];
    let center = ctx.input(|i| i.viewport().outer_rect).map(|r| {
        let c = r.center() * ctx.pixels_per_point();
        (c.x.round() as i32, c.y.round() as i32)
    });
    let rx = dlglive::open(
        dlglive::Request {
            module: pane.doc.path.clone(),
            content,
            name: format!("{} {}", r.kind, r.name),
            file: pane
                .doc
                .path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default(),
            look: dlglive::Look::new(&pane.p),
            center,
        },
        st.isolate,
    );
    st.live = Some((pane.i, rx));
    st.live_error = None;
}

/// Why resource `i`'s popup didn't open, if it didn't.
fn live_error(st: &Previews, i: usize) -> Option<&str> {
    st.live_error
        .as_ref()
        .filter(|(li, _)| *li == i)
        .map(|(_, e)| e.as_str())
}

/// Only failures come back to the panel; an opened window speaks for itself.
fn poll_live(ctx: &Context, st: &mut Previews) {
    let Some((li, rx)) = &st.live else { return };
    match rx.try_recv() {
        Ok(Ok(())) | Err(TryRecvError::Disconnected) => st.live = None,
        Ok(Err(e)) => {
            st.live_error = Some((*li, e));
            st.live = None;
        }
        Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
    }
}

/// The line under the header: what the resource is, or an error in its place.
fn about(pane: &Pane, text: &str, ink: Ink) {
    let cols = (pane.body.width() / CW) as usize;
    pane.term.text(
        pane.body.min + Vec2::new(CW, 0.0),
        &truncate(text, cols.saturating_sub(2)),
        ink,
    );
}

/// Snaps a point to whole physical pixels so 1:1 images stay sharp.
fn snap_px(ctx: &Context, p: Pos2) -> Pos2 {
    let ppp = ctx.pixels_per_point();
    Pos2::new((p.x * ppp).round() / ppp, (p.y * ppp).round() / ppp)
}

fn checker(term: &Term, r: Rect, p: &Palette) {
    const SQ: f32 = 8.0;
    term.fill(r, p.bg);
    let mut y = r.min.y;
    let mut row = 0;
    while y < r.max.y {
        let mut x = r.min.x + if row % 2 == 0 { 0.0 } else { SQ };
        while x < r.max.x {
            term.fill(
                Rect::from_min_max(
                    Pos2::new(x, y),
                    Pos2::new((x + SQ).min(r.max.x), (y + SQ).min(r.max.y)),
                ),
                p.bg_raised,
            );
            x += 2.0 * SQ;
        }
        y += SQ;
        row += 1;
    }
}

/// Bitmaps and icons: the largest whole-pixel zoom (in physical pixels) that
/// fits, side by side, each over a checkerboard with its size underneath.
fn pictures(ui: &Ui, term: &Term, body: Rect, pics: &[Pic], p: &Palette) {
    let ctx = ui.ctx();
    let ppp = ctx.pixels_per_point();
    let area = body.shrink2(Vec2::new(CW, 0.0));
    let gap = 2.0 * CW;
    let avail_w = area.width() - gap * (pics.len().saturating_sub(1)) as f32;
    let avail_h = area.height() - 2.0 * CH;
    let total_w: f32 = pics.iter().map(|q| q.w as f32).sum();
    let max_h = pics.iter().map(|q| q.h).max().unwrap_or(1) as f32;
    // Physical pixels per image pixel: whole numbers when it fits, a fraction when it doesn't.
    let fit = (avail_w * ppp / total_w).min(avail_h * ppp / max_h);
    let zoom = if fit >= 1.0 {
        fit.floor().min(16.0)
    } else {
        fit
    };

    let mut x = area.min.x;
    for q in pics {
        let size = Vec2::new(q.w as f32, q.h as f32) * zoom / ppp;
        let r = Rect::from_min_size(snap_px(ctx, Pos2::new(x, area.min.y)), size);
        checker(term, r, p);
        term.painter.image(
            q.tex.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        // Labels sit on the grid, under the tallest image.
        let ly = area.min.y + ((max_h * zoom / ppp) / CH).ceil() * CH;
        let room = ((area.max.x - x) / CW) as usize;
        term.text(
            Pos2::new(x, ly),
            &truncate(&q.label, room.max(6)),
            Ink::new(p.fg_muted).fine(),
        );
        x += size.x.max(width(&q.label).min(room.max(6)) as f32 * CW) + gap;
        x = (x / CW).ceil() * CW;
    }
    let note = if zoom >= 1.0 {
        format!("×{zoom}")
    } else {
        format!("{:.0}%", zoom * 100.0)
    };
    term.text_right(
        Pos2::new(body.max.x - CW, body.max.y - CH),
        &note,
        Ink::new(p.fg_muted),
    );
}
