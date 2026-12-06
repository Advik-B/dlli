//! Presence: popups that come and go with motion, though egui is immediate
//! mode and an owner simply stops drawing a popup that closes.
//!
//! A surface calls `keep` with its layer every pass it is drawn. At the end
//! of each pass (`install` hooks it in once, for every viewport) the layer's
//! shapes are copied. A layer kept last pass but not this one has closed: its
//! copy is painted again on a ghost layer of its own for `DURATION_FAST`,
//! fading and sliding out (README: exits are fast, never overshoot, never
//! stagger). The ghost has no `Area`, so it takes no input and clicks go
//! straight through. A layer that comes back drops its ghost.
//!
//! `keep` can also bring a layer in: it fades up and slides from an offset
//! over `DURATION_BASE`, applied to its finished shapes, so a surface needs no
//! motion code of its own.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::emath::TSTransform;
use egui::epaint::{ClippedShape, shape_transform::adjust_colors};
use egui::layers::ShapeIdx;
use egui::{Color32, Context, Id, LayerId, Vec2, ViewportId};

use super::motion::{self, Ease};
use super::tokens;

/// How a layer leaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Exit {
    /// Fades where it is.
    Fade,
    /// Fades as it sinks this many pixels (a dialog, the reverse of its rise).
    Drop(f32),
    /// Fades as it rises this many pixels (a menu, back into its bar).
    Rise(f32),
}

impl Exit {
    fn offset(self) -> Vec2 {
        match self {
            Exit::Fade => Vec2::ZERO,
            Exit::Drop(dy) => Vec2::new(0.0, dy),
            Exit::Rise(dy) => Vec2::new(0.0, -dy),
        }
    }
}

/// How a layer comes and goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Where it comes in from, relative to where it rests. `None`: it
    /// appears at once (its owner animates it, or it shouldn't move).
    pub enter: Option<Vec2>,
    pub enter_ease: Ease,
    /// How long the entrance takes: `DURATION_BASE` unless set.
    pub enter_dur: f32,
    pub exit: Exit,
}

impl Look {
    /// Comes in from nowhere: no entrance of ours.
    pub fn exit(exit: Exit) -> Self {
        Self {
            enter: None,
            enter_ease: Ease::Glide,
            enter_dur: tokens::DURATION_BASE,
            exit,
        }
    }

    /// Fades up as it slides in from `from`.
    pub fn slide(from: Vec2, exit: Exit) -> Self {
        Self {
            enter: Some(from),
            enter_ease: Ease::Glide,
            enter_dur: tokens::DURATION_BASE,
            exit,
        }
    }

    pub fn ease(self, enter_ease: Ease) -> Self {
        Self { enter_ease, ..self }
    }

    /// A quicker entrance, for small surfaces: menus and dropdowns.
    pub fn fast(self) -> Self {
        Self {
            enter_dur: tokens::DURATION_FAST,
            ..self
        }
    }
}

struct Kept {
    look: Look,
    /// The pass it was last kept in.
    pass: u64,
    opened: f64,
    /// Its shapes as of the last pass it was drawn.
    shapes: Arc<Vec<ClippedShape>>,
    /// How far in it was: a ghost leaves from there.
    shown: f32,
}

struct Ghost {
    of: LayerId,
    shapes: Arc<Vec<ClippedShape>>,
    exit: Exit,
    start: f64,
    from: f32,
}

#[derive(Default)]
struct State {
    kept: HashMap<LayerId, Kept>,
    ghosts: Vec<Ghost>,
}

type Shared = Arc<Mutex<State>>;

fn state(ctx: &Context, viewport: ViewportId) -> Shared {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Shared>(Id::unique(("tui-presence", viewport)))
            .clone()
    })
}

/// Hooks presence into every pass of every viewport. Call once.
pub fn install(ctx: &Context) {
    ctx.on_end_pass("tui-presence", Arc::new(|ui| end_pass(ui.ctx())));
}

/// Marks `layer` as drawn this pass, with how it comes and goes.
pub fn keep(ctx: &Context, layer: LayerId, look: Look) {
    let pass = ctx.cumulative_pass_nr();
    let now = ctx.input(|i| i.time);
    let st = state(ctx, ctx.viewport_id());
    let mut st = st.lock().unwrap();
    st.ghosts.retain(|g| g.of != layer);
    match st.kept.get_mut(&layer) {
        Some(k) => {
            k.pass = pass;
            k.look = look;
        }
        None => {
            st.kept.insert(
                layer,
                Kept {
                    look,
                    pass,
                    opened: now,
                    shapes: Arc::default(),
                    shown: 1.0,
                },
            );
        }
    }
}

/// The ghost of `layer`, painted on a layer of its own in the same order.
fn ghost_layer(of: LayerId) -> LayerId {
    LayerId::new(of.order, of.id.with("tui-ghost"))
}

fn faded(shape: &ClippedShape, alpha: f32) -> ClippedShape {
    let mut s = shape.clone();
    if alpha < 1.0 {
        adjust_colors(&mut s.shape, move |c: &mut Color32| {
            if *c != Color32::PLACEHOLDER {
                *c = c.gamma_multiply(alpha);
            }
        });
    }
    s
}

fn end_pass(ctx: &Context) {
    let pass = ctx.cumulative_pass_nr();
    let now = ctx.input(|i| i.time);
    let reduced = motion::reduced(ctx);
    let st = state(ctx, ctx.viewport_id());
    let mut st = st.lock().unwrap();
    let mut busy = false;

    // Layers drawn this pass: copy them, and bring new ones in.
    let mut closed = Vec::new();
    for (&layer, k) in st.kept.iter_mut() {
        if k.pass != pass {
            closed.push(layer);
            continue;
        }
        k.shapes = Arc::new(ctx.graphics(|g| {
            g.get(layer)
                .map(|l| l.all_entries().cloned().collect())
                .unwrap_or_default()
        }));
        k.shown = 1.0;
        let Some(from) = k.look.enter else {
            continue;
        };
        if reduced {
            continue;
        }
        let p = ((now - k.opened) as f32 / (k.look.enter_dur * motion::slow())).clamp(0.0, 1.0);
        if p >= 1.0 {
            continue;
        }
        busy = true;
        let e = k.look.enter_ease.apply(p);
        k.shown = e.clamp(0.0, 1.0);
        let alpha = k.shown;
        let offset = from * (1.0 - e);
        ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            let n = list.next_idx().0;
            for i in 0..n {
                list.mutate_shape(ShapeIdx(i), |s| {
                    *s = faded(s, alpha);
                });
            }
            list.transform_after_rounding(TSTransform::from_translation(offset));
        });
    }

    // Layers that weren't: they closed, so they leave as ghosts.
    for layer in closed {
        let Some(k) = st.kept.remove(&layer) else {
            continue;
        };
        if reduced || k.shapes.is_empty() {
            continue;
        }
        st.ghosts.push(Ghost {
            of: layer,
            shapes: k.shapes,
            exit: k.look.exit,
            start: now,
            from: k.shown,
        });
    }

    st.ghosts.retain(|g| {
        let p = ((now - g.start) as f32 / (tokens::DURATION_FAST * motion::slow())).clamp(0.0, 1.0);
        if p >= 1.0 || reduced {
            return false;
        }
        busy = true;
        let e = Ease::Glide.apply(p);
        let alpha = g.from * (1.0 - e);
        let offset = g.exit.offset() * e;
        let layer = ghost_layer(g.of);
        ctx.graphics_mut(|gr| {
            let list = gr.entry(layer);
            let start = list.next_idx();
            for s in g.shapes.iter() {
                let f = faded(s, alpha);
                let idx = list.add(f.clip_rect, f.shape);
                let t = f.transform_after_tessellation;
                list.mutate_shape(idx, |c| c.transform_after_tessellation = t);
            }
            let end = list.next_idx();
            list.transform_after_rounding_range(start, end, TSTransform::from_translation(offset));
        });
        true
    });

    if busy {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Order, Pos2, Rect, Stroke};

    /// Runs one headless pass at time `t`; `draw` decides whether the popup
    /// is drawn. Returns how many shapes the pass painted: with the popup
    /// shut, those are its ghost's.
    fn pass(ctx: &Context, t: f64, draw: bool) -> usize {
        let layer = LayerId::new(Order::Foreground, Id::unique("popup"));
        let input = egui::RawInput {
            time: Some(t),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            if draw {
                ui.ctx().layer_painter(layer).rect(
                    Rect::from_min_size(Pos2::ZERO, Vec2::splat(10.0)),
                    0.0,
                    Color32::WHITE,
                    Stroke::NONE,
                    egui::StrokeKind::Inside,
                );
                keep(ui.ctx(), layer, Look::exit(Exit::Fade));
            }
        });
        // Headless: nothing takes the font textures.
        out.textures_delta.clear();
        out.shapes.len()
    }

    fn ctx() -> Context {
        let ctx = Context::default();
        install(&ctx);
        ctx
    }

    #[test]
    fn a_closed_layer_leaves_as_a_ghost() {
        let ctx = ctx();
        pass(&ctx, 1.0, true);
        pass(&ctx, 1.016, true);
        // Closed: its ghost is painted this pass and the next few.
        assert!(pass(&ctx, 1.033, false) > 0);
        assert!(pass(&ctx, 1.1, false) > 0);
        // DURATION_FAST later it is gone.
        assert_eq!(
            pass(&ctx, 1.033 + tokens::DURATION_FAST as f64 + 0.01, false),
            0
        );
    }

    #[test]
    fn reopening_drops_the_ghost() {
        let ctx = ctx();
        pass(&ctx, 1.0, true);
        pass(&ctx, 1.016, false);
        pass(&ctx, 1.033, true);
        let st = state(&ctx, ViewportId::ROOT);
        assert!(st.lock().unwrap().ghosts.is_empty());
    }

    #[test]
    fn no_ghosts_with_reduced_motion() {
        let ctx = ctx();
        motion::set_reduced(&ctx, true);
        pass(&ctx, 1.0, true);
        assert_eq!(pass(&ctx, 1.016, false), 0);
    }
}
