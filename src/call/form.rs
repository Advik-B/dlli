//! The Call window's body, a form you can drive with the mouse alone: the
//! export picker, the arguments (click a value to type it, ▾ for its
//! choices, ▸ to open it), Run / Stop / Declare, and the runs so far.
//! Keys are shortcuts only; the hint row lists them.

use egui::{
    CursorIcon, FocusDirection, Id, Key, LayerId, Modifiers, Order, Pos2, Rect, Sense, Stroke, Ui,
    Vec2,
};

use super::args::{self, Row};
use super::runs::{Line, Role};
use super::{CallView, Edit, FieldError, Pick, Target, arg_names, extra_type};
use crate::ctype::Type;
use crate::ctype::encode::default_value;
use crate::panels::shown_name;
use crate::pe::{Kind, PeDoc};
use crate::runner;
use crate::sigs::{self, Source};
use crate::tui::grid::{CH, CW, Ink, STROKE_HEAVY, STROKE_LIGHT, Term, truncate, width};
use crate::tui::input::{input, select_all};
use crate::tui::list::{ListOpts, list};
use crate::tui::palette::score;
use crate::tui::pick::{PickItem, PickOut, PickState, pick};
use crate::tui::select::Select;
use crate::tui::theme::pal;
use crate::tui::widgets::{Tone, badge, button, spinner, tooltip};

/// Keys for the hint row: (keys, what they do).
pub type Hints = Vec<(&'static str, &'static str)>;

/// What a click or a key asked of an argument row.
enum Act {
    Edit(Vec<usize>),
    Retype(usize),
    Fold(Vec<usize>),
    Choose(Vec<usize>, Rect),
    Remove(usize),
}

fn section(ui: &Ui, rect: Rect, y: f32, label: &str) {
    let p = pal(ui.ctx());
    let term = Term::new(ui.painter().clone());
    term.hline(
        rect.min.x,
        rect.max.x,
        y,
        Stroke::new(STROKE_LIGHT, p.border),
    );
    if !label.is_empty() {
        let w = (width(label) + 2) as f32 * CW;
        term.fill(
            Rect::from_min_size(Pos2::new(rect.min.x + CW, y), Vec2::new(w, CH)),
            p.bg,
        );
        term.text(
            Pos2::new(rect.min.x + 2.0 * CW, y),
            label,
            Ink::new(p.fg_muted),
        );
    }
}

/// The value text a row starts editing with, or None if it isn't typed.
fn start_edit(t: &mut Target, path: &[usize]) -> Option<Edit> {
    let (ty, val) = args::at(&t.res.db, &mut t.args, path)?;
    Some(Edit {
        path: path.to_vec(),
        text: args::edit_text(&t.res.db, &ty, val)?,
        focus: true,
        ty: false,
    })
}

fn start_retype(t: &Target, k: usize) -> Edit {
    Edit {
        path: vec![k],
        text: t.res.db.spell(&t.args[k].0, ""),
        focus: true,
        ty: true,
    }
}

/// The next (or, `back`, previous) row after `from` that takes typing.
fn next_editable(rows: &[Row], from: usize, back: bool) -> Option<usize> {
    if back {
        (0..from).rev().find(|&i| rows[i].editable)
    } else {
        (from + 1..rows.len()).find(|&i| rows[i].editable)
    }
}

pub(super) fn ui(
    ui: &mut Ui,
    rect: Rect,
    v: &mut CallView,
    doc: Option<&PeDoc>,
    generation: u64,
    demangle: bool,
) -> Hints {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let id = Id::unique("call-form");
    let term = Term::new(ui.painter().clone());
    let x0 = rect.min.x + CW;
    let cols = ((rect.width() / CW) as usize).saturating_sub(2);

    let Some(doc) = doc else {
        term.text_center(
            rect,
            "Open a DLL in dlli to call what it exports.",
            Ink::new(p.fg_muted),
        );
        return Vec::new();
    };
    if runner::ptr_size(doc.machine).is_none() {
        let msg = format!("Can't call {} code: only x64 and x86.", doc.machine_name());
        term.text_center(rect, &msg, Ink::new(p.fg_muted));
        return Vec::new();
    }
    if doc.exports.is_empty() {
        let msg = format!("{} exports nothing to call.", doc.file_name);
        term.text_center(rect, &msg, Ink::new(p.fg_muted));
        return Vec::new();
    }
    v.sync(doc, generation);

    // --- the export picker ---------------------------------------------------
    let mut y = rect.min.y;
    let fx = term.text(Pos2::new(x0, y), "export", Ink::new(p.fg_muted)) + CW;
    let field_cols = (cols / 2).clamp(24, 56).min(cols.saturating_sub(8));
    let field = Rect::from_min_size(Pos2::new(fx, y), Vec2::new(field_cols as f32 * CW, CH));
    let current = v.export.filter(|&i| i < doc.exports.len());
    let name_of = |i: usize| {
        let e = &doc.exports[i];
        let n = shown_name(e.name.as_deref(), e.demangled.as_deref(), demangle);
        if n.is_empty() {
            format!("#{}", e.ordinal)
        } else {
            n.to_owned()
        }
    };
    let picking_export = matches!(v.pick, Some(Pick::Export(_)));
    let fr = ui.interact(field, id.with("export"), Sense::click());
    term.fill(
        field,
        if fr.hovered() || picking_export {
            p.bg_raised
        } else {
            p.bg_control
        },
    );
    let (shown, ink) = match current {
        Some(i) => (name_of(i), Ink::new(p.fg).bold()),
        None => ("pick an export".to_owned(), Ink::new(p.fg_faint)),
    };
    term.text(
        field.min + Vec2::new(CW, 0.0),
        &truncate(&shown, field_cols.saturating_sub(4)),
        ink,
    );
    term.text(
        Pos2::new(field.max.x - 2.0 * CW, y),
        "▾",
        Ink::new(p.accent),
    );
    if fr.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    if fr.clicked() {
        v.pick = (!picking_export).then(|| Pick::Export(PickState::default()));
        v.edit = None;
    }

    // An open dropdown takes the keys before anything else here.
    let mut picked_export = None;
    let mut picked_choice = None;
    let mut picked_preset = None;
    let mut close_pick = false;
    // The presets dropdown's items: the presets, then saving, then
    // forgetting the one the arguments match.
    let (presets, matched) = if matches!(v.pick, Some(Pick::Presets(..))) {
        let ps = v.presets(doc);
        let now = v.saved_args();
        let m = ps.iter().position(|p| Some(&p.args) == now.as_ref());
        (ps, m)
    } else {
        (Vec::new(), None)
    };
    match &mut v.pick {
        Some(Pick::Presets(anchor, st)) => {
            let mut items: Vec<PickItem> = presets
                .iter()
                .map(|p| PickItem {
                    label: p.name.clone(),
                    hint: match p.args.len() {
                        1 => "1 argument".into(),
                        n => format!("{n} arguments"),
                    },
                    marks: Vec::new(),
                })
                .collect();
            items.push(PickItem::new("Save as preset…"));
            if let Some(m) = matched {
                items.push(PickItem::new(format!("Forget “{}”", presets[m].name)));
            }
            match pick(
                &ctx,
                id.with("preset-pick"),
                *anchor,
                &items,
                matched,
                st,
                false,
                12,
            ) {
                PickOut::Chose(k) => picked_preset = Some(k),
                PickOut::Close => close_pick = true,
                PickOut::Stay => {}
            }
        }
        Some(Pick::Export(st)) => {
            let q = st.filter.trim().to_owned();
            let mut found: Vec<(i32, usize, Vec<usize>)> = (0..doc.exports.len())
                .filter_map(|i| score(&q, &name_of(i)).map(|(s, m)| (s, i, m)))
                .collect();
            if !q.is_empty() {
                found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            }
            let items: Vec<PickItem> = found
                .iter()
                .map(|(_, i, m)| PickItem {
                    label: name_of(*i),
                    hint: format!("@{}", doc.exports[*i].ordinal),
                    marks: m.clone(),
                })
                .collect();
            let at = current.and_then(|c| found.iter().position(|f| f.1 == c));
            match pick(
                &ctx,
                id.with("export-pick"),
                field,
                &items,
                at,
                st,
                true,
                16,
            ) {
                PickOut::Chose(k) => picked_export = Some(found[k].1),
                PickOut::Close => close_pick = true,
                PickOut::Stay => {}
            }
        }
        Some(Pick::Choice(path, anchor, st)) => match &mut v.target {
            Some(t) => match args::at(&t.res.db, &mut t.args, path) {
                Some((ty, val)) => {
                    let items: Vec<PickItem> = args::choices(&t.res.db, &ty, val)
                        .into_iter()
                        .map(PickItem::new)
                        .collect();
                    let at = args::chosen(&t.res.db, &ty, val);
                    match pick(
                        &ctx,
                        id.with(("choice-pick", path.clone())),
                        *anchor,
                        &items,
                        at,
                        st,
                        false,
                        12,
                    ) {
                        PickOut::Chose(k) => picked_choice = Some((path.clone(), k)),
                        PickOut::Close => close_pick = true,
                        PickOut::Stay => {}
                    }
                }
                None => close_pick = true,
            },
            None => close_pick = true,
        },
        None => {}
    }
    if close_pick {
        v.pick = None;
    }
    if let Some(k) = picked_preset {
        v.pick = None;
        if let Some(p) = presets.get(k) {
            v.apply_saved(&p.args);
        } else if k == presets.len() {
            v.naming = Some(matched.map(|m| presets[m].name.clone()).unwrap_or_default());
        } else if let Some(m) = matched {
            v.forget_preset(doc, &presets[m].name);
        }
    }
    if let Some(i) = picked_export {
        v.pick = None;
        v.pick_export(i);
        v.sync(doc, generation);
    }
    if let Some((path, k)) = picked_choice {
        v.pick = None;
        if let Some(t) = &mut v.target
            && args::choose(&t.res.db, &mut t.args, &path, k)
        {
            v.error = None;
            v.field_error = None;
        }
    }

    let Some(t) = &mut v.target else {
        y += 2.0 * CH;
        term.text(
            Pos2::new(x0, y),
            "Pick the export to call above, or press r on one in dlli's Exports.",
            Ink::new(p.fg_muted),
        );
        return vec![("click", "pick an export")];
    };

    // The rest of the header: where its declaration came from, the convention.
    let e = &doc.exports[t.export];
    let mut x = field.max.x + CW;
    let tone = match t.res.source {
        Source::Guess => Tone::Muted,
        _ => Tone::Badge,
    };
    x = badge(&term, &ctx, Pos2::new(x, y), t.res.source.label(), tone) + CW;
    let conv = if t.res.db.ptr == 8 {
        "x64"
    } else {
        t.res.sig.conv.keyword().trim_start_matches('_')
    };
    x = badge(&term, &ctx, Pos2::new(x, y), conv, Tone::Muted) + CW;
    let warn = "runs this module's code";
    if x + (width(warn) + 1) as f32 * CW < rect.max.x {
        term.text_right(Pos2::new(rect.max.x - CW, y), warn, Ink::new(p.warning));
    }
    y += CH;

    // The declaration, then anything worth knowing about it.
    let proto = t.res.db.prototype(&t.res.sig);
    term.text(
        Pos2::new(x0, y),
        &truncate(&proto, cols),
        Ink::new(p.fg_muted).plain(),
    );
    y += CH;
    let mut notes: Vec<(String, egui::Color32)> = Vec::new();
    if let Some(r) = &t.refusal {
        notes.push((r.clone(), p.error));
    }
    if let Err(h) = runner::helper(doc.machine) {
        notes.push((h, p.error));
    }
    if let Some(n) = &t.res.note {
        notes.push((n.clone(), p.fg_muted));
    }
    if let Some((_, s)) = &v.sources
        && let Some(first) = s.errors.first()
    {
        let more = if s.errors.len() > 1 {
            format!(" (+{} more in the Log)", s.errors.len() - 1)
        } else {
            String::new()
        };
        notes.push((format!("{first}{more}"), p.warning));
    }
    if doc.kind == Kind::Exe {
        notes.push((
            "an EXE: its entry point and C runtime start-up don't run".into(),
            p.fg_muted,
        ));
    }
    if e.name.is_none() {
        notes.push((
            format!("exported by ordinal {} only", e.ordinal),
            p.fg_muted,
        ));
    }
    // Three lines at most: past that, two and a line that holds the rest
    // (hover it to read them).
    let (shown, rest) = if notes.len() > 3 {
        notes.split_at(2)
    } else {
        (&notes[..], &[][..])
    };
    for (n, c) in shown {
        term.text(Pos2::new(x0, y), &truncate(n, cols), Ink::new(*c));
        y += CH;
    }
    if !rest.is_empty() {
        let line = format!("+{} more", rest.len());
        let r = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(width(&line) as f32 * CW, CH));
        term.text(r.min, &line, Ink::new(p.fg_muted).underline());
        let resp = ui.interact(r, ui.scope_id().with("more notes"), Sense::hover());
        let all: Vec<&str> = rest.iter().map(|(n, _)| n.as_str()).collect();
        tooltip(&ctx, &resp, &all.join("\n"));
        y += CH;
    }

    // --- keys ----------------------------------------------------------------
    let typing = ctx.egui_wants_keyboard_input();
    let picking = v.pick.is_some();
    let mut run = false;
    let mut esc = false;
    let mut f2 = false;
    let mut enter = false;
    let mut tab = false;
    let mut back_tab = false;
    let mut step = 0;
    let mut fold: Option<bool> = None;
    ui.input_mut(|i| {
        if picking {
            return;
        }
        run = i.consume_key(Modifiers::NONE, Key::F5)
            || i.consume_key(Modifiers::COMMAND, Key::Enter);
        back_tab = i.consume_key(Modifiers::SHIFT, Key::Tab);
        tab = i.consume_key(Modifiers::NONE, Key::Tab);
        if typing {
            return;
        }
        esc = i.consume_key(Modifiers::NONE, Key::Escape);
        f2 = i.consume_key(Modifiers::NONE, Key::F2);
        if v.confirm {
            enter = i.consume_key(Modifiers::NONE, Key::Enter);
        }
        if i.consume_key(Modifiers::NONE, Key::CloseBracket) {
            step = 1;
        }
        if i.consume_key(Modifiers::NONE, Key::OpenBracket) {
            step = -1;
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
            fold = Some(true);
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
            fold = Some(false);
        }
    });
    if tab || back_tab {
        // Tab is ours: egui mustn't move focus to the next widget on its own.
        ui.memory_mut(|m| m.move_focus(FocusDirection::None));
    }

    // --- arguments ------------------------------------------------------------
    section(ui, rect, y, "arguments");
    y += CH;
    let declared = t.res.sig.params.len();
    let variadic = t.res.sig.variadic;
    let mut acts: Vec<Act> = Vec::new();
    let rows = args::rows(&t.res.db, &t.names, &t.args, &t.open);
    let editing = v.edit.is_some();
    if !rows.is_empty() && !editing && !picking {
        let sel = t.list.selected.min(rows.len() - 1);
        let r = &rows[sel];
        if let Some(open) = fold {
            match r.open {
                Some(o) if o != open => acts.push(Act::Fold(r.path.clone())),
                None if r.choices => step = if open { 1 } else { -1 },
                None if !open && r.depth > 0 => {
                    if let Some(pi) = (0..sel).rev().find(|&j| rows[j].depth < r.depth) {
                        t.list.selected = pi;
                    }
                }
                _ => {}
            }
        }
        if step != 0 && args::cycle(&t.res.db, &mut t.args, &r.path, step) {
            v.error = None;
        }
        if f2 && r.editable {
            acts.push(Act::Edit(r.path.clone()));
        }
        if tab || back_tab {
            // From the selected row itself, then on.
            let k = if tab {
                (sel..rows.len()).find(|&i| rows[i].editable)
            } else {
                (0..=sel).rev().find(|&i| rows[i].editable)
            };
            if let Some(k) = k {
                acts.push(Act::Edit(rows[k].path.clone()));
            }
        }
    }
    let rows = args::rows(&t.res.db, &t.names, &t.args, &t.open);
    let room = ((rect.max.y - y) / CH).floor() as usize;
    let arg_rows = if rows.is_empty() {
        1
    } else {
        rows.len().min(room.saturating_sub(10).max(3))
    };
    let args_r = Rect::from_min_size(
        Pos2::new(rect.min.x, y),
        Vec2::new(rect.width(), arg_rows as f32 * CH),
    );
    let label_w = (cols / 2).clamp(16, 44);
    let value_x = (label_w + 2) as f32 * CW;
    let editing_row = v
        .edit
        .as_ref()
        .and_then(|e| rows.iter().position(|r| r.path == e.path));
    let is_extra = |r: &Row| r.depth == 0 && r.path[0] >= declared;
    // Where the value and its ▾ go in a row.
    let cells = |r: &Row, row: Rect| {
        let right = row.max.x - if is_extra(r) { 4.0 * CW } else { CW };
        let drop = r.choices.then(|| {
            Rect::from_min_max(
                Pos2::new(right - 3.0 * CW, row.min.y),
                Pos2::new(right, row.max.y),
            )
        });
        let value = Rect::from_min_max(
            Pos2::new(row.min.x + value_x, row.min.y),
            Pos2::new(drop.map_or(right, |d| d.min.x), row.max.y),
        );
        (value, drop)
    };
    // Where a `...` argument's type starts, after its name.
    let type_x = |r: &Row, row: Rect| {
        row.min.x + CW + (width(&format!("{}  {}", "  ".repeat(r.depth), r.name)) + 1) as f32 * CW
    };
    let mut shown: Vec<(usize, Rect)> = Vec::new();
    let lo = if rows.is_empty() {
        term.text(Pos2::new(x0, y), "(no arguments)", Ink::new(p.fg_faint));
        None
    } else {
        let opts = ListOpts::new(ui, id.with("args"))
            .focused(!editing && !picking && v.naming.is_none())
            .no_stagger();
        Some(list(
            ui,
            args_r,
            rows.len(),
            &mut t.list,
            opts,
            |term, r, st| {
                shown.push((st.index, r));
                let row = &rows[st.index];
                let (fg, muted, accent) = if st.lit {
                    (p.selection_fg, p.selection_fg, p.selection_fg)
                } else {
                    (p.fg, p.fg_muted, p.accent)
                };
                let marker = match row.open {
                    Some(true) => "▾ ",
                    Some(false) => "▸ ",
                    None => "  ",
                };
                let head = format!("{}{marker}{}", "  ".repeat(row.depth), row.name);
                let x = term.text(
                    Pos2::new(r.min.x + CW, r.min.y),
                    &truncate(&head, label_w),
                    Ink::new(fg),
                );
                let room = label_w.saturating_sub(width(&head) + 1);
                if room > 3
                    && !(editing_row == Some(st.index) && v.edit.as_ref().is_some_and(|e| e.ty))
                {
                    let ink = if is_extra(row) {
                        Ink::new(accent).plain()
                    } else {
                        Ink::new(muted).plain()
                    };
                    term.text(Pos2::new(x + CW, r.min.y), &truncate(&row.ty, room), ink);
                }
                if is_extra(row) {
                    term.text(Pos2::new(r.max.x - 3.0 * CW, r.min.y), "×", Ink::new(muted));
                }
                let (value_r, drop_r) = cells(row, r);
                if let Some(d) = drop_r {
                    term.text(Pos2::new(d.min.x + CW, r.min.y), "▾", Ink::new(accent));
                }
                if editing_row == Some(st.index) && v.edit.as_ref().is_some_and(|e| !e.ty) {
                    return;
                }
                let vroom = (value_r.width() / CW) as usize;
                let ink = if row.editable || row.choices {
                    Ink::new(fg).bold()
                } else {
                    Ink::new(muted)
                };
                term.text(
                    value_r.min,
                    &truncate(&row.value, vroom.saturating_sub(1)),
                    ink,
                );
            },
        ))
    };
    if let Some(lo) = &lo
        && let Some(i) = lo.activated
        && let Some(r) = rows.get(i)
    {
        if r.editable {
            acts.push(Act::Edit(r.path.clone()));
        } else if r.open.is_some() {
            acts.push(Act::Fold(r.path.clone()));
        } else if r.choices
            && let Some(&(_, row)) = shown.iter().find(|s| s.0 == i)
        {
            let (value, drop) = cells(r, row);
            acts.push(Act::Choose(
                r.path.clone(),
                drop.map_or(value, |d| value.union(d)),
            ));
        }
    }

    // The field being typed in, over its value (or its type, for a `...` one).
    let mut moved_to: Option<Vec<usize>> = None;
    if let Some(mut ed) = v.edit.take() {
        let mut keep = true;
        match rows.iter().position(|r| r.path == ed.path) {
            None => keep = false,
            Some(i) => match shown.iter().find(|s| s.0 == i) {
                // Scrolled away: ask for focus again once it's back.
                None => ed.focus = true,
                Some(&(_, row)) => {
                    let r = &rows[i];
                    let fr = if ed.ty {
                        Rect::from_min_max(
                            Pos2::new(type_x(r, row), row.min.y),
                            Pos2::new(row.min.x + value_x - CW, row.max.y),
                        )
                    } else {
                        cells(r, row).0
                    };
                    term.fill(fr, p.bg_control);
                    let fid = id.with("edit");
                    let focus = std::mem::take(&mut ed.focus);
                    if focus {
                        select_all(&ctx, fid, &ed.text);
                    }
                    let out = input(
                        ui,
                        fr,
                        fid,
                        &mut ed.text,
                        "",
                        if ed.ty { "type " } else { "" },
                        focus,
                    );
                    let clicked_away =
                        out.response.lost_focus() && !out.submitted && !tab && !back_tab;
                    if out.cancelled {
                        keep = false;
                        v.field_error = None;
                    } else if out.submitted || tab || back_tab || run || clicked_away {
                        let done = if ed.ty {
                            extra_type(&mut t.res.db, &ed.text).map(|ty| {
                                let k = ed.path[0];
                                t.args[k] = (ty.clone(), default_value(&t.res.db, &ty));
                                t.open.retain(|p| p[0] != k);
                            })
                        } else {
                            args::apply(&t.res.db, &mut t.args, &ed.path, &ed.text)
                        };
                        match done {
                            Ok(()) => {
                                keep = false;
                                v.field_error = None;
                                if tab || back_tab {
                                    let rows = args::rows(&t.res.db, &t.names, &t.args, &t.open);
                                    let here =
                                        rows.iter().position(|r| r.path == ed.path).unwrap_or(i);
                                    moved_to = next_editable(&rows, here, back_tab)
                                        .map(|k| rows[k].path.clone());
                                }
                            }
                            // Clicked elsewhere with something that doesn't fit: keep the old value.
                            Err(err) if clicked_away => {
                                keep = false;
                                v.field_error = Some(FieldError {
                                    path: ed.path.clone(),
                                    ty: ed.ty,
                                    text: format!("{err}: kept the value it had"),
                                });
                            }
                            Err(err) => {
                                v.field_error = Some(FieldError {
                                    path: ed.path.clone(),
                                    ty: ed.ty,
                                    text: err,
                                });
                                ed.focus = true;
                                run = false;
                            }
                        }
                    } else if out.changed {
                        v.field_error = None;
                    }
                }
            },
        }
        if keep {
            v.edit = Some(ed);
        }
    }
    if let Some(path) = moved_to {
        acts.push(Act::Edit(path));
    }

    // Clicks on a row's parts: the fold marker, the type of a `...` argument,
    // the value, its ▾, the ×.
    for &(i, row) in &shown {
        let r = &rows[i];
        if editing_row == Some(i) {
            continue;
        }
        let indent = CW + (2 * r.depth) as f32 * CW;
        let label_r = Rect::from_min_max(row.min, Pos2::new(row.min.x + value_x - CW, row.max.y));
        let mut hit = false;
        if is_extra(r) {
            let marker = Rect::from_min_size(
                Pos2::new(row.min.x + indent, row.min.y),
                Vec2::new(2.0 * CW, CH),
            );
            let ty_r = Rect::from_min_max(Pos2::new(marker.max.x, row.min.y), label_r.max);
            if r.open.is_some()
                && ui
                    .interact(marker, id.with(("fold", i)), Sense::click())
                    .clicked()
            {
                acts.push(Act::Fold(r.path.clone()));
                hit = true;
            }
            let tr = ui.interact(ty_r, id.with(("type", i)), Sense::click());
            if tr.hovered() {
                ctx.set_cursor_icon(CursorIcon::Text);
            }
            tooltip(&ctx, &tr, "click to change its type");
            if tr.clicked() {
                acts.push(Act::Retype(r.path[0]));
                hit = true;
            }
            let x_r = Rect::from_min_size(
                Pos2::new(row.max.x - 3.0 * CW, row.min.y),
                Vec2::new(CW, CH),
            );
            let xr = ui.interact(x_r, id.with(("remove", i)), Sense::click());
            if xr.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                term.text(x_r.min, "×", Ink::new(p.error));
            }
            tooltip(&ctx, &xr, "remove this argument");
            if xr.clicked() {
                acts.push(Act::Remove(r.path[0]));
                hit = true;
            }
        } else if r.open.is_some() {
            let lr = ui.interact(label_r, id.with(("fold", i)), Sense::click());
            if lr.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if lr.clicked() {
                acts.push(Act::Fold(r.path.clone()));
                hit = true;
            }
        }
        let (value_r, drop_r) = cells(r, row);
        let vr = ui.interact(value_r, id.with(("value", i)), Sense::click());
        if vr.hovered() && (r.editable || r.choices || r.open.is_some()) {
            let w = (width(&r.value).min((value_r.width() / CW) as usize) as f32 * CW).max(CW);
            term.painter.hline(
                value_r.min.x..=value_r.min.x + w,
                value_r.max.y - 1.0,
                Stroke::new(1.0, p.accent),
            );
            ctx.set_cursor_icon(if r.editable {
                CursorIcon::Text
            } else {
                CursorIcon::PointingHand
            });
        }
        if vr.clicked() {
            hit = true;
            if r.editable {
                acts.push(Act::Edit(r.path.clone()));
            } else if r.choices {
                acts.push(Act::Choose(
                    r.path.clone(),
                    drop_r.map_or(value_r, |d| value_r.union(d)),
                ));
            } else if r.open.is_some() {
                acts.push(Act::Fold(r.path.clone()));
            }
        }
        if let Some(d) = drop_r {
            let dr = ui.interact(d, id.with(("drop", i)), Sense::click());
            if dr.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            tooltip(&ctx, &dr, "choose what it is");
            if dr.clicked() {
                acts.push(Act::Choose(r.path.clone(), value_r.union(d)));
                hit = true;
            }
        }
        if hit {
            t.list.selected = i;
        }
    }

    // A value that didn't fit: why, just under its row, over whatever is
    // below it, so nothing moves while you fix it.
    if let Some(fe) = &v.field_error
        && let Some(i) = rows.iter().position(|r| r.path == fe.path)
        && let Some(&(_, row)) = shown.iter().find(|s| s.0 == i)
    {
        let x = if fe.ty {
            type_x(&rows[i], row)
        } else {
            row.min.x + value_x
        };
        let room = ((rect.max.x - CW - x) / CW) as usize;
        let text = truncate(&fe.text, room.saturating_sub(2).max(8));
        let strip = Rect::from_min_size(
            Pos2::new(x - CW, row.max.y),
            Vec2::new((width(&text) + 2) as f32 * CW, CH),
        );
        let et =
            Term::new(ctx.layer_painter(LayerId::new(Order::Foreground, id.with("field-error"))));
        et.fill(strip, p.bg_raised);
        et.painter.vline(
            strip.min.x + 1.5,
            strip.y_range(),
            Stroke::new(STROKE_HEAVY, p.error),
        );
        et.text(
            Pos2::new(strip.min.x + CW, strip.min.y),
            &text,
            Ink::new(p.error),
        );
    }

    // Anything else done to the arguments makes an old complaint moot.
    if !acts.is_empty() && !acts.iter().all(|a| matches!(a, Act::Fold(_))) {
        v.field_error = None;
    }
    for a in acts {
        match a {
            Act::Edit(path) => {
                if let Some(ed) = start_edit(t, &path) {
                    if let Some(k) = rows.iter().position(|r| r.path == path) {
                        t.list.select(k, rows.len(), arg_rows);
                    }
                    v.edit = Some(ed);
                    v.pick = None;
                }
            }
            Act::Retype(k) => {
                v.edit = Some(start_retype(t, k));
                v.pick = None;
            }
            Act::Fold(path) => {
                if !t.open.remove(&path) {
                    t.open.insert(path);
                }
            }
            Act::Choose(path, anchor) => {
                v.edit = None;
                v.pick = Some(Pick::Choice(path, anchor, PickState::default()));
            }
            Act::Remove(k) => {
                t.args.remove(k);
                t.open.retain(|p| p[0] < k);
                t.names = arg_names(&t.res.sig, t.args.len());
                v.edit = None;
                v.error = None;
            }
        }
    }
    y = args_r.max.y;

    if variadic {
        let b = button(ui, Pos2::new(x0, y), "+ argument", false);
        tooltip(&ctx, &b, "pass one more value to `...`");
        if b.clicked() {
            let ty = Type::int(4, true);
            t.args.push((ty.clone(), default_value(&t.res.db, &ty)));
            t.names = arg_names(&t.res.sig, t.args.len());
            let k = t.args.len() - 1;
            let rows = args::rows(&t.res.db, &t.names, &t.args, &t.open);
            if let Some(i) = rows.iter().position(|r| r.path == [k]) {
                t.list.select(i, rows.len(), arg_rows);
            }
            v.edit = Some(start_retype(t, k));
            v.error = None;
            v.field_error = None;
        }
        y += CH;
    }

    // --- run -----------------------------------------------------------------
    section(ui, rect, y, "");
    y += CH;
    let mut start = false;
    let mut stop = false;
    let mut declare = false;
    let mut to_script = false;
    if v.confirm {
        let msg = format!(
            "This runs {}'s own code (DllMain, then the export) in a new process.",
            doc.file_name
        );
        term.text(Pos2::new(x0, y), &truncate(&msg, cols), Ink::new(p.warning));
        y += CH;
        let yes = button(ui, Pos2::new(x0, y), "Run it", true);
        let no = button(ui, yes.rect.max + Vec2::new(CW, -CH), "Cancel", false);
        if yes.clicked() || enter {
            start = true;
        }
        if no.clicked() || esc {
            v.confirm = false;
        }
    } else {
        let running = v.running.is_some();
        let main = if running {
            let b = button(ui, Pos2::new(x0, y), "Stop", false);
            stop = b.clicked();
            b
        } else {
            let b = button(ui, Pos2::new(x0, y), "Run", t.refusal.is_none());
            start = b.clicked();
            b
        };
        let pr = button(ui, main.rect.max + Vec2::new(CW, -CH), "Presets ▾", false);
        // Not over its own dropdown or the name being typed.
        if !matches!(v.pick, Some(Pick::Presets(..))) && v.naming.is_none() {
            tooltip(
                &ctx,
                &pr,
                "arguments kept under a name, in calls\\<file>.toml beside dlli.exe",
            );
        }
        if pr.clicked() {
            v.pick = match v.pick {
                Some(Pick::Presets(..)) => None,
                _ => Some(Pick::Presets(pr.rect, PickState::default())),
            };
            v.edit = None;
        }
        let d = button(ui, pr.rect.max + Vec2::new(CW, -CH), "Declare", false);
        if let Some(path) = sigs::decl_path(doc) {
            // From the folder dlli is in: `decls\user32.dll.h`.
            let short = match (path.parent().and_then(|d| d.file_name()), path.file_name()) {
                (Some(d), Some(f)) => format!("{}\\{}", d.to_string_lossy(), f.to_string_lossy()),
                _ => path.display().to_string(),
            };
            tooltip(
                &ctx,
                &d,
                &format!("add its declaration to {short} in the Declarations tab"),
            );
        }
        declare = d.clicked();
        let sc = button(ui, d.rect.max + Vec2::new(CW, -CH), "→ Script", false);
        tooltip(
            &ctx,
            &sc,
            "add this call, with these arguments, to the script",
        );
        to_script = sc.clicked();
        let sx = sc.rect.max.x + 2.0 * CW;
        let room = ((rect.max.x - sx) / CW) as usize;
        if let Some(r) = &v.running {
            let secs = r.running.started.elapsed().as_secs_f32();
            let what = if r.loaded { "running" } else { "loading" };
            let s = format!("{} {what} {} … {secs:.1} s", spinner(&ctx), r.export);
            term.text(Pos2::new(sx, y), &truncate(&s, room), Ink::new(p.info));
        }
        if esc {
            stop = running;
        }
    }
    if run {
        start = true;
    }
    y += CH;
    // A preset's name, typed in place.
    let mut save_as = None;
    if let Some(name) = &mut v.naming {
        let w = cols.min(56) as f32 * CW;
        let out = input(
            ui,
            Rect::from_min_size(Pos2::new(x0, y), Vec2::new(w, CH)),
            id.with("preset-name"),
            name,
            "a name for these arguments",
            "save as ",
            true,
        );
        if out.submitted {
            let n = name.trim().to_owned();
            if !n.is_empty() {
                save_as = Some(n);
            }
            v.naming = None;
        } else if out.cancelled {
            v.naming = None;
        }
        y += CH;
    }
    if let Some(n) = save_as {
        v.save_preset(doc, &n);
    }
    if let Some(err) = &v.error {
        term.text(
            Pos2::new(x0, y),
            &truncate(&format!("error: {err}"), cols),
            Ink::new(p.error),
        );
        y += CH;
    }

    // --- results -------------------------------------------------------------
    section(ui, rect, y, "results");
    // Earlier sessions' runs, from calls\<file>.toml.
    v.store(&doc.path);
    let mut clear = false;
    let mut reuse = None;
    let runs = v.history.entry(doc.path.clone()).or_default();
    let clear_r = Rect::from_min_size(Pos2::new(rect.max.x - 8.0 * CW, y), Vec2::new(7.0 * CW, CH));
    if !runs.is_empty() {
        let cr = ui.interact(clear_r, id.with("clear"), Sense::click());
        term.fill(clear_r, p.bg);
        let c = if cr.hovered() { p.error } else { p.fg_muted };
        term.text(clear_r.min + Vec2::new(CW, 0.0), "Clear", Ink::new(c));
        if cr.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        tooltip(
            &ctx,
            &cr,
            "forget the runs of this file, here and in calls\\<file>.toml (presets stay)",
        );
        if cr.clicked() {
            clear = true;
            Select::clear(ui, id.with("results-sel"));
        }
    }
    y += CH;
    // (run, header?) for each line shown.
    let mut lines: Vec<(usize, bool, &Line)> = Vec::new();
    for (k, r) in runs.iter().enumerate() {
        if k > 0 {
            lines.push((k, false, &BLANK));
        }
        if let Some((head, rest)) = r.lines.split_first() {
            lines.push((k, true, head));
            if r.open {
                lines.extend(rest.iter().map(|l| (k, false, l)));
            }
        }
    }
    let res_r = Rect::from_min_max(Pos2::new(rect.min.x, y), rect.max);
    if lines.is_empty() {
        let hint = if v.running.is_some() {
            ""
        } else {
            "Runs show here, newest first."
        };
        term.text(Pos2::new(x0, y), hint, Ink::new(p.fg_faint));
    } else {
        let ink = |r: Role| match r {
            Role::Fg => Ink::new(p.fg),
            Role::Muted => Ink::new(p.fg_muted),
            Role::Faint => Ink::new(p.fg_faint),
            Role::Accent => Ink::new(p.accent).bold(),
            Role::Good => Ink::new(p.success).bold(),
            Role::Warn => Ink::new(p.warning),
            Role::Bad => Ink::new(p.error).bold(),
            Role::Changed => Ink::new(p.highlight),
        };
        let opts = ListOpts::new(ui, id.with("results"))
            .focused(false)
            .no_stagger()
            .bar(egui::Color32::TRANSPARENT, egui::Color32::TRANSPARENT);
        let sel_id = id.with("results-sel");
        let mut sel: Option<Select> = None;
        // A header row under the pointer offers "Reuse" and "Copy" at its
        // right end.
        let copy_x = res_r.max.x - 9.0 * CW;
        let reuse_x = copy_x - 7.0 * CW;
        let now = ctx.input(|i| i.time);
        let copied: Option<(usize, f64)> = ctx.data(|d| d.get_temp(sel_id.with("copied")));
        let just_copied = |k: usize| copied.is_some_and(|(c, t)| c == k && now - t < 1.5);
        let out = list(
            ui,
            res_r,
            lines.len(),
            &mut v.results,
            opts,
            |term, r, st| {
                let (k, head, line) = lines[st.index];
                let mut x = r.min.x + CW;
                if head {
                    let mark = if runs[k].open { "▾ " } else { "▸ " };
                    x = term.text(Pos2::new(x, r.min.y), mark, Ink::new(p.fg_muted));
                }
                sel.get_or_insert_with(|| Select::begin(&term.painter, sel_id, res_r))
                    .row(st.index, r, x);
                let copy = head && st.hovered;
                let end = if copy { reuse_x - CW } else { r.max.x };
                let mut room = ((end - x) / CW).max(0.0) as usize;
                for (s, role) in line {
                    if room == 0 {
                        break;
                    }
                    let s = truncate(s, room);
                    room -= width(&s);
                    x = term.text(Pos2::new(x, r.min.y), &s, ink(*role));
                }
                if copy {
                    let over_reuse = ctx
                        .pointer_hover_pos()
                        .is_some_and(|p| p.x >= reuse_x && p.x < copy_x);
                    let ink = Ink::new(p.accent);
                    term.text(
                        Pos2::new(reuse_x + CW, r.min.y),
                        "Reuse",
                        if over_reuse { ink.underline() } else { ink },
                    );
                    let (label, c) = if just_copied(k) {
                        ("✓ Copied", p.success)
                    } else {
                        ("Copy", p.accent)
                    };
                    term.text(
                        Pos2::new(copy_x, r.min.y),
                        &format!("{label:>8}"),
                        Ink::new(c),
                    );
                }
            },
        );
        let line_text =
            |i: usize| -> String { lines[i].2.iter().map(|(s, _)| s.as_str()).collect() };
        let copy_run = sel.and_then(|s| {
            s.finish(ui, lines.len(), line_text, |row| {
                row.map(|i| vec![("Copy run".to_owned(), lines[i].0)])
                    .unwrap_or_default()
            })
        });
        let at_x = ctx.pointer_interact_pos().map(|p| p.x);
        let on_copy = at_x.is_some_and(|x| x >= copy_x);
        let on_reuse = at_x.is_some_and(|x| x >= reuse_x && x < copy_x);
        let mut toggle = None;
        let mut copy = copy_run;
        if let Some(i) = out.clicked.or(out.activated)
            && let (k, true, _) = lines[i]
        {
            if out.clicked.is_some() && on_copy {
                copy = Some(k);
            } else if out.clicked.is_some() && on_reuse {
                reuse = Some(k);
            } else {
                toggle = Some(k);
            }
        }
        if let Some(k) = copy {
            ctx.copy_text(runs[k].text());
            let now = ctx.input(|i| i.time);
            ctx.data_mut(|d| d.insert_temp(sel_id.with("copied"), (k, now)));
        }
        if let Some(k) = toggle {
            runs[k].open = !runs[k].open;
            Select::clear(ui, sel_id);
        }
    }

    // --- what the buttons and keys asked for -------------------------------------
    if clear {
        v.clear_history(&doc.path);
    }
    if let Some(k) = reuse {
        v.reuse(doc, generation, k);
    }
    if declare {
        v.declare(doc);
    }
    if to_script && let Some(line) = v.script_line(doc) {
        v.to_script = Some(line);
        v.tab = 2;
    }
    if stop && let Some(r) = &v.running {
        r.running.stop();
    }
    if start && v.edit.is_none() && v.naming.is_none() {
        v.start(doc);
    }

    let mut hints: Hints = Vec::new();
    if v.pick.is_some() {
        if matches!(v.pick, Some(Pick::Export(_))) {
            hints.push(("type", "filter"));
        }
        hints.extend([("↑↓", "move"), ("enter", "choose"), ("esc", "cancel")]);
        return hints;
    }
    if v.naming.is_some() {
        hints.extend([("enter", "save preset"), ("esc", "cancel")]);
        return hints;
    }
    if v.edit.is_some() {
        hints.extend([("enter", "keep"), ("tab", "next field"), ("esc", "undo")]);
    } else if v.confirm {
        hints.extend([("enter", "run it"), ("esc", "don't")]);
    } else {
        hints.extend([
            ("↑↓", "move"),
            ("enter", "edit"),
            ("[ ]", "choose"),
            ("←/→", "fold"),
            ("tab", "next field"),
        ]);
    }
    hints.push(("f5/ctrl+enter", "run"));
    if v.running.is_some() {
        hints.push(("esc", "stop"));
    }
    hints
}

static BLANK: Line = Vec::new();
