//! CommandPalette: fzf-style. A `>` prompt, a count, and a list that narrows as
//! you type, with the matched letters in bold `highlight`.

use egui::{Context, Id, Key, Modifiers, Pos2, Rect, Stroke, Vec2};

use super::grid::{CH, CW, Ink, STROKE_LIGHT, Span, Term, truncate, width};
use super::icons;
use super::input::input;
use super::list::{ListOpts, ListState, list};
use super::theme::pal;
use super::widgets::Dialog;

#[derive(Clone)]
pub struct Command<A> {
    pub label: String,
    pub group: &'static str,
    pub shortcut: String,
    pub action: A,
    /// Shown before the text in a column of its own.
    pub icon: Option<char>,
}

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    pub query: String,
    pub list: ListState,
    just_opened: bool,
}

impl PaletteState {
    pub fn open(&mut self) {
        self.open = true;
        self.query.clear();
        self.list = ListState::default();
        self.just_opened = true;
    }
}

/// Subsequence match, case-insensitive. Letters in a row and letters that start
/// a word score higher; returns the score and the matched char positions.
pub fn score(query: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let t: Vec<char> = text.chars().collect();
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    let mut pos = Vec::with_capacity(q.len());
    let mut score = 0;
    let mut ti = 0;
    let mut last: Option<usize> = None;
    for qc in q {
        let found = (ti..t.len()).find(|&i| t[i].to_lowercase().next() == Some(qc))?;
        let start = found == 0
            || matches!(t[found - 1], ' ' | ':' | '_' | '-' | '.' | '/' | '(')
            || (t[found].is_uppercase() && t[found - 1].is_lowercase());
        score += 1;
        if start {
            score += 8;
        }
        match last {
            Some(l) if l + 1 == found => score += 6,
            Some(l) => score -= ((found - l - 1) as i32).min(5),
            None => score -= (found as i32).min(5),
        }
        pos.push(found);
        last = Some(found);
        ti = found + 1;
    }
    score -= (t.len() as i32) / 16;
    Some((score, pos))
}

/// Draws the palette while open. Returns the chosen action.
pub fn palette<A: Clone>(ctx: &Context, st: &mut PaletteState, cmds: &[Command<A>]) -> Option<A> {
    if !st.open {
        return None;
    }
    let p = pal(ctx);
    let mut matches: Vec<(i32, usize, Vec<usize>)> = cmds
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            score(&st.query, &format!("{}: {}", c.group, c.label)).map(|(s, pos)| (s, i, pos))
        })
        .collect();
    matches.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));

    // Escape clears the query first, then closes.
    let mut close = false;
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        if st.query.is_empty() {
            close = true;
        } else {
            st.query.clear();
            st.list = ListState::default();
        }
    }

    let rows = 16;
    let cols = 64;
    let mut chosen = None;
    let id = Id::unique("palette");
    let out = Dialog::new(id, "Commands")
        .icon(icons::COMMAND, p.accent)
        .tight()
        .body(cols - 4, rows - 2)
        .hints(&[("enter", "run"), ("esc", "close")])
        .show(ctx, |ui, inner| {
            let row0 = Rect::from_min_size(inner.min, Vec2::new(inner.width() - 8.0 * CW, CH));
            let focus =
                std::mem::take(&mut st.just_opened) || !ui.ctx().egui_wants_keyboard_input();
            let inp = input(
                ui,
                row0,
                id.with("q"),
                &mut st.query,
                "Type a command",
                "> ",
                focus,
            );
            if inp.changed {
                st.list = ListState::default();
            }
            let term = Term::new(ui.painter().clone());
            let count = format!("{}/{}", matches.len(), cmds.len());
            term.text_right(
                Pos2::new(inner.max.x, inner.min.y),
                &count,
                Ink::new(p.fg_muted),
            );
            term.hline(
                inner.min.x - CW,
                inner.max.x + CW,
                inner.min.y + CH,
                Stroke::new(STROKE_LIGHT, p.border),
            );

            let body = Rect::from_min_max(
                inner.min + Vec2::new(-CW, 2.0 * CH),
                inner.max + Vec2::new(CW, 0.0),
            );
            if matches.is_empty() {
                term.text(
                    body.min + Vec2::new(CW, 0.0),
                    "No command matches.",
                    Ink::new(p.fg_muted),
                );
                return;
            }
            // ctrl+n / ctrl+p and ctrl+j / ctrl+k move too.
            let n = matches.len();
            let visible = (body.height() / CH) as usize;
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::CTRL, Key::N) || i.consume_key(Modifiers::CTRL, Key::J)
                {
                    st.list.select(st.list.selected + 1, n, visible);
                }
                if i.consume_key(Modifiers::CTRL, Key::P) || i.consume_key(Modifiers::CTRL, Key::K)
                {
                    st.list
                        .select(st.list.selected.saturating_sub(1), n, visible);
                }
            });
            let opts = ListOpts::new(ui, id.with("list"))
                .focused(true)
                .no_stagger();
            let lo = list(ui, body, n, &mut st.list, opts, |t, r, rs| {
                let (_, ci, pos) = &matches[rs.index];
                let c = &cmds[*ci];
                let text = format!("{}: {}", c.group, c.label);
                let base = if rs.lit { p.selection_fg } else { p.fg };
                let muted = if rs.lit { p.selection_fg } else { p.fg_muted };
                let room = (r.width() / CW) as usize - width(&c.shortcut) - 6;
                let shown = truncate(&text, room);
                if let Some(icon) = c.icon {
                    let ic = if rs.lit { p.selection_fg } else { p.fg_muted };
                    t.text(
                        Pos2::new(r.min.x + CW, r.min.y),
                        &icon.to_string(),
                        Ink::new(ic),
                    );
                }
                let mut x = r.min.x + 3.0 * CW;
                let group_len = width(c.group) + 2;
                for (i, ch) in shown.chars().enumerate() {
                    let s = ch.to_string();
                    let ink = if pos.contains(&i) {
                        Ink::new(if rs.lit { p.selection_fg } else { p.highlight }).bold()
                    } else if i < group_len {
                        Ink::new(muted)
                    } else {
                        Ink::new(base)
                    };
                    let span: [Span; 1] = [(&s, ink)];
                    x = t.spans(Pos2::new(x, r.min.y), &span);
                }
                t.text_right(
                    Pos2::new(r.max.x - CW, r.min.y),
                    &c.shortcut,
                    Ink::new(muted),
                );
            });
            let pick = if inp.submitted {
                Some(st.list.selected)
            } else {
                lo.activated.or(lo.clicked)
            };
            if let Some(i) = pick.filter(|&i| i < n) {
                chosen = Some(cmds[matches[i].1].action.clone());
            }
        });
    if out.close || close || chosen.is_some() {
        st.open = false;
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::score;

    #[test]
    fn subsequence() {
        assert!(score("gcom", "Git: commit staged").is_some());
        assert!(score("xyz", "Git: commit staged").is_none());
    }

    #[test]
    fn word_starts_win() {
        let (a, _) = score("op", "File: Open").unwrap();
        let (b, _) = score("op", "View: Show properties").unwrap();
        assert!(a > b, "{a} vs {b}");
    }

    #[test]
    fn positions() {
        assert_eq!(score("fo", "File: Open").unwrap().1, vec![0, 6]);
    }
}
