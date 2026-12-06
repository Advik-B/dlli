//! The window's own title bar: the `>` mark, the app name, the menus, the open
//! file in the middle and `─ □ ×` at the right, all on `bg-bar`.
//!
//! On Windows the empty cells and the `□` button are handed to the OS through
//! [`crate::win`] so dragging, Snap Layouts and edge snapping stay native.

use egui::{Color32, Id, Pos2, Rect, Sense, Ui, Vec2, ViewportCommand};

use super::grid::{CH, CW, Ink, Term, truncate, width};
use super::menubar::{Menu, menubar};
use super::motion::{self, Ease};
use super::theme::pal;
use super::tokens;
use crate::win;

pub struct TitleOut<A> {
    pub action: Option<A>,
}

/// How tall the bar is, in rows. Two rows is about a native caption's height.
pub const ROWS: f32 = 2.0;

const BUTTON_COLS: f32 = 5.0;

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Min,
    Max,
    Close,
}

/// The bar of the window `hwnd` (from [`win::main_window`] or [`win::adopt`];
/// 0 if it has none, and then dragging goes through egui). `name` follows the
/// `>` mark.
pub fn titlebar<A: Clone>(
    ui: &mut Ui,
    rect: Rect,
    hwnd: isize,
    name: &str,
    menus: &[Menu<A>],
    title: &str,
    // Off while a dialog owns the keyboard: Alt+letter and F10 stay shut.
    keys: bool,
) -> TitleOut<A> {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let id = Id::unique(("titlebar", hwnd));
    let native = win::NATIVE && hwnd != 0;
    let (maximized, focused) = ctx.input(|i| {
        (
            i.viewport().maximized.unwrap_or(false),
            i.viewport().focused.unwrap_or(true),
        )
    });
    let term = Term::new(ui.painter().clone());
    term.fill(rect, p.bg_bar);

    // Empty title-bar cells: drag and double-click (non-Windows fallback; Windows does it natively).
    let caption = ui.interact(rect, id.with("caption"), Sense::click_and_drag());
    if !native {
        if caption.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if caption.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
    }

    // Text sits in the middle row. No cursor after the prompt: nothing here takes typing.
    let ty = rect.center().y - CH / 2.0;
    let mut x = rect.min.x + CW;
    x = term.text(Pos2::new(x, ty), ">", Ink::new(p.highlight).bold());
    x += CW;
    x = term.text(Pos2::new(x, ty), name, Ink::new(p.fg_bar).bold());
    x += CW;

    let bar = menubar(ui, id.with("menus"), x, rect, menus, keys);
    let menus_end = bar.title_rects.last().map_or(x, |r| r.max.x);

    // Window buttons.
    let bw = BUTTON_COLS * CW;
    let close_r = Rect::from_min_size(
        Pos2::new(rect.max.x - bw, rect.min.y),
        Vec2::new(bw, rect.height()),
    );
    let max_r = close_r.translate(Vec2::new(-bw, 0.0));
    let min_r = max_r.translate(Vec2::new(-bw, 0.0));

    // The file name, centred in what's left.
    let room_l = menus_end + 2.0 * CW;
    let room_r = min_r.min.x - 2.0 * CW;
    if room_r > room_l {
        let cols = ((room_r - room_l) / CW) as usize;
        let t = truncate(title, cols);
        let mid = ((rect.center().x - width(&t) as f32 * CW / 2.0) / CW).round() * CW;
        let tx = mid.clamp(room_l, room_r - width(&t) as f32 * CW);
        term.text(
            Pos2::new(tx, ty),
            &t,
            Ink::new(if focused { p.fg_bar } else { p.fg_muted }),
        );
    }

    for (r, which) in [(min_r, Btn::Min), (max_r, Btn::Max), (close_r, Btn::Close)] {
        let resp = ui.interact(r, id.with(("btn", which as u8)), Sense::click());
        let native_max = native && which == Btn::Max;
        let hovered = if native_max {
            win::max_hovered(hwnd)
        } else {
            resp.hovered()
        };
        let pressed = if native_max {
            win::max_pressed(hwnd)
        } else {
            resp.is_pointer_button_down_on()
        };
        let (bg, fg) = match (which, hovered || pressed) {
            (Btn::Close, true) => (p.error, p.on_highlight),
            (_, true) => (p.bg_raised, p.fg),
            _ => (Color32::TRANSPARENT, p.fg_bar),
        };
        // Eased, as Windows does: the close button warms to red.
        let bg = motion::tween(
            ui.ctx(),
            id.with(("btn-bg", which as u8)),
            bg,
            tokens::DURATION_FAST,
            Ease::Glide,
        );
        let fg = motion::tween(
            ui.ctx(),
            id.with(("btn-fg", which as u8)),
            fg,
            tokens::DURATION_FAST,
            Ease::Glide,
        );
        term.fill(r, bg);
        let glyph = match which {
            Btn::Min => "─",
            Btn::Max if maximized => "❐",
            Btn::Max => "□",
            Btn::Close => "×",
        };
        term.text(Pos2::new(r.min.x + 2.0 * CW, ty), glyph, Ink::new(fg));
        if resp.clicked() {
            match which {
                Btn::Min => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                Btn::Max if !native => {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized))
                }
                Btn::Max => {}
                Btn::Close => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }

    // Tell the window procedure what is caption and what is a button, in physical pixels.
    let ppp = ctx.pixels_per_point();
    let phys = |r: Rect| {
        Rect::from_min_max(
            (r.min.to_vec2() * ppp).to_pos2(),
            (r.max.to_vec2() * ppp).to_pos2(),
        )
    };
    let mut no_drag: Vec<Rect> = bar.title_rects.iter().copied().map(phys).collect();
    no_drag.push(phys(min_r));
    no_drag.push(phys(close_r));
    // While a menu is open the whole row belongs to us, so clicks close it.
    if bar.open {
        no_drag.push(phys(rect));
    }
    win::publish(
        hwnd,
        win::Hits {
            caption: phys(rect),
            max_button: phys(max_r),
            no_drag,
        },
    );
    win::set_border(hwnd, if focused { p.accent } else { p.border });

    TitleOut { action: bar.action }
}
