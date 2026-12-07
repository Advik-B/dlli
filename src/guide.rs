//! The user guide: `docs/user/*.md`, bundled into the exe, in a window of
//! its own (Help › User guide, in dlli's window or the Call window), so it
//! can sit beside what it explains. Its pages are tabs, laid out by the
//! cards' Markdown (`editor::card::page`) to a readable width; a link to
//! another page goes there, to the heading it names. Its text can be
//! selected and copied.

use egui::{
    Color32, Context, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Sense, Vec2, ViewportBuilder,
    ViewportCommand, ViewportId,
};

use crate::editor::card::{self, Page};
use crate::tui::frame;
use crate::tui::grid::{CH, CW, Term};
use crate::tui::icons;
use crate::tui::motion::{self, Ease};
use crate::tui::select::Select;
use crate::tui::tabs::{self, tabs};
use crate::tui::theme::pal;
use crate::tui::titlebar::{self, titlebar};
use crate::tui::tokens;
use crate::win;

/// The pages, in order: their files' names (as links give them), and
/// their text. Every page in `docs/user` is here (a test sees to it).
pub const PAGES: [(&str, &str); 3] = [
    ("call.md", include_str!("../docs/user/call.md")),
    ("scripts.md", include_str!("../docs/user/scripts.md")),
    (
        "troubleshooting.md",
        include_str!("../docs/user/troubleshooting.md"),
    ),
];

const TITLE: &str = "Guide · dlli";

/// The widest the text gets, in columns: wider is hard to read.
const MEASURE: usize = 88;

fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("dlli-guide")
}

#[derive(Default)]
pub struct Guide {
    open: bool,
    raise: bool,
    page: usize,
    /// The first line shown.
    top: f32,
    /// A heading to scroll to once the page is laid out.
    goto: Option<String>,
    /// The page laid out: for (which, its width, the text's colour).
    laid: Option<((usize, usize, Color32), Page)>,
}

impl Guide {
    /// Opens it, or brings it to the front, at `to`: a page's file name,
    /// with a heading's anchor after `#` if it's to start there.
    pub fn open_at(&mut self, to: &str) {
        self.open = true;
        self.raise = true;
        self.go(to);
    }

    /// Goes to `to` (as a link gives it). False when it's no page here.
    fn go(&mut self, to: &str) -> bool {
        let (file, anchor) = to.split_once('#').unwrap_or((to, ""));
        let page = if file.is_empty() {
            Some(self.page)
        } else {
            PAGES.iter().position(|(f, _)| *f == file)
        };
        let Some(page) = page else {
            return false;
        };
        if page != self.page {
            self.page = page;
            self.top = 0.0;
        }
        if anchor.is_empty() {
            self.top = 0.0;
        } else {
            self.goto = Some(anchor.to_owned());
        }
        true
    }
}

/// A page's title: its first heading.
fn title(md: &str) -> &str {
    md.lines()
        .find_map(|l| l.strip_prefix("# "))
        .unwrap_or("Guide")
}

/// Draws the window while it's open; closing it shuts it.
pub fn show(ctx: &Context, g: &mut Guide) {
    if !g.open {
        return;
    }
    let builder = ViewportBuilder::default()
        .with_title(TITLE)
        .with_app_id("dlli")
        .with_decorations(false)
        .with_transparent(false)
        .with_taskbar(true)
        .with_inner_size([(MEASURE + 8) as f32 * CW, 40.0 * CH])
        .with_min_inner_size([48.0 * CW, 16.0 * CH]);
    ctx.show_viewport_immediate(viewport_id(), builder, |ui, _| {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let hwnd = ctx.data_mut(|d| {
            let slot = d.get_temp_mut_or_default::<isize>(Id::unique("guide-hwnd"));
            if *slot == 0 {
                *slot = win::adopt(TITLE).unwrap_or(0);
            }
            *slot
        });
        if std::mem::take(&mut g.raise) {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        let screen = ctx.content_rect();
        ui.painter().rect_filled(screen, 0.0, p.bg);
        let title_r =
            Rect::from_min_size(screen.min, Vec2::new(screen.width(), titlebar::ROWS * CH));
        let _ = titlebar::<()>(ui, title_r, hwnd, "Guide", &[], "", false);

        // The pages as tabs: ctrl+tab goes round them.
        let tabs_r = Rect::from_min_size(
            Pos2::new(screen.min.x, title_r.max.y),
            Vec2::new(screen.width(), tabs::ROWS * CH),
        );
        let labels: Vec<&str> = PAGES.iter().map(|(_, md)| title(md)).collect();
        let mut active = g.page;
        let (next, back, close_key) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::Tab),
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab),
                i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::COMMAND, Key::W),
            )
        });
        if next {
            active = (active + 1) % PAGES.len();
        }
        if back {
            active = (active + PAGES.len() - 1) % PAGES.len();
        }
        tabs(
            ui,
            tabs_r,
            Id::unique("guide-tabs"),
            &labels,
            &vec![(icons::BOOK, p.info); labels.len()],
            &[],
            &mut active,
        );
        if active != g.page {
            g.page = active;
            g.top = 0.0;
        }

        // The page, under a blank row, centred when the window is wide.
        let body = Rect::from_min_max(
            Pos2::new(screen.min.x, tabs_r.max.y + CH),
            Pos2::new(screen.max.x, screen.max.y - CH),
        );
        let room = ((body.width() / CW) as usize).saturating_sub(5);
        let cols = room.clamp(20, MEASURE);
        let key = (g.page, cols, p.fg);
        if g.laid.as_ref().is_none_or(|(k, _)| *k != key) {
            g.laid = Some((key, card::page(PAGES[g.page].1, cols, &p)));
        }
        let Some((_, page)) = &g.laid else { return };
        let lines = &page.lines;
        let rows = ((body.height() / CH).floor() as usize).max(1);
        let most = lines.len().saturating_sub(rows) as f32;
        if let Some(a) = g.goto.take()
            && let Some((_, l)) = page.heads.iter().find(|(h, _)| *h == a)
        {
            g.top = *l as f32;
        }
        // The wheel over it, and the keys that scroll.
        let over = ctx.pointer_hover_pos().is_some_and(|q| body.contains(q));
        let (wheel, step) = ctx.input_mut(|i| {
            let wheel = if over {
                std::mem::take(&mut i.smooth_scroll_delta.y)
            } else {
                0.0
            };
            let page = rows.saturating_sub(2).max(1) as f32;
            let mut step = 0.0;
            for (k, by) in [
                (Key::ArrowDown, 1.0),
                (Key::ArrowUp, -1.0),
                (Key::PageDown, page),
                (Key::PageUp, -page),
                (Key::End, f32::INFINITY),
                (Key::Home, f32::NEG_INFINITY),
            ] {
                if i.consume_key(Modifiers::NONE, k) {
                    step += by;
                }
            }
            (wheel, step)
        });
        g.top = (g.top - wheel / CH + step).clamp(0.0, most);
        // The scroll bar down the right edge: press to jump, drag to scroll.
        let n = lines.len().max(1) as f32;
        let track = Rect::from_min_max(
            Pos2::new(body.max.x - CW, body.min.y),
            Pos2::new(body.max.x - CW + 3.0, body.max.y),
        );
        let hit = Rect::from_min_max(Pos2::new(body.max.x - 1.5 * CW, body.min.y), body.max);
        let thumb = (g.top / n, rows as f32 / n);
        let bar = frame::scroll_bar(
            ui,
            Id::unique("guide-bar"),
            track,
            hit,
            thumb.0,
            thumb.1,
            CH,
        );
        let glide = Id::unique("guide-top");
        if let Some(s) = bar.seek {
            g.top = (s.to * n).round().clamp(0.0, most);
            // Dragged, the page follows the pointer at once.
            if s.snap {
                motion::jump(&ctx, glide, g.top.round());
            }
        }
        // The wheel, the keys and links to headings glide the page to the
        // whole row it settles on; a new page starts where it starts.
        if g.page
            != ctx
                .data(|d| d.get_temp(glide.with("page")))
                .unwrap_or(usize::MAX)
        {
            ctx.data_mut(|d| d.insert_temp(glide.with("page"), g.page));
            motion::jump(&ctx, glide, g.top.round());
        }
        let shown = motion::tween(
            &ctx,
            glide,
            g.top.round(),
            tokens::DURATION_FAST,
            Ease::Glide,
        );
        let first = shown.floor().max(0.0) as usize;
        let frac = shown - first as f32;

        let x0 = body.min.x + (room.saturating_sub(cols) / 2 + 2) as f32 * CW;
        // Not over the scroll bar, so dragging it doesn't select text.
        let text_clip = Rect::from_min_max(
            Pos2::new(x0 - CW, body.min.y),
            Pos2::new(hit.min.x, body.max.y),
        );
        let term = Term::new(ui.painter().with_clip_rect(text_clip));
        let sel_id = Id::unique("guide-select");
        let mut sel = Select::begin(&ui.painter().with_clip_rect(text_clip), sel_id, text_clip);
        for (k, line) in lines.iter().skip(first).take(rows + 1).enumerate() {
            let y = body.min.y + (k as f32 - frac) * CH;
            let mut x = x0;
            for (s, ink) in line {
                x = term.text(Pos2::new(x, y), s, *ink);
            }
            sel.row(
                first + k,
                Rect::from_min_max(
                    Pos2::new(text_clip.min.x, y),
                    Pos2::new(text_clip.max.x, y + CH),
                ),
                x0,
            );
        }
        // Links: a click goes where they say.
        let mut follow = None;
        for (i, l) in page.links.iter().enumerate() {
            if l.line < first || l.line >= first + rows {
                continue;
            }
            let r = Rect::from_min_size(
                Pos2::new(
                    x0 + l.cols.start as f32 * CW,
                    body.min.y + ((l.line - first) as f32 - frac) * CH,
                ),
                Vec2::new(l.cols.len() as f32 * CW, CH),
            );
            let resp = ui.interact(r, Id::unique(("guide-link", g.page, i)), Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                follow = Some(l.to.clone());
            }
        }
        let line = |i: usize| -> String { lines[i].iter().map(|(s, _)| s.as_str()).collect() };
        sel.finish::<()>(ui, lines.len(), line, |_| Vec::new());
        // A thumb down the right edge: how much shows, and where.
        if most > 0.0 {
            ui.painter().rect_filled(track, 1.5, p.bg_control);
            let t = frame::thumb_rect(track, g.top / n, thumb.1, CH);
            frame::paint_thumb(ui.painter(), t, bar, p.fg_faint, p.highlight);
        }
        if let Some(to) = follow
            && !g.go(&to)
        {
            ctx.open_url(egui::OpenUrl::new_tab(to));
        }

        let close = close_key || ctx.input(|i| i.viewport().close_requested());
        if close {
            g.open = false;
            ctx.data_mut(|d| d.remove::<isize>(Id::unique("guide-hwnd")));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_user_page_is_bundled() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/user");
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .expect("docs/user is in the repository")
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.ends_with(".md"))
            .collect();
        files.sort();
        let mut bundled: Vec<String> = PAGES.iter().map(|(f, _)| f.to_string()).collect();
        bundled.sort();
        assert_eq!(files, bundled, "add the page to guide::PAGES");
    }

    #[test]
    fn links_between_pages_land_on_their_headings() {
        let p = crate::tui::theme::Theme::default().palette();
        let mut n = 0;
        for (_, md) in PAGES {
            for l in card::page(md, MEASURE, &p).links {
                let (file, anchor) = l.to.split_once('#').unwrap_or((&l.to, ""));
                let Some((_, target)) = PAGES.iter().find(|(f, _)| *f == file) else {
                    assert!(l.to.starts_with("http"), "{} goes nowhere", l.to);
                    continue;
                };
                if !anchor.is_empty() {
                    let heads = card::page(target, MEASURE, &p).heads;
                    assert!(
                        heads.iter().any(|(h, _)| h == anchor),
                        "no #{anchor} in {file}"
                    );
                }
                n += 1;
            }
        }
        assert!(n > 0);
    }
}
