//! Syntax colours for C declarations and Lua scripts, with the shared
//! highlighter tones (see tui::codeblock): keywords `highlight`, strings
//! `success`, numbers `warning`, types and known names `info`, comments
//! italic `fg-muted`.

use std::ops::Range;

use egui::Color32;

use crate::tui::tokens::Palette;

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

const C_KEYWORDS: &[&str] = &[
    "typedef", "struct", "union", "enum", "const", "volatile", "extern", "static", "inline",
    "sizeof", "return", "if", "else", "for", "while", "do", "switch", "case", "default", "break",
    "continue", "goto", "__cdecl", "__stdcall", "__fastcall", "__thiscall", "__declspec",
    "__attribute__", "_cdecl", "_stdcall", "WINAPI", "APIENTRY", "CALLBACK", "NTAPI", "restrict",
];

const C_TYPES: &[&str] = &[
    "void", "char", "short", "int", "long", "float", "double", "signed", "unsigned", "bool",
    "_Bool", "wchar_t", "__int8", "__int16", "__int32", "__int64", "size_t", "intptr_t",
    "uintptr_t", "int8_t", "int16_t", "int32_t", "int64_t", "uint8_t", "uint16_t", "uint32_t",
    "uint64_t",
];

const LUA_KEYWORDS: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

const LUA_KNOWN: &[&str] = &[
    "dlli", "ffi", "jit", "bit", "string", "table", "math", "io", "os", "coroutine", "debug",
    "print", "pairs", "ipairs", "select", "type", "tostring", "tonumber", "error", "assert",
    "pcall", "xpcall", "setmetatable", "getmetatable", "rawget", "rawset", "require", "self",
];

/// A Lua long bracket at `i` (`[[`, `[==[`): its level.
fn long_open(c: &[char], i: usize) -> Option<usize> {
    if c.get(i) != Some(&'[') {
        return None;
    }
    let mut j = i + 1;
    while c.get(j) == Some(&'=') {
        j += 1;
    }
    (c.get(j) == Some(&'[')).then_some(j - i - 1)
}

/// The end (past the close) of a long bracket of `level` starting at `from`.
fn long_close(c: &[char], from: usize, level: usize) -> usize {
    let mut i = from;
    while i < c.len() {
        if c[i] == ']' {
            let mut j = i + 1;
            let mut n = 0;
            while c.get(j) == Some(&'=') {
                j += 1;
                n += 1;
            }
            if n == level && c.get(j) == Some(&']') {
                return j + 1;
            }
        }
        i += 1;
    }
    c.len()
}

/// Coloured spans over the text, as char ranges, in order.
pub fn spans(lang: Lang, text: &str) -> Vec<(Range<usize>, Kind)> {
    let c: Vec<char> = text.chars().collect();
    let mut out: Vec<(Range<usize>, Kind)> = Vec::new();
    let mut i = 0;
    let mut line_start = true;
    while i < c.len() {
        let ch = c[i];
        let start = i;
        let kind;
        if ch == '\n' {
            line_start = true;
            i += 1;
            continue;
        }
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        let was_line_start = line_start;
        line_start = false;
        match lang {
            Lang::C if ch == '/' && c.get(i + 1) == Some(&'/') => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                kind = Kind::Comment;
            }
            Lang::C if ch == '/' && c.get(i + 1) == Some(&'*') => {
                i += 2;
                while i < c.len() && !(c[i] == '*' && c.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i = (i + 2).min(c.len());
                kind = Kind::Comment;
            }
            Lang::C if ch == '#' && was_line_start => {
                // The directive word; the rest of the line reads as code.
                i += 1;
                while i < c.len() && (c[i] == ' ' || c[i] == '\t') {
                    i += 1;
                }
                while i < c.len() && c[i].is_alphanumeric() {
                    i += 1;
                }
                kind = Kind::Directive;
            }
            Lang::Lua if ch == '-' && c.get(i + 1) == Some(&'-') => {
                i += 2;
                if let Some(level) = long_open(&c, i) {
                    i = long_close(&c, i + level + 2, level);
                } else {
                    while i < c.len() && c[i] != '\n' {
                        i += 1;
                    }
                }
                kind = Kind::Comment;
            }
            Lang::Lua if long_open(&c, i).is_some() => {
                let level = long_open(&c, i).unwrap_or(0);
                i = long_close(&c, i + level + 2, level);
                kind = Kind::String;
            }
            _ if ch == '"' || ch == '\'' => {
                i += 1;
                while i < c.len() && c[i] != ch && c[i] != '\n' {
                    if c[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i = (i + 1).min(c.len());
                kind = Kind::String;
            }
            _ if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) => {
                while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '.' || c[i] == '_') {
                    i += 1;
                }
                kind = Kind::Number;
            }
            _ if ch == '_' || ch.is_alphabetic() => {
                while i < c.len() && (c[i] == '_' || c[i].is_alphanumeric()) {
                    i += 1;
                }
                let w: String = c[start..i].iter().collect();
                let mut j = i;
                while j < c.len() && c[j] == ' ' {
                    j += 1;
                }
                let called = c.get(j) == Some(&'(');
                kind = match lang {
                    Lang::C if C_KEYWORDS.contains(&w.as_str()) => Kind::Keyword,
                    Lang::C if C_TYPES.contains(&w.as_str()) => Kind::Type,
                    Lang::Lua if LUA_KEYWORDS.contains(&w.as_str()) => Kind::Keyword,
                    Lang::Lua if LUA_KNOWN.contains(&w.as_str()) => Kind::Type,
                    _ if called => Kind::Call,
                    _ => Kind::Plain,
                };
            }
            _ => {
                i += 1;
                continue;
            }
        }
        out.push((start..i, kind));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(lang: Lang, t: &str) -> Vec<(String, Kind)> {
        let c: Vec<char> = t.chars().collect();
        spans(lang, t).into_iter().map(|(r, k)| (c[r].iter().collect(), k)).collect()
    }

    #[test]
    fn colours_c() {
        let k = kinds(Lang::C, "#define X 0x20 /* hi */\nint __cdecl F(const char* s); // end");
        assert_eq!(k[0], ("#define".into(), Kind::Directive));
        assert!(k.contains(&("0x20".into(), Kind::Number)));
        assert!(k.contains(&("/* hi */".into(), Kind::Comment)));
        assert!(k.contains(&("int".into(), Kind::Type)));
        assert!(k.contains(&("__cdecl".into(), Kind::Keyword)));
        assert!(k.contains(&("F".into(), Kind::Call)));
        assert!(k.contains(&("// end".into(), Kind::Comment)));
    }

    #[test]
    fn colours_lua() {
        let k = kinds(Lang::Lua, "local s = [[long\nstring]] --[==[ c\n ]==] dlli.load('x') -- c");
        assert_eq!(k[0], ("local".into(), Kind::Keyword));
        assert!(k.contains(&("[[long\nstring]]".into(), Kind::String)));
        assert!(k.contains(&("--[==[ c\n ]==]".into(), Kind::Comment)));
        assert!(k.contains(&("dlli".into(), Kind::Type)));
        assert!(k.contains(&("load".into(), Kind::Call)));
        assert!(k.contains(&("'x'".into(), Kind::String)));
        assert!(k.contains(&("-- c".into(), Kind::Comment)));
    }
}
