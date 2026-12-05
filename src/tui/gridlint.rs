//! GridLint: F12 draws the 9 × 18 grid over everything, to check that text
//! and lines sit on it while building screens.

use egui::{Context, Id, LayerId, Order, Pos2, Stroke};

use super::grid::{CH, CW};
use super::theme::pal;

pub fn overlay(ctx: &Context) {
    let p = pal(ctx);
    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(LayerId::new(Order::Debug, Id::unique("gridlint")));
    let faint = Stroke::new(1.0, p.error.gamma_multiply(0.18));
    let strong = Stroke::new(1.0, p.error.gamma_multiply(0.4));
    let mut x = 0.0;
    let mut i = 0;
    while x <= screen.max.x {
        painter.vline(
            x,
            screen.y_range(),
            if i % 10 == 0 { strong } else { faint },
        );
        x += CW;
        i += 1;
    }
    let mut y = 0.0;
    let mut j = 0;
    while y <= screen.max.y {
        painter.hline(screen.x_range(), y, if j % 5 == 0 { strong } else { faint });
        y += CH;
        j += 1;
    }
    let label = format!(
        "{} × {} cells",
        (screen.width() / CW) as i32,
        (screen.height() / CH) as i32
    );
    painter.text(
        Pos2::new(screen.max.x - 4.0, screen.max.y - 4.0),
        egui::Align2::RIGHT_BOTTOM,
        label,
        egui::FontId::new(super::grid::FINE_SIZE, super::fonts::Face::Body.family()),
        p.error,
    );
}
