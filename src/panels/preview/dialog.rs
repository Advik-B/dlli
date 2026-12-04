//! Dialogs: `native` (Windows builds the dialog off-screen and we show a
//! snapshot), `wireframe` (the template drawn in dlli's own style) and
//! `controls` (a table). `open ↗` shows it working, in a window of its own.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{Color32, Context, Pos2, Rect, Sense, TextureOptions, Ui, Vec2};

use super::wireframe::{label, wireframe};
use super::{
    Pane, Pic, Previews, REST, about, launch, live_error, open_button, snap_px, texture, views,
};
use crate::dlglive;
use crate::dlgrender::{self, Rendered};
use crate::pe::PeDoc;
use crate::pe::res::{self, Dialog};
use crate::tui::grid::{CH, CW, Ink, Term, truncate};
use crate::tui::list::{ListOpts, ListState};
use crate::tui::table::{Col, table};
use crate::tui::theme::pal;
use crate::tui::tokens::Palette;
use crate::tui::widgets::spinner;

/// Native first when Windows can draw it.
const VIEWS: &[&str] = if dlgrender::NATIVE {
    &["native", "wireframe", "controls"]
} else {
    &["wireframe", "controls"]
};

#[derive(Default)]
pub(super) struct State {
    /// An index into [`VIEWS`], kept from one dialog to the next.
    view: usize,
    /// A control was picked in the table, so the wireframe outlines it.
    pub(super) picked: bool,
}

pub(super) enum Native {
    Pending(Receiver<Result<Rendered, String>>),
    Ready {
        pic: Pic,
        scale: f32,
        placeholders: Vec<String>,
    },
    Failed(String),
}

pub(super) fn ui(
    ui: &mut Ui,
    pane: &Pane,
    d: &Dialog,
    native: &mut Option<Native>,
    st: &mut Previews,
) {
    let ctx = ui.ctx().clone();
    let (term, p, i) = (&pane.term, &pane.p, pane.i);
    let x = views(ui, pane, VIEWS, &mut st.dialog.view);
    let mut open = open_button(ui, pane, x, "click and type in");

    // One line about the dialog, then the view.
    match live_error(st, i) {
        Some(e) => about(pane, &format!("error: {e}"), Ink::new(p.error)),
        None => {
            let font = d
                .font
                .as_ref()
                .map(|f| format!(" · {}pt {}", f.points, f.face))
                .unwrap_or_default();
            let title = if d.title.is_empty() {
                String::new()
            } else {
                format!("\"{}\" · ", d.title)
            };
            let line = format!(
                "{title}{}×{} dlu{font} · {} controls",
                d.cx,
                d.cy,
                d.controls.len()
            );
            about(pane, &line, Ink::new(p.fg_muted));
        }
    }
    let cols = (pane.body.width() / CW) as usize;
    let view_r = Rect::from_min_max(pane.body.min + Vec2::new(0.0, 2.0 * CH), pane.body.max);
    let selected = st.dialog.picked.then_some(st.table.selected);
    match VIEWS[st.dialog.view] {
        "native" => {
            // Rendered once the selection rests here, so stepping through
            // the list doesn't start a render for every dialog passed.
            let rested = st.shown_at.is_none_or(|t| t.elapsed() >= REST);
            if native.is_none() && !rested {
                ctx.request_repaint_after(REST);
            } else {
                let n = native.get_or_insert_with(|| start_render(&ctx, pane.doc, d));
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
                        let r =
                            Rect::from_min_max(view_r.min + Vec2::new(0.0, 2.0 * CH), view_r.max);
                        wireframe(ui, r, d, selected, &mut st.scroll, p);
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
                        open |= snapshot(ui, term, r, pic, *scale, p);
                    }
                }
            }
        }
        "wireframe" => wireframe(ui, view_r, d, selected, &mut st.scroll, p),
        _ => st.dialog.picked |= controls(ui, view_r, d, &mut st.table),
    }

    if open {
        launch(&ctx, pane, dlglive::Content::Dialog(d.clone()), st);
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
        Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
        Err(_) => *n = Native::Failed("the renderer stopped".into()),
    }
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
