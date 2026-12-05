//! Dark, Light and Phosphor, applied to egui's own visuals too.

use egui::{Color32, Context, CornerRadius, FontId, Id, Margin, Shadow, Stroke, TextStyle, Vec2};
use serde::{Deserialize, Serialize};

use super::fonts::Face;
use super::grid::{CH, CW, FINE_SIZE, FONT_SIZE, STROKE_LIGHT};
use super::tokens::{self, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Phosphor,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::Dark, Theme::Light, Theme::Phosphor];

    pub fn palette(self) -> Palette {
        match self {
            Theme::Dark => tokens::DARK,
            Theme::Light => tokens::LIGHT,
            Theme::Phosphor => tokens::PHOSPHOR,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Theme::Dark => "Dark",
            Theme::Light => "Light",
            Theme::Phosphor => "Phosphor",
        }
    }
}

fn palette_id() -> Id {
    Id::unique("tui-palette")
}
fn theme_id() -> Id {
    Id::unique("tui-theme")
}

/// The palette of the current theme.
pub fn pal(ctx: &Context) -> Palette {
    ctx.data(|d| d.get_temp(palette_id()))
        .unwrap_or(tokens::DARK)
}

pub fn current(ctx: &Context) -> Theme {
    ctx.data(|d| d.get_temp(theme_id())).unwrap_or_default()
}

/// Makes `theme` current for both our widgets and egui's built-in ones.
pub fn apply(ctx: &Context, theme: Theme) {
    let p = theme.palette();
    ctx.data_mut(|d| {
        d.insert_temp(palette_id(), p);
        d.insert_temp(theme_id(), theme);
    });

    let dark = theme != Theme::Light;
    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.all_styles_mut(|style| {
        let body = FontId::new(FONT_SIZE, Face::Body.family());
        style.text_styles = [
            (
                TextStyle::Small,
                FontId::new(FINE_SIZE, Face::Body.family()),
            ),
            (TextStyle::Body, body.clone()),
            (TextStyle::Monospace, body.clone()),
            (TextStyle::Button, body.clone()),
            (
                TextStyle::Heading,
                FontId::new(FONT_SIZE, Face::Bold.family()),
            ),
        ]
        .into();

        let s = &mut style.spacing;
        s.item_spacing = Vec2::ZERO;
        s.button_padding = Vec2::new(CW, 0.0);
        s.interact_size = Vec2::new(CW * 2.0, CH);
        s.window_margin = Margin::symmetric(CW as i8, 0);
        s.menu_margin = Margin::same(0);
        s.indent = CW * 2.0;
        s.text_edit_width = CW * 30.0;
        s.scroll.bar_width = CW / 3.0;
        s.scroll.floating = true;

        style.animation_time = tokens::DURATION_FAST;

        let v = &mut style.visuals;
        v.dark_mode = dark;
        v.override_text_color = Some(p.fg);
        v.weak_text_color = Some(p.fg_muted);
        v.hyperlink_color = p.info;
        v.faint_bg_color = p.bg_raised;
        v.extreme_bg_color = p.bg;
        v.text_edit_bg_color = Some(p.bg);
        v.code.bg_color = p.bg_raised;
        v.warn_fg_color = p.warning;
        v.error_fg_color = p.error;
        v.panel_fill = p.bg;
        v.window_fill = p.bg;
        v.window_stroke = Stroke::new(STROKE_LIGHT, p.accent);
        v.window_corner_radius = CornerRadius::same(9);
        v.menu_corner_radius = CornerRadius::same(9);
        v.window_shadow = Shadow {
            offset: [9, 18],
            blur: 0,
            spread: 0,
            color: p.shadow_overlay,
        };
        v.popup_shadow = v.window_shadow;
        v.selection.bg_fill = p.selection_bg;
        v.selection.stroke = Stroke::new(1.0, p.selection_fg);
        v.text_cursor.stroke = Stroke::new(2.0, p.success);
        v.text_cursor.on_duration = tokens::DURATION_BLINK / 2.0;
        v.text_cursor.off_duration = tokens::DURATION_BLINK / 2.0;
        v.indent_has_left_vline = true;

        let w = &mut v.widgets;
        for (wv, fill, fg) in [
            (&mut w.noninteractive, p.bg, p.fg),
            (&mut w.inactive, p.bg_control, p.fg),
            (&mut w.hovered, p.bg_raised, p.fg),
            (&mut w.active, p.highlight, p.on_highlight),
            (&mut w.open, p.bg_raised, p.fg),
        ] {
            wv.bg_fill = fill;
            wv.weak_bg_fill = fill;
            wv.bg_stroke = Stroke::new(STROKE_LIGHT, p.border);
            wv.fg_stroke = Stroke::new(STROKE_LIGHT, fg);
            wv.corner_radius = CornerRadius::ZERO;
            wv.expansion = 0.0;
        }
        w.noninteractive.bg_stroke = Stroke::new(STROKE_LIGHT, p.border);
        w.hovered.bg_stroke = Stroke::new(STROKE_LIGHT, p.accent);
    });
    // A theme change rebuilds the style: keep reduced motion in it.
    super::motion::set_reduced(ctx, super::motion::reduced(ctx));
}

/// Mixes two colours; `t` = 0 gives `a`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}
