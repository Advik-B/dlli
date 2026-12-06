//! TextInput: a `> ` prompt in `highlight`, then the value on the grid. No box around it.

use std::sync::Arc;

use egui::{
    Frame, Id, Key, Margin, Pos2, Rect, Response, TextBuffer, Ui, UiBuilder, text::LayoutJob,
};

use super::grid::{CH, CW, Ink, Term};
use super::motion::{self, Ease};
use super::theme::pal;
use super::tokens;

pub struct InputOut {
    pub response: Response,
    pub changed: bool,
    /// Enter pressed while focused.
    pub submitted: bool,
    /// Escape pressed while focused.
    pub cancelled: bool,
}

/// A one-row input. `focus` asks for keyboard focus this frame.
pub fn input(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    value: &mut String,
    placeholder: &str,
    prompt: &str,
    focus: bool,
) -> InputOut {
    let p = pal(ui.ctx());
    let term = Term::new(ui.painter_at(rect));
    let x = term.text(rect.min, prompt, Ink::new(p.highlight));
    let field = Rect::from_min_max(
        Pos2::new(x, rect.min.y),
        Pos2::new(rect.max.x, rect.min.y + CH),
    );

    let fg = p.fg;
    let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, _wrap: f32| -> Arc<egui::Galley> {
        let mut job = LayoutJob::default();
        job.append(buf.as_str(), 0.0, Ink::new(fg).format(1.0));
        ui.fonts_mut(|f| f.layout_job(job))
    };

    // Focused before it's drawn: a TextEdit without focus drops any selection
    // set for it (see `select_all`).
    // The key that opened it (`/`, `t`) isn't typed into it.
    if focus && !ui.memory(|m| m.has_focus(id)) {
        ui.memory_mut(|m| m.request_focus(id));
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(field).id_salt(id));
    let te = egui::TextEdit::singleline(value)
        .id(id)
        .frame(Frame::NONE)
        .margin(Margin::ZERO)
        .desired_width(field.width())
        .layouter(&mut layouter);
    let te_out = te.show(&mut child);
    let response = te_out.response.response;

    // The placeholder fades as typing starts, and back when it's cleared.
    let ph = motion::tween(
        ui.ctx(),
        id.with("placeholder"),
        if value.is_empty() { 1.0 } else { 0.0 },
        tokens::DURATION_FAST,
        Ease::Glide,
    );
    if ph > 0.0 && !placeholder.is_empty() {
        let shown = super::grid::truncate(placeholder, (field.width() / CW) as usize);
        let x = field.min.x + (1.0 - ph) * CW;
        term.text(
            Pos2::new(x, field.min.y),
            &shown,
            Ink::new(p.fg_faint.gamma_multiply(ph)),
        );
    }
    let has_focus = response.has_focus() || response.lost_focus();
    let (submitted, cancelled) = if has_focus {
        ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)))
    } else {
        (false, false)
    };
    InputOut {
        changed: response.changed(),
        response,
        submitted,
        cancelled,
    }
}

/// Selects all of `value` in the input `id`, so typing replaces it. Call it
/// on the frame the input is asked to take focus.
pub fn select_all(ctx: &egui::Context, id: Id, value: &str) {
    let mut st = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    st.cursor
        .set_char_range(Some(egui::text::CCursorRange::select_all_str(value)));
    st.store(ctx, id);
}
