//! Cards: the boxes hover, completion docs and signature help show in. They
//! hold Markdown (what language servers send), parsed by `pulldown-cmark`
//! and wrapped by `textwrap` to the grid; fenced code is coloured. The hover
//! card takes the pointer ([`show`]): its text can be selected and copied,
//! as in VS Code. [`page`] lays out the same Markdown for the user guide,
//! with tables, and says where its links and headings went.

use egui::{
    Color32, Context, CornerRadius, CursorIcon, Id, LayerId, Order, Pos2, Rect, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2,
};
use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use textwrap::core::Fragment;

use super::highlight::{self, Lang};
use crate::tui::frame;
use crate::tui::grid::{CH, CW, Ink, RADIUS_ROUND, STROKE_LIGHT, Term, truncate, width};
use crate::tui::motion::{self, Ease};
use crate::tui::select::Select;
use crate::tui::theme::pal;
use crate::tui::tokens;
use crate::tui::tokens::Palette;

pub type Line = Vec<(String, Ink)>;

/// A styled run of text, and the link it's part of (an index into the
/// page's links).
type Run = (String, Ink, Option<usize>);

/// A link's place on a line: (the line, its columns, which link).
type Span = (usize, Range<usize>, usize);

/// A word with its ink, its link, and whether a space follows it.
#[derive(Debug)]
struct Word {
    text: String,
    ink: Ink,
    link: Option<usize>,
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
fn words(runs: &[Run]) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    for (s, ink, link) in runs {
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
                    link: *link,
                    space: false,
                });
            }
        }
    }
    out
}

/// Runs wrapped to `cols`, the first line after `lead` (a bullet) and the
/// rest indented to match. Where the links went goes in `spans`.
fn wrap(
    runs: &[Run],
    cols: usize,
    lead: &str,
    lead_ink: Ink,
    out: &mut Vec<Line>,
    spans: &mut Vec<Span>,
) {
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
                // A space is underlined only inside a link.
                let mut ink = w.ink;
                ink.underline &= line[i - 1].link == w.link;
                l.push((" ".into(), ink));
                used += 1;
            }
            // A word longer than the line is cut.
            let t = truncate(&w.text, room.saturating_sub(used).max(1));
            let at = indent + used;
            used += width(&t);
            if let Some(id) = w.link {
                // One span for a link's words on a line, and the spaces
                // between them.
                match spans.last_mut() {
                    Some((ln, r, j)) if *ln == out.len() && *j == id && r.end + 1 >= at => {
                        r.end = indent + used;
                    }
                    _ => spans.push((out.len(), at..indent + used, id)),
                }
            }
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

/// A link on a laid-out page: its line, the columns it covers there, and
/// where it goes (as the Markdown says: `scripts.md#declarations`).
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub line: usize,
    pub cols: Range<usize>,
    pub to: String,
}

/// Markdown laid out as a page: its lines, its links, and the line each
/// heading starts on, by its anchor (`calling-an-export`).
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub lines: Vec<Line>,
    pub links: Vec<Link>,
    pub heads: Vec<(String, usize)>,
}

/// A heading's anchor, as GitHub makes them: lower case, spaces to
/// hyphens, other punctuation dropped.
pub fn anchor(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// A table's rows: (a heading row, its cells' runs).
type Rows = Vec<(bool, Vec<Vec<Run>>)>;

/// A table, its columns two apart. The last column takes what room is
/// left and wraps in it; the others are as wide as their widest cell, a
/// rule goes under the heading row.
fn table(rows: &Rows, cols: usize, p: &Palette, out: &mut Vec<Line>, spans: &mut Vec<Span>) {
    const GAP: usize = 2;
    let n = rows.iter().map(|r| r.1.len()).max().unwrap_or(0);
    if n == 0 {
        return;
    }
    let cell_w = |c: &[Run]| c.iter().map(|(s, _, _)| width(s)).sum::<usize>();
    let mut w: Vec<usize> = (0..n)
        .map(|k| {
            rows.iter()
                .map(|r| r.1.get(k).map_or(0, |c| cell_w(c)))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let before: usize = w[..n - 1].iter().map(|x| x + GAP).sum();
    // Too narrow for the last column beside the others: each row's last
    // cell goes under the rest of it, indented.
    if n > 1 && cols.saturating_sub(before) < 20.min(w[n - 1]) {
        for (head, cells) in rows {
            let mut first: Vec<Run> = Vec::new();
            for (c, cell) in cells.iter().take(n - 1).enumerate() {
                if c > 0 {
                    first.push((" ".repeat(GAP), Ink::new(p.fg), None));
                }
                first.extend(cell.iter().cloned());
            }
            wrap(&first, cols, "", Ink::new(p.fg), out, spans);
            if let Some(last) = cells.get(n - 1) {
                wrap(last, cols, "    ", Ink::new(p.fg), out, spans);
            }
            if *head {
                out.push(vec![("─".repeat(cols), Ink::new(p.border))]);
            }
        }
        return;
    }
    w[n - 1] = w[n - 1].min(cols.saturating_sub(before)).max(8);
    for (head, cells) in rows {
        let last = cells.get(n - 1).map(Vec::as_slice).unwrap_or_default();
        let (mut wrapped, mut wspans) = (Vec::new(), Vec::new());
        wrap(
            last,
            w[n - 1],
            "",
            Ink::new(p.fg),
            &mut wrapped,
            &mut wspans,
        );
        if wrapped.is_empty() {
            wrapped.push(Vec::new());
        }
        let top = out.len();
        for (ln, r, id) in wspans {
            spans.push((top + ln, before + r.start..before + r.end, id));
        }
        for (k, rest) in wrapped.into_iter().enumerate() {
            let mut line: Line = Vec::new();
            if k == 0 {
                for (c, &cw) in w.iter().enumerate().take(n - 1) {
                    let mut used = 0;
                    for (s, ink, _) in cells.get(c).map(Vec::as_slice).unwrap_or_default() {
                        if used >= cw {
                            break;
                        }
                        let t = truncate(s, cw - used);
                        used += width(&t);
                        line.push((t, *ink));
                    }
                    line.push((" ".repeat(cw - used + GAP), Ink::new(p.fg)));
                }
            } else {
                line.push((" ".repeat(before), Ink::new(p.fg)));
            }
            line.extend(rest);
            out.push(line);
        }
        if *head {
            let rule = (before + w[n - 1]).min(cols);
            out.push(vec![("─".repeat(rule), Ink::new(p.border))]);
        }
    }
}

/// Markdown laid out in lines at most `cols` wide.
pub fn layout(md: &str, cols: usize, p: &Palette) -> Vec<Line> {
    page(md, cols, p).lines
}

/// Markdown laid out as a [`Page`], at most `cols` wide.
pub fn page(md: &str, cols: usize, p: &Palette) -> Page {
    let mut out: Vec<Line> = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut targets: Vec<String> = Vec::new();
    let mut heads: Vec<(String, usize)> = Vec::new();
    let mut runs: Vec<Run> = Vec::new();
    let (mut bold, mut italic, mut heading) = (0, 0, false);
    let mut link: Option<usize> = None;
    let mut fence: Option<(Option<Lang>, String)> = None;
    let mut rows: Option<Rows> = None;
    // Bullets of the lists we're in: None for a bulleted list, else the
    // next number.
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut lead: Option<String> = None;
    let gap = |out: &mut Vec<Line>| {
        if out.last().is_some_and(|l| !l.is_empty()) {
            out.push(Vec::new());
        }
    };
    let ink = |bold: i32, italic: i32, heading: bool, link: Option<usize>| {
        let mut i = Ink::new(if link.is_some() { p.accent } else { p.fg });
        if bold > 0 || heading {
            i = i.bold();
        }
        if italic > 0 {
            i = i.italic();
        }
        if link.is_some() {
            i = i.underline();
        }
        i
    };
    let flush = |runs: &mut Vec<Run>,
                 lead: &mut Option<String>,
                 depth: usize,
                 out: &mut Vec<Line>,
                 spans: &mut Vec<Span>| {
        let indent = "  ".repeat(depth.saturating_sub(1));
        match lead.take() {
            Some(b) => wrap(
                runs,
                cols,
                &format!("{indent}{b}"),
                Ink::new(p.fg_muted),
                out,
                spans,
            ),
            None if !runs.is_empty() => wrap(runs, cols, &indent, Ink::new(p.fg_muted), out, spans),
            None => {}
        }
        runs.clear();
    };
    for ev in Parser::new_ext(md, Options::ENABLE_TABLES) {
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
        let depth = lists.len();
        match ev {
            Event::Start(Tag::Paragraph) => {
                if lead.is_none() && lists.is_empty() {
                    gap(&mut out);
                }
            }
            Event::End(TagEnd::Paragraph) => {
                flush(&mut runs, &mut lead, depth, &mut out, &mut spans)
            }
            Event::Start(Tag::Heading { .. }) => {
                gap(&mut out);
                heading = true;
            }
            Event::End(TagEnd::Heading(_)) => {
                let text: String = runs.iter().map(|(s, _, _)| s.as_str()).collect();
                heads.push((anchor(&text), out.len()));
                flush(&mut runs, &mut lead, 0, &mut out, &mut spans);
                heading = false;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                flush(&mut runs, &mut lead, depth, &mut out, &mut spans);
                gap(&mut out);
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => Lang::from_fence(&info),
                    CodeBlockKind::Indented => None,
                };
                fence = Some((lang, String::new()));
            }
            Event::Start(Tag::List(start)) => {
                flush(&mut runs, &mut lead, depth, &mut out, &mut spans);
                if lists.is_empty() {
                    gap(&mut out);
                }
                lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                flush(&mut runs, &mut lead, depth, &mut out, &mut spans);
                lead = Some(match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{}. ", *n - 1)
                    }
                    _ => "• ".into(),
                });
            }
            Event::End(TagEnd::Item) => flush(&mut runs, &mut lead, depth, &mut out, &mut spans),
            Event::Start(Tag::Table(_)) => {
                flush(&mut runs, &mut lead, depth, &mut out, &mut spans);
                gap(&mut out);
                rows = Some(Vec::new());
            }
            Event::Start(Tag::TableHead) => {
                heading = true;
                rows.get_or_insert_default().push((true, Vec::new()));
            }
            Event::End(TagEnd::TableHead) => heading = false,
            Event::Start(Tag::TableRow) => rows.get_or_insert_default().push((false, Vec::new())),
            Event::Start(Tag::TableCell) => runs.clear(),
            Event::End(TagEnd::TableCell) => {
                if let Some(row) = rows.as_mut().and_then(|r| r.last_mut()) {
                    row.1.push(std::mem::take(&mut runs));
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(r) = rows.take() {
                    table(&r, cols, p, &mut out, &mut spans);
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                link = Some(targets.len());
                targets.push(dest_url.into_string());
            }
            Event::End(TagEnd::Link) => link = None,
            Event::Start(Tag::Strong) => bold += 1,
            Event::End(TagEnd::Strong) => bold -= 1,
            Event::Start(Tag::Emphasis) => italic += 1,
            Event::End(TagEnd::Emphasis) => italic -= 1,
            Event::Text(t) => runs.push((t.into_string(), ink(bold, italic, heading, link), link)),
            Event::Code(t) => {
                let mut i = Ink::new(p.info).plain();
                if link.is_some() {
                    i = i.underline();
                }
                runs.push((t.into_string(), i, link));
            }
            Event::SoftBreak => runs.push((" ".into(), ink(bold, italic, heading, link), link)),
            Event::HardBreak => flush(&mut runs, &mut lead, depth, &mut out, &mut spans),
            Event::Rule => {
                flush(&mut runs, &mut lead, depth, &mut out, &mut spans);
                gap(&mut out);
                out.push(vec![("─".repeat(cols), Ink::new(p.border))]);
            }
            _ => {}
        }
    }
    if let Some((lang, text)) = fence {
        code(&text, lang, cols, p, &mut out);
    }
    flush(&mut runs, &mut lead, 0, &mut out, &mut spans);
    while out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    // Blank lines taken off the top move everything up.
    let blank = out.iter().take_while(|l| l.is_empty()).count();
    out.drain(..blank);
    let links = spans
        .into_iter()
        .filter(|(l, _, _)| *l >= blank && *l - blank < out.len())
        .map(|(l, cols, id)| Link {
            line: l - blank,
            cols,
            to: targets[id].clone(),
        })
        .collect();
    let heads = heads
        .into_iter()
        .map(|(a, l)| (a, l.saturating_sub(blank).min(out.len().saturating_sub(1))))
        .collect();
    Page {
        lines: out,
        links,
        heads,
    }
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

/// Cards painted last frame: (the id of their scroll state, where, whether
/// they scroll).
fn card_rects_id() -> Id {
    Id::unique("editor-card-rects")
}

/// Before anything else scrolls this frame: the wheel over a card is the
/// card's (it scrolls one that's too tall), not the text's under it.
pub fn grab_wheel(ctx: &Context) {
    let rects: Vec<(Id, Rect, bool)> =
        ctx.data_mut(|d| d.remove_temp(card_rects_id()).unwrap_or_default());
    let Some(ptr) = ctx.pointer_hover_pos() else {
        return;
    };
    if let Some((sid, _, scrolls)) = rects.iter().find(|(_, r, _)| r.contains(ptr)) {
        let dy = ctx.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
        if *scrolls && dy != 0.0 {
            ctx.data_mut(|d| *d.get_temp_mut_or_default::<f32>(sid.with("wheel")) += dy);
        }
    }
}

/// A card as drawn: where, and what of its lines show where.
struct Drawn {
    rect: Rect,
    layer: LayerId,
    /// The first line shown, and how many.
    first: usize,
    rows: usize,
    /// Where the lines are (not the scroll bar).
    text_clip: Rect,
    scroll: Option<Scroll>,
}

/// A card's scroll bar, when it has one.
struct Scroll {
    /// Where its scroll state is kept.
    sid: Id,
    track: Rect,
    /// The thumb: the first line shown and how many, as fractions.
    start: f32,
    len: f32,
}

impl Scroll {
    fn paint(&self, painter: &egui::Painter, bar: frame::ScrollBar, p: &Palette) {
        let t = frame::thumb_rect(self.track, self.start, self.len, CH);
        frame::paint_thumb(painter, t, bar, p.fg_faint, p.highlight);
    }
}

const PAD: f32 = 4.0;

/// Draws the card.
fn draw(ctx: &Context, id: &str, at: Pos2, flip_y: f32, lines: &[Line], screen: Rect) -> Drawn {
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
    }
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<(Id, Rect, bool)>>(card_rects_id())
            .push((sid, rect, scrolls));
        d.insert_temp(sid, (lines.len(), top));
    });
    // The wheel glides the lines to the whole one they settle on.
    let shown = motion::tween(
        ctx,
        sid.with("glide"),
        top.round(),
        tokens::DURATION_FAST,
        Ease::Glide,
    );
    let first = shown.floor().max(0.0) as usize;
    let frac = shown - first as f32;

    let layer = LayerId::new(Order::Tooltip, Id::unique(("editor-card", id)));
    // Fades in, and out as it goes.
    crate::tui::presence::keep(
        ctx,
        layer,
        crate::tui::presence::Look::slide(Vec2::new(0.0, 2.0), crate::tui::presence::Exit::Fade)
            .fast(),
    );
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
        Pos2::new(
            rect.max.x - (1 + extra) as f32 * CW + CW * 0.5,
            rect.min.y + PAD + rows as f32 * CH,
        ),
    );
    // Lines part-way out of view stop at the padding.
    let lines_clip =
        Rect::from_min_max(Pos2::new(text_clip.min.x, rect.min.y + PAD), text_clip.max);
    let body = Term::new(term.painter.with_clip_rect(lines_clip));
    for (k, line) in lines.iter().skip(first).take(rows + 1).enumerate() {
        let mut x = rect.min.x + CW;
        let y = rect.min.y + PAD + (k as f32 - frac) * CH;
        for (s, ink) in line {
            x = body.text(Pos2::new(x, y), s, *ink);
        }
    }
    // The track in the last column; the thumb goes on once the pointer is seen.
    let scroll = scrolls.then(|| {
        let track = Rect::from_min_max(
            Pos2::new(rect.max.x - CW, rect.min.y + PAD),
            Pos2::new(rect.max.x - CW + 3.0, text_clip.max.y),
        );
        term.painter.rect_filled(track, 1.5, p.bg_control);
        let n = lines.len() as f32;
        Scroll {
            sid,
            track,
            start: shown / n,
            len: rows as f32 / n,
        }
    });
    Drawn {
        rect,
        layer,
        first,
        rows,
        text_clip,
        scroll,
    }
}

/// Draws a card of `lines` with its top-left at `at`, kept on `screen`:
/// when it doesn't fit below `at`, it goes above `flip_y`. A card taller
/// than 60 % of the screen shows what fits and scrolls under the wheel.
/// Returns where it went.
pub fn paint(ctx: &Context, id: &str, at: Pos2, flip_y: f32, lines: &[Line], screen: Rect) -> Rect {
    let d = draw(ctx, id, at, flip_y, lines, screen);
    if let Some(s) = &d.scroll {
        s.paint(
            &ctx.layer_painter(d.layer),
            frame::ScrollBar::default(),
            &pal(ctx),
        );
    }
    d.rect
}

/// What a card that takes the pointer did this frame.
pub struct Shown {
    pub rect: Rect,
    /// A button went down on it: it has the focus now, as a clicked VS
    /// Code hover does.
    pub pressed: bool,
    /// The text selected on it, if any.
    pub selection: Option<String>,
}

/// A card as [`paint`] draws it, that takes the pointer, as VS Code's
/// hovers do: nothing under it is clicked through it, its text can be
/// selected by dragging and copied (ctrl+c, or the right-click menu), and
/// while the pointer is on it a Copy button in its top-right corner copies
/// all of it.
pub fn show(ctx: &Context, id: &str, at: Pos2, flip_y: f32, lines: &[Line], screen: Rect) -> Shown {
    let p = pal(ctx);
    let d = draw(ctx, id, at, flip_y, lines, screen);
    let ui = Ui::new(
        ctx.clone(),
        Id::unique(("editor-card-ui", id)),
        UiBuilder::new().layer_id(d.layer).max_rect(d.rect),
    );
    // A widget over all of it, so what's under the card doesn't get the
    // pointer.
    ui.interact(
        d.rect,
        Id::unique(("editor-card-hit", id)),
        Sense::click_and_drag(),
    );
    // Its scroll bar, over that: press to jump, drag to scroll.
    if let Some(s) = &d.scroll {
        let hit = Rect::from_min_max(
            Pos2::new(d.rect.max.x - 1.5 * CW, s.track.min.y),
            Pos2::new(d.rect.max.x, s.track.max.y),
        );
        let bar = frame::scroll_bar(
            &ui,
            Id::unique(("editor-card-bar", id)),
            s.track,
            hit,
            s.start,
            s.len,
            CH,
        );
        if let Some(k) = bar.seek {
            let most = lines.len().saturating_sub(d.rows) as f32;
            let top = (k.to * lines.len() as f32).round().clamp(0.0, most);
            ctx.data_mut(|dd| dd.insert_temp(s.sid, (lines.len(), top)));
        }
        s.paint(&ctx.layer_painter(d.layer), bar, &p);
    }
    let (ptr, pressed, press, clicked, now) = ctx.input(|i| {
        (
            i.pointer.hover_pos(),
            i.pointer.any_pressed(),
            i.pointer.press_origin(),
            i.pointer.primary_clicked(),
            i.time,
        )
    });
    let on = ptr.is_some_and(|q| d.rect.contains(q));

    // The Copy button, over the top-right corner while the pointer is on
    // the card (VS Code's hover copy button). "✓ Copied" for a moment after.
    let copied_id = Id::unique(("editor-card-copied", id));
    let copied: Option<f64> = ctx.data(|dd| dd.get_temp(copied_id));
    let just = copied.is_some_and(|t| now - t < 1.5);
    let mut on_copy = false;
    if on || just {
        let label = if just { "✓ Copied" } else { "Copy" };
        let w = (width(label) + 2) as f32 * CW;
        let r = Rect::from_min_size(
            Pos2::new(d.text_clip.max.x - w, d.rect.min.y + PAD),
            Vec2::new(w, CH),
        );
        on_copy = ptr.is_some_and(|q| r.contains(q));
        let term = Term::new(ctx.layer_painter(d.layer));
        term.painter.rect_filled(
            r,
            CornerRadius::same(RADIUS_ROUND as u8),
            if on_copy { p.bg_control } else { p.bg_raised },
        );
        let ink = if just {
            Ink::new(p.success)
        } else if on_copy {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            Ink::new(p.accent)
        } else {
            Ink::new(p.fg_muted)
        };
        term.text(r.min + Vec2::new(CW, 0.0), label, ink);
        if clicked && on_copy {
            ctx.copy_text(text(lines));
            ctx.data_mut(|dd| dd.insert_temp(copied_id, now));
        }
        if just {
            ctx.request_repaint_after_secs(0.25);
        }
    }

    // Selecting and copying the text.
    let sel_id = Id::unique(("editor-card-select", id));
    let mut sel = Select::begin(
        &ctx.layer_painter(d.layer).with_clip_rect(d.text_clip),
        sel_id,
        d.text_clip,
    );
    for k in 0..d.rows {
        let y = d.rect.min.y + PAD + k as f32 * CH;
        let row = Rect::from_min_size(
            Pos2::new(d.rect.min.x, y),
            Vec2::new(d.text_clip.width(), CH),
        );
        sel.row(d.first + k, row, d.rect.min.x + CW);
    }
    let line = |i: usize| -> String { lines[i].iter().map(|(s, _)| s.as_str()).collect() };
    if !on_copy {
        sel.finish::<()>(&ui, lines.len(), line, |_| Vec::new());
    }
    let selection = Select::selected_text(ctx, sel_id, lines.len(), line);
    Shown {
        rect: d.rect,
        pressed: pressed && press.is_some_and(|q| d.rect.contains(q)),
        selection,
    }
}

/// Forgets what was selected on card `id`: it shows something new.
pub fn forget(ctx: &Context, id: &str) {
    Select::forget(ctx, Id::unique(("editor-card-select", id)));
}

/// Everything on the card as text, a line each.
pub fn text(lines: &[Line]) -> String {
    lines
        .iter()
        .map(|l| {
            l.iter()
                .map(|(s, _)| s.as_str())
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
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
    fn lays_out_pages() {
        let p = crate::tui::theme::Theme::default().palette();
        let md = "# The Call window\n\nSee [scripts](scripts.md#declarations) for more.\n\n\
                  ## Calling an export\n\n| Key | Does |\n|---|---|\n\
                  | ctrl+p | find an export in the side bar |\n| F5 | run it |\n";
        let pg = page(md, 30, &p);
        assert_eq!(
            text(&pg.lines),
            [
                "The Call window",
                "",
                "See scripts for more.",
                "",
                "Calling an export",
                "",
                "Key     Does",
                &"─".repeat(30),
                "ctrl+p  find an export in the",
                "        side bar",
                "F5      run it",
            ]
        );
        assert_eq!(
            pg.links,
            [Link {
                line: 2,
                cols: 4..11,
                to: "scripts.md#declarations".into()
            }]
        );
        // Narrow, the last column goes under the rest of its row.
        let t = text(&page(md, 16, &p).lines);
        assert_eq!(
            t[t.iter().position(|l| l == "Key").unwrap()..],
            [
                "Key",
                "    Does",
                &"─".repeat(16),
                "ctrl+p",
                "    find an",
                "    export in",
                "    the side bar",
                "F5",
                "    run it",
            ]
        );
        assert_eq!(
            pg.heads,
            [
                ("the-call-window".to_owned(), 0),
                ("calling-an-export".to_owned(), 4)
            ]
        );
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
