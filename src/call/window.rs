//! The Call window: an OS window of its own (an egui viewport, with its own
//! keyboard), laid out as VS Code's workbench: dlli's title bar, the side
//! bar (`sidebar.rs`) on the left, the tabs and the one shown, and a row of
//! key hints with the status on its right. It has a taskbar button and
//! isn't owned by dlli's window, so it can sit beside or behind it.

use egui::{
    Context, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, Vec2, ViewportBuilder,
    ViewportCommand, ViewportId,
};

use super::{Ask, CallView, decls, form, panel, script, sidebar};
use crate::config;
use crate::pe::PeDoc;
use crate::sigs;
use crate::tui::grid::{CH, CW, Ink, Term};
use crate::tui::icons;
use crate::tui::menubar::{Item, Menu};
use crate::tui::motion;
use crate::tui::tabs::{self, tabs};
use crate::tui::theme::pal;
use crate::tui::titlebar::{self, titlebar};
use crate::win;

/// Its title, as Windows knows it. It never changes, so [`win::adopt`]
/// can find the window; what's being called shows in the drawn title bar.
const TITLE: &str = "Call · dlli";

/// The icons of Simple Mode (the gutter's run mark), Declarations,
/// Common and Advanced.
const TAB_ICONS: [char; 4] = ['▷', icons::LANG_H, icons::LANG_H, icons::LANG_LUA];

/// What the menus do.
#[derive(Clone, Copy)]
enum Act {
    Save,
    Reveal,
    Close,
    Side,
    Panel,
    Tab(usize),
    Run,
    Stop,
    Find,
    Keys,
    Guide,
}

pub fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("dlli-call")
}

/// Draws the window while `v.open`; closing it clears that. Where it was
/// last (`s.call_window`) and its layout (`s.call_layout`) are kept up to
/// date.
pub fn show(
    ctx: &Context,
    v: &mut CallView,
    doc: Option<&PeDoc>,
    generation: u64,
    s: &mut config::Settings,
) {
    let demangle = s.demangle;
    let config::Settings {
        call_window: place,
        call_layout: layout,
        help,
        ..
    } = s;
    if !v.open {
        return;
    }
    // Where it opens, worked out once: the builder must say the same thing
    // every frame, or egui would move the window back there.
    let made: Option<config::Window> =
        ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(Id::unique("call-made"), || *place));
    let mut builder = ViewportBuilder::default()
        .with_title(TITLE)
        .with_app_id("dlli")
        .with_decorations(false)
        .with_transparent(false)
        .with_taskbar(true)
        .with_inner_size([100.0 * CW, 38.0 * CH])
        .with_min_inner_size([60.0 * CW, 20.0 * CH]);
    if let Some(w) = made {
        builder = builder
            .with_position([w.x as f32, w.y as f32])
            .with_inner_size([w.width as f32, w.height as f32])
            .with_maximized(w.maximized);
    }

    ctx.show_viewport_immediate(viewport_id(), builder, |ui, _| {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let hwnd = ctx.data_mut(|d| {
            let slot = d.get_temp_mut_or_default::<isize>(Id::unique("call-hwnd"));
            if *slot == 0 {
                *slot = win::adopt(TITLE).unwrap_or(0);
            }
            *slot
        });
        if std::mem::take(&mut v.raise) {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }

        let screen = ctx.content_rect();
        ui.painter().rect_filled(screen, 0.0, p.bg);
        let rows = (screen.height() / CH).floor();
        let title_r =
            Rect::from_min_size(screen.min, Vec2::new(screen.width(), titlebar::ROWS * CH));
        let hint_r = Rect::from_min_size(
            Pos2::new(screen.min.x, screen.min.y + (rows - 1.0) * CH),
            Vec2::new(screen.width(), CH),
        );
        let title = match (doc, v.target.as_ref()) {
            (Some(d), Some(t)) => format!("{} — {}", t.res.sig.name, d.file_name),
            (Some(d), None) => d.file_name.clone(),
            (None, _) => String::new(),
        };
        // The tab shown, of the four.
        let was = match (v.tab, v.decls_common) {
            (1, false) => 1,
            (1, true) => 2,
            (2, _) => 3,
            _ => 0,
        };

        // The menus: what the keys do, where they can be found.
        let picked_menu = {
            let script = was == 3;
            let can_run = match was {
                0 => v.target.as_ref().is_some_and(|t| t.refusal.is_none()),
                1 => doc.is_some_and(|d| {
                    let line = decls::editor(v, d).map(|e| e.cursor_line_col().0 as usize);
                    line.is_some_and(|l| v.glyphs.act(l.saturating_sub(1), 0).is_some())
                }),
                2 => false,
                _ => v.script.is_some(),
            };
            let can_stop = if script {
                v.script.as_ref().is_some_and(|s| s.is_running())
            } else {
                v.running.is_some()
            };
            let tab = |k: usize, label: &str| {
                Item::new(label, Act::Tab(k))
                    .key(&format!("ctrl+{}", k + 1))
                    .checked(was == k)
                    .icon(TAB_ICONS[k])
            };
            let menus = [
                Menu {
                    label: "&File",
                    items: vec![
                        Item::new("Save", Act::Save)
                            .key("ctrl+s")
                            .icon(icons::DOWNLOAD),
                        Item::new("Show in dlli", Act::Reveal)
                            .enabled(v.export.is_some())
                            .icon(icons::PACKAGE),
                        Item::Separator,
                        Item::new("Close window", Act::Close)
                            .key("ctrl+w")
                            .icon(icons::X),
                    ],
                },
                Menu {
                    label: "&View",
                    items: vec![
                        Item::new("Side bar", Act::Side)
                            .key("ctrl+b")
                            .checked(layout.side_shown),
                        Item::new("Panel", Act::Panel)
                            .key("ctrl+j")
                            .checked(layout.panel_shown),
                        Item::Separator,
                        tab(0, "Simple Mode"),
                        tab(1, "Declarations"),
                        tab(2, "Common"),
                        tab(3, "Advanced (Scripting)"),
                    ],
                },
                Menu {
                    label: "&Run",
                    items: vec![
                        Item::new("Run", Act::Run)
                            .key(if script { "ctrl+enter" } else { "f5" })
                            .enabled(can_run)
                            .icon(icons::PLAY),
                        Item::new("Stop", Act::Stop)
                            .key(if script { "ctrl+." } else { "esc" })
                            .enabled(can_stop)
                            .icon(icons::STOP),
                        Item::Separator,
                        Item::new("Find export…", Act::Find)
                            .key("ctrl+p")
                            .icon(icons::SEARCH),
                    ],
                },
                Menu {
                    label: "&Help",
                    items: vec![
                        Item::new("User guide", Act::Guide).icon(icons::BOOK),
                        Item::new("Keys", Act::Keys).key("?").icon(icons::KEYBOARD),
                    ],
                },
            ];
            titlebar(ui, title_r, hwnd, "Call", &menus, &title, true).action
        };

        // ctrl+b shows or hides the side bar, ctrl+j the panel; ctrl+p
        // finds an export in the side bar. Taken before the editors see them.
        let (mut toggle_side, mut toggle_panel, mut find) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::B),
                i.consume_key(Modifiers::COMMAND, Key::J),
                i.consume_key(Modifiers::COMMAND, Key::P),
            )
        });
        let (mut menu_tab, mut menu_close) = (None, false);
        match picked_menu {
            Some(Act::Save) => v.save_all(),
            Some(Act::Reveal) => v.reveal = v.export,
            Some(Act::Close) => menu_close = true,
            Some(Act::Side) => toggle_side = true,
            Some(Act::Panel) => toggle_panel = true,
            Some(Act::Tab(k)) => menu_tab = Some(k),
            Some(Act::Run) => v.asked = Some(Ask::Run),
            Some(Act::Stop) => v.asked = Some(Ask::Stop),
            Some(Act::Find) => find = true,
            Some(Act::Keys) => *help = true,
            Some(Act::Guide) => {
                v.guide = Some(match was {
                    1 | 2 => "call.md#declarations",
                    3 => "scripts.md",
                    _ => "call.md",
                })
            }
            None => {}
        }
        if toggle_side {
            layout.side_shown = !layout.side_shown;
        }
        if toggle_panel {
            layout.panel_shown = !layout.panel_shown;
        }
        if find {
            layout.side_shown = true;
            v.side.focus_filter();
        }
        let work = Rect::from_min_max(
            Pos2::new(screen.min.x, title_r.max.y),
            Pos2::new(screen.max.x, hint_r.min.y),
        );
        // The side bar slides in from the left and back out, as the main
        // area makes room; dragging its edge follows the pointer.
        let shown = motion::reveal(
            &ctx,
            Id::unique("call-side-reveal"),
            1.0,
            layout.side_shown,
            f32::INFINITY,
        );
        let main_x = if shown > 0.0 {
            let most = ((work.width() / CW) as u16).saturating_sub(48).max(16);
            let cols = layout.side.clamp(16, most);
            let full = cols as f32 * CW;
            let w = (full * shown).round();
            let side_r = Rect::from_min_size(
                Pos2::new(work.min.x + w - full, work.min.y),
                Vec2::new(full, work.height()),
            );
            let mut side_ui = ui.new_child(egui::UiBuilder::new().max_rect(side_r));
            side_ui.set_clip_rect(Rect::from_min_size(work.min, Vec2::new(w, work.height())));
            if let Some(i) = sidebar::ui(&mut side_ui, side_r, v, doc, demangle, generation) {
                v.save_all();
                v.pick_export(i);
                v.tab = 0;
            }
            // The edge between, dragged to size the side bar.
            let edge = Rect::from_min_size(
                Pos2::new(side_r.max.x, work.min.y),
                Vec2::new(CW, work.height()),
            );
            let drag = ui.interact(edge, Id::unique("call-side-edge"), Sense::drag());
            let lit = drag.hovered() || drag.dragged();
            if lit {
                ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            let x = edge.center().x.round() + 0.5;
            ui.painter().vline(
                x,
                edge.y_range(),
                Stroke::new(
                    if lit { 2.0 } else { 1.0 },
                    if lit { p.accent } else { p.border },
                ),
            );
            if drag.dragged()
                && let Some(at) = drag.interact_pointer_pos()
            {
                layout.side = (((at.x - work.min.x) / CW).round() as u16).clamp(16, most);
            }
            edge.max.x
        } else {
            work.min.x
        };

        // The tabs, then the tab shown.
        let tabs_r = Rect::from_min_size(
            Pos2::new(main_x, work.min.y),
            Vec2::new(work.max.x - main_x, tabs::ROWS * CH),
        );
        // Named for what they're for, with a dot on a file not yet saved;
        // the files they hold are in their tooltips.
        let decls_dir = sigs::decls_dir();
        let dirty = |path: Option<std::path::PathBuf>| {
            path.and_then(|p| v.decl_editors.get(&p))
                .is_some_and(|e| e.dirty())
        };
        let dot = |d: bool| if d { " ●" } else { "" };
        let labels = [
            "Simple Mode".to_owned(),
            format!(
                "Declarations{}",
                dot(doc.is_some_and(|d| dirty(sigs::decl_path(d))))
            ),
            format!(
                "Common{}",
                dot(dirty(decls_dir.as_ref().map(|d| d.join("common.h"))))
            ),
            format!(
                "Advanced (Scripting){}",
                dot(v.script.as_ref().is_some_and(|s| s.editor.dirty()))
            ),
        ];
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let file = doc.map(|d| d.file_name.as_str()).unwrap_or("the file");
        let tips = [
            match &v.target {
                Some(t) => format!("Call {} with arguments you fill in", t.res.sig.name),
                None => "Call an export with arguments you fill in".to_owned(),
            },
            format!("decls\\{file}.h: the C declarations of {file}'s exports"),
            "decls\\common.h: declarations read before every file's own".to_owned(),
            format!("scripts\\{file}.lua: call {file}'s exports from LuaJIT"),
        ];
        let tips: Vec<&str> = tips.iter().map(String::as_str).collect();
        let mut active = was;
        // ctrl+1 to 4 picks one, ctrl+tab goes round them.
        let (picked, next, back) = ctx.input_mut(|i| {
            (
                [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
                    .into_iter()
                    .position(|k| i.consume_key(Modifiers::COMMAND, k)),
                i.consume_key(Modifiers::COMMAND, Key::Tab),
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab),
            )
        });
        if let Some(k) = picked.or(menu_tab) {
            active = k;
        }
        if next {
            active = (active + 1) % labels.len();
        }
        if back {
            active = (active + labels.len() - 1) % labels.len();
        }
        // Before the editors see it: TextEdit takes ctrl+w for "delete a word".
        let close_key = menu_close || ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W));
        tabs(
            ui,
            tabs_r,
            Id::unique("call-tabs"),
            &labels,
            &TAB_ICONS.map(|c| {
                let tone = if c == '▷' {
                    p.accent
                } else {
                    icons::Tone::Info.color(&p)
                };
                (c, tone)
            }),
            &tips,
            &mut active,
        );
        if active != was {
            v.save_all();
            v.tab = [0, 1, 1, 2][active];
            v.decls_common = active == 2;
        }
        let mut body = Rect::from_min_max(
            Pos2::new(main_x, tabs_r.max.y + CH),
            Pos2::new(screen.max.x, hint_r.min.y),
        );
        // The panel takes the bottom of it.
        let room = body.height();
        // It rises from the bottom edge and sinks back, as the tab above
        // makes room.
        let rise = motion::reveal(
            &ctx,
            Id::unique("call-panel-reveal"),
            1.0,
            layout.panel_shown,
            f32::INFINITY,
        );
        let panel_r = (rise > 0.0).then(|| {
            let full = panel::rows(layout.panel, room) as f32 * CH;
            let h = (full * rise).round();
            let r = Rect::from_min_size(
                Pos2::new(main_x, body.max.y - h),
                Vec2::new(body.max.x - main_x, full),
            );
            let clip = Rect::from_min_max(r.min, body.max);
            body.max.y = r.min.y - CH * 0.5 * rise;
            (r, clip)
        });
        if v.tab > 0
            && let Some(d) = doc
        {
            v.sync(d, generation);
        }
        let mut hints = match v.tab {
            1 => decls::ui(ui, body, v, doc),
            2 => script::ui(ui, body, v, doc),
            _ => form::ui(ui, body, v, doc, generation, demangle),
        };
        // A Run or Stop the tab had no use for doesn't wait for the next.
        v.asked = None;
        if let Some((r, clip)) = panel_r {
            let mut panel_ui = ui.new_child(egui::UiBuilder::new().max_rect(r));
            panel_ui.set_clip_rect(clip);
            match panel::ui(&mut panel_ui, r, v, doc, generation, room) {
                Some(0) => layout.panel_shown = false,
                Some(n) => layout.panel = n,
                None => {}
            }
        }
        hints.push(("ctrl+tab", "next tab"));
        // Unless the tab says it already (Simple Mode with no export).
        if !hints.iter().any(|(k, _)| *k == "ctrl+p") {
            hints.push(("ctrl+p", "find export"));
        }
        if !layout.panel_shown {
            hints.push(("ctrl+j", "results and output"));
        }

        // The status, on the right as VS Code has it: a run going, where
        // the export's declaration is from, the bitness, and the cursor.
        let mut status: Vec<String> = Vec::new();
        if v.running.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            status.push(format!("{} running", crate::tui::widgets::spinner(&ctx)));
        }
        if v.tab == 0
            && let Some(t) = &v.target
        {
            status.push(format!("declared from {}", t.res.source.label()));
        }
        if let Some(d) = doc {
            match crate::runner::ptr_size(d.machine) {
                Some(8) => status.push("x64".into()),
                Some(4) => status.push("x86".into()),
                _ => {}
            }
        }
        let cursor = match (v.tab, doc) {
            (1, Some(d)) => decls::editor(v, d).map(|e| e.cursor_line_col()),
            (2, _) => v.script.as_ref().map(|s| s.editor.cursor_line_col()),
            _ => None,
        };
        if let Some((l, c)) = cursor {
            status.push(format!("Ln {l}, Col {c}"));
        }
        let status = if status.is_empty() {
            String::new()
        } else {
            format!(" {} ", status.join("  ·  "))
        };
        let status_w = crate::tui::grid::width(&status) as f32 * CW;

        // The key hints, short of the status: `?` or a click hides them, as
        // in dlli's own window, and the choice is the same `help` setting.
        let term = Term::new(ui.painter().clone());
        term.fill(Rect::from_min_max(hint_r.min, screen.max), p.bg_bar);
        let hints_r = Rect::from_min_max(
            hint_r.min,
            Pos2::new(hint_r.max.x - status_w - 2.0 * CW, hint_r.max.y),
        );
        *help = crate::tui::statusbar::help(ui, hints_r, &hints, *help, true);
        if !status.is_empty() {
            term.text_right(
                Pos2::new(hint_r.max.x - CW, hint_r.min.y),
                &status,
                Ink::new(p.fg_bar),
            );
        }

        let close = close_key || ctx.input(|i| i.viewport().close_requested());
        crate::app::track(&ctx, place);
        if close {
            // A script dies with its window, as one run from a terminal would.
            v.shut("the Call window was closed");
            v.open = false;
            v.pick = None;
            v.edit = None;
            // A new window next time: it opens where this one was, and gets set up again.
            ctx.data_mut(|d| {
                d.remove::<Option<config::Window>>(Id::unique("call-made"));
                d.remove::<isize>(Id::unique("call-hwnd"));
            });
        }
    });
}
