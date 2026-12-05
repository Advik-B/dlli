//! Syntax colours for C declarations and Lua scripts. `syntect` parses with
//! Sublime Text's grammars; its scopes map onto the shared highlighter tones
//! (see tui::codeblock): keywords `highlight`, strings `success`, numbers
//! `warning`, types `info`, calls `accent`, comments italic `fg-muted`.

use std::ops::Range;
use std::sync::LazyLock;

use egui::Color32;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

use crate::tui::tokens::Palette;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    C,
    Lua,
}

impl Lang {
    pub fn from_path(p: &std::path::Path) -> Lang {
        match p.extension().and_then(|e| e.to_str()) {
            Some("lua") => Lang::Lua,
            _ => Lang::C,
        }
    }

    /// From a Markdown fence's info string.
    pub fn from_fence(info: &str) -> Option<Lang> {
        match info.split_whitespace().next()? {
            "lua" => Some(Lang::Lua),
            "c" | "h" | "cpp" | "c++" => Some(Lang::C),
            _ => None,
        }
    }

    /// The comment a line starts with when it's commented out.
    pub fn line_comment(self) -> &'static str {
        match self {
            Lang::C => "//",
            Lang::Lua => "--",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Lang::C => "c",
            Lang::Lua => "lua",
        }
    }

    fn syntax(self) -> &'static SyntaxReference {
        let ss = &*SYNTAXES;
        ss.find_syntax_by_extension(self.id())
            .unwrap_or_else(|| ss.find_syntax_plain_text())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Keyword,
    Type,
    String,
    Number,
    Comment,
    Directive,
    Call,
}

impl Kind {
    pub fn color(self, p: &Palette) -> Color32 {
        match self {
            Kind::Plain => p.fg,
            Kind::Keyword | Kind::Directive => p.highlight,
            Kind::Type => p.info,
            Kind::String => p.success,
            Kind::Number => p.warning,
            Kind::Comment => p.fg_muted,
            Kind::Call => p.accent,
        }
    }

    pub fn italic(self) -> bool {
        self == Kind::Comment
    }
}

/// The tone for the innermost scope that has one.
fn kind(stack: &ScopeStack) -> Kind {
    const MAP: &[(&str, Kind)] = &[
        ("comment", Kind::Comment),
        ("punctuation.definition.comment", Kind::Comment),
        ("string", Kind::String),
        ("constant.character", Kind::String),
        ("constant.numeric", Kind::Number),
        ("keyword.control.import", Kind::Directive),
        ("punctuation.definition.directive", Kind::Directive),
        ("punctuation.definition.preprocessor", Kind::Directive),
        ("keyword.operator", Kind::Plain),
        ("keyword", Kind::Keyword),
        ("storage.modifier", Kind::Keyword),
        ("constant.language", Kind::Keyword),
        ("variable.language", Kind::Keyword),
        ("storage.type", Kind::Type),
        ("support.type", Kind::Type),
        ("entity.name.type", Kind::Type),
        ("entity.name.struct", Kind::Type),
        ("entity.name.enum", Kind::Type),
        ("entity.name.union", Kind::Type),
        ("support.class", Kind::Type),
        ("entity.name.function", Kind::Call),
        ("support.function", Kind::Call),
        ("variable.function", Kind::Call),
    ];
    static SCOPES: LazyLock<Vec<(Scope, Kind)>> = LazyLock::new(|| {
        MAP.iter()
            .filter_map(|(s, k)| Scope::new(s).ok().map(|s| (s, *k)))
            .collect()
    });
    for scope in stack.as_slice().iter().rev() {
        if let Some((_, k)) = SCOPES.iter().find(|(s, _)| s.is_prefix_of(*scope)) {
            return *k;
        }
    }
    Kind::Plain
}

/// Coloured spans over the text, as char ranges, in order. Plain text has
/// no span.
pub fn spans(lang: Lang, text: &str) -> Vec<(Range<usize>, Kind)> {
    let mut state = ParseState::new(lang.syntax());
    let mut stack = ScopeStack::new();
    let mut out: Vec<(Range<usize>, Kind)> = Vec::new();
    let mut base = 0; // chars before this line
    let push = |r: Range<usize>, k: Kind, out: &mut Vec<(Range<usize>, Kind)>| {
        if r.is_empty() || k == Kind::Plain {
            return;
        }
        match out.last_mut() {
            Some((last, lk)) if *lk == k && last.end == r.start => last.end = r.end,
            _ => out.push((r, k)),
        }
    };
    for line in LinesWithEndings::from(text) {
        let ops = state.parse_line(line, &SYNTAXES).unwrap_or_default();
        // Byte offsets in the line -> chars in the text.
        let chars_to = |b: usize| base + line[..b].chars().count();
        // The line break isn't coloured.
        let body = line.trim_end_matches(['\n', '\r']).len();
        let mut last = 0;
        for (b, op) in ops {
            push(
                chars_to(last.min(body))..chars_to(b.min(body)),
                kind(&stack),
                &mut out,
            );
            let _ = stack.apply(&op);
            last = b;
        }
        push(
            chars_to(last.min(body))..chars_to(body),
            kind(&stack),
            &mut out,
        );
        base += line.chars().count();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(lang: Lang, t: &str) -> Vec<(String, Kind)> {
        let c: Vec<char> = t.chars().collect();
        spans(lang, t)
            .into_iter()
            .map(|(r, k)| (c[r].iter().collect(), k))
            .collect()
    }

    #[test]
    fn colours_c() {
        let k = kinds(
            Lang::C,
            "#define X 0x20 /* hi */\nint __cdecl F(const char* s); // end\n",
        );
        assert!(k.contains(&("#define".into(), Kind::Directive)), "{k:?}");
        assert!(k.contains(&("F".into(), Kind::Call)), "{k:?}");
        assert!(k.contains(&("0x20".into(), Kind::Number)), "{k:?}");
        assert!(k.contains(&("/* hi */".into(), Kind::Comment)), "{k:?}");
        assert!(k.contains(&("int".into(), Kind::Type)), "{k:?}");
        assert!(k.contains(&("const".into(), Kind::Keyword)), "{k:?}");
        assert!(k.contains(&("// end".into(), Kind::Comment)), "{k:?}");
    }

    #[test]
    fn colours_lua() {
        let k = kinds(
            Lang::Lua,
            "local s = [[long\nstring]] --[==[ c\n ]==] print('x', 12) -- c\n",
        );
        assert_eq!(k[0], ("local".into(), Kind::Keyword), "{k:?}");
        // Spans stop at line ends.
        assert!(k.contains(&("[[long".into(), Kind::String)), "{k:?}");
        assert!(k.contains(&("string]]".into(), Kind::String)), "{k:?}");
        assert!(k.contains(&("--[==[ c".into(), Kind::Comment)), "{k:?}");
        assert!(k.contains(&(" ]==]".into(), Kind::Comment)), "{k:?}");
        assert!(k.contains(&("print".into(), Kind::Call)), "{k:?}");
        assert!(k.contains(&("'x'".into(), Kind::String)), "{k:?}");
        assert!(k.contains(&("12".into(), Kind::Number)), "{k:?}");
        assert!(k.contains(&("-- c".into(), Kind::Comment)), "{k:?}");
    }
}
