//! The Call window's side bar, as VS Code's: EXPORTS lists what the file
//! exports, filtered as you type. Each row has a dot for where its
//! declaration comes from and a mark for how its last run went. Picking
//! one opens it in the Form.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use egui::{Color32, Id, Key, Modifiers, Pos2, Rect, Ui, Vec2};

use super::CallView;
use crate::panels::{shown_name, thousands};
use crate::pe::PeDoc;
use crate::sigs::Source;
use crate::sigs::generate::declared_as;
use crate::tui::grid::{CH, CW, Ink, Term, truncate, width};
use crate::tui::input::input;
use crate::tui::list::{ListOpts, ListState, list};
use crate::tui::palette::score;
use crate::tui::theme::pal;
use crate::tui::tokens::Palette;
use crate::tui::widgets::{Level, spinner};

/// An export as the list shows it.
struct Row {
    /// Its name as shown (demangled when that's on).
    label: String,
    /// The name it's declared by, when it has one.
    name: Option<String>,
    /// The key its runs are kept by.
    key: String,
    ordinal: u32,
}

type Rows = Arc<Vec<Row>>;

/// Rows that match a filter, best first: (row, the chars matched).
type Matches = Vec<(usize, Vec<usize>)>;

#[derive(Default)]
pub struct Sidebar {
    filter: String,
    list: ListState,
    /// For this file, demangled or not.
    rows: Option<(PathBuf, bool, Rows)>,
    job: Option<(PathBuf, bool, Receiver<Vec<Row>>)>,
    /// The rows that match the filter (by index), and the chars matched:
    /// for this filter over these rows.
    shown: Option<(String, usize, Matches)>,
    /// The filter takes focus next frame.
    focus: bool,
    /// The export the selection last followed.
    followed: Option<usize>,
}

impl Sidebar {
    /// Puts the cursor in the filter (ctrl+p).
    pub fn focus_filter(&mut self) {
        self.focus = true;
    }

    /// The rows for `doc`, made on a thread the first time (demangling
    /// and undecorating every export can take a while in a big DLL).
    fn rows(&mut self, doc: &PeDoc, demangle: bool) -> Option<Rows> {
        let want = (doc.path.clone(), demangle);
        if let Some((p, d, rx)) = &self.job {
            match rx.try_recv() {
                Ok(rows) => {
                    self.rows = Some((p.clone(), *d, Arc::new(rows)));
                    self.shown = None;
                    self.job = None;
                }
                Err(TryRecvError::Disconnected) => self.job = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let current = self
            .rows
            .as_ref()
            .filter(|(p, d, _)| (p, d) == (&want.0, &want.1));
        if current.is_none()
            && self
                .job
                .as_ref()
                .is_none_or(|(p, d, _)| (p, d) != (&want.0, &want.1))
        {
            let exports = doc.exports.clone();
            let (tx, rx) = mpsc::channel();
            let made = std::thread::Builder::new()
                .name("dlli-exports".into())
                .spawn(move || {
                    let rows = exports
                        .iter()
                        .map(|e| {
                            let n = shown_name(e.name.as_deref(), e.demangled.as_deref(), demangle);
                            Row {
                                label: if n.is_empty() {
                                    format!("#{}", e.ordinal)
                                } else {
                                    n.to_owned()
                                },
                                name: declared_as(e),
                                key: e.name.clone().unwrap_or_else(|| format!("#{}", e.ordinal)),
                                ordinal: e.ordinal,
                            }
                        })
                        .collect();
                    let _ = tx.send(rows);
                });
            if made.is_ok() {
                self.job = Some((want.0, want.1, rx));
            }
        }
        current.map(|(_, _, r)| r.clone())
    }
}

/// The dot for where a declaration comes from, and its colour.
fn dot(source: Option<Source>, p: &Palette) -> (&'static str, Color32) {
    match source {
        Some(Source::Decl) => ("●", p.accent),
        Some(Source::Pdb) => ("●", p.success),
        Some(Source::Winmd) => ("●", p.info),
        Some(Source::Mangled) => ("●", p.warning),
        Some(Source::Guess) => ("○", p.fg_muted),
        None => ("·", p.fg_faint),
    }
}

/// Draws the side bar in `rect`. Returns the export picked.
pub fn ui(
    ui: &mut Ui,
    rect: Rect,
    v: &mut CallView,
    doc: Option<&PeDoc>,
    demangle: bool,
) -> Option<usize> {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let term = Term::new(ui.painter_at(rect));
    term.fill(rect, p.bg);
    let x0 = rect.min.x + CW;
    let cols = ((rect.width() / CW) as usize).saturating_sub(2);
    let mut side = std::mem::take(&mut v.side);
    let rows = doc.and_then(|d| side.rows(d, demangle));

    // The pane's title, as VS Code writes them.
    let y = rect.min.y;
    term.text(Pos2::new(x0, y), "EXPORTS", Ink::new(p.fg_muted).bold());
    let count = match (&rows, &side.shown) {
        (Some(r), Some((q, _, s))) if !q.is_empty() => {
            format!("{} of {}", thousands(s.len()), thousands(r.len()))
        }
        (Some(r), _) => thousands(r.len()),
        (None, _) if side.job.is_some() => {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            spinner(&ctx).to_string()
        }
        (None, _) => String::new(),
    };
    term.text_right(Pos2::new(rect.max.x - CW, y), &count, Ink::new(p.fg_faint));

    let Some(rows) = rows else {
        v.side = side;
        return None;
    };

    // The filter.
    let fid = Id::unique("call-side-filter");
    let focus = std::mem::take(&mut side.focus);
    let f_r = Rect::from_min_size(Pos2::new(x0, y + CH), Vec2::new(cols as f32 * CW, CH));
    term.fill(f_r.expand2(Vec2::new(CW, 0.0)), p.bg_control);
    let typed = input(ui, f_r, fid, &mut side.filter, "filter", "› ", focus);
    let filtering = typed.response.has_focus();
    if typed.cancelled {
        side.filter.clear();
    }

    // Matches, best first, worked out again when the filter changes.
    let q = side.filter.trim().to_owned();
    let stale = side
        .shown
        .as_ref()
        .is_none_or(|(sq, n, _)| *sq != q || *n != Arc::as_ptr(&rows) as usize);
    if stale {
        let mut found: Vec<(i32, usize, Vec<usize>)> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| score(&q, &r.label).map(|(s, m)| (s, i, m)))
            .collect();
        if !q.is_empty() {
            found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        }
        side.shown = Some((
            q.clone(),
            Arc::as_ptr(&rows) as usize,
            found.into_iter().map(|(_, i, m)| (i, m)).collect(),
        ));
        side.list = ListState::default();
        side.followed = None;
    }
    let shown = &side.shown.as_ref().expect("just made").2;
    let visible = ((rect.max.y - y - 2.0 * CH - 4.0) / CH) as usize;
    // The selection follows the export picked, wherever it was picked.
    if v.export != side.followed {
        side.followed = v.export;
        if let Some(k) = v
            .export
            .and_then(|i| shown.iter().position(|(j, _)| *j == i))
        {
            side.list.center_on(k, shown.len(), visible);
        }
    }

    // How each export's last run went.
    let mut last: HashMap<&str, Level> = HashMap::new();
    if let Some(h) = doc.and_then(|d| v.history.get(&d.path)) {
        // Newest first: the first one seen is the last run.
        for r in h {
            last.entry(r.export.as_str()).or_insert(r.level);
        }
    }
    let sources = v.sources.as_ref().map(|(_, s)| s.clone());

    let list_r = Rect::from_min_max(Pos2::new(rect.min.x, y + 2.0 * CH + 4.0), rect.max);
    // Typing in the filter, the arrows move through the list.
    if filtering {
        let n = shown.len();
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                side.list.select(side.list.selected + 1, n, visible);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                side.list
                    .select(side.list.selected.saturating_sub(1), n, visible);
            }
        });
    }
    let current = v.export;
    // No bar while nothing's picked and nothing's being looked for.
    let bar_off = if current.is_some() || filtering || !q.is_empty() {
        p.bg_control
    } else {
        Color32::TRANSPARENT
    };
    let out = list(
        ui,
        list_r,
        shown.len(),
        &mut side.list,
        ListOpts::new(ui, Id::unique("call-side-list"))
            .no_stagger()
            .bar(p.selection_bg, bar_off),
        |t, r, st| {
            let (i, marks) = &shown[st.index];
            let row = &rows[*i];
            let on = current == Some(*i);
            let fg = if st.lit { p.selection_fg } else { p.fg };
            let source = row
                .name
                .as_deref()
                .and_then(|n| sources.as_ref().and_then(|s| s.source_of(n)));
            let (glyph, c) = dot(source, &p);
            t.text(Pos2::new(r.min.x + CW, r.min.y), glyph, Ink::new(c));
            // Right: the last run's mark, then where the declaration is from.
            let mut right = r.max.x - CW;
            if let Some(l) = last.get(row.key.as_str()) {
                right =
                    t.text_right(Pos2::new(right, r.min.y), l.mark(), Ink::new(l.color(&ctx))) - CW;
            }
            let tag = source.map_or_else(|| format!("@{}", row.ordinal), |s| s.label().to_owned());
            if cols > 24 {
                right = t.text_right(Pos2::new(right, r.min.y), &tag, Ink::new(p.fg_faint)) - CW;
            }
            let room = (((right - r.min.x) / CW) as usize).saturating_sub(4);
            let label = truncate(&row.label, room);
            let lx = r.min.x + 3.0 * CW;
            let ink = if on {
                Ink::new(fg).bold()
            } else {
                Ink::new(fg)
            };
            t.text(Pos2::new(lx, r.min.y), &label, ink);
            // The chars the filter matched.
            for &m in marks.iter().filter(|&&m| m < width(&label)) {
                let ch: String = label.chars().skip(m).take(1).collect();
                t.text(
                    Pos2::new(lx + m as f32 * CW, r.min.y),
                    &ch,
                    Ink::new(if st.lit { fg } else { p.highlight }).bold(),
                );
            }
        },
    );
    // Enter in the filter picks the one selected.
    let entered = (typed.submitted && !shown.is_empty()).then_some(side.list.selected);
    let picked = out
        .clicked
        .or(out.activated)
        .or(entered)
        .map(|k| shown[k].0);
    v.side = side;
    picked
}
