//! The Call window: an OS window of its own (an egui viewport, with its own
//! keyboard), dlli's title bar on it, the form, and a row of key hints. It
//! has a taskbar button and isn't owned by dlli's window, so it can sit
//! beside or behind it.

use egui::{
    Context, Id, Key, Modifiers, Pos2, Rect, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
};

use super::{CallView, decls, form, script};
use crate::config;
use crate::pe::PeDoc;
use crate::tui::grid::{CH, CW, Ink, Term, width};
use crate::tui::tabs::{self, tabs};
use crate::tui::theme::pal;
use crate::tui::titlebar::{self, titlebar};
use crate::win;

/// Its title, as Windows knows it. It never changes, so [`win::adopt`]
/// can find the window; what's being called shows in the drawn title bar.
const TITLE: &str = "Call · dlli";

pub fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("dlli-call")
}

/// Draws the window while `v.open`; closing it clears that. `place` is
/// where it was last (from `dlli.toml`) and is kept up to date.
pub fn show(
    ctx: &Context,
    v: &mut CallView,
    doc: Option<&PeDoc>,
    generation: u64,
    demangle: bool,
    place: &mut Option<config::Window>,
) {
    if !v.open {
        return;
    }
    // Where it opens, worked out once: the builder must say the same thing
    // every frame, or egui would move the window back there.
    let made: Option<config::Window> =
        ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(Id::unique("call-made"), || *place));
    let mut builder = ViewportBuilder::default()
        .with_title(TITLE)
        .with_app_id("dlli")
        .with_decorations(false)
        .with_transparent(false)
        .with_taskbar(true)
        .with_inner_size([100.0 * CW, 38.0 * CH])
        .with_min_inner_size([60.0 * CW, 20.0 * CH]);
    if let Some(w) = made {
        builder = builder
            .with_position([w.x as f32, w.y as f32])
            .with_inner_size([w.width as f32, w.height as f32])
            .with_maximized(w.maximized);
    }

    ctx.show_viewport_immediate(viewport_id(), builder, |ui, _| {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let hwnd = ctx.data_mut(|d| {
            let slot = d.get_temp_mut_or_default::<isize>(Id::unique("call-hwnd"));
            if *slot == 0 {
                *slot = win::adopt(TITLE).unwrap_or(0);
            }
            *slot
        });
        if std::mem::take(&mut v.raise) {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }

        let screen = ctx.content_rect();
        ui.painter().rect_filled(screen, 0.0, p.bg);
        let rows = (screen.height() / CH).floor();
        let title_r =
            Rect::from_min_size(screen.min, Vec2::new(screen.width(), titlebar::ROWS * CH));
        let hint_r = Rect::from_min_size(
            Pos2::new(screen.min.x, screen.min.y + (rows - 1.0) * CH),
            Vec2::new(screen.width(), CH),
        );
        let title = match (doc, v.target.as_ref()) {
            (Some(d), Some(t)) => format!("{} — {}", t.res.sig.name, d.file_name),
            (Some(d), None) => d.file_name.clone(),
            (None, _) => String::new(),
        };
        let _ = titlebar::<()>(ui, title_r, hwnd, "Call", &[], &title, false);

        // The tabs under the title bar, then the tab shown.
        let tabs_r = Rect::from_min_size(
            Pos2::new(screen.min.x, title_r.max.y),
            Vec2::new(screen.width(), tabs::ROWS * CH),
        );
        let picked = ctx.input_mut(|i| {
            [Key::Num1, Key::Num2, Key::Num3]
                .into_iter()
                .position(|k| i.consume_key(Modifiers::COMMAND, k))
        });
        // Before the editors see it: TextEdit takes ctrl+w for "delete a word".
        let close_key = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W));
        let was = v.tab;
        if let Some(k) = picked {
            v.tab = k;
        }
        tabs(
            ui,
            tabs_r,
            Id::unique("call-tabs"),
            &["Form", "Declarations", "Script"],
            &mut v.tab,
        );
        if v.tab != was {
            v.save_all();
        }
        let body = Rect::from_min_max(
            Pos2::new(screen.min.x, tabs_r.max.y + CH),
            Pos2::new(screen.max.x, hint_r.min.y),
        );
        if v.tab > 0
            && let Some(d) = doc
        {
            v.sync(d, generation);
        }
        let mut hints = match v.tab {
            1 => decls::ui(ui, body, v, doc),
            2 => script::ui(ui, body, v, doc),
            _ => form::ui(ui, body, v, doc, generation, demangle),
        };
        hints.push(("ctrl+1 2 3", "tabs"));

        // The key hints, on the bar colour like dlli's status bar.
        let term = Term::new(ui.painter().clone());
        term.fill(Rect::from_min_max(hint_r.min, screen.max), p.bg_bar);
        let mut x = hint_r.min.x + CW;
        for (i, (k, d)) in hints.iter().enumerate() {
            if x + (width(k) + width(d) + 4) as f32 * CW > hint_r.max.x {
                break;
            }
            if i > 0 {
                x = term.text(Pos2::new(x, hint_r.min.y), " • ", Ink::new(p.fg_faint));
            }
            x = term.text(Pos2::new(x, hint_r.min.y), k, Ink::new(p.fg_bar));
            x = term.text(Pos2::new(x + CW, hint_r.min.y), d, Ink::new(p.fg_muted));
        }

        let close = close_key || ctx.input(|i| i.viewport().close_requested());
        crate::app::track(&ctx, place);
        if close {
            // A script dies with its window, as one run from a terminal would.
            v.shut("the Call window was closed");
            v.open = false;
            v.pick = None;
            v.edit = None;
            // A new window next time: it opens where this one was, and gets set up again.
            ctx.data_mut(|d| {
                d.remove::<Option<config::Window>>(Id::unique("call-made"));
                d.remove::<isize>(Id::unique("call-hwnd"));
            });
        }
    });
}
