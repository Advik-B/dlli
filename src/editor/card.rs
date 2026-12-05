//! Cards: the boxes hover, completion docs and signature help show in. They
//! hold Markdown (what language servers send), parsed by `pulldown-cmark`
//! and wrapped by `textwrap` to the grid; fenced code is coloured.

use egui::{
    Color32, Context, CornerRadius, Id, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, Vec2,
};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use textwrap::core::Fragment;

use super::highlight::{self, Lang};
use crate::tui::grid::{CH, CW, Ink, RADIUS_ROUND, STROKE_LIGHT, Term, truncate, width};
use crate::tui::theme::pal;
use crate::tui::tokens::Palette;

pub type Line = Vec<(String, Ink)>;

/// A word with its ink, and whether a space follows it.
#[derive(Debug)]
struct Word {
    text: String,
    ink: Ink,
    space: bool,
}

impl Fragment for Word {
    fn width(&self) -> f64 {
        width(&self.text) as f64
    }
    fn whitespace_width(&self) -> f64 {
        f64::from(u8::from(self.space))
    }
    fn penalty_width(&self) -> f64 {
        0.0
    }
}

/// Styled runs as words: a run's spaces split it, and a space at a run's
/// edge goes with the word before it.
fn words(runs: &[(String, Ink)]) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    for (s, ink) in runs {
        for (k, w) in s.split(' ').enumerate() {
            if k > 0
                && let Some(last) = out.last_mut()
            {
                last.space = true;
            }
            if !w.is_empty() {
                out.push(Word {
                    text: w.to_owned(),
                    ink: *ink,
                    space: false,
                });
            }
        }
    }
    out
}

/// Runs wrapped to `cols`, the first line after `lead` (a bullet) and the
/// rest indented to match.
fn wrap(runs: &[(String, Ink)], cols: usize, lead: &str, lead_ink: Ink, out: &mut Vec<Line>) {
    let indent = width(lead);
    let room = cols.saturating_sub(indent).max(1);
    let words = words(runs);
    for (k, line) in textwrap::wrap_algorithms::wrap_first_fit(&words, &[room as f64])
        .into_iter()
        .enumerate()
    {
        let pad = if k == 0 {
            lead.to_owned()
        } else {
            " ".repeat(indent)
        };
        let mut l: Line = Vec::new();
        if !pad.is_empty() {
            l.push((
                pad,
                if k == 0 {
                    lead_ink
                } else {
                    Ink::new(Color32::TRANSPARENT)
                },
            ));
        }
        let mut used = 0;
        for (i, w) in line.iter().enumerate() {
            if i > 0 && line[i - 1].space {
                l.push((" ".into(), w.ink));
                used += 1;
            }
            // A word longer than the line is cut.
            let t = truncate(&w.text, room.saturating_sub(used).max(1));
            used += width(&t);
            l.push((t, w.ink));
        }
        out.push(l);
    }
}

/// Code, coloured, one source line per line, cut at the edge.
fn code(text: &str, lang: Option<Lang>, cols: usize, p: &Palette, out: &mut Vec<Line>) {
    let text = text.trim_end_matches('\n');
    let chars: Vec<char> = text.chars().collect();
    let mut colour = vec![highlight::Kind::Plain; chars.len()];
    if let Some(lang) = lang {
        for (r, k) in highlight::spans(lang, text) {
            colour[r].fill(k);
        }
    }
    let mut line: Line = Vec::new();
    let mut used = 0;
    for (i, ch) in chars.iter().enumerate() {
        if *ch == '\n' {
            out.push(std::mem::take(&mut line));
            used = 0;
            continue;
        }
        if used >= cols || *ch == '\r' {
            continue;
        }
        let k = colour[i];
        let mut ink = Ink::new(k.color(p));
        if k.italic() {
            ink = ink.italic();
        }
        match line.last_mut() {
            Some((s, i)) if i.color == ink.color && i.face == ink.face => s.push(*ch),
            _ => line.push((ch.to_string(), ink)),
        }
        used += 1;
    }
    out.push(line);
}

/// Markdown laid out in lines at most `cols` wide.
pub fn layout(md: &str, cols: usize, p: &Palette) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut runs: Vec<(String, Ink)> = Vec::new();
    let (mut bold, mut italic, mut heading) = (0, 0, false);
    let mut fence: Option<(Option<Lang>, String)> = None;
    // Bullets of the lists we're in: None for a bulleted list, else the
    // next number.
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut lead: Option<String> = None;
    let gap = |out: &mut Vec<Line>| {
        if out.last().is_some_and(|l| !l.is_empty()) {
            out.push(Vec::new());
        }
    };
    let ink = |bold: i32, italic: i32, heading: bool| {
        let mut i = Ink::new(p.fg);
        if bold > 0 || heading {
            i = i.bold();
        }
        if italic > 0 {
            i = i.italic();
        }
        i
    };
    let flush = |runs: &mut Vec<(String, Ink)>,
                 lead: &mut Option<String>,
                 depth: usize,
                 out: &mut Vec<Line>| {
        let indent = "  ".repeat(depth.saturating_sub(1));
        match lead.take() {
            Some(b) => wrap(
                runs,
                cols,
                &format!("{indent}{b}"),
                Ink::new(p.fg_muted),
                out,
            ),
            None if !runs.is_empty() => wrap(runs, cols, &indent, Ink::new(p.fg_muted), out),
            None => {}
        }
        runs.clear();
    };
    for ev in Parser::new(md) {
        if let Some((_, text)) = &mut fence {
            match ev {
                Event::Text(t) => text.push_str(&t),
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, text) = fence.take().unwrap_or_default();
                    code(&text, lang, cols, p, &mut out);
                }
                _ => {}
            }
            continue;
        }
        match ev {
            Event::Start(Tag::Paragraph) => {
                if lead.is_none() && lists.is_empty() {
                    gap(&mut out);
                }
            }
            Event::End(TagEnd::Paragraph) => flush(&mut runs, &mut lead, lists.len(), &mut out),
            Event::Start(Tag::Heading { .. }) => {
                gap(&mut out);
                heading = true;
            }
            Event::End(TagEnd::Heading(_)) => {
                flush(&mut runs, &mut lead, 0, &mut out);
                heading = false;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                flush(&mut runs, &mut lead, lists.len(), &mut out);
                gap(&mut out);
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => Lang::from_fence(&info),
                    CodeBlockKind::Indented => None,
                };
                fence = Some((lang, String::new()));
            }
            Event::Start(Tag::List(start)) => {
                flush(&mut runs, &mut lead, lists.len(), &mut out);
                if lists.is_empty() {
                    gap(&mut out);
                }
                lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                flush(&mut runs, &mut lead, lists.len(), &mut out);
                lead = Some(match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{}. ", *n - 1)
                    }
                    _ => "• ".into(),
                });
            }
            Event::End(TagEnd::Item) => flush(&mut runs, &mut lead, lists.len(), &mut out),
            Event::Start(Tag::Strong) => bold += 1,
            Event::End(TagEnd::Strong) => bold -= 1,
            Event::Start(Tag::Emphasis) => italic += 1,
            Event::End(TagEnd::Emphasis) => italic -= 1,
            Event::Text(t) => runs.push((t.into_string(), ink(bold, italic, heading))),
            Event::Code(t) => runs.push((t.into_string(), Ink::new(p.info).plain())),
            Event::SoftBreak => runs.push((" ".into(), ink(bold, italic, heading))),
            Event::HardBreak => flush(&mut runs, &mut lead, lists.len(), &mut out),
            Event::Rule => {
                flush(&mut runs, &mut lead, lists.len(), &mut out);
                gap(&mut out);
                out.push(vec![("─".repeat(cols), Ink::new(p.border))]);
            }
            _ => {}
        }
    }
    if let Some((lang, text)) = fence {
        code(&text, lang, cols, p, &mut out);
    }
    flush(&mut runs, &mut lead, 0, &mut out);
    while out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    while out.first().is_some_and(Vec::is_empty) {
        out.remove(0);
    }
    out
}

/// How big a card of `lines` is.
pub fn size(lines: &[Line]) -> Vec2 {
    let cols = lines
        .iter()
        .map(|l| l.iter().map(|(s, _)| width(s)).sum::<usize>())
        .max()
        .unwrap_or(0);
    Vec2::new((cols + 2) as f32 * CW, lines.len() as f32 * CH + 8.0)
}

/// Cards that scroll were painted here last frame, by the id of their
/// scroll state.
fn wheel_rects_id() -> Id {
    Id::unique("editor-card-wheel-rects")
}

/// Before anything else scrolls this frame: the wheel over a card that
/// scrolls goes to that card, not to the text under it.
pub fn grab_wheel(ctx: &Context) {
    let rects: Vec<(Id, Rect)> =
        ctx.data_mut(|d| d.remove_temp(wheel_rects_id()).unwrap_or_default());
    let Some(ptr) = ctx.pointer_hover_pos() else {
        return;
    };
    if let Some((sid, _)) = rects.iter().find(|(_, r)| r.contains(ptr)) {
        let dy = ctx.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
        if dy != 0.0 {
            ctx.data_mut(|d| *d.get_temp_mut_or_default::<f32>(sid.with("wheel")) += dy);
        }
    }
}

/// Whether `pos` is over a card that scrolls, as painted last frame.
pub fn over_card(ctx: &Context, pos: Pos2) -> bool {
    ctx.data(|d| d.get_temp::<Vec<(Id, Rect)>>(wheel_rects_id()))
        .is_some_and(|rs| rs.iter().any(|(_, r)| r.contains(pos)))
}

/// Draws a card of `lines` with its top-left at `at`, kept on `screen`:
/// when it doesn't fit below `at`, it goes above `flip_y`. A card taller
/// than 60 % of the screen shows what fits and scrolls under the wheel.
/// Returns where it went.
pub fn paint(ctx: &Context, id: &str, at: Pos2, flip_y: f32, lines: &[Line], screen: Rect) -> Rect {
    const PAD: f32 = 4.0;
    let p = pal(ctx);
    let cols = lines
        .iter()
        .map(|l| l.iter().map(|(s, _)| width(s)).sum::<usize>())
        .max()
        .unwrap_or(0);
    // No wider than the screen: a long code line is cut at the edge.
    let cols = cols.min(((screen.width() / CW) as usize).saturating_sub(4));
    let fit = (((screen.height() * 0.6 - 2.0 * PAD) / CH).floor().max(3.0)) as usize;
    let rows = lines.len().min(fit);
    let scrolls = lines.len() > rows;
    // A column for the scroll bar.
    let extra = if scrolls { 1 } else { 0 };
    let size = Vec2::new((cols + 2 + extra) as f32 * CW, rows as f32 * CH + 2.0 * PAD);
    let mut min = at;
    if min.x + size.x > screen.max.x - 1.0 {
        min.x = (screen.max.x - 1.0 - size.x).max(screen.min.x + 1.0);
    }
    if min.y + size.y > screen.max.y - 1.0 {
        min.y = (flip_y - size.y).max(screen.min.y + 1.0);
    }
    let rect = Rect::from_min_size(min, size);

    // Where it's scrolled to; a card with other lines starts at the top.
    let sid = Id::unique(("editor-card-scroll", id));
    let (seen, mut top): (usize, f32) = ctx.data(|d| d.get_temp(sid)).unwrap_or_default();
    if seen != lines.len() || !scrolls {
        top = 0.0;
    }
    if scrolls {
        let wheel: f32 = ctx.data_mut(|d| d.remove_temp(sid.with("wheel")).unwrap_or(0.0));
        top = (top - wheel / CH).clamp(0.0, (lines.len() - rows) as f32);
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Vec<(Id, Rect)>>(wheel_rects_id())
                .push((sid, rect))
        });
    }
    ctx.data_mut(|d| d.insert_temp(sid, (lines.len(), top)));
    let first = top.round() as usize;

    let layer = LayerId::new(Order::Tooltip, Id::unique(("editor-card", id)));
    let term = Term::new(ctx.layer_painter(layer));
    let radius = CornerRadius::same(RADIUS_ROUND as u8);
    term.painter.rect_filled(
        rect.translate(Vec2::new(3.0, 4.0)),
        radius,
        p.shadow_overlay,
    );
    term.painter.rect(
        rect,
        radius,
        p.bg_raised,
        Stroke::new(STROKE_LIGHT, p.border),
        StrokeKind::Inside,
    );
    let text_clip = Rect::from_min_max(
        rect.min,
        Pos2::new(rect.max.x - (1 + extra) as f32 * CW + CW * 0.5, rect.max.y),
    );
    let body = Term::new(term.painter.with_clip_rect(text_clip));
    for (k, line) in lines.iter().skip(first).take(rows).enumerate() {
        let mut x = rect.min.x + CW;
        let y = rect.min.y + PAD + k as f32 * CH;
        for (s, ink) in line {
            x = body.text(Pos2::new(x, y), s, *ink);
        }
    }
    if scrolls {
        // A thumb in the last column: how much shows, and where.
        let track = Rect::from_min_max(
            Pos2::new(rect.max.x - CW, rect.min.y + PAD),
            Pos2::new(rect.max.x - CW + 3.0, rect.max.y - PAD),
        );
        let h = track.height() * rows as f32 / lines.len() as f32;
        let y = track.min.y + (track.height() - h) * first as f32 / (lines.len() - rows) as f32;
        term.painter.rect_filled(track, 1.5, p.bg_control);
        term.painter.rect_filled(
            Rect::from_min_size(Pos2::new(track.min.x, y), Vec2::new(track.width(), h)),
            1.5,
            p.fg_faint,
        );
    }
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.iter().map(|(s, _)| s.as_str()).collect())
            .collect()
    }

    #[test]
    fn lays_out_markdown() {
        let p = crate::tui::theme::Theme::default().palette();
        let md = "```lua\nfunction lib.SDL_Init(flags)\n```\n\n---\n\nInitialize the **SDL** library, with `flags` set.\n\n- `flags`: what to start up\n";
        let l = layout(md, 24, &p);
        let t = text(&l);
        assert_eq!(t[0], "function lib.SDL_Init(fl");
        assert!(t.contains(&"─".repeat(24)), "{t:?}");
        assert!(t.contains(&"Initialize the SDL".to_owned()), "{t:?}");
        assert!(t.contains(&"library, with flags set.".to_owned()), "{t:?}");
        assert!(
            t.iter().any(|s| s.starts_with("• flags: what to start")),
            "{t:?}"
        );
    }
}
