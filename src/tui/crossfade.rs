//! The theme cross-fade. Lerping the palette would mean laying text out
//! again every frame, since galleys (the editor's, the cards', the guide's)
//! bake their colours in. Instead `switch` asks every window for a
//! screenshot of its last frame in the old theme, applies the new theme once
//! they're in, and paints each window's shot over it, fading out over
//! `DURATION_SLOW`.
//!
//! The shots come back after the frame is painted, so the switch waits for
//! them, at most `WAIT`: a window whose shot is late just changes at once.
//! Under reduced motion the theme changes at once everywhere.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Mutex};

use egui::{
    Color32, ColorImage, Context, Id, LayerId, Order, Rect, TextureHandle, TextureOptions,
    ViewportId, pos2,
};

use super::motion::{self, Ease};
use super::theme::{self, Theme};
use super::tokens;

/// How long a switch waits for the screenshots.
const WAIT: f64 = 0.15;

#[derive(Default)]
struct Shot {
    image: Option<Arc<ColorImage>>,
    tex: Option<TextureHandle>,
    /// When it started fading: set once the new theme is on.
    start: Option<f64>,
}

#[derive(Default)]
struct Fade {
    /// The theme to switch to once the shots are in.
    want: Option<Theme>,
    asked: f64,
    shots: HashMap<ViewportId, Shot>,
}

type Shared = Arc<Mutex<Fade>>;

fn state(ctx: &Context) -> Shared {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Shared>(Id::unique("tui-crossfade"))
            .clone()
    })
}

/// Hooks the cross-fade into every pass of every viewport. Call once.
pub fn install(ctx: &Context) {
    ctx.on_end_pass("tui-crossfade", Arc::new(|ui| end_pass(ui.ctx())));
}

/// Changes the theme to `to`, cross-fading every window.
pub fn switch(ctx: &Context, to: Theme) {
    if motion::reduced(ctx) || theme::current(ctx) == to {
        theme::apply(ctx, to);
        return;
    }
    let st = state(ctx);
    let mut st = st.lock().unwrap();
    st.want = Some(to);
    st.asked = ctx.input(|i| i.time);
    st.shots.clear();
    ctx.request_repaint();
}

fn end_pass(ctx: &Context) {
    let shared = state(ctx);
    let mut st = shared.lock().unwrap();
    let vid = ctx.viewport_id();
    let now = ctx.input(|i| i.time);

    if let Some(want) = st.want {
        if motion::reduced(ctx) {
            st.want = None;
            st.shots.clear();
            theme::apply(ctx, want);
            return;
        }
        // This window's last frame in the old theme: what this pass paints.
        if let Entry::Vacant(e) = st.shots.entry(vid) {
            e.insert(Shot::default());
            let back = shared.clone();
            let repaint = ctx.clone();
            ctx.request_screenshot(move |image| {
                if let Some(s) = back.lock().unwrap().shots.get_mut(&vid) {
                    s.image = Some(image);
                }
                repaint.request_repaint();
            });
        }
        // The main window decides, once every window's shot is in.
        if vid == ViewportId::ROOT {
            let ready = st.shots.values().all(|s| s.image.is_some());
            if ready || now - st.asked > WAIT {
                st.want = None;
                st.shots.retain(|_, s| s.image.is_some());
                for s in st.shots.values_mut() {
                    s.start = Some(now);
                }
                theme::apply(ctx, want);
            }
        }
        ctx.request_repaint();
        return;
    }

    let Some(shot) = st.shots.get_mut(&vid) else {
        return;
    };
    let (Some(start), Some(image)) = (shot.start, shot.image.clone()) else {
        return;
    };
    let p = ((now - start) as f32 / (tokens::DURATION_SLOW * motion::slow())).clamp(0.0, 1.0);
    if p >= 1.0 {
        st.shots.remove(&vid);
        return;
    }
    let tex = shot
        .tex
        .get_or_insert_with(|| ctx.load_texture("tui-crossfade", image, TextureOptions::LINEAR));
    let alpha = 1.0 - Ease::InOut.apply(p);
    let screen = ctx.content_rect();
    ctx.layer_painter(LayerId::new(Order::Debug, Id::unique("tui-crossfade")))
        .image(
            tex.id(),
            screen,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE.gamma_multiply(alpha),
        );
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(ctx: &Context, t: f64) {
        let input = egui::RawInput {
            time: Some(t),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |_| {});
        out.textures_delta.clear();
    }

    fn ctx() -> Context {
        let ctx = Context::default();
        install(&ctx);
        theme::apply(&ctx, Theme::Dark);
        pass(&ctx, 1.0);
        ctx
    }

    #[test]
    fn a_shot_that_never_comes_only_delays_the_switch() {
        // Headless, no screenshot ever comes back.
        let ctx = ctx();
        switch(&ctx, Theme::Light);
        pass(&ctx, 1.016);
        assert_eq!(theme::current(&ctx), Theme::Dark);
        pass(&ctx, 1.016 + WAIT + 0.01);
        assert_eq!(theme::current(&ctx), Theme::Light);
    }

    #[test]
    fn reduced_motion_switches_at_once() {
        let ctx = ctx();
        motion::set_reduced(&ctx, true);
        switch(&ctx, Theme::Phosphor);
        assert_eq!(theme::current(&ctx), Theme::Phosphor);
    }
}
