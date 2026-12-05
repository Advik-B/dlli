//! The editor's text rules, apart from any drawing: what Enter, Tab,
//! ctrl+/ and the pairs do, snippet text, bracket matching and finding.
//! Positions are char indices.

use std::ops::Range;

use super::highlight::Lang;

pub const TAB: usize = 4;

/// A change: replace `range` with `text`, then select `select` (char
/// indices into the new text).
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
    pub select: Range<usize>,
}

pub fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

/// A char index -> byte index in `s`.
pub fn byte_of(s: &str, idx: usize) -> usize {
    s.char_indices().nth(idx).map(|(b, _)| b).unwrap_or(s.len())
}

/// Applies a change to `s`.
pub fn apply(s: &mut String, c: &Change) {
    let (a, b) = (byte_of(s, c.range.start), byte_of(s, c.range.end));
    s.replace_range(a..b, &c.text);
}

/// Where line `idx` is in starts at (its first char).
fn line_start(c: &[char], idx: usize) -> usize {
    c[..idx.min(c.len())]
        .iter()
        .rposition(|&ch| ch == '\n')
        .map_or(0, |p| p + 1)
}

fn line_end(c: &[char], idx: usize) -> usize {
    c[idx.min(c.len())..]
        .iter()
        .position(|&ch| ch == '\n')
        .map_or(c.len(), |p| idx + p)
}

/// Snippet text (`${1:x}`, `$1`, `$0`) as plain text, and what to select:
/// the first placeholder, else where `$0` or `$1` was, else the end.
pub fn expand_snippet(s: &str) -> (String, Range<usize>) {
    let c = chars(s);
    let mut out = String::new();
    let mut n = 0; // chars in out
    let mut stops: Vec<(u32, Range<usize>)> = Vec::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '\\' if i + 1 < c.len() => {
                out.push(c[i + 1]);
                n += 1;
                i += 2;
            }
            '$' if c.get(i + 1).is_some_and(char::is_ascii_digit) => {
                let mut j = i + 1;
                while j < c.len() && c[j].is_ascii_digit() {
                    j += 1;
                }
                let k: u32 = c[i + 1..j].iter().collect::<String>().parse().unwrap_or(0);
                stops.push((k, n..n));
                i = j;
            }
            '$' if c.get(i + 1) == Some(&'{') => {
                let mut j = i + 2;
                while j < c.len() && c[j].is_ascii_digit() {
                    j += 1;
                }
                let k: u32 = c[i + 2..j].iter().collect::<String>().parse().unwrap_or(0);
                // `${1:default}` or `${1|a,b|}`: the default, nested braces kept whole.
                let mut depth = 1;
                let mut end = j;
                while end < c.len() && depth > 0 {
                    match c[end] {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    if depth > 0 {
                        end += 1;
                    }
                }
                let inner: String = c[j..end.min(c.len())].iter().collect();
                let default = match inner.chars().next() {
                    Some(':') => expand_snippet(&inner[1..]).0,
                    Some('|') => inner
                        .trim_matches('|')
                        .split(',')
                        .next()
                        .unwrap_or("")
                        .to_owned(),
                    _ => String::new(),
                };
                let len = default.chars().count();
                stops.push((k, n..n + len));
                out.push_str(&default);
                n += len;
                i = end + 1;
            }
            ch => {
                out.push(ch);
                n += 1;
                i += 1;
            }
        }
    }
    // $1, $2… first; $0 is the last stop.
    stops.sort_by_key(|(k, _)| if *k == 0 { u32::MAX } else { *k });
    let select = stops.into_iter().next().map_or(n..n, |(_, r)| r);
    (out, select)
}

/// ctrl+/: comments out the lines `sel` touches, or uncomments them when
/// they all already are.
pub fn toggle_comment(text: &str, sel: Range<usize>, prefix: &str) -> Change {
    let c = chars(text);
    let start = line_start(&c, sel.start);
    // A selection ending at a line's start leaves that line alone.
    let last = if sel.end > sel.start && sel.end > 0 && c.get(sel.end - 1) == Some(&'\n') {
        sel.end - 1
    } else {
        sel.end
    };
    let end = line_end(&c, last.max(start));
    let block: String = c[start..end].iter().collect();
    let lines: Vec<&str> = block.split('\n').collect();
    fn code(l: &&&str) -> bool {
        !l.trim().is_empty()
    }
    let all = lines
        .iter()
        .filter(code)
        .all(|l| l.trim_start().starts_with(prefix));
    let indent = lines
        .iter()
        .filter(code)
        .map(|l| l.chars().take_while(|c| *c == ' ' || *c == '\t').count())
        .min()
        .unwrap_or(0);
    let out: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                return (*l).to_owned();
            }
            if all {
                let lead = l.len() - l.trim_start().len();
                let rest = &l[lead + prefix.len()..];
                format!("{}{}", &l[..lead], rest.strip_prefix(' ').unwrap_or(rest))
            } else {
                let at = byte_of(l, indent);
                format!("{}{prefix} {}", &l[..at], &l[at..])
            }
        })
        .collect();
    let text = out.join("\n");
    let len = text.chars().count();
    Change {
        range: start..end,
        select: start..start + len,
        text,
    }
}

/// Tab / shift+Tab over a selection of lines: indents or outdents each.
pub fn shift_lines(text: &str, sel: Range<usize>, out: bool) -> Change {
    let c = chars(text);
    let start = line_start(&c, sel.start);
    let last = if sel.end > sel.start && c.get(sel.end - 1) == Some(&'\n') {
        sel.end - 1
    } else {
        sel.end
    };
    let end = line_end(&c, last.max(start));
    let block: String = c[start..end].iter().collect();
    let pad = " ".repeat(TAB);
    let lines: Vec<String> = block
        .split('\n')
        .map(|l| {
            if out {
                let n = l.chars().take(TAB).take_while(|c| *c == ' ').count();
                let n = if n == 0 && l.starts_with('\t') { 1 } else { n };
                l[n..].to_owned()
            } else if l.is_empty() {
                String::new()
            } else {
                format!("{pad}{l}")
            }
        })
        .collect();
    let text = lines.join("\n");
    let len = text.chars().count();
    Change {
        range: start..end,
        select: start..start + len,
        text,
    }
}

/// Tab with no selection: spaces to the next tab stop.
pub fn tab(text: &str, at: usize) -> Change {
    let c = chars(text);
    let col = at - line_start(&c, at);
    let n = TAB - col % TAB;
    Change {
        range: at..at,
        text: " ".repeat(n),
        select: at + n..at + n,
    }
}

/// Does a line (up to the cursor) open a block, so the next is indented?
fn opens_block(lang: Lang, before: &str) -> bool {
    let t = before.trim_end();
    if t.ends_with(['{', '(', '[']) {
        return true;
    }
    if lang != Lang::Lua {
        return false;
    }
    // Lua: `then`, `do`, `else`, `repeat`, or a `function(...)` header,
    // when the line isn't closed again by an `end` of its own.
    let code = t.split("--").next().unwrap_or(t).trim_end();
    let last = code
        .rsplit(|c: char| !super::text::is_ident(c))
        .next()
        .unwrap_or("");
    let header = code.contains("function") && code.ends_with(')');
    let closed = code
        .split(|c: char| !super::text::is_ident(c))
        .any(|w| w == "end");
    !closed && (matches!(last, "then" | "do" | "else" | "repeat") || header)
}

/// Enter: a new line with the indent of this one, one more after a block
/// opener; between a pair (`{|}`), the closer goes on a line of its own.
pub fn newline(lang: Lang, text: &str, sel: Range<usize>) -> Change {
    let c = chars(text);
    let at = sel.start;
    let start = line_start(&c, at);
    let before: String = c[start..at].iter().collect();
    let indent: String = before
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let deeper = opens_block(lang, &before);
    let inner = if deeper {
        format!("{indent}{}", " ".repeat(TAB))
    } else {
        indent.clone()
    };
    let prev = before.trim_end().chars().last();
    let next = c.get(sel.end).copied();
    let pair = matches!(
        (prev, next),
        (Some('{'), Some('}')) | (Some('('), Some(')')) | (Some('['), Some(']'))
    );
    let mut ins = format!("\n{inner}");
    let cursor = at + ins.chars().count();
    if pair {
        ins.push_str(&format!("\n{indent}"));
    }
    Change {
        range: sel,
        text: ins,
        select: cursor..cursor,
    }
}

/// What typing `ch` does beyond inserting it, if anything: pairs get their
/// closer (or wrap the selection), and a closer that's already there is
/// typed over.
pub fn typed(text: &str, sel: Range<usize>, ch: char) -> Option<Change> {
    let c = chars(text);
    let close = match ch {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '"' | '\'' => ch,
        _ => {
            return (sel.is_empty()
                && matches!(ch, ')' | ']' | '}')
                && c.get(sel.start) == Some(&ch))
            .then(|| Change {
                range: sel.start..sel.start,
                text: String::new(),
                select: sel.start + 1..sel.start + 1,
            });
        }
    };
    if !sel.is_empty() {
        let inner: String = c[sel.clone()].iter().collect();
        let n = inner.chars().count();
        return Some(Change {
            range: sel.clone(),
            text: format!("{ch}{inner}{close}"),
            select: sel.start + 1..sel.start + 1 + n,
        });
    }
    let at = sel.start;
    let prev = at.checked_sub(1).and_then(|i| c.get(i)).copied();
    let next = c.get(at).copied();
    if ch == close {
        // A quote: over its own closer, and not inside a word.
        if next == Some(ch) {
            return Some(Change {
                range: at..at,
                text: String::new(),
                select: at + 1..at + 1,
            });
        }
        if prev.is_some_and(super::text::is_ident) || next.is_some_and(super::text::is_ident) {
            return None;
        }
    }
    // Only where nothing would end up inside the pair by accident.
    if next.is_some_and(|n| !n.is_whitespace() && !matches!(n, ')' | ']' | '}' | ',' | ';')) {
        return None;
    }
    Some(Change {
        range: at..at,
        text: format!("{ch}{close}"),
        select: at + 1..at + 1,
    })
}

/// The bracket matching the one just before or at `at`: both positions.
pub fn matching_bracket(text: &str, at: usize) -> Option<(usize, usize)> {
    let c = chars(text);
    let pairs = [('(', ')'), ('[', ']'), ('{', '}')];
    let try_at = |i: usize| -> Option<(usize, usize)> {
        let ch = *c.get(i)?;
        for (open, close) in pairs {
            let (step, mine, other): (isize, char, char) = if ch == open {
                (1, open, close)
            } else if ch == close {
                (-1, close, open)
            } else {
                continue;
            };
            let mut depth = 0;
            let mut j = i as isize;
            let mut seen = 0;
            while j >= 0 && (j as usize) < c.len() && seen < 50_000 {
                let x = c[j as usize];
                if x == mine {
                    depth += 1;
                } else if x == other {
                    depth -= 1;
                    if depth == 0 {
                        return Some((i, j as usize));
                    }
                }
                j += step;
                seen += 1;
            }
        }
        None
    };
    at.checked_sub(1).and_then(try_at).or_else(|| try_at(at))
}

/// How Find matches.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FindOpts {
    /// Case counts (Aa).
    pub case: bool,
    /// Only whole words (W).
    pub word: bool,
}

/// A char as Find compares it: lowercased when case doesn't count, where
/// that gives one char (so places in the text stay where they are).
fn fold(c: char, opts: FindOpts) -> char {
    if opts.case {
        return c;
    }
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// Every place `query` occurs, as char ranges.
pub fn find_all(text: &str, query: &str, opts: FindOpts) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let hay: Vec<char> = text.chars().map(|c| fold(c, opts)).collect();
    let q: Vec<char> = query.chars().map(|c| fold(c, opts)).collect();
    let ident = super::text::is_ident;
    let mut out = Vec::new();
    let mut i = 0;
    while i + q.len() <= hay.len() {
        if hay[i..i + q.len()] == q[..] {
            let end = i + q.len();
            let whole = !opts.word
                || (i.checked_sub(1).is_none_or(|b| !ident(hay[b]))
                    && hay.get(end).is_none_or(|&c| !ident(c)));
            if whole {
                out.push(i..end);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Backspace at `at` with nothing selected, between a pair typing made
/// (`(|)`, `"|"`): takes both.
pub fn unpair(text: &str, at: usize) -> Option<Change> {
    let c = chars(text);
    let (open, close) = (*c.get(at.checked_sub(1)?)?, *c.get(at)?);
    matches!(
        (open, close),
        ('(', ')') | ('[', ']') | ('{', '}') | ('"', '"') | ('\x27', '\x27')
    )
    .then(|| Change {
        range: at - 1..at + 1,
        text: String::new(),
        select: at - 1..at - 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, c: &Change) -> String {
        let mut s = text.to_owned();
        apply(&mut s, c);
        s
    }

    #[test]
    fn snippets() {
        assert_eq!(
            expand_snippet("SDL_Init(${1:flags})"),
            ("SDL_Init(flags)".into(), 9..14)
        );
        assert_eq!(expand_snippet("f($1, $2)$0"), ("f(, )".into(), 2..2));
        assert_eq!(expand_snippet("plain"), ("plain".into(), 5..5));
        assert_eq!(
            expand_snippet("for ${1:i} = ${2:1}, ${3:n} do\n\t$0\nend").0,
            "for i = 1, n do\n\t\nend"
        );
    }

    #[test]
    fn comments() {
        let t = "a = 1\n  b = 2\n\nc";
        let c = toggle_comment(t, 0..9, "--");
        assert_eq!(run(t, &c), "-- a = 1\n--   b = 2\n\nc");
        let t2 = run(t, &c);
        let c2 = toggle_comment(&t2, 0..12, "--");
        assert_eq!(run(&t2, &c2), t);
    }

    #[test]
    fn indents() {
        let lua = "if x then";
        let c = newline(Lang::Lua, lua, 9..9);
        assert_eq!(c.text, "\n    ");
        let c = newline(Lang::Lua, "  local f = function(a)", 23..23);
        assert_eq!(c.text, "\n      ");
        assert_eq!(newline(Lang::Lua, "if x then y() end", 17..17).text, "\n");
        // Between braces the closer drops to its own line.
        let c = newline(Lang::C, "struct S {}", 10..10);
        assert_eq!(run("struct S {}", &c), "struct S {\n    \n}");
        assert_eq!(c.select, 15..15);
        assert_eq!(
            run("ab\ncd", &shift_lines("ab\ncd", 0..4, false)),
            "    ab\n    cd"
        );
        assert_eq!(run("    ab", &shift_lines("    ab", 0..1, true)), "ab");
        assert_eq!(tab("ab", 2).text, "  ");
    }

    #[test]
    fn pairs_and_brackets() {
        assert_eq!(
            typed("f", 1..1, '(').map(|c| run("f", &c)),
            Some("f()".into())
        );
        assert_eq!(typed("f()", 2..2, ')').map(|c| c.select), Some(3..3));
        assert_eq!(
            typed("ab", 0..2, '"').map(|c| run("ab", &c)),
            Some("\"ab\"".into())
        );
        assert_eq!(typed("don", 3..3, '\''), None, "an apostrophe in a word");
        assert_eq!(typed("x", 0..0, '('), None, "nothing pulled inside");
        assert_eq!(matching_bracket("f(a[1])", 7), Some((6, 1)));
        assert_eq!(matching_bracket("f(a[1])", 1), Some((1, 6)));
        let any = FindOpts::default();
        assert_eq!(find_all("Ab ab AB", "ab", any), vec![0..2, 3..5, 6..8]);
        let case = FindOpts {
            case: true,
            word: false,
        };
        assert_eq!(find_all("Ab ab AB", "ab", case), vec![3..5]);
        let word = FindOpts {
            case: false,
            word: true,
        };
        assert_eq!(
            find_all("ab abc ab_x xab ab", "ab", word),
            vec![0..2, 16..18]
        );
        // Beyond ASCII, and places stay in chars.
        assert_eq!(find_all("Ünïcode ünï", "ÜNÏ", any), vec![0..3, 8..11]);
        assert_eq!(unpair("f()", 2).map(|c| c.range), Some(1..3));
        assert_eq!(unpair("f(x)", 2), None);
    }
}
