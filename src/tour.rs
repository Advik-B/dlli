//! The first-run tour: a few steps, each outlining part of the window with
//! a card that says what it's for. It shows once (`tour_done` in
//! dlli.toml), and again from Help › Tour.

use egui::{
    Area, Context, CornerRadius, Id, Key, LayerId, Modifiers, Order, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};

use crate::tui::grid::{CH, CW, Ink, RADIUS_OVERLAY, STROKE_HEAVY, STROKE_LIGHT, Term, width};
use crate::tui::motion::{self, Ease};
use crate::tui::presence::{self, Exit, Look};
use crate::tui::theme::pal;
use crate::tui::tokens;
use crate::tui::widgets::button;

/// The parts of the window a step can point at, where they are this frame.
pub struct Areas {
    /// The centre panel.
    pub center: Option<Rect>,
    /// Structure, on the left.
    pub left: Option<Rect>,
    /// The bottom panels.
    pub bottom: Option<Rect>,
    /// The title bar with the menus.
    pub top: Rect,
    /// The status bar and the key help.
    pub status: Rect,
}

#[derive(Clone, Copy)]
enum Target {
    Center,
    Left,
    Top,
    Bottom,
    Status,
}

struct Step {
    target: Target,
    title: &'static str,
    text: &'static [&'static str],
}

const STEPS: [Step; 5] = [
    Step {
        target: Target::Center,
        title: "Open a file",
        text: &[
            "Drop a DLL or EXE here, or press ctrl+o.",
            "dlli only reads it: nothing in it runs",
            "until you call it.",
        ],
    },
    Step {
        target: Target::Left,
        title: "See what's in it",
        text: &[
            "Structure lists the parts of the file.",
            "Pick one to show its panel; alt+1 to",
            "alt+7 bring panels to the front.",
        ],
    },
    Step {
        target: Target::Top,
        title: "Find anything",
        text: &[
            "ctrl+shift+f searches exports, imports,",
            "strings, sections, resources and headers",
            "at once. ctrl+k finds any command.",
        ],
    },
    Step {
        target: Target::Bottom,
        title: "Arrange the panels",
        text: &[
            "Drag a tab to another edge, or out of",
            "the dock to float it. F6 goes from one",
            "panel to the next.",
        ],
    },
    Step {
        target: Target::Status,
        title: "Call it",
        text: &[
            "alt+8 opens the Call window. Pick an",
            "export, fill in its arguments, run it.",
            "Its C declarations come written, with",
            "docs where there are any, and LuaJIT",
            "scripts it. ? shows or hides the keys.",
        ],
    },
];

pub const LEN: usize = STEPS.len();

/// What the person did with the tour this frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Out {
    Stay,
    Next,
    Back,
    /// Done, or skipped.
    Close,
}

const COLS: usize = 46;

/// Draws step `k` over the window: the rest dimmed, its part outlined, and
/// a card beside it. enter or → goes on, ← back, esc skips the rest.
pub fn show(ctx: &Context, k: usize, areas: &Areas) -> Out {
    let p = pal(ctx);
    let screen = ctx.content_rect();
    let step = &STEPS[k.min(LEN - 1)];
    let goal = match step.target {
        Target::Center => areas.center,
        Target::Left => areas.left,
        Target::Bottom => areas.bottom,
        Target::Top => Some(areas.top),
        Target::Status => Some(areas.status),
    }
    // A part that isn't on screen: the card stands in the middle.
    .unwrap_or_else(|| Rect::from_center_size(screen.center(), Vec2::ZERO))
    .intersect(screen);
    // The ring springs from part to part (the tour is a moment, so Snap).
    let target = motion::tween(
        ctx,
        Id::unique("tour-ring"),
        goal,
        tokens::DURATION_BASE,
        Ease::Snap,
    );

    // Everything but the part is washed out (`veil`), and nothing under it takes
    // a click. The part keeps full contrast and a `highlight` ring with a glow, so
    // it reads apart from the `accent` border of a focused panel.
    let shade_layer = LayerId::new(Order::Foreground, Id::unique("tour-shade"));
    // The veil fades in and out.
    presence::keep(ctx, shade_layer, Look::slide(Vec2::ZERO, Exit::Fade));
    let shade = Term::new(ctx.layer_painter(shade_layer));
    for r in [
        Rect::from_min_max(screen.min, Pos2::new(screen.max.x, target.min.y)),
        Rect::from_min_max(Pos2::new(screen.min.x, target.max.y), screen.max),
        Rect::from_min_max(
            Pos2::new(screen.min.x, target.min.y),
            Pos2::new(target.min.x, target.max.y),
        ),
        Rect::from_min_max(
            Pos2::new(target.max.x, target.min.y),
            Pos2::new(screen.max.x, target.max.y),
        ),
    ] {
        if r.is_positive() {
            shade.painter.rect_filled(r, 0.0, p.veil);
        }
    }
    if target.is_positive() {
        let radius = CornerRadius::same(RADIUS_OVERLAY as u8);
        // The glow: fainter rings further out. Where the part meets the window's
        // edge (the title and status bars) the ring goes inside it, with no glow:
        // the bars are too thin for one.
        let edge = target.min.y <= screen.min.y + 1.0 || target.max.y >= screen.max.y - 1.0;
        let kind = if edge {
            StrokeKind::Inside
        } else {
            StrokeKind::Outside
        };
        if !edge {
            for (i, a) in [0.30, 0.18, 0.09, 0.04].into_iter().enumerate() {
                shade.painter.rect_stroke(
                    target.expand((i as f32 + 1.0) * 3.0),
                    radius,
                    Stroke::new(3.0, p.highlight.gamma_multiply(a)),
                    kind,
                );
            }
        }
        shade
            .painter
            .rect_stroke(target, radius, Stroke::new(STROKE_HEAVY, p.highlight), kind);
    }
    Area::new(Id::unique("tour-block"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.allocate_rect(screen, Sense::click());
        });

    // The card: beside the part if there's room, else below or above it.
    let rows = step.text.len() + 6;
    let size = Vec2::new(COLS as f32 * CW, rows as f32 * CH);
    let room_right = screen.max.x - goal.max.x;
    let room_left = goal.min.x - screen.min.x;
    let mut at = if room_right >= size.x + 2.0 * CW {
        Pos2::new(goal.max.x + 2.0 * CW, goal.min.y)
    } else if room_left >= size.x + 2.0 * CW {
        Pos2::new(goal.min.x - 2.0 * CW - size.x, goal.min.y)
    } else if screen.max.y - goal.max.y >= size.y + CH {
        Pos2::new(goal.min.x, goal.max.y + CH)
    } else {
        Pos2::new(goal.min.x, goal.min.y - CH - size.y)
    };
    at.x = at.x.clamp(
        screen.min.x + CW,
        (screen.max.x - size.x - CW).max(screen.min.x),
    );
    at.y = at.y.clamp(
        screen.min.y + CH,
        (screen.max.y - size.y - CH).max(screen.min.y),
    );
    // The card follows it.
    let at = motion::tween(
        ctx,
        Id::unique("tour-card-at"),
        at,
        tokens::DURATION_BASE,
        Ease::Snap,
    );
    let card = Rect::from_min_size(at, size);

    let mut out = Out::Stay;
    presence::keep(
        ctx,
        LayerId::new(Order::Tooltip, Id::unique("tour-card")),
        Look::slide(Vec2::new(0.0, 6.0), Exit::Fade).ease(Ease::Snap),
    );
    Area::new(Id::unique("tour-card"))
        .order(Order::Tooltip)
        .fixed_pos(card.min)
        .show(ctx, |ui| {
            let t = Term::new(ui.painter().clone());
            let radius = CornerRadius::same(RADIUS_OVERLAY as u8);
            t.painter.rect_filled(
                card.translate(Vec2::new(3.0, 4.0)),
                radius,
                p.shadow_overlay,
            );
            t.painter.rect(
                card,
                radius,
                p.bg_raised,
                Stroke::new(STROKE_LIGHT, p.highlight),
                StrokeKind::Inside,
            );
            let x = card.min.x + 2.0 * CW;
            let mut y = card.min.y + CH;
            let count = format!("{} of {LEN}", k + 1);
            t.text(Pos2::new(x, y), step.title, Ink::new(p.highlight).bold());
            t.text(
                Pos2::new(card.max.x - (width(&count) + 2) as f32 * CW, y),
                &count,
                Ink::new(p.fg_muted),
            );
            y += 2.0 * CH;
            for line in step.text {
                t.text(Pos2::new(x, y), line, Ink::new(p.fg));
                y += CH;
            }
            y += CH;
            let last = k + 1 >= LEN;
            let next = button(
                ui,
                Pos2::new(x, y),
                if last { "Done" } else { "Next" },
                true,
            );
            let mut bx = next.rect.max.x + CW;
            if k > 0 {
                let back = button(ui, Pos2::new(bx, y), "Back", false);
                bx = back.rect.max.x + CW;
                if back.clicked() {
                    out = Out::Back;
                }
            }
            if !last {
                let skip = button(ui, Pos2::new(bx, y), "Skip", false);
                if skip.clicked() {
                    out = Out::Close;
                }
            }
            if next.clicked() {
                out = Out::Next;
            }
        });

    let (next, back, close) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Enter)
                || i.consume_key(Modifiers::NONE, Key::ArrowRight),
            i.consume_key(Modifiers::NONE, Key::ArrowLeft),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    if close {
        out = Out::Close;
    } else if next {
        out = Out::Next;
    } else if back && k > 0 {
        out = Out::Back;
    }
    out
}
