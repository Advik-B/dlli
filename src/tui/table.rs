//! Table (Bubbles style): a bold header, a rule, then rows with one column of
//! padding each side. The selected row is `selection-bg` with `selection-fg` text.

use egui::{Pos2, Rect, Stroke, Ui, Vec2};

use super::grid::{CH, CW, Ink, STROKE_LIGHT, Term, fit, fit_cols};
use super::list::{ListOpts, ListOut, ListState, list};
use super::theme::pal;

#[derive(Clone, Copy, Debug)]
pub struct Col {
    pub title: &'static str,
    /// Width in columns, padding excluded.
    pub width: usize,
    pub right: bool,
    /// Takes whatever width is left over.
    pub grow: bool,
}

impl Col {
    pub const fn new(title: &'static str, width: usize) -> Self {
        Self {
            title,
            width,
            right: false,
            grow: false,
        }
    }
    /// Numbers right-align.
    pub const fn num(title: &'static str, width: usize) -> Self {
        Self {
            title,
            width,
            right: true,
            grow: false,
        }
    }
    pub const fn grow(title: &'static str, min: usize) -> Self {
        Self {
            title,
            width: min,
            right: false,
            grow: true,
        }
    }
}

/// Column widths for the space available (in columns).
pub fn layout(cols: &[Col], avail: usize) -> Vec<usize> {
    let fixed: usize = cols.iter().map(|c| c.width + 2).sum();
    let growers = cols.iter().filter(|c| c.grow).count().max(1);
    let extra = avail.saturating_sub(fixed) / growers;
    cols.iter()
        .map(|c| if c.grow { c.width + extra } else { c.width })
        .collect()
}

/// One cell's text and look. `None` ink means plain `fg`.
pub type Cell = (String, Option<Ink>);

pub fn table(
    ui: &mut Ui,
    rect: Rect,
    cols: &[Col],
    n: usize,
    state: &mut ListState,
    opts: ListOpts,
    mut cell: impl FnMut(usize, usize) -> Cell,
) -> ListOut {
    let p = pal(ui.ctx());
    let term = Term::new(ui.painter_at(rect));
    let widths = layout(cols, fit_cols(rect.width()));

    // Header and rule.
    let mut x = rect.min.x;
    for (c, w) in cols.iter().zip(&widths) {
        let text = fit(c.title, *w, c.right);
        term.text(Pos2::new(x + CW, rect.min.y), &text, Ink::new(p.fg).bold());
        x += (*w + 2) as f32 * CW;
    }
    term.hline(
        rect.min.x,
        rect.max.x,
        rect.min.y + CH,
        Stroke::new(STROKE_LIGHT, p.border),
    );

    let body = Rect::from_min_max(rect.min + Vec2::new(0.0, 2.0 * CH), rect.max);
    list(ui, body, n, state, opts, |t, r, st| {
        let mut x = r.min.x;
        for (ci, (c, w)) in cols.iter().zip(&widths).enumerate() {
            let (text, ink) = cell(st.index, ci);
            let mut ink = ink.unwrap_or(Ink::new(p.fg));
            if st.lit {
                ink = ink.with_color(p.selection_fg);
            }
            t.text(Pos2::new(x + CW, r.min.y), &fit(&text, *w, c.right), ink);
            x += (*w + 2) as f32 * CW;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growers_take_the_rest() {
        let cols = [Col::num("ord", 5), Col::grow("name", 10)];
        assert_eq!(layout(&cols, 40), vec![5, 10 + (40 - 7 - 12)]);
        assert_eq!(layout(&cols, 5), vec![5, 10]);
    }
}
