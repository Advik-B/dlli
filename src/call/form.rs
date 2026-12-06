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
use super::{Ask, CallView, Edit, FieldError, Pick, Target, arg_names, extra_type};
use crate::ctype::encode::default_value;
use crate::ctype::{Type, doxy};
use crate::editor::highlight;
use crate::panels::shown_name;
use crate::pe::{Kind, PeDoc};
use crate::runner;
use crate::tui::grid::{CH, CW, Ink, STROKE_HEAVY, STROKE_LIGHT, Term, truncate, width};
use crate::tui::input::{input, select_all};
use crate::tui::list::{Fold, ListOpts, list};
use crate::tui::motion::{self, Ease};
use crate::tui::pick::{PickItem, PickOut, PickState, pick};
use crate::tui::presence::{self, Exit, Look};
use crate::tui::select::Select;
use crate::tui::theme::pal;
use crate::tui::tokens;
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
    let asked = v.asked.take();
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

    // An open dropdown takes the keys before anything else here.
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
    if let Some((path, k)) = picked_choice {
        v.pick = None;
        if let Some(t) = &mut v.target
            && args::choose(&t.res.db, &mut t.args, &path, k)
        {
            v.error = None;
            v.field_error = None;
        }
    }

    let mut y = rect.min.y;
    let Some(t) = &mut v.target else {
        term.text(
            Pos2::new(x0, y),
            &truncate(
                "Pick an export in the side bar (ctrl+p finds one), or press r on one in dlli's Exports.",
                cols,
            ),
            Ink::new(p.fg_muted),
        );
        return vec![("ctrl+p", "find an export")];
    };

    // --- the signature card --------------------------------------------------
    // Its name and what's known of it, with links to its declaration and to
    // it in dlli's own Exports.
    let e = &doc.exports[t.export];
    let key = super::export_key(doc, t.export);
    let name = match shown_name(e.name.as_deref(), e.demangled.as_deref(), demangle) {
        "" => format!("#{}", e.ordinal),
        n => n.to_owned(),
    };
    let mut x = term.text(
        Pos2::new(x0, y),
        &truncate(&name, cols.saturating_sub(24)),
        Ink::new(p.fg).bold(),
    ) + 2.0 * CW;
    let tone = if t.res.source.unverified() {
        Tone::Muted
    } else {
        Tone::Badge
    };
    x = badge(&term, &ctx, Pos2::new(x, y), t.res.source.label(), tone) + CW;
    // On the right, links; the chips have what room is left between, the
    // declaration's link going first and the one to dlli's Exports last.
    let mut right = rect.max.x - CW;
    let link = |right: &mut f32, label: &str, tip: &str, k: u8, left: f32| -> bool {
        let w = width(label) as f32 * CW;
        if *right - w < left + CW {
            return false;
        }
        let r = Rect::from_min_size(Pos2::new(*right - w, y), Vec2::new(w, CH));
        let resp = ui.interact(r, id.with(("card-link", k)), Sense::click());
        let ink = Ink::new(if resp.hovered() { p.accent } else { p.fg_muted });
        term.text(
            r.min,
            label,
            if resp.hovered() { ink.underline() } else { ink },
        );
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        tooltip(&ctx, &resp, tip);
        *right = r.min.x - 2.0 * CW;
        resp.clicked()
    };
    let declare = link(
        &mut right,
        "Edit declaration ↗",
        "open its declaration (added if it isn't there) to fix it up",
        1,
        x,
    );
    let conv = if t.res.db.ptr == 8 {
        "x64".to_owned()
    } else {
        t.res.sig.conv.keyword().trim_start_matches('_').to_owned()
    };
    let mut chips = vec![conv, format!("@{}", e.ordinal)];
    if let Some(rva) = e.rva {
        chips.push(format!("RVA {rva:X}"));
    }
    let mut chips_end = x;
    for c in &chips {
        let w = (width(c) + 3) as f32 * CW;
        if chips_end + w < right - 16.0 * CW {
            chips_end = badge(&term, &ctx, Pos2::new(chips_end, y), c, Tone::Muted) + CW;
        }
    }
    let reveal = link(
        &mut right,
        "Show in dlli ↗",
        "show it in dlli's Exports",
        0,
        chips_end,
    );
    y += CH + 4.0;

    // The prototype, coloured as C, wrapped between its parameters.
    let proto = t.res.db.prototype(&t.res.sig);
    let spans = highlight::spans(highlight::Lang::C, &proto);
    let lines = wrap_prototype(&proto, cols);
    let most = 4;
    for (k, (from, to)) in lines.iter().enumerate().take(most) {
        let indent = if k == 0 { 0 } else { 4 };
        let mut at = Pos2::new(x0 + indent as f32 * CW, y);
        let last = k + 1 == most && lines.len() > most;
        let to = if last {
            (*from..*to).len().min(cols.saturating_sub(indent + 2)) + from
        } else {
            *to
        };
        let mut i = *from;
        while i < to {
            let (kind, end) = spans
                .iter()
                .find(|(r, _)| r.start <= i && i < r.end)
                .map_or((highlight::Kind::Plain, to), |(r, k)| (*k, r.end.min(to)));
            // Up to the next span when this char is outside them all.
            let end = if kind == highlight::Kind::Plain {
                spans
                    .iter()
                    .map(|(r, _)| r.start)
                    .filter(|&s0| s0 > i)
                    .min()
                    .map_or(end, |s0| s0.min(end))
            } else {
                end
            };
            let piece = &proto[i..end];
            at.x = term.text(at, piece, Ink::new(kind.color(&p)).plain());
            i = end;
        }
        if last {
            term.text(at, " …", Ink::new(p.fg_faint));
        }
        y += CH;
    }
    if lines.len() > most {
        let r = Rect::from_min_size(
            Pos2::new(x0, y - most as f32 * CH),
            Vec2::new(cols as f32 * CW, most as f32 * CH),
        );
        let resp = ui.interact(r, id.with("proto"), Sense::hover());
        tooltip(&ctx, &resp, &proto);
    }

    // What its doc comment says of it, in two lines at most.
    let docs = t.res.db.docs.get(&t.res.sig.name).map(|d| doxy::split(d));
    if let Some(d) = &docs {
        let summary = d.text.split("\n\n").next().unwrap_or("").replace('\n', " ");
        let summary = summary.trim();
        if !summary.is_empty() {
            let wrapped = wrap_words(summary, cols);
            for (k, l) in wrapped.iter().take(2).enumerate() {
                let l = if k == 1 && wrapped.len() > 2 {
                    truncate(&format!("{l} …"), cols)
                } else {
                    l.clone()
                };
                term.text(Pos2::new(x0, y), &l, Ink::new(p.fg_muted));
                y += CH;
            }
            if wrapped.len() > 2 {
                let r = Rect::from_min_size(
                    Pos2::new(x0, y - 2.0 * CH),
                    Vec2::new(cols as f32 * CW, 2.0 * CH),
                );
                let resp = ui.interact(r, id.with("doc"), Sense::hover());
                tooltip(&ctx, &resp, &d.text);
            }
        }
    }
    y += 4.0;

    // Anything else worth knowing about it.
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
            format!(" (+{} more in PROBLEMS)", s.errors.len() - 1)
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
        rows.len().min(room.saturating_sub(6).max(3))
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
    // `in`, `out` or `in out`, from the argument's SAL.
    let tags: Vec<Option<&str>> = rows
        .iter()
        .map(|r| {
            let p = t.res.sig.params.get(r.path[0]).filter(|_| r.depth == 0)?;
            p.sal.tag()
        })
        .collect();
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
                    let (mut tx, mut room) = (x + CW, room);
                    if let Some(tag) = tags[st.index]
                        && room > tag.len() + 4
                    {
                        tx = term.text(Pos2::new(tx, r.min.y), tag, Ink::new(accent).plain()) + CW;
                        room -= tag.len() + 1;
                    }
                    term.text(Pos2::new(tx, r.min.y), &truncate(&row.ty, room), ink);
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
        // A new complaint shakes once, with its message there to say why;
        // it fades in, and out when it's settled.
        let key = Id::unique((&fe.path, &fe.text));
        let now = ctx.input(|i| i.time);
        let shook: Option<(Id, f64)> = ctx.data(|d| d.get_temp(id.with("field-error-at")));
        let since = match shook {
            Some((k, at)) if k == key => at,
            _ => {
                ctx.data_mut(|d| d.insert_temp(id.with("field-error-at"), (key, now)));
                now
            }
        };
        let dx = motion::shake(&ctx, (now - since) as f32);
        let strip = Rect::from_min_size(
            Pos2::new(x - CW + dx, row.max.y),
            Vec2::new((width(&text) + 2) as f32 * CW, CH),
        );
        let layer = LayerId::new(Order::Foreground, id.with("field-error"));
        presence::keep(
            &ctx,
            layer,
            Look::slide(Vec2::new(0.0, -2.0), Exit::Fade).fast(),
        );
        let et = Term::new(ctx.layer_painter(layer));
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

    // What the doc comment says of the selected argument.
    if let Some(d) = &docs
        && let Some(r) = rows.get(t.list.selected)
        && let Some(name) = r.path.first().and_then(|&k| t.names.get(k))
        && let Some((_, text)) = d.params.iter().find(|(n, _)| n == name)
    {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let line = format!("{name}: {text}");
        let r = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(cols as f32 * CW, CH));
        term.text(r.min, &truncate(&line, cols), Ink::new(p.fg_faint));
        if width(&line) > cols {
            let resp = ui.interact(r, id.with("param-doc"), Sense::hover());
            tooltip(&ctx, &resp, &text);
        }
        y += CH;
    }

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
        let sc = button(ui, pr.rect.max + Vec2::new(CW, -CH), "→ Script", false);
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
        if esc || asked == Some(Ask::Stop) {
            stop = running;
        }
    }
    if run || asked == Some(Ask::Run) {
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

    // --- the last run, as a notebook shows a cell's output ---------------------
    y += CH * 0.5;
    let runs: Vec<&super::runs::Run> = v
        .history
        .get(&doc.path)
        .map(|h| h.iter().filter(|r| r.export == key).collect())
        .unwrap_or_default();
    let running_this = v.running.as_ref().is_some_and(|r| r.export == key);
    let n = runs.len();
    let mut x = term.text(
        Pos2::new(x0, y),
        &if n == 0 && !running_this {
            "[ ]".to_owned()
        } else {
            format!("[{}]", n + usize::from(running_this))
        },
        Ink::new(p.fg_faint).plain(),
    ) + CW;
    if running_this {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let secs = v
            .running
            .as_ref()
            .map_or(0.0, |r| r.running.started.elapsed().as_secs_f32());
        term.text(
            Pos2::new(x, y),
            &format!("{} running … {}", spinner(&ctx), elapsed(secs)),
            Ink::new(p.info),
        );
    } else if let Some(run) = runs.first() {
        x = term.text(
            Pos2::new(x, y),
            run.level.mark(),
            Ink::new(run.level.color(&ctx)),
        ) + CW;
        // Its first line without the time, which goes on the right.
        let at = super::runs::when(run.at);
        let right = term.text_right(Pos2::new(rect.max.x - CW, y), &at, Ink::new(p.fg_faint));
        let mut room = (((right - x) / CW) as usize).saturating_sub(2);
        if let Some(head) = run.lines.first() {
            for (s, role) in head.iter().skip(1) {
                if room == 0 {
                    break;
                }
                let s = truncate(s.trim_start(), room);
                room = room.saturating_sub(width(&s) + 1);
                x = term.text(Pos2::new(x, y), &s, role_ink(*role, &p)) + CW;
            }
        }
        y += CH;
        // Then what else it gave back, as much as fits.
        let fit = ((rect.max.y - y) / CH).floor().max(0.0) as usize;
        let rest = &run.lines[1.min(run.lines.len())..];
        let shown = if rest.len() > fit {
            fit.saturating_sub(1)
        } else {
            rest.len()
        };
        for line in &rest[..shown] {
            let mut x = x0 + 4.0 * CW;
            let mut room = cols.saturating_sub(4);
            for (s, role) in line {
                if room == 0 {
                    break;
                }
                let s = truncate(s, room);
                room -= width(&s);
                x = term.text(Pos2::new(x, y), &s, role_ink(*role, &p));
            }
            y += CH;
        }
        if shown < rest.len() {
            term.text(
                Pos2::new(x0 + 4.0 * CW, y),
                &format!("… {} more lines in RESULTS", rest.len() - shown),
                Ink::new(p.fg_faint),
            );
        }
    } else {
        term.text(
            Pos2::new(x, y),
            "not run yet: F5 runs it, and what it gives back shows here",
            Ink::new(p.fg_faint),
        );
    }

    // --- what the buttons and keys asked for -------------------------------------
    if declare {
        v.declare(doc);
    }
    if reveal {
        v.reveal = Some(v.export.unwrap_or(0));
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

/// The file's runs, newest first, in `rect`: the panel's RESULTS. A run's
/// first line opens it; Reuse and Copy show at its end under the pointer.
pub(super) fn results(ui: &mut Ui, rect: Rect, v: &mut CallView, doc: &PeDoc, generation: u64) {
    let ctx = ui.ctx().clone();
    let p = pal(&ctx);
    let id = Id::unique("call-form");
    let term = Term::new(ui.painter_at(rect));
    let x0 = rect.min.x + CW;
    // Earlier sessions' runs, from calls\<file>.toml.
    v.store(&doc.path);
    let mut reuse = None;
    let runs = v.history.entry(doc.path.clone()).or_default();
    // The newest run, just made, rises half a row as it fades up.
    let rise = arrived(&ctx, &doc.path, runs.first().map(|r| r.at))
        .map(|t| motion::progress(&ctx, t, 0.0, tokens::DURATION_BASE, Ease::Glide));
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
    let res_r = rect;
    if lines.is_empty() {
        let hint = if v.running.is_some() {
            ""
        } else {
            "Runs show here, newest first."
        };
        term.text(Pos2::new(x0, rect.min.y), hint, Ink::new(p.fg_faint));
    } else {
        let ink = |r: Role| role_ink(r, &p);
        // A run opening grows a gap its lines slide into; one closing keeps
        // a copy of them fading in a gap that shuts.
        let now = ctx.input(|i| i.time);
        let visible = (res_r.height() / CH) as usize;
        let head_of = |k: usize| lines.iter().position(|&(j, h, _)| j == k && h);
        let opened: Option<(usize, f64)> = ctx.data(|d| d.get_temp(id.with("run-opened")));
        let closing: Option<(usize, f64, std::sync::Arc<Vec<Line>>)> =
            ctx.data(|d| d.get_temp(id.with("run-closing")));
        let mut fold = None;
        let mut ghost = None;
        if let Some((k, when)) = opened
            && runs.get(k).is_some_and(|r| r.open)
            && let Some(at) = head_of(k)
        {
            let len = runs[k].lines.len().saturating_sub(1);
            let full = len.min(visible) as f32;
            let g = motion::progress(
                &ctx,
                (now - when) as f32,
                0.0,
                tokens::DURATION_BASE,
                Ease::Glide,
            );
            if g < 1.0 {
                fold = Some(Fold {
                    at,
                    len,
                    gap: g * full,
                    full,
                });
            }
        }
        if let Some((k, when, kept)) = &closing
            && runs.get(*k).is_some_and(|r| !r.open)
            && let Some(at) = head_of(*k)
        {
            let g = motion::progress(
                &ctx,
                (now - when) as f32,
                0.0,
                tokens::DURATION_FAST,
                Ease::Glide,
            );
            if g < 1.0 {
                let gap = (1.0 - g) * kept.len() as f32;
                fold = Some(Fold {
                    at,
                    len: 0,
                    gap,
                    full: 0.0,
                });
                ghost = Some((kept.clone(), gap, 1.0 - g));
            }
        }
        let opts = ListOpts::new(ui, id.with("results"))
            .focused(false)
            .no_stagger()
            .bar(egui::Color32::TRANSPARENT, egui::Color32::TRANSPARENT)
            .fold(fold);
        let sel_id = id.with("results-sel");
        let mut sel: Option<Select> = None;
        // A header row under the pointer offers "Reuse" and "Copy" at its
        // right end.
        let copy_x = res_r.max.x - 9.0 * CW;
        let reuse_x = copy_x - 7.0 * CW;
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
                let mut term = term.clone();
                let mut r = r;
                if k == 0
                    && let Some(a) = rise.filter(|&a| a < 1.0)
                {
                    term.painter.multiply_opacity(a);
                    r = r.translate(Vec2::new(0.0, (1.0 - a) * CH / 2.0));
                }
                let term = &term;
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
                    // "Copy" turns into "✓ Copied" and back, the colour fading.
                    let c = motion::tween(
                        &ctx,
                        sel_id.with(("copy-c", k)),
                        c,
                        tokens::DURATION_FAST,
                        Ease::Linear,
                    );
                    term.text(
                        Pos2::new(copy_x, r.min.y),
                        &format!("{label:>8}"),
                        Ink::new(c),
                    );
                }
            },
        );
        // The lines of a run just closed, fading in what's left of their gap.
        if let (Some((kept, gap, alpha)), Some(y0)) = (ghost, out.fold_y) {
            let clip = Rect::from_min_max(
                Pos2::new(res_r.min.x, y0),
                Pos2::new(res_r.max.x, y0 + gap * CH),
            )
            .intersect(res_r);
            if clip.is_positive() {
                let mut painter = ui.painter_at(clip);
                painter.multiply_opacity(alpha);
                let t = Term::new(painter);
                for (j, line) in kept.iter().enumerate() {
                    let mut x = res_r.min.x + CW;
                    let y = y0 + j as f32 * CH;
                    if y >= clip.max.y {
                        break;
                    }
                    for (s, role) in line {
                        x = t.text(Pos2::new(x, y), s, ink(*role));
                    }
                }
            }
        }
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
            ctx.data_mut(|d| {
                if runs[k].open {
                    d.insert_temp(id.with("run-opened"), (k, now));
                    d.remove::<(usize, f64, std::sync::Arc<Vec<Line>>)>(id.with("run-closing"));
                } else {
                    let kept: Vec<Line> = runs[k]
                        .lines
                        .iter()
                        .skip(1)
                        .take(visible)
                        .cloned()
                        .collect();
                    d.insert_temp(id.with("run-closing"), (k, now, std::sync::Arc::new(kept)));
                    d.remove::<(usize, f64)>(id.with("run-opened"));
                }
            });
            Select::clear(ui, sel_id);
        }
    }

    if let Some(k) = reuse {
        v.reuse(doc, generation, k);
    }
}

/// Seconds since the newest run of `path` arrived, the one at `newest`, or
/// None when it didn't just arrive (runs read from disk aren't arrivals).
pub(super) fn arrived(
    ctx: &egui::Context,
    path: &std::path::Path,
    newest: Option<jiff::Timestamp>,
) -> Option<f32> {
    let id = Id::unique(("call-run-arrived", path));
    let now = ctx.input(|i| i.time);
    let key = newest.map(|t| t.as_nanosecond());
    let seen: Option<(Option<i128>, Option<f64>)> = ctx.data(|d| d.get_temp(id));
    let at = match seen {
        Some((last, at)) if last == key => at,
        _ => newest
            .filter(|t| jiff::Timestamp::now().duration_since(*t).as_secs_f64() < 3.0)
            .map(|_| now),
    };
    ctx.data_mut(|d| d.insert_temp(id, (key, at)));
    at.map(|t| (now - t) as f32)
}

/// How a part of a run's line is drawn.
fn role_ink(r: Role, p: &crate::tui::tokens::Palette) -> Ink {
    match r {
        Role::Fg => Ink::new(p.fg),
        Role::Muted => Ink::new(p.fg_muted),
        Role::Faint => Ink::new(p.fg_faint),
        Role::Accent => Ink::new(p.accent).bold(),
        Role::Good => Ink::new(p.success).bold(),
        Role::Warn => Ink::new(p.warning),
        Role::Bad => Ink::new(p.error).bold(),
        Role::Changed => Ink::new(p.highlight),
    }
}

/// A running time as VS Code's notebooks show it: `0.4s`, `12.1s`, `2m 3.4s`.
fn elapsed(secs: f32) -> String {
    if secs < 60.0 {
        format!("{secs:.1}s")
    } else {
        format!("{}m {:.1}s", (secs / 60.0) as u32, secs % 60.0)
    }
}

/// Forgets the file's runs (RESULTS' Clear).
pub(super) fn clear_results(ui: &Ui, v: &mut CallView, doc: &PeDoc) {
    v.clear_history(&doc.path);
    Select::clear(ui, Id::unique("call-form").with("results-sel"));
}

static BLANK: Line = Vec::new();

/// Where to break a prototype to fit `cols`: after the `(` and after each
/// `, ` that would run past the edge. Byte ranges into it.
fn wrap_prototype(proto: &str, cols: usize) -> Vec<(usize, usize)> {
    let cols = cols.max(20);
    if width(proto) <= cols {
        return vec![(0, proto.len())];
    }
    // The places it may break: after the `(` and after each `, `.
    let mut breaks: Vec<usize> = Vec::new();
    if let Some(i) = proto.find('(') {
        breaks.push(i + 1);
    }
    let mut depth = 0;
    for (i, c) in proto.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 1 => breaks.push(i + 2),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut from = 0;
    let mut last = None;
    for &b in &breaks {
        let room = if out.is_empty() { cols } else { cols - 4 };
        if b > proto.len() {
            break;
        }
        if width(&proto[from..b]) > room
            && let Some(l) = last
        {
            out.push((from, l));
            from = l;
        }
        last = Some(b);
    }
    let room = if out.is_empty() { cols } else { cols - 4 };
    if width(&proto[from..]) > room
        && let Some(l) = last.filter(|&l| l > from)
    {
        out.push((from, l));
        from = l;
    }
    out.push((from, proto.len()));
    out
}

/// Text in lines of `cols` at most, broken between words.
fn wrap_words(text: &str, cols: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    for w in text.split_whitespace() {
        if !line.is_empty() && width(&line) + 1 + width(w) > cols {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(w);
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_prototype_breaks_between_parameters() {
        let p = "HANDLE CreateFileW(LPCWSTR lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode)";
        let lines: Vec<&str> = wrap_prototype(p, 40)
            .iter()
            .map(|&(a, b)| &p[a..b])
            .collect();
        assert_eq!(
            lines,
            [
                "HANDLE CreateFileW(LPCWSTR lpFileName, ",
                "DWORD dwDesiredAccess, ",
                "DWORD dwShareMode)"
            ]
        );
        assert_eq!(wrap_prototype("int f(void)", 40), [(0, 11)]);
    }

    #[test]
    fn times_read_as_notebooks_write_them() {
        assert_eq!(elapsed(0.42), "0.4s");
        assert_eq!(elapsed(123.4), "2m 3.4s");
    }

    #[test]
    fn words_wrap() {
        assert_eq!(
            wrap_words("one two three four", 9),
            ["one two", "three", "four"]
        );
    }
}
