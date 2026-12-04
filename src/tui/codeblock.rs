//! CodeBlock and Log: text with the shared highlighter tones, on the list engine.
//! Code is coloured with UI tones, never `ansi-*`: keywords/tags `highlight`,
//! strings `success`, numbers `warning`, keys `info`, comments italic `fg-muted`.

use egui::{Pos2, Rect, Ui};

use super::grid::{CW, Ink, Term, truncate, width};
use super::list::{ListOpts, ListOut, ListState, list};
use super::theme::pal;
use super::tokens::Palette;

/// Splits one line of XML into coloured runs. Carries "inside a comment" across lines.
pub fn xml_line(line: &str, p: &Palette, in_comment: &mut bool) -> Vec<(String, Ink)> {
    let mut out: Vec<(String, Ink)> = Vec::new();
    let push = |out: &mut Vec<(String, Ink)>, s: &str, ink: Ink| {
        if !s.is_empty() {
            out.push((s.to_owned(), ink));
        }
    };
    let comment = Ink::new(p.fg_muted).italic();
    let mut rest = line;
    while !rest.is_empty() {
        if *in_comment {
            match rest.find("-->") {
                Some(i) => {
                    push(&mut out, &rest[..i + 3], comment);
                    rest = &rest[i + 3..];
                    *in_comment = false;
                }
                None => {
                    push(&mut out, rest, comment);
                    rest = "";
                }
            }
            continue;
        }
        if let Some(r) = rest.strip_prefix("<!--") {
            *in_comment = true;
            push(&mut out, "<!--", comment);
            rest = r;
            continue;
        }
        if rest.starts_with('<') {
            let end = rest.find('>').map_or(rest.len(), |i| i + 1);
            let tag = &rest[..end];
            rest = &rest[end..];
            // `<name attr="v" …>`
            let lead = tag
                .chars()
                .take_while(|c| matches!(c, '<' | '/' | '?' | '!'))
                .count();
            push(&mut out, &tag[..lead], Ink::new(p.fg_muted));
            let body = &tag[lead..];
            let name_end = body
                .find(|c: char| c.is_whitespace() || c == '>' || c == '/' || c == '?')
                .unwrap_or(body.len());
            push(&mut out, &body[..name_end], Ink::new(p.highlight));
            let mut attrs = &body[name_end..];
            while !attrs.is_empty() {
                if let Some(q) = attrs.find('"') {
                    let (before, after) = attrs.split_at(q);
                    // before: ` key=`
                    let eq = before.rfind('=').unwrap_or(before.len());
                    push(&mut out, &before[..eq], Ink::new(p.info));
                    push(&mut out, &before[eq..], Ink::new(p.fg_muted));
                    let close = after[1..].find('"').map_or(after.len(), |i| i + 2);
                    push(&mut out, &after[..close], Ink::new(p.success));
                    attrs = &after[close..];
                } else {
                    push(&mut out, attrs, Ink::new(p.fg_muted));
                    attrs = "";
                }
            }
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        push(&mut out, &rest[..end], Ink::new(p.fg));
        rest = &rest[end..];
    }
    out
}

/// Pre-highlights a whole XML document.
pub fn xml(text: &str, p: &Palette) -> Vec<Vec<(String, Ink)>> {
    let mut in_comment = false;
    text.lines()
        .map(|l| xml_line(&l.replace('\t', "    "), p, &mut in_comment))
        .collect()
}

/// Scrolling code with faint line numbers.
pub fn code_view(
    ui: &mut Ui,
    rect: Rect,
    lines: &[Vec<(String, Ink)>],
    state: &mut ListState,
    opts: ListOpts,
) -> ListOut {
    let p = pal(ui.ctx());
    let gutter = width(&lines.len().to_string()) + 1;
    let opts = opts.bar(p.bg_raised, egui::Color32::TRANSPARENT);
    list(ui, rect, lines.len(), state, opts, |t: &Term, r, st| {
        let n = format!("{:>w$} ", st.index + 1, w = gutter - 1);
        let mut x = t.text(Pos2::new(r.min.x + CW, r.min.y), &n, Ink::new(p.fg_faint));
        let mut room = ((r.max.x - x) / CW) as usize;
        for (s, ink) in &lines[st.index] {
            if room == 0 {
                break;
            }
            let s = truncate(s, room);
            room -= width(&s);
            x = t.text(Pos2::new(x, r.min.y), &s, *ink);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::tokens::DARK;

    #[test]
    fn xml_runs_cover_the_line() {
        let line = r#"<assemblyIdentity name="Microsoft.Windows" version="1.0"/>"#;
        let mut c = false;
        let runs = xml_line(line, &DARK, &mut c);
        let joined: String = runs.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(joined, line);
        assert!(
            runs.iter()
                .any(|(s, i)| s == "assemblyIdentity" && i.color == DARK.highlight)
        );
        assert!(
            runs.iter()
                .any(|(s, i)| s == "\"1.0\"" && i.color == DARK.success)
        );
    }

    #[test]
    fn comments_span_lines() {
        let mut c = false;
        xml_line("<!-- start", &DARK, &mut c);
        assert!(c);
        xml_line("end -->", &DARK, &mut c);
        assert!(!c);
    }
}
