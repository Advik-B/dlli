//! Motion: the easing tokens as real curves, tweens kept in egui's memory,
//! and the "since it appeared" clocks that reveals, staggers and typewriters run on.

use egui::{Color32, Context, Id, Pos2, Rect};

use super::theme::mix;
use super::tokens;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Glide,
    Snap,
    InOut,
    /// `steps(1, end)`: nothing, then everything.
    Terminal,
    Linear,
}

impl Ease {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Glide => bezier(tokens::EASE_GLIDE, t),
            Ease::Snap => bezier(tokens::EASE_SNAP, t),
            Ease::InOut => bezier(tokens::EASE_IN_OUT, t),
            Ease::Terminal => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Ease::Linear => t,
        }
    }
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at progress `t`.
pub fn bezier([x1, y1, x2, y2]: [f32; 4], t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let curve = |a: f32, b: f32, s: f32| {
        let u = 1.0 - s;
        3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
    };
    // x(s) is monotonic for valid CSS curves, so bisection always finds s.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if curve(x1, x2, mid) < t {
            lo = mid
        } else {
            hi = mid
        }
    }
    curve(y1, y2, (lo + hi) / 2.0)
}

// ---------------------------------------------------------------------------

fn reduced_id() -> Id {
    Id::unique("tui-reduced-motion")
}

pub fn reduced(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(reduced_id())).unwrap_or(false)
}

pub fn set_reduced(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(reduced_id(), on));
    // egui's own motion too: collapsing and scroll animation, and the
    // text cursor's blink.
    ctx.all_styles_mut(|s| {
        s.animation_time = if on { 0.0 } else { tokens::DURATION_FAST };
        s.visuals.text_cursor.blink = !on;
    });
}

fn now(ctx: &Context) -> f64 {
    ctx.input(|i| i.time)
}

/// Things that can be tweened.
pub trait Lerp: Copy + PartialEq + Send + Sync + 'static {
    fn lerp(a: Self, b: Self, t: f32) -> Self;
}
impl Lerp for f32 {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        a + (b - a) * t
    }
}
impl Lerp for Pos2 {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        a + (b - a) * t
    }
}
impl Lerp for Rect {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        Rect::from_min_max(
            <Pos2 as Lerp>::lerp(a.min, b.min, t),
            <Pos2 as Lerp>::lerp(a.max, b.max, t),
        )
    }
}
impl Lerp for Color32 {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        mix(a, b, t)
    }
}

#[derive(Clone, Copy)]
struct Tween<T> {
    from: T,
    to: T,
    start: f64,
}

/// Moves towards `target` over `dur` seconds with `ease`; restarts from the
/// current value whenever the target changes. The first call jumps straight there.
pub fn tween<T: Lerp>(ctx: &Context, id: Id, target: T, dur: f32, ease: Ease) -> T {
    let t_now = now(ctx);
    let state: Option<Tween<T>> = ctx.data(|d| d.get_temp(id));
    let Some(mut s) = state else {
        ctx.data_mut(|d| {
            d.insert_temp(
                id,
                Tween {
                    from: target,
                    to: target,
                    start: t_now,
                },
            )
        });
        return target;
    };
    if reduced(ctx) || dur <= 0.0 {
        if s.to != target || s.from != target {
            ctx.data_mut(|d| {
                d.insert_temp(
                    id,
                    Tween {
                        from: target,
                        to: target,
                        start: t_now,
                    },
                )
            });
        }
        return target;
    }

    let progress = |s: &Tween<T>| ((t_now - s.start) as f32 / dur).clamp(0.0, 1.0);
    if s.to != target {
        let cur = T::lerp(s.from, s.to, ease.apply(progress(&s)));
        s = Tween {
            from: cur,
            to: target,
            start: t_now,
        };
        ctx.data_mut(|d| d.insert_temp(id, s));
    }
    let p = progress(&s);
    if p < 1.0 {
        ctx.request_repaint();
    }
    T::lerp(s.from, s.to, ease.apply(p))
}

/// Puts the tween at `id` straight at `value`, so the next `tween` towards
/// it doesn't glide (a dragged scroll thumb follows the pointer).
pub fn jump<T: Lerp>(ctx: &Context, id: Id, value: T) {
    let start = now(ctx);
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            Tween {
                from: value,
                to: value,
                start,
            },
        )
    });
}

/// Like `tween` but starting from `from` the first time it is seen,
/// so something can glide in on first show.
pub fn tween_from<T: Lerp>(ctx: &Context, id: Id, from: T, target: T, dur: f32, ease: Ease) -> T {
    let seen: Option<Tween<T>> = ctx.data(|d| d.get_temp(id));
    if seen.is_none() && !reduced(ctx) {
        ctx.data_mut(|d| {
            d.insert_temp(
                id,
                Tween {
                    from,
                    to: target,
                    start: now(ctx),
                },
            )
        });
    }
    tween(ctx, id, target, dur, ease)
}

// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Appear {
    key: u64,
    /// When its animation started; long ago when it was skipped.
    at: f64,
    /// When the key last changed.
    changed: f64,
}

/// Changes closer together than this are someone skimming: an arrow key held
/// down, or tapped fast. Windows waits at least this long before a held key
/// repeats, so a single press still animates.
pub const SKIM: f64 = 0.25;

/// Seconds since `id` first appeared with this `key`. A new key restarts the clock
/// (e.g. the loaded file changed, so its rows stagger in again), unless it
/// came hard on the heels of the last one: then it shows at once, finished,
/// or a held key would only ever show things halfway in.
pub fn since(ctx: &Context, id: Id, key: u64) -> f32 {
    let t = now(ctx);
    let a: Option<Appear> = ctx.data(|d| d.get_temp(id));
    match a {
        Some(a) if a.key == key => (t - a.at) as f32,
        prev => {
            let skimming = prev.is_some_and(|a| t - a.changed < SKIM);
            let at = if skimming { t - 3600.0 } else { t };
            ctx.data_mut(|d| {
                d.insert_temp(
                    id,
                    Appear {
                        key,
                        at,
                        changed: t,
                    },
                )
            });
            (t - at) as f32
        }
    }
}

/// Progress 0..=1 of something that started `delay` seconds into `elapsed`.
/// Keeps repainting until it is done. Reduced motion is always 1.
pub fn progress(ctx: &Context, elapsed: f32, delay: f32, dur: f32, ease: Ease) -> f32 {
    if reduced(ctx) {
        return 1.0;
    }
    let p = ((elapsed - delay) / dur).clamp(0.0, 1.0);
    if p < 1.0 {
        ctx.request_repaint();
    }
    ease.apply(p)
}

/// Stagger delay for row `i` of a list: 40ms apart for the first twelve, then the rest together.
pub fn stagger_delay(i: usize, step: f32) -> f32 {
    i.min(12) as f32 * step
}

pub const STAGGER_LIST: f32 = 0.040;
pub const STAGGER_TREE: f32 = 0.045;

/// How many characters a typewriter shows after `elapsed` seconds.
pub fn typed(ctx: &Context, elapsed: f32, delay: f32, len: usize) -> usize {
    if reduced(ctx) {
        return len;
    }
    let n = (((elapsed - delay) / tokens::DURATION_TYPE).max(0.0)) as usize;
    if n < len {
        ctx.request_repaint();
    }
    n.min(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skimming_skips_the_animation() {
        let ctx = Context::default();
        let id = Id::unique("appear");
        // `since` for `key`, in a frame at time `t`.
        let at = |t: f64, key: u64| {
            let mut out = 0.0;
            let input = egui::RawInput {
                time: Some(t),
                ..Default::default()
            };
            // A headless frame: nothing takes its font textures.
            ctx.run_ui(input, |ui| out = since(ui.ctx(), id, key))
                .textures_delta
                .clear();
            out
        };
        // A first look, and a change after a pause, animate from the start.
        assert_eq!(at(10.0, 1), 0.0);
        assert!((at(10.1, 1) - 0.1).abs() < 1e-3);
        assert_eq!(at(11.0, 2), 0.0);
        // A held key repeats every few dozen ms: shown at once, finished.
        assert!(at(11.03, 3) > 60.0);
        assert!(at(11.06, 4) > 60.0);
        // Let go, then a single press: it animates again.
        assert_eq!(at(12.0, 5), 0.0);
    }

    #[test]
    fn curves_hit_their_ends() {
        for e in [Ease::Glide, Ease::Snap, Ease::InOut, Ease::Linear] {
            assert!(e.apply(0.0).abs() < 1e-4);
            assert!((e.apply(1.0) - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn snap_overshoots() {
        let peak = (1..100)
            .map(|i| Ease::Snap.apply(i as f32 / 100.0))
            .fold(0.0, f32::max);
        assert!(peak > 1.01, "peak {peak}");
        let glide = (1..100)
            .map(|i| Ease::Glide.apply(i as f32 / 100.0))
            .fold(0.0, f32::max);
        assert!(glide <= 1.0001);
    }

    #[test]
    fn terminal_is_a_step() {
        assert_eq!(Ease::Terminal.apply(0.99), 0.0);
        assert_eq!(Ease::Terminal.apply(1.0), 1.0);
    }

    #[test]
    fn stagger_caps_at_twelve() {
        assert_eq!(stagger_delay(30, 0.04), stagger_delay(12, 0.04));
    }
}
