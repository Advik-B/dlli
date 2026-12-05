//! Cards: the boxes hover, completion docs and signature help show in. They
//! hold a little Markdown (what language servers send): paragraphs with
//! **bold** and `code`, lists, rules and fenced code, which is coloured.

use egui::{Color32, Context, CornerRadius, Id, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, Vec2};

use super::highlight::{self, Lang};
use crate::tui::grid::{CH, CW, Ink, RADIUS_ROUND, STROKE_LIGHT, Term, truncate, width};
use crate::tui::theme::pal;
use crate::tui::tokens::Palette;

pub type Line = Vec<(String, Ink)>;

/// Inline Markdown: `**bold**` and `` `code` ``; the rest plain.
fn inline(text: &str, p: &Palette, base: Ink) -> Vec<(String, Ink)> {
    let mut out: Vec<(String, Ink)> = Vec::new();
    let mut rest = text;
    let mut bold = false;
    let push = |out: &mut Vec<(String, Ink)>, s: &str, ink: Ink| {
        if !s.is_empty() {
            out.push((s.to_owned(), ink));
        }
    };
    while !rest.is_empty() {
        let tick = rest.find('`');
        let star = rest.find("**");
        match (tick, star) {
            (Some(t), s) if s.is_none_or(|s| t < s) => {
                push(&mut out, &rest[..t], if bold { base.bold() } else { base });
                let after = &rest[t + 1..];
                match after.find('`') {
                    Some(e) => {
                        push(&mut out, &after[..e], Ink::new(p.info).plain());
                        rest = &after[e + 1..];
                    }
                    None => {
                        push(&mut out, &rest[t..], base);
                        rest = "";
                    }
                }
            }
            (_, Some(s)) => {
                push(&mut out, &rest[..s], if bold { base.bold() } else { base });
                bold = !bold;
                rest = &rest[s + 2..];
            }
            _ => {
                push(&mut out, rest, if bold { base.bold() } else { base });
                rest = "";
            }
        }
    }
    out
}

/// Words and their inks wrapped to `cols`, the first line after `first`
/// (a bullet) and the rest indented to match.
fn wrap(runs: Vec<(String, Ink)>, cols: usize, first: Option<(String, Ink)>, out: &mut Vec<Line>) {
    let indent = first.as_ref().map(|f| width(&f.0)).unwrap_or(0);
    let mut line: Line = first.into_iter().collect();
    let mut used = indent;
    // Words, each with the space before it.
    let mut words: Vec<(String, Ink, bool)> = Vec::new();
    // A space at the end of one run comes before the next run's first word.
    let mut space = false;
    for (s, ink) in runs {
        for (k, w) in s.split(' ').enumerate() {
            if k > 0 {
                space = true;
            }
            if w.is_empty() {
                continue;
            }
            words.push((w.to_owned(), ink, space));
            space = false;
        }
    }
    let mut first_word = true;
    for (w, ink, space) in words {
        let gap = usize::from(space && !first_word && used > indent);
        if used + gap + width(&w) > cols && used > indent {
            out.push(std::mem::take(&mut line));
            line.push((" ".repeat(indent), Ink::new(Color32::TRANSPARENT)));
            used = indent;
        } else if gap == 1 {
            line.push((" ".into(), ink));
            used += 1;
        }
        let w = truncate(&w, cols.saturating_sub(used).max(1));
        used += width(&w);
        line.push((w, ink));
        first_word = false;
    }
    if !line.is_empty() {
        out.push(line);
    }
}

/// Markdown laid out in lines at most `cols` wide.
pub fn layout(md: &str, cols: usize, p: &Palette) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let mut fence: Option<Lang> = None;
    let mut code: Vec<String> = Vec::new();
    let base = Ink::new(p.fg);
    let gap = |out: &mut Vec<Line>| {
        if out.last().is_some_and(|l| !l.is_empty()) {
            out.push(Vec::new());
        }
    };
    let flush = |para: &mut Vec<String>, out: &mut Vec<Line>| {
        if !para.is_empty() {
            let text = para.join(" ");
            wrap(inline(&text, p, base), cols, None, out);
            para.clear();
        }
    };
    for raw in md.lines() {
        let t = raw.trim_end();
        if let Some(lang) = fence {
            if t.trim_start().starts_with("```") {
                // Coloured, one source line per line, cut at the edge.
                let text = code.join("\n");
                let chars: Vec<char> = text.chars().collect();
                let kinds = highlight::spans(lang, &text);
                let mut colour = vec![highlight::Kind::Plain; chars.len()];
                for (r, k) in kinds {
                    for c in &mut colour[r] {
                        *c = k;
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
                    if used >= cols {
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
                code.clear();
                fence = None;
            } else {
                code.push(t.to_owned());
            }
            continue;
        }
        let s = t.trim_start();
        if let Some(lang) = s.strip_prefix("```") {
            flush(&mut para, &mut out);
            gap(&mut out);
            fence = Some(if lang.starts_with("lua") { Lang::Lua } else { Lang::C });
            continue;
        }
        if s.is_empty() {
            flush(&mut para, &mut out);
            gap(&mut out);
            continue;
        }
        if s == "---" || s == "***" || s == "___" {
            flush(&mut para, &mut out);
            gap(&mut out);
            out.push(vec![("─".repeat(cols), Ink::new(p.border))]);
            out.push(Vec::new());
            continue;
        }
        if let Some(h) = s.strip_prefix('#') {
            flush(&mut para, &mut out);
            wrap(inline(h.trim_start_matches('#').trim(), p, base.bold()), cols, None, &mut out);
            continue;
        }
        if let Some(item) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
            flush(&mut para, &mut out);
            wrap(inline(item, p, base), cols, Some(("• ".into(), Ink::new(p.fg_muted))), &mut out);
            continue;
        }
        para.push(s.to_owned());
    }
    if fence.is_some() && !code.is_empty() {
        for l in code {
            out.push(vec![(truncate(&l, cols), Ink::new(p.fg))]);
        }
    }
    flush(&mut para, &mut out);
    while out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    // Rules at the very end or start say nothing.
    while out.first().is_some_and(Vec::is_empty) {
        out.remove(0);
    }
    out
}

/// Draws a card of `lines` with its top-left at `at`, kept on `screen`.
/// `above`: when it doesn't fit below `at`, it goes above `flip_y`.
/// Returns where it went.
pub fn paint(ctx: &Context, id: &str, at: Pos2, flip_y: f32, lines: &[Line], screen: Rect) -> Rect {
    paint_with(ctx, id, at, flip_y, lines, screen, |_| {})
}

/// The same, with `extra` drawing over the card's body (a highlighted row).
pub fn paint_with(
    ctx: &Context,
    id: &str,
    at: Pos2,
    flip_y: f32,
    lines: &[Line],
    screen: Rect,
    extra: impl FnOnce(&Term),
) -> Rect {
    const PAD: f32 = 4.0;
    let p = pal(ctx);
    let cols = lines.iter().map(|l| l.iter().map(|(s, _)| width(s)).sum::<usize>()).max().unwrap_or(0);
    let size = Vec2::new((cols + 2) as f32 * CW, lines.len() as f32 * CH + 2.0 * PAD);
    let mut min = at;
    if min.x + size.x > screen.max.x - 1.0 {
        min.x = (screen.max.x - 1.0 - size.x).max(screen.min.x + 1.0);
    }
    if min.y + size.y > screen.max.y - 1.0 {
        min.y = (flip_y - size.y).max(screen.min.y + 1.0);
    }
    let rect = Rect::from_min_size(min, size);
    let layer = LayerId::new(Order::Tooltip, Id::new(("editor-card", id)));
    let term = Term::new(ctx.layer_painter(layer));
    let radius = CornerRadius::same(RADIUS_ROUND as u8);
    term.painter.rect_filled(rect.translate(Vec2::new(3.0, 4.0)), radius, p.shadow_overlay);
    term.painter.rect(rect, radius, p.bg_raised, Stroke::new(STROKE_LIGHT, p.border), StrokeKind::Inside);
    extra(&term);
    for (k, line) in lines.iter().enumerate() {
        let mut x = rect.min.x + CW;
        let y = rect.min.y + PAD + k as f32 * CH;
        for (s, ink) in line {
            x = term.text(Pos2::new(x, y), s, *ink);
        }
    }
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| l.iter().map(|(s, _)| s.as_str()).collect()).collect()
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
        assert!(t.iter().any(|s| s.starts_with("• flags: what to start")), "{t:?}");
    }
}
