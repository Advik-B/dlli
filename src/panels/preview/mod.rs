//! Previews for image and dialog resources, drawn in the Resources panel.
//!
//! Bitmaps and icons are decoded once into textures. Dialogs have three views:
//! `native` (Windows builds the dialog off-screen and we show a snapshot),
//! `wireframe` (the template drawn in dlli's own style) and `controls` (a table).

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// How long a dialog must stay selected before Windows renders it.
const REST: Duration = Duration::from_millis(150);

use egui::{
    Color32, ColorImage, Context, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::dlglive;
use crate::dlgrender::{self, Rendered};
use crate::pe::res::{self, Dialog, Image};
use crate::pe::{PeDoc, Resource};
use crate::tui::grid::{CH, CW, Ink, Term, truncate, width};
use crate::tui::list::{ListOpts, ListState};
use crate::tui::table::{Col, table};
use crate::tui::theme::pal;
use crate::tui::tokens::Palette;
use crate::tui::widgets::spinner;
use wireframe::{label, wireframe};

mod wireframe;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DialogView {
    #[default]
    Native,
    Wireframe,
    Controls,
}

impl DialogView {
    pub const ALL: [DialogView; 3] = [
        DialogView::Native,
        DialogView::Wireframe,
        DialogView::Controls,
    ];
    fn name(self) -> &'static str {
        match self {
            DialogView::Native => "native",
            DialogView::Wireframe => "wireframe",
            DialogView::Controls => "controls",
        }
    }
    pub fn next(self) -> Self {
        let all: Vec<_> = Self::ALL
            .into_iter()
            .filter(|v| dlgrender::NATIVE || *v != DialogView::Native)
            .collect();
        let i = all.iter().position(|v| *v == self).unwrap_or(0);
        all[(i + 1) % all.len()]
    }
}

struct Pic {
    tex: TextureHandle,
    w: usize,
    h: usize,
    label: String,
}

enum Native {
    Pending(Receiver<Result<Rendered, String>>),
    Ready {
        pic: Pic,
        scale: f32,
        placeholders: Vec<String>,
    },
    Failed(String),
}

enum Cached {
    Pics(Vec<Pic>),
    Dialog(Box<Dialog>, Option<Native>),
    Failed(String),
}

#[derive(Default)]
pub struct Previews {
    cache: HashMap<usize, Cached>,
    pub view: Option<DialogView>,
    pub controls: ListState,
    /// A control was picked in the table, so the wireframe outlines it.
    picked: bool,
    scroll: Vec2,
    shown: Option<usize>,
    /// A live popup being opened: which resource, and whether it worked.
    live: Option<(usize, Receiver<Result<(), String>>)>,
    live_error: Option<(usize, String)>,
    /// The `isolate_previews` setting, set by the panel each frame.
    pub isolate: bool,
    shown_at: Option<Instant>,
}

impl Previews {
    fn view(&self) -> DialogView {
        self.view.unwrap_or(if dlgrender::NATIVE {
            DialogView::Native
        } else {
            DialogView::Wireframe
        })
    }
}

/// Kinds this module can show.
pub fn handles(kind: &str) -> bool {
    matches!(
        kind,
        "BITMAP" | "ICON" | "CURSOR" | "GROUP_ICON" | "GROUP_CURSOR" | "DIALOG"
    )
}

fn data<'a>(doc: &'a PeDoc, r: &Resource) -> Option<&'a [u8]> {
    doc.bytes.get(r.offset?..r.offset? + r.size as usize)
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
            let label = format!("{}×{} · {}", img.width, img.height, img.about);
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
        _ => Cached::Failed("no preview for this kind".into()),
    }
}

/// Draws the preview of resource `i` into `body` (under the panel's own header row).
/// `focused` lets `v` switch dialog views.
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
    let p = pal(&ctx);
    let term = Term::new(ui.painter_at(header.union(body)));
    // Another resource: start its table, outline and scroll afresh.
    if st.shown != Some(i) {
        st.shown = Some(i);
        st.shown_at = Some(Instant::now());
        st.controls = ListState::default();
        st.picked = false;
        st.scroll = Vec2::ZERO;
    }
    let mut view = st.view();
    let entry = st.cache.entry(i).or_insert_with(|| load(&ctx, doc, i));
    match entry {
        Cached::Failed(e) => {
            term.text(
                body.min + Vec2::new(CW, 0.0),
                &format!("error: {e}"),
                Ink::new(p.error),
            );
        }
        Cached::Pics(pics) => pictures(ui, &term, body, pics, &p),
        Cached::Dialog(d, native) => {
            let d = d.clone();
            // `v` steps through the views; the tabs at the right of the header click.
            if focused
                && !ctx.egui_wants_keyboard_input()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::V))
            {
                view = view.next();
                st.view = Some(view);
            }
            let mut x = header.max.x - CW;
            for v in DialogView::ALL.into_iter().rev() {
                if v == DialogView::Native && !dlgrender::NATIVE {
                    continue;
                }
                let label = v.name();
                x -= width(label) as f32 * CW;
                let r = Rect::from_min_size(
                    Pos2::new(x, header.min.y),
                    Vec2::new(width(label) as f32 * CW, CH),
                );
                let resp = ui.interact(r, ui.scope_id().with(("dlg-view", label)), Sense::click());
                let on = view == v;
                let ink = if on {
                    Ink::new(p.accent).bold()
                } else if resp.hovered() {
                    Ink::new(p.fg)
                } else {
                    Ink::new(p.fg_muted)
                };
                term.text(r.min, label, if on { ink.underline() } else { ink });
                if resp.clicked() {
                    view = v;
                    st.view = Some(v);
                }
                // A dot between tabs, none before the first.
                if v != DialogView::ALL[0] && (v != DialogView::Wireframe || dlgrender::NATIVE) {
                    x -= 3.0 * CW;
                    term.text(Pos2::new(x + CW, header.min.y), "·", Ink::new(p.fg_faint));
                }
            }

            // `open ↗` (or `o`): the dialog, working, in its own window.
            let mut open = false;
            if dlgrender::NATIVE {
                let label = "open ↗";
                x -= (width(label) + 3) as f32 * CW;
                let r = Rect::from_min_size(
                    Pos2::new(x, header.min.y),
                    Vec2::new(width(label) as f32 * CW, CH),
                );
                let resp = ui
                    .interact(r, ui.scope_id().with("dlg-open"), Sense::click())
                    .on_hover_text("Open it in a window you can click and type in (o)");
                let ink = if resp.hovered() {
                    Ink::new(p.accent).underline()
                } else {
                    Ink::new(p.accent)
                };
                term.text(r.min, label, ink);
                term.text(
                    Pos2::new(r.max.x + CW, header.min.y),
                    "│",
                    Ink::new(p.fg_faint),
                );
                open = resp.clicked()
                    || (focused
                        && !ctx.egui_wants_keyboard_input()
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::O)));
            }

            // One line about the dialog, then the view.
            let font = d
                .font
                .as_ref()
                .map(|f| format!(" · {}pt {}", f.points, f.face))
                .unwrap_or_default();
            let about = format!(
                "{}×{} dlu{font} · {} controls",
                d.cx,
                d.cy,
                d.controls.len()
            );
            let title = if d.title.is_empty() {
                String::new()
            } else {
                format!("\"{}\" · ", d.title)
            };
            let cols = (body.width() / CW) as usize;
            let (line, ink) = match &st.live_error {
                Some((li, e)) if *li == i => (format!("error: {e}"), Ink::new(p.error)),
                _ => (format!("{title}{about}"), Ink::new(p.fg_muted)),
            };
            term.text(
                body.min + Vec2::new(CW, 0.0),
                &truncate(&line, cols.saturating_sub(2)),
                ink,
            );
            let view_r = Rect::from_min_max(body.min + Vec2::new(0.0, 2.0 * CH), body.max);
            let selected = st.picked.then_some(st.controls.selected);
            match view {
                DialogView::Native => {
                    // Rendered once the selection rests here, so stepping through
                    // the list doesn't start a render for every dialog passed.
                    let rested = st.shown_at.is_none_or(|t| t.elapsed() >= REST);
                    if native.is_none() && !rested {
                        ctx.request_repaint_after(REST);
                    } else {
                        let n = native.get_or_insert_with(|| start_render(&ctx, doc, &d));
                        poll(&ctx, n, i);
                        match n {
                            Native::Pending(_) => {
                                let x = term.text(
                                    view_r.min + Vec2::new(CW, 0.0),
                                    &spinner(&ctx).to_string(),
                                    Ink::new(p.accent),
                                );
                                term.text(
                                    Pos2::new(x + CW, view_r.min.y),
                                    "Windows is drawing it…",
                                    Ink::new(p.fg_muted),
                                );
                            }
                            Native::Failed(e) => {
                                let msg = format!("error: {e}. Showing the wireframe.");
                                term.text(
                                    view_r.min + Vec2::new(CW, 0.0),
                                    &truncate(&msg, cols.saturating_sub(2)),
                                    Ink::new(p.error),
                                );
                                let r = Rect::from_min_max(
                                    view_r.min + Vec2::new(0.0, 2.0 * CH),
                                    view_r.max,
                                );
                                wireframe(ui, r, &d, selected, &mut st.scroll, &p);
                            }
                            Native::Ready {
                                pic,
                                scale,
                                placeholders,
                            } => {
                                let mut r = view_r;
                                if !placeholders.is_empty() {
                                    let msg = format!(
                                        "custom controls drawn as boxes: {}",
                                        placeholders.join(", ")
                                    );
                                    term.text(
                                        Pos2::new(r.min.x + CW, r.max.y - CH),
                                        &truncate(&msg, cols.saturating_sub(2)),
                                        Ink::new(p.warning),
                                    );
                                    r.max.y -= 2.0 * CH;
                                }
                                open |= snapshot(ui, &term, r, pic, *scale, &p);
                            }
                        }
                    }
                }
                DialogView::Wireframe => wireframe(ui, view_r, &d, selected, &mut st.scroll, &p),
                DialogView::Controls => st.picked |= controls(ui, view_r, &d, &mut st.controls),
            }

            if open {
                let r = &doc.resources[i];
                let center = ctx.input(|i| i.viewport().outer_rect).map(|r| {
                    let c = r.center() * ctx.pixels_per_point();
                    (c.x.round() as i32, c.y.round() as i32)
                });
                let rx = dlglive::open(
                    dlglive::Request {
                        module: doc.path.clone(),
                        dialog: (*d).clone(),
                        name: format!("{} {}", r.kind, r.name),
                        file: doc
                            .path
                            .file_name()
                            .map(|f| f.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        look: dlglive::Look::new(&p),
                        center,
                    },
                    st.isolate,
                );
                st.live = Some((i, rx));
                st.live_error = None;
            }
        }
    }

    // Only failures come back to the panel; an opened window speaks for itself.
    if let Some((li, rx)) = &st.live {
        match rx.try_recv() {
            Ok(Ok(())) | Err(std::sync::mpsc::TryRecvError::Disconnected) => st.live = None,
            Ok(Err(e)) => {
                st.live_error = Some((*li, e));
                st.live = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50))
            }
        }
    }
}

fn start_render(ctx: &Context, doc: &PeDoc, d: &Dialog) -> Native {
    let (tx, rx) = channel();
    let (path, d, wake) = (doc.path.clone(), d.clone(), ctx.clone());
    // Its own thread: the dialog's windows and messages stay off the UI thread.
    std::thread::spawn(move || {
        let _ = tx.send(dlgrender::render(&path, &d));
        wake.request_repaint();
    });
    Native::Pending(rx)
}

fn poll(ctx: &Context, n: &mut Native, i: usize) {
    let Native::Pending(rx) = n else { return };
    match rx.try_recv() {
        Ok(Ok(r)) => {
            let tex = texture(ctx, format!("dlg-{i}"), &r.image, TextureOptions::LINEAR);
            let pic = Pic {
                tex,
                w: r.image.width,
                h: r.image.height,
                label: r.image.about,
            };
            *n = Native::Ready {
                pic,
                scale: r.scale,
                placeholders: r.placeholders,
            };
        }
        Ok(Err(e)) => *n = Native::Failed(e),
        Err(std::sync::mpsc::TryRecvError::Empty) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(50))
        }
        Err(_) => *n = Native::Failed("the renderer stopped".into()),
    }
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
        Ink::new(p.fg_faint),
    );
}

/// The native snapshot at its real size (one image pixel per screen pixel),
/// shrunk to fit if it must.
/// Returns true on a double click (open it live).
fn snapshot(ui: &Ui, term: &Term, r: Rect, pic: &Pic, scale: f32, p: &Palette) -> bool {
    let ctx = ui.ctx();
    let ppp = ctx.pixels_per_point();
    let natural = Vec2::new(pic.w as f32, pic.h as f32) / ppp;
    let area = r.shrink2(Vec2::new(CW, 0.0));
    let k = (area.width() / natural.x)
        .min(area.height() / natural.y)
        .min(1.0);
    let size = natural * k;
    let at = snap_px(ctx, area.min);
    let img = Rect::from_min_size(at, size);
    term.painter.image(
        pic.tex.id(),
        img,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    let resp = ui
        .interact(img, ui.scope_id().with("dlg-snapshot"), Sense::click())
        .on_hover_text("Double-click to open it live");
    let mut note = pic.label.clone();
    if (scale - ppp).abs() > 0.01 {
        note.push_str(&format!(" at {:.0}%", scale * 100.0));
    }
    if k < 1.0 {
        note.push_str(&format!(", shown at {:.0}%", k * 100.0));
    }
    term.text_right(
        Pos2::new(r.max.x - CW, r.max.y - CH),
        &note,
        Ink::new(p.fg_faint),
    );
    resp.double_clicked()
}

const COLS: [Col; 8] = [
    Col::num("ID", 6),
    Col::new("Class", 14),
    Col::grow("Text", 12),
    Col::num("X", 4),
    Col::num("Y", 4),
    Col::num("W", 4),
    Col::num("H", 4),
    Col::num("Style", 8),
];

/// Returns whether a row was picked. Clicks only: the resource tree above
/// keeps the arrow keys.
fn controls(ui: &mut Ui, area: Rect, d: &Dialog, state: &mut ListState) -> bool {
    let p = pal(ui.ctx());
    let opts = ListOpts::new(ui, ui.scope_id().with("dlg-controls"));
    let out = table(ui, area, &COLS, d.controls.len(), state, opts, |r, k| {
        let c = &d.controls[r];
        let hidden = c.style & res::WS_VISIBLE == 0;
        let muted = Some(Ink::new(p.fg_muted).plain());
        match k {
            // -1 and 0xFFFF both mean "no id" (IDC_STATIC).
            0 => (
                if c.id == 0xFFFF || c.id == u32::MAX {
                    "-".into()
                } else {
                    c.id.to_string()
                },
                muted,
            ),
            1 => (res::class_name(&c.class), None),
            2 => {
                let (t, _) = res::mnemonic(&label(c));
                let t = if hidden { format!("{t} (hidden)") } else { t };
                (
                    t,
                    if hidden {
                        Some(Ink::new(p.fg_muted).italic())
                    } else {
                        None
                    },
                )
            }
            3 => (c.x.to_string(), muted),
            4 => (c.y.to_string(), muted),
            5 => (c.cx.to_string(), muted),
            6 => (c.cy.to_string(), muted),
            _ => (format!("{:08X}", c.style), muted),
        }
    });
    out.changed || out.clicked.is_some()
}
