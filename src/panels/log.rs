//! Log: what happened, newest last. Status words, not just colour.

use egui::{Pos2, Rect, Ui};

use super::{Cx, PanelId};
use crate::tui::dock::BodyOut;
use crate::tui::grid::{CW, Ink, truncate};
use crate::tui::list::{ListOpts, list};
use crate::tui::theme::pal;
use crate::tui::widgets::Level;

pub fn ui(ui: &mut Ui, rect: Rect, cx: &mut Cx) -> BodyOut {
    let p = pal(ui.ctx());
    let id = cx.id(PanelId::Log);
    let n = cx.log.len();
    // Follow the tail unless you've moved up from it.
    let seen = std::mem::replace(&mut cx.views.log_seen, n);
    let state = &mut cx.views.log;
    if n != seen && (seen == 0 || state.selected + 1 >= seen) {
        state.selected = n.saturating_sub(1);
        state.reveal(n, (rect.height() / crate::tui::grid::CH) as usize);
    }
    let opts = ListOpts::new(ui, id)
        .focused(cx.focused)
        .no_stagger()
        .bar(p.bg_raised, egui::Color32::TRANSPARENT)
        .seek(cx.seek);
    let log = cx.log;
    let out = list(ui, rect, n, state, opts, |t, r, st| {
        let line = &log[st.index];
        let (mark, color) = match line.level {
            Level::Success => ("✓", p.success),
            Level::Error => ("*", p.error),
            Level::Warning => ("!", p.warning),
            Level::Info => ("•", p.fg_muted),
        };
        let x = t.text(
            Pos2::new(r.min.x + CW, r.min.y),
            mark,
            Ink::new(color).bold(),
        );
        let room = ((r.max.x - x) / CW) as usize;
        let text_c = match line.level {
            Level::Error => p.error,
            Level::Warning => p.warning,
            _ => p.fg,
        };
        t.text(
            Pos2::new(x + CW, r.min.y),
            &truncate(&line.text, room.saturating_sub(2)),
            Ink::new(text_c),
        );
    });
    BodyOut {
        thumb: Some(out.thumb),
    }
}
