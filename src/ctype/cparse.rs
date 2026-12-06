//! A parser for C declarations: enough of C to read a header's prototypes,
//! typedefs, structs, unions and enums, plus `#define NAME <integer>` and
//! `#pragma pack`. Bodies, other directives and SAL annotations are skipped.
//!
//! `Mode::Cpp` reads the parameter lists of demangled C++ names: `T const&`,
//! `ns::Class`, `std::vector<int>` (an opaque name).

use std::collections::HashMap;
use std::fmt;

use super::layout::{Member, lay_out};
use super::{Conv, Enum, Param, Record, RecordKind, Sig, Type, TypeDb, sal};

pub const PRELUDE: &str = include_str!("prelude.h");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    C,
    Cpp,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub line: u32,
    pub msg: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}

/// Parses `src` into `db`. Declarations that fail are skipped and reported;
/// the rest still land in `db`.
pub fn parse(db: &mut TypeDb, src: &str, mode: Mode) -> Result<(), Vec<Error>> {
    let (toks, docs) = lex_docs(src, mode);
    let mut p = P::new(db, toks, mode);
    p.docs = docs;
    let mut errors = Vec::new();
    while !p.eof() {
        if let Err(e) = p.top() {
            errors.push(e);
            p.recover();
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// One type name, such as `const wchar_t*` or `struct _RECT[4]`.
pub fn parse_type(db: &mut TypeDb, src: &str, mode: Mode) -> Result<Type, Error> {
    let toks = lex(src, mode);
    let mut p = P::new(db, toks, mode);
    let t = p.type_name()?;
    if !p.eof() {
        return Err(p.err("unexpected text after the type"));
    }
    Ok(t)
}

/// A parameter list without its parentheses: `int, char const*, ...`.
pub fn parse_params(db: &mut TypeDb, src: &str, mode: Mode) -> Result<(Vec<Param>, bool), Error> {
    let toks = lex(&format!("({src})"), mode);
    let mut p = P::new(db, toks, mode);
    let r = p.params()?;
    if !p.eof() {
        return Err(p.err("unexpected text after the parameters"));
    }
    Ok(r)
}

// --- lexer ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Num(i64),
    Str(String),
    Punct(&'static str),
    /// `#pragma pack(...)`
    Pack(PackOp),
    /// `#define NAME tokens...`
    Define(String, Vec<(Tok, u32)>),
    /// Something the lexer couldn't read (a float, a stray character).
    Bad(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PackOp {
    Push(Option<u32>),
    Pop,
    Set(Option<u32>),
}

const PUNCTS: [&str; 33] = [
    "...", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "->", "{", "}", "(", ")", "[", "]", ";",
    ",", "*", "&", "=", ":", "+", "-", "/", "%", "~", "!", "<", ">", "|", "^", "?",
];

fn lex(src: &str, mode: Mode) -> Vec<(Tok, u32)> {
    lex_docs(src, mode).0
}

/// A comment, and where it sits among the tokens.
struct Comment {
    text: String,
    start: u32,
    end: u32,
    /// Index of the token after it.
    before: usize,
    /// It follows code on its line (`int x; /**< the x */`).
    trailing: bool,
}

/// The tokens, and the comments that document them.
fn lex_docs(src: &str, mode: Mode) -> (Vec<(Tok, u32)>, Docs) {
    let mut out: Vec<(Tok, u32)> = Vec::new();
    let mut comments: Vec<Comment> = Vec::new();
    let mut line = 1u32;
    let mut at_line_start = true;
    let b: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == '\n' {
            line += 1;
            at_line_start = true;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && b.get(i + 1) == Some(&'/') {
            let s = i;
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            comments.push(Comment {
                text: b[s..i].iter().collect(),
                start: line,
                end: line,
                before: out.len(),
                trailing: out.last().is_some_and(|t| t.1 == line),
            });
            continue;
        }
        if c == '/' && b.get(i + 1) == Some(&'*') {
            let (s, start) = (i, line);
            i += 2;
            while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                if b[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
            i = (i + 2).min(b.len());
            comments.push(Comment {
                text: b[s..i].iter().collect(),
                start,
                end: line,
                before: out.len(),
                trailing: out.last().is_some_and(|t| t.1 == start),
            });
            continue;
        }
        if c == '#' && at_line_start {
            // The directive runs to the end of the line, `\` continuing it.
            let start_line = line;
            let mut text = String::new();
            // Comments on the line: what it says about the definition.
            let mut notes: Vec<(String, u32)> = Vec::new();
            i += 1;
            while i < b.len() && b[i] != '\n' {
                if b[i] == '\\' && b.get(i + 1) == Some(&'\n') {
                    line += 1;
                    i += 2;
                    text.push(' ');
                    continue;
                }
                if b[i] == '/' && b.get(i + 1) == Some(&'/') {
                    let s = i;
                    while i < b.len() && b[i] != '\n' {
                        i += 1;
                    }
                    notes.push((b[s..i].iter().collect(), line));
                    break;
                }
                if b[i] == '/' && b.get(i + 1) == Some(&'*') {
                    let (s, at) = (i, line);
                    i += 2;
                    while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                        if b[i] == '\n' {
                            line += 1;
                        }
                        i += 1;
                    }
                    i = (i + 2).min(b.len());
                    notes.push((b[s..i].iter().collect(), at));
                    text.push(' ');
                    continue;
                }
                text.push(b[i]);
                i += 1;
            }
            if let Some(t) = directive(&text, start_line, mode) {
                out.push((t, start_line));
                for (text, at) in notes {
                    comments.push(Comment {
                        text,
                        start: at,
                        end: at,
                        before: out.len(),
                        trailing: true,
                    });
                }
            }
            continue;
        }
        at_line_start = false;

        // L"..." and L'x'
        let wide = c == 'L' && matches!(b.get(i + 1), Some('"') | Some('\''));
        let q = if wide { i + 1 } else { i };
        if b[q] == '"' || b[q] == '\'' {
            let quote = b[q];
            let mut j = q + 1;
            let mut s = String::new();
            while j < b.len() && b[j] != quote && b[j] != '\n' {
                if b[j] == '\\' && j + 1 < b.len() {
                    let (ch, n) = escape(&b[j + 1..]);
                    s.push(ch);
                    j += 1 + n;
                } else {
                    s.push(b[j]);
                    j += 1;
                }
            }
            i = j + 1;
            if quote == '"' {
                out.push((Tok::Str(s), line));
            } else {
                let v = s.chars().next().map(|c| c as i64).unwrap_or(0);
                out.push((Tok::Num(v), line));
            }
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let mut j = i;
            let mut s = String::new();
            loop {
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == '_' || b[j] == '$') {
                    s.push(b[j]);
                    j += 1;
                }
                if mode == Mode::Cpp {
                    if b.get(j) == Some(&'<') && s != "operator" {
                        let mut depth = 0;
                        while j < b.len() {
                            match b[j] {
                                '<' => depth += 1,
                                '>' => depth -= 1,
                                _ => {}
                            }
                            s.push(b[j]);
                            j += 1;
                            if depth == 0 {
                                break;
                            }
                        }
                    }
                    if b.get(j) == Some(&':')
                        && b.get(j + 1) == Some(&':')
                        && b.get(j + 2)
                            .is_some_and(|c| c.is_ascii_alphabetic() || *c == '_' || *c == '~')
                    {
                        s.push_str("::");
                        j += 2;
                        continue;
                    }
                }
                break;
            }
            out.push((Tok::Ident(s), line));
            i = j;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let mut j = i;
            let mut s = String::new();
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == '.' || b[j] == '_') {
                s.push(b[j]);
                j += 1;
            }
            i = j;
            out.push((number(&s).map(Tok::Num).unwrap_or(Tok::Bad(s)), line));
            continue;
        }
        if mode == Mode::Cpp && c == ':' && b.get(i + 1) == Some(&':') {
            // a leading `::name`
            i += 2;
            continue;
        }
        let rest: String = b[i..(i + 3).min(b.len())].iter().collect();
        if let Some(p) = PUNCTS.iter().find(|p| rest.starts_with(**p)) {
            out.push((Tok::Punct(p), line));
            i += p.len();
            continue;
        }
        out.push((Tok::Bad(c.to_string()), line));
        i += 1;
    }
    let docs = Docs::new(&out, &comments);
    (out, docs)
}

/// Documentation from comments: one above a declaration (no blank line
/// between), or one after it on the same line (`/**< ... */`).
#[derive(Default)]
struct Docs {
    /// Token index -> the comment just above it.
    lead: HashMap<usize, String>,
    /// Token index -> the comment right after it, on its line.
    trail: HashMap<usize, String>,
}

impl Docs {
    fn new(toks: &[(Tok, u32)], comments: &[Comment]) -> Self {
        let mut d = Docs::default();
        // Each run of comments touching line to line, right above a token.
        let mut run: Vec<&Comment> = Vec::new();
        let flush = |run: &mut Vec<&Comment>, d: &mut Docs| {
            if let Some(last) = run.last()
                && let Some((_, line)) = toks.get(last.before)
                && last.end + 1 >= *line
            {
                let text: Vec<String> = run.iter().map(|c| clean_comment(&c.text)).collect();
                let text = text.join("\n").trim().to_owned();
                if !text.is_empty() {
                    d.lead.insert(last.before, text);
                }
            }
            run.clear();
        };
        for c in comments {
            // The marks dlli puts on the lines it wrote (`// dlli:winmd ...`)
            // aren't docs.
            if c.text
                .trim_start_matches(['/', '*', ' '])
                .starts_with("dlli:")
            {
                continue;
            }
            if c.trailing {
                let text = clean_comment(&c.text);
                if !text.is_empty()
                    && let Some(after) = c.before.checked_sub(1)
                {
                    let e = d.trail.entry(after).or_default();
                    if !e.is_empty() {
                        e.push('\n');
                    }
                    e.push_str(&text);
                }
                continue;
            }
            if run
                .last()
                .is_some_and(|p| p.before != c.before || p.end + 1 < c.start)
            {
                flush(&mut run, &mut d);
            }
            run.push(c);
        }
        flush(&mut run, &mut d);
        d
    }
}

/// A comment's words, without `/** */`, `///<` or the `*` down its left side.
fn clean_comment(text: &str) -> String {
    let t = text.trim();
    let body = if let Some(body) = t.strip_prefix("/*") {
        let body = body.strip_suffix("*/").unwrap_or(body);
        let body = body.trim_start_matches(['*', '!']);
        let body = body.strip_prefix('<').unwrap_or(body);
        let lines: Vec<&str> = body
            .lines()
            .map(|l| {
                let t = l.trim_start();
                t.strip_prefix('*').unwrap_or(l).trim_end()
            })
            .collect();
        // Text indented alike (` *  text`) loses the indent it shares.
        let indent = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        lines
            .iter()
            .map(|l| l.get(indent..).unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        let body = t.trim_start_matches('/').trim_start_matches('!');
        let body = body.strip_prefix('<').unwrap_or(body);
        body.strip_prefix(' ').unwrap_or(body).trim_end().to_owned()
    };
    body.trim_matches('\n').trim().to_owned()
}

fn escape(rest: &[char]) -> (char, usize) {
    match rest.first() {
        Some('n') => ('\n', 1),
        Some('t') => ('\t', 1),
        Some('r') => ('\r', 1),
        Some('0') if !rest.get(1).is_some_and(|c| c.is_digit(8)) => ('\0', 1),
        Some('x') => {
            let hex: String = rest[1..]
                .iter()
                .take_while(|c| c.is_ascii_hexdigit())
                .collect();
            let v = u32::from_str_radix(&hex, 16).unwrap_or(0);
            (char::from_u32(v).unwrap_or('?'), 1 + hex.len())
        }
        Some(c) if c.is_digit(8) => {
            let oct: String = rest.iter().take(3).take_while(|c| c.is_digit(8)).collect();
            let v = u32::from_str_radix(&oct, 8).unwrap_or(0);
            (char::from_u32(v).unwrap_or('?'), oct.len())
        }
        Some(c) => (*c, 1),
        None => ('\\', 0),
    }
}

/// `0x1F`, `017`, `42u`, `100L`, `5i64`; None for floats.
fn number(s: &str) -> Option<i64> {
    let lower = s.to_ascii_lowercase();
    let digits = lower
        .trim_end_matches("ui64")
        .trim_end_matches("i64")
        .trim_end_matches(['u', 'l']);
    if let Some(h) = digits.strip_prefix("0x") {
        return u64::from_str_radix(h, 16).ok().map(|v| v as i64);
    }
    if digits.len() > 1 && digits.starts_with('0') {
        return u64::from_str_radix(&digits[1..], 8).ok().map(|v| v as i64);
    }
    digits.parse::<u64>().ok().map(|v| v as i64)
}

fn directive(text: &str, line: u32, mode: Mode) -> Option<Tok> {
    let text = text.trim();
    let (word, rest) = text
        .split_once(|c: char| c.is_whitespace() || c == '(')
        .map(|(w, _)| (w, text[w.len()..].trim_start()))
        .unwrap_or((text, ""));
    match word {
        "define" => {
            let name_end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            let name = &rest[..name_end];
            // Function-like macros are skipped.
            if name.is_empty() || rest[name_end..].starts_with('(') {
                return None;
            }
            let body = lex(&rest[name_end..], mode)
                .into_iter()
                .map(|(t, _)| (t, line))
                .collect();
            Some(Tok::Define(name.to_owned(), body))
        }
        "pragma" => {
            let r = rest.trim();
            let args = r.strip_prefix("pack")?.trim();
            let args = args.strip_prefix('(')?.strip_suffix(')')?;
            let parts: Vec<&str> = args.split(',').map(str::trim).collect();
            let n = |s: &str| s.parse::<u32>().ok();
            Some(Tok::Pack(match parts.as_slice() {
                [""] => PackOp::Set(None),
                ["push"] => PackOp::Push(None),
                ["pop", ..] => PackOp::Pop,
                ["push", v] => PackOp::Push(n(v)),
                ["push", _, v] => PackOp::Push(n(v)),
                [v] => PackOp::Set(n(v)),
                _ => return None,
            }))
        }
        _ => None,
    }
}

// --- parser --------------------------------------------------------------------

/// Default `#pragma pack`: MSVC's /Zp8.
const DEFAULT_PACK: u32 = 8;

#[derive(Clone, Debug)]
enum Op {
    Ptr,
    Array(u32),
    Func {
        params: Vec<Param>,
        variadic: bool,
        conv: Option<Conv>,
    },
}

struct Spec {
    ty: Type,
    conv: Option<Conv>,
    typedef: bool,
}

struct Decl {
    name: Option<String>,
    ops: Vec<Op>,
    conv: Option<Conv>,
}

struct P<'a> {
    db: &'a mut TypeDb,
    toks: Vec<(Tok, u32)>,
    i: usize,
    mode: Mode,
    pack: u32,
    pack_stack: Vec<u32>,
    extern_depth: u32,
    docs: Docs,
    /// What the SAL annotations skipped since `params` last took them said.
    sal: Vec<sal::Part>,
}

fn conv_keyword(s: &str) -> Option<Conv> {
    Some(match s {
        "__cdecl" | "_cdecl" | "cdecl" | "WINAPIV" | "__CRTDECL" => Conv::Cdecl,
        "__stdcall" | "_stdcall" | "WINAPI" | "APIENTRY" | "CALLBACK" | "NTAPI" | "PASCAL"
        | "STDAPICALLTYPE" | "STDMETHODCALLTYPE" | "WSAAPI" | "SEC_ENTRY" | "NET_API_FUNCTION" => {
            Conv::Stdcall
        }
        "__fastcall" | "_fastcall" | "FASTCALL" => Conv::Fastcall,
        "__thiscall" => Conv::Thiscall,
        _ => return None,
    })
}

/// Words that say nothing about the type and are dropped.
fn ignorable(s: &str) -> bool {
    matches!(
        s,
        "const"
            | "volatile"
            | "static"
            | "inline"
            | "__inline"
            | "__forceinline"
            | "register"
            | "restrict"
            | "__restrict"
            | "__unaligned"
            | "UNALIGNED"
            | "__ptr64"
            | "__ptr32"
            | "virtual"
            | "mutable"
            | "explicit"
            | "CONST"
            | "IN"
            | "OUT"
            | "OPTIONAL"
            | "WINBASEAPI"
            | "WINUSERAPI"
            | "WINADVAPI"
            | "WINGDIAPI"
            | "NTSYSAPI"
            | "NTSYSCALLAPI"
            | "DECLSPEC_IMPORT"
            | "DECLSPEC_NORETURN"
            | "EXTERN_C"
            | "STDAPI_"
            | "FAR"
            | "NEAR"
            | "far"
            | "near"
            | "__far"
            | "__near"
            | "public"
            | "private"
            | "protected"
    )
}

/// SAL annotations: `_In_`, `_Out_writes_(n)`, `__in_opt` ...
fn sal(s: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "_In_",
        "_Inout_",
        "_Out_",
        "_Outptr_",
        "_Outref_",
        "_Ret_",
        "_Success_",
        "_Check_return_",
        "_Field_",
        "_Pre_",
        "_Post_",
        "_Printf_",
        "_Reserved_",
        "_When_",
        "_Use_decl_",
        "_Must_inspect",
        "_Null_",
        "_NullNull_",
        "_Frees_",
        "_Deref_",
        "_Maybenull_",
        "_Notnull_",
        "_At_",
        "_Always_",
        "_Struct_size_",
        "_Analysis_",
        "_Readable_",
        "_Writable_",
        "_Interlocked_",
        "_Kernel_",
        "_IRQL_",
        "_Function_class_",
        "_Guarded_by_",
        "_Requires_",
        "_Acquires_",
        "_Releases_",
        "_Strict_",
        "_Literal_",
        "_Scanf_",
        "__drv_",
        "_Points_to_data_",
        "_Inexpressible_",
    ];
    const OLD: &[&str] = &[
        "__in",
        "__out",
        "__inout",
        "__deref",
        "__reserved",
        "__nullterminated",
        "__success",
        "__checkReturn",
        "__callback",
        "__field_",
    ];
    PREFIXES.iter().any(|p| s.starts_with(p))
        || OLD
            .iter()
            .any(|p| s.starts_with(p) && !s.starts_with("__int") && s != "__inline")
}

/// A parameter's SAL from its annotations, with a size's name found among
/// `params`. Only a pointer keeps it.
fn sal_of(params: &[Param], parts: Vec<sal::Part>) -> sal::Sal {
    let Some(first) = parts.first() else {
        return sal::Sal::default();
    };
    let size = parts.iter().find_map(|p| {
        let (arg, bytes) = p.size.as_ref()?;
        let count = match arg {
            sal::Arg::Const(n) => sal::Count::Const(*n),
            sal::Arg::Name(n) => {
                sal::Count::Param(params.iter().position(|q| q.name.as_deref() == Some(n))?)
            }
        };
        Some(sal::Size {
            count,
            bytes: *bytes,
        })
    });
    sal::Sal {
        dir: Some(first.dir),
        opt: parts.iter().any(|p| p.opt),
        size,
    }
}

fn decay(t: Type) -> Type {
    match t.bare() {
        Type::Array(e, _) => Type::ptr((**e).clone()),
        Type::Fn(_) => Type::ptr(t),
        _ => t,
    }
}

fn apply(base: Type, ops: Vec<Op>) -> Type {
    ops.into_iter().fold(base, |t, op| match op {
        Op::Ptr => Type::ptr(t),
        Op::Array(n) => Type::Array(Box::new(t), n),
        Op::Func {
            params,
            variadic,
            conv,
        } => Type::Fn(Box::new(Sig {
            name: String::new(),
            conv: conv.unwrap_or(Conv::Cdecl),
            ret: t,
            params,
            variadic,
        })),
    })
}

/// Gives `conv` to the first function in `ops` that has none.
fn set_conv(ops: &mut [Op], c: Option<Conv>) {
    let Some(c) = c else { return };
    for op in ops {
        if let Op::Func { conv, .. } = op {
            if conv.is_none() {
                *conv = Some(c);
            }
            return;
        }
    }
}

type R<T> = Result<T, Error>;

impl<'a> P<'a> {
    fn new(db: &'a mut TypeDb, toks: Vec<(Tok, u32)>, mode: Mode) -> Self {
        Self {
            db,
            toks,
            i: 0,
            mode,
            pack: DEFAULT_PACK,
            pack_stack: Vec::new(),
            extern_depth: 0,
            docs: Docs::default(),
            sal: Vec::new(),
        }
    }

    fn eof(&self) -> bool {
        self.i >= self.toks.len()
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.i).map(|t| &t.0)
    }

    fn peek_at(&self, n: usize) -> Option<&Tok> {
        self.toks.get(self.i + n).map(|t| &t.0)
    }

    fn line(&self) -> u32 {
        self.toks
            .get(self.i)
            .or(self.toks.last())
            .map(|t| t.1)
            .unwrap_or(1)
    }

    fn err(&self, msg: impl Into<String>) -> Error {
        Error {
            line: self.line(),
            msg: msg.into(),
        }
    }

    /// The doc for something that started at token `start` and has just
    /// been read: the comment above it, else the one right after it.
    fn doc(&self, start: usize) -> Option<String> {
        self.docs
            .lead
            .get(&start)
            .or_else(|| self.i.checked_sub(1).and_then(|j| self.docs.trail.get(&j)))
            .cloned()
    }

    /// The same, where a `,` may come before the comment after it (an enum
    /// constant).
    fn doc_through(&self, start: usize) -> Option<String> {
        self.doc(start).or_else(|| {
            self.toks
                .get(self.i)
                .filter(|t| t.0 == Tok::Punct(","))
                .and_then(|_| self.docs.trail.get(&self.i))
                .cloned()
        })
    }

    /// The same for one name of a declaration (`int x, y; /**< both */`):
    /// the comment above the declaration or after its `;`.
    fn doc_statement(&self, start: usize) -> Option<String> {
        self.doc_through(start).or_else(|| {
            let mut depth = 0i32;
            for (k, (t, _)) in self.toks.iter().enumerate().skip(self.i) {
                match t {
                    Tok::Punct("(") | Tok::Punct("[") => depth += 1,
                    Tok::Punct(")") | Tok::Punct("]") => depth -= 1,
                    Tok::Punct(";") if depth == 0 => return self.docs.trail.get(&k).cloned(),
                    Tok::Punct("{") | Tok::Punct("}") => return None,
                    _ => {}
                }
            }
            None
        })
    }

    fn is(&self, p: &str) -> bool {
        matches!(self.peek(), Some(Tok::Punct(q)) if *q == p)
    }

    fn eat(&mut self, p: &str) -> bool {
        if self.is(p) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, p: &str) -> R<()> {
        if self.eat(p) {
            Ok(())
        } else {
            Err(self.err(format!("expected `{p}`{}", self.found())))
        }
    }

    fn found(&self) -> String {
        match self.peek() {
            None => " at the end".into(),
            Some(Tok::Ident(s)) => format!(", found `{s}`"),
            Some(Tok::Punct(p)) => format!(", found `{p}`"),
            Some(Tok::Num(n)) => format!(", found {n}"),
            Some(Tok::Bad(s)) => format!(", found `{s}`"),
            Some(_) => String::new(),
        }
    }

    fn ident(&self) -> Option<&str> {
        match self.peek() {
            Some(Tok::Ident(s)) => Some(s),
            _ => None,
        }
    }

    /// Skips to just past the next `;` outside braces.
    fn recover(&mut self) {
        let mut depth = 0i32;
        while let Some(t) = self.peek() {
            match t {
                Tok::Punct("{") => depth += 1,
                Tok::Punct("}") => {
                    if depth == 0 {
                        if self.extern_depth == 0 {
                            self.i += 1;
                        }
                        return;
                    }
                    depth -= 1;
                }
                Tok::Punct(";") if depth == 0 => {
                    self.i += 1;
                    return;
                }
                _ => {}
            }
            self.i += 1;
        }
    }

    fn skip_balanced(&mut self, open: &str, close: &str) {
        if !self.eat(open) {
            return;
        }
        let mut depth = 1;
        while let Some(t) = self.peek() {
            if let Tok::Punct(p) = t {
                if *p == open {
                    depth += 1;
                } else if *p == close {
                    depth -= 1;
                }
            }
            self.i += 1;
            if depth == 0 {
                return;
            }
        }
    }

    // --- top level ---

    fn top(&mut self) -> R<()> {
        match self.peek().cloned() {
            Some(Tok::Pack(op)) => {
                self.i += 1;
                self.apply_pack(op);
                Ok(())
            }
            Some(Tok::Define(name, body)) => {
                let start = self.i;
                self.i += 1;
                if let Ok(v) = self.eval_tokens(body) {
                    if let Some(d) = self.doc(start) {
                        self.db.docs.insert(name.clone(), d);
                    }
                    self.db.consts.insert(name, v);
                }
                Ok(())
            }
            Some(Tok::Punct(";")) => {
                self.i += 1;
                Ok(())
            }
            Some(Tok::Punct("}")) if self.extern_depth > 0 => {
                self.i += 1;
                self.extern_depth -= 1;
                Ok(())
            }
            Some(Tok::Ident(s))
                if s == "extern" && matches!(self.peek_at(1), Some(Tok::Str(_))) =>
            {
                self.i += 2;
                if self.eat("{") {
                    self.extern_depth += 1;
                }
                Ok(())
            }
            Some(Tok::Ident(s)) if s == "namespace" || s == "using" || s == "template" => {
                Err(self.err(format!("`{s}` isn't supported in declarations")))
            }
            Some(Tok::Bad(s)) => Err(self.err(format!("can't read `{s}`"))),
            _ => self.declaration(),
        }
    }

    fn apply_pack(&mut self, op: PackOp) {
        match op {
            PackOp::Push(n) => {
                self.pack_stack.push(self.pack);
                if let Some(n) = n {
                    self.pack = n;
                }
            }
            PackOp::Pop => self.pack = self.pack_stack.pop().unwrap_or(DEFAULT_PACK),
            PackOp::Set(n) => self.pack = n.unwrap_or(DEFAULT_PACK),
        }
    }

    fn declaration(&mut self) -> R<()> {
        let start = self.i;
        let spec = self.specifiers()?;
        // `struct X { ... }` or `enum E { ... }` takes the comment above it;
        // a declaration that only uses one doesn't.
        let body = self.toks[start..self.i]
            .iter()
            .any(|t| t.0 == Tok::Punct("{"));
        let tag = match &spec.ty {
            _ if !body => None,
            Type::Record(i) => self.db.records[*i].name.as_ref().map(|n| {
                let kw = if self.db.records[*i].kind == RecordKind::Struct {
                    "struct"
                } else {
                    "union"
                };
                format!("{kw} {n}")
            }),
            Type::Enum(i) => self.db.enums[*i].name.as_ref().map(|n| format!("enum {n}")),
            _ => None,
        };
        if let (Some(tag), Some(d)) = (tag, self.docs.lead.get(&start)) {
            self.db.docs.entry(tag).or_insert_with(|| d.clone());
        }
        if self.eat(";") {
            return Ok(());
        }
        loop {
            let mut d = self.declarator()?;
            set_conv(&mut d.ops, d.conv.or(spec.conv));
            let ty = apply(spec.ty.clone(), d.ops);
            let Some(name) = d.name else {
                return Err(self.err("expected a name"));
            };
            if let Some(d) = self.doc_statement(start) {
                self.db.docs.insert(name.clone(), d);
            }
            if spec.typedef {
                let t = Type::alias(&name, ty);
                self.db.typedefs.insert(name, t);
            } else if let Type::Fn(mut sig) = ty {
                sig.name = name.clone();
                self.db.funcs.insert(name, *sig);
                if self.is("{") {
                    self.skip_balanced("{", "}");
                    return Ok(());
                }
            }
            if self.eat("=") {
                self.skip_initializer();
            }
            if self.eat(",") {
                continue;
            }
            return self.expect(";");
        }
    }

    fn skip_initializer(&mut self) {
        let mut depth = 0;
        while let Some(t) = self.peek() {
            match t {
                Tok::Punct("{") | Tok::Punct("(") => depth += 1,
                Tok::Punct("}") | Tok::Punct(")") => depth -= 1,
                Tok::Punct(",") | Tok::Punct(";") if depth == 0 => return,
                _ => {}
            }
            self.i += 1;
        }
    }

    // --- specifiers ---

    fn starts_type(&self, s: &str) -> bool {
        matches!(
            s,
            "void"
                | "char"
                | "short"
                | "int"
                | "long"
                | "float"
                | "double"
                | "signed"
                | "unsigned"
                | "bool"
                | "_Bool"
                | "wchar_t"
                | "__wchar_t"
                | "char16_t"
                | "__int8"
                | "__int16"
                | "__int32"
                | "__int64"
                | "__int3264"
                | "intptr_t"
                | "uintptr_t"
                | "struct"
                | "union"
                | "enum"
                | "class"
                | "typedef"
        ) || ignorable(s)
            || sal(s)
            || conv_keyword(s).is_some()
            || s == "__declspec"
            || self.db.typedefs.contains_key(s)
    }

    fn skip_annotation(&mut self) {
        let word = self.ident().map(str::to_owned);
        self.i += 1;
        let arg = self.first_arg();
        if self.is("(") {
            self.skip_balanced("(", ")");
        }
        if let Some(part) = word.and_then(|w| sal::read(&w, arg)) {
            self.sal.push(part);
        }
    }

    /// The first argument in the `(...)` ahead, when it's a name, `*name`
    /// or a number (a SAL size).
    fn first_arg(&self) -> Option<sal::Arg> {
        if !self.is("(") {
            return None;
        }
        let toks: Vec<&Tok> = self.toks[self.i + 1..]
            .iter()
            .map(|(t, _)| t)
            .take_while(|t| !matches!(t, Tok::Punct(",") | Tok::Punct(")")))
            .take(3)
            .collect();
        match toks.as_slice() {
            [Tok::Ident(n)] | [Tok::Punct("*"), Tok::Ident(n)] => Some(sal::Arg::Name(n.clone())),
            [Tok::Num(n)] => u32::try_from(*n).ok().map(sal::Arg::Const),
            _ => None,
        }
    }

    fn specifiers(&mut self) -> R<Spec> {
        let mut signed = false;
        let mut unsigned = false;
        let mut short = 0;
        let mut long = 0;
        let mut base: Option<&'static str> = None;
        let mut ty: Option<Type> = None;
        let mut conv = None;
        let mut typedef = false;
        let mut is_const = false;
        let ptr = self.db.ptr as u8;

        while let Some(s) = self.ident().map(str::to_owned) {
            let have = base.is_some() || ty.is_some() || short + long > 0 || signed || unsigned;
            match s.as_str() {
                "typedef" => typedef = true,
                "const" | "CONST" => is_const = true,
                "extern" => {
                    if matches!(self.peek_at(1), Some(Tok::Str(_))) {
                        self.i += 1;
                    }
                }
                "__declspec" | "__attribute__" | "alignas" | "_Alignas" => {
                    self.skip_annotation();
                    continue;
                }
                s if ignorable(s) => {}
                s if sal(s) => {
                    self.skip_annotation();
                    continue;
                }
                s if conv_keyword(s).is_some() => conv = conv_keyword(s),
                "signed" => signed = true,
                "unsigned" => unsigned = true,
                "short" => short += 1,
                "long" => long += 1,
                "int" | "char" | "float" | "double" | "void" | "bool" | "_Bool" | "wchar_t"
                | "__wchar_t" | "char16_t" | "__int8" | "__int16" | "__int32" | "__int64"
                | "__int3264" | "intptr_t" | "uintptr_t" => {
                    if base.is_some() || ty.is_some() {
                        return Err(self.err(format!("`{s}` after a type")));
                    }
                    base = Some(match s.as_str() {
                        "int" => "int",
                        "char" => "char",
                        "float" => "float",
                        "double" => "double",
                        "void" => "void",
                        "bool" | "_Bool" => "bool",
                        "wchar_t" | "__wchar_t" | "char16_t" => "wchar_t",
                        "__int8" => "__int8",
                        "__int16" => "__int16",
                        "__int32" => "__int32",
                        "__int64" => "__int64",
                        "intptr_t" => "intptr_t",
                        "uintptr_t" => "uintptr_t",
                        _ => "__int3264",
                    });
                }
                "struct" | "union" | "class" if !have => {
                    ty = Some(self.record_spec()?);
                    continue;
                }
                "enum" if !have => {
                    ty = Some(self.enum_spec()?);
                    continue;
                }
                name if !have && self.db.typedefs.contains_key(name) => {
                    ty = Some(self.db.typedefs[name].clone());
                }
                name if !have && self.mode == Mode::Cpp => {
                    ty = Some(Type::Opaque(name.to_owned()));
                }
                name if !have => {
                    // An unknown name followed by a declarator is most likely a type nobody declared.
                    let next_is_decl = matches!(
                        self.peek_at(1),
                        Some(Tok::Ident(_)) | Some(Tok::Punct("*")) | Some(Tok::Punct("&"))
                    );
                    if next_is_decl {
                        return Err(self.err(format!(
                            "unknown type `{name}`: declare it first (typedef or struct)"
                        )));
                    }
                    break;
                }
                _ => break,
            }
            self.i += 1;
        }

        let ty = match ty {
            Some(t) => t,
            None => {
                let int = |bytes: u8| Type::int(bytes, !unsigned);
                match base {
                    Some("void") => Type::Void,
                    Some("bool") => Type::Bool,
                    Some("float") => Type::Float,
                    Some("double") => Type::Double,
                    Some("wchar_t") => Type::Char16,
                    Some("char") if unsigned => Type::int(1, false),
                    Some("char") if signed => Type::int(1, true),
                    Some("char") => Type::Char8,
                    Some("__int8") => int(1),
                    Some("__int16") => int(2),
                    Some("__int32") => int(4),
                    Some("__int64") => int(8),
                    Some("intptr_t") => Type::int(ptr, true),
                    Some("uintptr_t") => Type::int(ptr, false),
                    Some("__int3264") => int(ptr),
                    _ if short > 0 => int(2),
                    _ if long >= 2 => int(8),
                    Some("int") | None
                        if short + long > 0 || signed || unsigned || base.is_some() =>
                    {
                        int(4)
                    }
                    _ => return Err(self.err(format!("expected a type{}", self.found()))),
                }
            }
        };
        let ty = if is_const && !matches!(ty, Type::Const(_)) {
            Type::Const(Box::new(ty))
        } else {
            ty
        };
        Ok(Spec { ty, conv, typedef })
    }

    fn record_spec(&mut self) -> R<Type> {
        let kind = match self.ident() {
            Some("union") => RecordKind::Union,
            _ => RecordKind::Struct,
        };
        self.i += 1;
        while matches!(self.ident(), Some("__declspec") | Some("__attribute__")) {
            self.skip_annotation();
        }
        let name = match self.peek() {
            Some(Tok::Ident(s)) => {
                let s = s.clone();
                self.i += 1;
                Some(s)
            }
            _ => None,
        };
        // C++ base classes aren't followed.
        if self.mode == Mode::Cpp && self.is(":") {
            while !self.is("{") && !self.eof() {
                self.i += 1;
            }
        }
        let existing = name
            .as_ref()
            .and_then(|n| self.db.tags.get(n))
            .and_then(|t| match t {
                Type::Record(i) => Some(*i),
                _ => None,
            });
        if !self.is("{") {
            if let Some(i) = existing {
                return Ok(Type::Record(i));
            }
            let Some(name) = name else {
                return Err(self.err("expected a struct name or `{`"));
            };
            return Ok(Type::Record(self.new_record(kind, Some(name))));
        }
        self.i += 1;
        // Index first, so the members can point at their own struct.
        let idx = match existing {
            Some(i) if !self.db.records[i].complete => i,
            _ => self.new_record(kind, name.clone()),
        };
        let mut members = Vec::new();
        while !self.eat("}") {
            if self.eof() {
                return Err(self.err("missing `}`"));
            }
            if let Some(Tok::Pack(op)) = self.peek().cloned() {
                self.i += 1;
                self.apply_pack(op);
                continue;
            }
            if matches!(
                self.ident(),
                Some("public") | Some("private") | Some("protected")
            ) && matches!(self.peek_at(1), Some(Tok::Punct(":")))
            {
                self.i += 2;
                continue;
            }
            if self.eat(";") {
                continue;
            }
            let start = self.i;
            let spec = self.specifiers()?;
            if self.eat(";") {
                // An anonymous struct or union lives inside this one.
                if self.db.record(&spec.ty).is_some_and(|r| r.name.is_none()) {
                    members.push(Member {
                        name: None,
                        ty: spec.ty,
                        width: None,
                    });
                }
                continue;
            }
            loop {
                let (name, ty) = if self.is(":") {
                    (None, spec.ty.clone())
                } else {
                    let mut d = self.declarator()?;
                    set_conv(&mut d.ops, d.conv.or(spec.conv));
                    (d.name, apply(spec.ty.clone(), d.ops))
                };
                let width = if self.eat(":") {
                    Some(self.const_expr()?.clamp(0, 64) as u8)
                } else {
                    None
                };
                if matches!(ty, Type::Fn(_)) {
                    // a C++ member function
                    if self.is("{") {
                        self.skip_balanced("{", "}");
                    }
                } else if !self.db.complete(&ty) {
                    return Err(self.err(format!(
                        "`{}` has an incomplete type",
                        name.as_deref().unwrap_or("a member")
                    )));
                } else {
                    if let Some(n) = &name
                        && let Some(d) = self.doc_statement(start)
                    {
                        self.db.field_docs.insert((idx, n.clone()), d);
                    }
                    members.push(Member { name, ty, width });
                }
                if self.eat("=") {
                    self.skip_initializer();
                }
                if self.eat(",") {
                    continue;
                }
                break;
            }
            if !self.eat(";") && !self.is("}") {
                return Err(self.err(format!("expected `;`{}", self.found())));
            }
        }
        let (fields, size, align) = lay_out(self.db, kind, members, self.pack);
        let r = &mut self.db.records[idx];
        r.fields = fields;
        r.size = size;
        r.align = align;
        r.complete = true;
        Ok(Type::Record(idx))
    }

    fn new_record(&mut self, kind: RecordKind, name: Option<String>) -> usize {
        self.db.records.push(Record {
            kind,
            name: name.clone(),
            fields: Vec::new(),
            size: 0,
            align: 1,
            complete: false,
        });
        let idx = self.db.records.len() - 1;
        if let Some(n) = name {
            self.db.tags.insert(n, Type::Record(idx));
        }
        idx
    }

    fn enum_spec(&mut self) -> R<Type> {
        self.i += 1;
        if matches!(self.ident(), Some("class") | Some("struct")) {
            self.i += 1;
        }
        let name = match self.peek() {
            Some(Tok::Ident(s)) => {
                let s = s.clone();
                self.i += 1;
                Some(s)
            }
            _ => None,
        };
        let mut base = Type::int(4, true);
        if self.eat(":") {
            base = self.specifiers()?.ty;
        }
        if !self.is("{")
            && let Some(t) = name.as_ref().and_then(|n| self.db.tags.get(n))
        {
            return Ok(t.clone());
        }
        let idx = self.db.enums.len();
        self.db.enums.push(Enum {
            name: name.clone(),
            base,
            consts: Vec::new(),
        });
        if let Some(n) = name {
            self.db.tags.insert(n, Type::Enum(idx));
        }
        if self.eat("{") {
            let mut next = 0i64;
            while !self.eat("}") {
                let Some(c) = self.ident().map(str::to_owned) else {
                    return Err(self.err(format!("expected an enum constant{}", self.found())));
                };
                let start = self.i;
                self.i += 1;
                if self.eat("=") {
                    next = self.const_expr()?;
                }
                if let Some(d) = self.doc_through(start) {
                    self.db.docs.insert(c.clone(), d);
                }
                self.db.consts.insert(c.clone(), next);
                self.db.enums[idx].consts.push((c, next));
                next = next.wrapping_add(1);
                if !self.eat(",") && !self.is("}") {
                    return Err(self.err(format!("expected `,` or `}}`{}", self.found())));
                }
            }
        }
        Ok(Type::Enum(idx))
    }

    // --- declarators ---

    /// After a `(`: is this a nested declarator rather than a parameter list?
    fn nested_ahead(&self) -> bool {
        match self.peek_at(1) {
            Some(Tok::Punct("*"))
            | Some(Tok::Punct("&"))
            | Some(Tok::Punct("&&"))
            | Some(Tok::Punct("("))
            | Some(Tok::Punct("[")) => true,
            Some(Tok::Ident(s)) => conv_keyword(s).is_some() || !self.starts_type(s),
            _ => false,
        }
    }

    fn declarator(&mut self) -> R<Decl> {
        let mut ptrs = 0;
        let mut conv = None;
        loop {
            if self.eat("*") || self.eat("&") || self.eat("&&") {
                ptrs += 1;
                continue;
            }
            match self.ident() {
                Some(s) if conv_keyword(s).is_some() => {
                    conv = conv_keyword(s);
                    self.i += 1;
                }
                Some(s) if ignorable(s) => self.i += 1,
                Some(s) if sal(s) || s == "__declspec" => self.skip_annotation(),
                _ => break,
            }
        }
        let mut name = None;
        let mut inner = Decl {
            name: None,
            ops: Vec::new(),
            conv: None,
        };
        match self.peek() {
            Some(Tok::Ident(s)) if !self.starts_type(s) => {
                name = Some(s.clone());
                self.i += 1;
            }
            Some(Tok::Punct("(")) if self.nested_ahead() => {
                self.i += 1;
                inner = self.declarator()?;
                self.expect(")")?;
                name = inner.name.take();
            }
            _ => {}
        }
        let mut suffix = Vec::new();
        loop {
            if self.eat("[") {
                let n = if self.is("]") { 0 } else { self.const_expr()? };
                self.expect("]")?;
                if n < 0 {
                    return Err(self.err("negative array size"));
                }
                suffix.push(Op::Array(n as u32));
            } else if self.is("(") {
                let (params, variadic) = self.params()?;
                suffix.push(Op::Func {
                    params,
                    variadic,
                    conv: None,
                });
                // `const`, `noexcept`, `throw()` after a C++ member function
                while let Some(s) = self.ident() {
                    if ignorable(s) || s == "noexcept" || s == "override" {
                        self.i += 1;
                    } else if s == "throw" {
                        self.i += 1;
                        self.skip_balanced("(", ")");
                    } else {
                        break;
                    }
                }
            } else {
                break;
            }
        }
        // `int (__stdcall *fp)(int)`: the convention inside belongs to the function outside.
        set_conv(&mut suffix, inner.conv);
        let mut ops: Vec<Op> = std::iter::repeat_n(Op::Ptr, ptrs).collect();
        ops.extend(suffix.into_iter().rev());
        ops.extend(inner.ops);
        Ok(Decl { name, ops, conv })
    }

    fn params(&mut self) -> R<(Vec<Param>, bool)> {
        self.expect("(")?;
        let mut params = Vec::new();
        if self.eat(")") {
            return Ok((params, false));
        }
        if self.ident() == Some("void") && matches!(self.peek_at(1), Some(Tok::Punct(")"))) {
            self.i += 2;
            return Ok((params, false));
        }
        let mut variadic = false;
        // Each parameter's SAL, its size still a name.
        let mut sals: Vec<Vec<sal::Part>> = Vec::new();
        loop {
            if self.eat("...") {
                variadic = true;
                self.expect(")")?;
                break;
            }
            self.sal.clear();
            let spec = self.specifiers()?;
            // Before the declarator, which may hold parameters of its own.
            let mut parts = std::mem::take(&mut self.sal);
            let mut d = self.declarator()?;
            parts.append(&mut self.sal);
            set_conv(&mut d.ops, d.conv);
            let ty = decay(apply(spec.ty, d.ops));
            if matches!(ty, Type::Void) {
                return Err(self.err("a parameter can't be `void`"));
            }
            params.push(Param::new(d.name, ty));
            sals.push(parts);
            if self.eat("=") {
                self.skip_initializer();
            }
            if self.eat(",") {
                continue;
            }
            self.expect(")")?;
            break;
        }
        for (k, parts) in sals.into_iter().enumerate() {
            if params[k].ty.pointee().is_some() {
                params[k].sal = sal_of(&params, parts);
            }
        }
        Ok((params, variadic))
    }

    /// A type with an abstract declarator, as in a cast or `sizeof(...)`.
    fn type_name(&mut self) -> R<Type> {
        let spec = self.specifiers()?;
        let mut d = self.declarator()?;
        if let Some(n) = d.name {
            return Err(self.err(format!("unexpected name `{n}` in a type")));
        }
        set_conv(&mut d.ops, d.conv.or(spec.conv));
        Ok(apply(spec.ty, d.ops))
    }

    // --- constant expressions ---

    fn eval_tokens(&mut self, body: Vec<(Tok, u32)>) -> R<i64> {
        let saved_toks = std::mem::replace(&mut self.toks, body);
        let saved_i = std::mem::replace(&mut self.i, 0);
        let r = self.const_expr().and_then(|v| {
            if self.eof() {
                Ok(v)
            } else {
                Err(self.err("not a constant"))
            }
        });
        self.toks = saved_toks;
        self.i = saved_i;
        r
    }

    fn const_expr(&mut self) -> R<i64> {
        let c = self.binary(0)?;
        if self.eat("?") {
            let a = self.const_expr()?;
            self.expect(":")?;
            let b = self.const_expr()?;
            return Ok(if c != 0 { a } else { b });
        }
        Ok(c)
    }

    fn binary(&mut self, min: u8) -> R<i64> {
        let mut lhs = self.unary()?;
        while let Some(Tok::Punct(op)) = self.peek() {
            let op = *op;
            let prec = match op {
                "*" | "/" | "%" => 10,
                "+" | "-" => 9,
                "<<" | ">>" => 8,
                "<" | ">" | "<=" | ">=" => 7,
                "==" | "!=" => 6,
                "&" => 5,
                "^" => 4,
                "|" => 3,
                "&&" => 2,
                "||" => 1,
                _ => break,
            };
            if prec < min {
                break;
            }
            self.i += 1;
            let rhs = self.binary(prec + 1)?;
            lhs = match op {
                "*" => lhs.wrapping_mul(rhs),
                "/" | "%" if rhs == 0 => return Err(self.err("division by zero")),
                "/" => lhs.wrapping_div(rhs),
                "%" => lhs.wrapping_rem(rhs),
                "+" => lhs.wrapping_add(rhs),
                "-" => lhs.wrapping_sub(rhs),
                "<<" => lhs.wrapping_shl(rhs as u32),
                ">>" => lhs.wrapping_shr(rhs as u32),
                "<" => (lhs < rhs) as i64,
                ">" => (lhs > rhs) as i64,
                "<=" => (lhs <= rhs) as i64,
                ">=" => (lhs >= rhs) as i64,
                "==" => (lhs == rhs) as i64,
                "!=" => (lhs != rhs) as i64,
                "&" => lhs & rhs,
                "^" => lhs ^ rhs,
                "|" => lhs | rhs,
                "&&" => (lhs != 0 && rhs != 0) as i64,
                _ => (lhs != 0 || rhs != 0) as i64,
            };
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> R<i64> {
        match self.peek().cloned() {
            Some(Tok::Num(n)) => {
                self.i += 1;
                Ok(n)
            }
            Some(Tok::Punct("-")) => {
                self.i += 1;
                Ok(self.unary()?.wrapping_neg())
            }
            Some(Tok::Punct("+")) => {
                self.i += 1;
                self.unary()
            }
            Some(Tok::Punct("~")) => {
                self.i += 1;
                Ok(!self.unary()?)
            }
            Some(Tok::Punct("!")) => {
                self.i += 1;
                Ok((self.unary()? == 0) as i64)
            }
            Some(Tok::Punct("(")) => {
                let cast = matches!(self.peek_at(1), Some(Tok::Ident(s)) if self.starts_type(s));
                self.i += 1;
                if cast {
                    let t = self.type_name()?;
                    self.expect(")")?;
                    let v = self.unary()?;
                    return Ok(self.cast(&t, v));
                }
                let v = self.const_expr()?;
                self.expect(")")?;
                Ok(v)
            }
            Some(Tok::Ident(s)) if s == "sizeof" => {
                self.i += 1;
                self.expect("(")?;
                let t = self.type_name()?;
                self.expect(")")?;
                Ok(self.db.size_of(&t) as i64)
            }
            Some(Tok::Ident(s)) => match self.db.consts.get(&s) {
                Some(v) => {
                    self.i += 1;
                    Ok(*v)
                }
                None => Err(self.err(format!("unknown constant `{s}`"))),
            },
            _ => Err(self.err(format!("expected a number{}", self.found()))),
        }
    }

    fn cast(&self, t: &Type, v: i64) -> i64 {
        let (bytes, signed) = match t.bare() {
            Type::Int { bytes, signed } => (*bytes as u32, *signed),
            Type::Char8 => (1, true),
            Type::Char16 => (2, false),
            Type::Bool => return (v != 0) as i64,
            Type::Ptr(_) => (self.db.ptr, false),
            Type::Enum(i) => (self.db.size_of(&self.db.enums[*i].base), true),
            _ => return v,
        };
        if bytes >= 8 {
            return v;
        }
        let bits = bytes * 8;
        let masked = (v as u64) & ((1u64 << bits) - 1);
        if signed && masked >> (bits - 1) & 1 == 1 {
            (masked | !((1u64 << bits) - 1)) as i64
        } else {
            masked as i64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> TypeDb {
        TypeDb::with_prelude(8)
    }

    fn proto(db: &TypeDb, name: &str) -> String {
        db.prototype(&db.funcs[name])
    }

    #[test]
    fn prototypes() {
        let mut d = db();
        parse(
            &mut d,
            "
            WINBASEAPI BOOL WINAPI GetComputerNameW(_Out_writes_to_opt_(*nSize, *nSize + 1) LPWSTR lpBuffer, _Inout_ LPDWORD nSize);
            int __cdecl printf(const char *fmt, ...);
            extern \"C\" {
              __declspec(dllexport) void __stdcall Fill(struct _RECT *r, int n[4]);
            }
            int add(int, int b);
            static double twice(double x) { return x * 2; }
            ",
            Mode::C,
        )
        .unwrap();
        assert_eq!(
            proto(&d, "GetComputerNameW"),
            "BOOL __stdcall GetComputerNameW(_Out_writes_opt_(*nSize) LPWSTR lpBuffer, _Inout_ LPDWORD nSize)"
        );
        let p = &d.funcs["printf"];
        assert!(p.variadic);
        assert_eq!(p.conv, Conv::Cdecl);
        assert_eq!(
            p.params[0].ty,
            Type::ptr(Type::Const(Box::new(Type::Char8)))
        );
        let f = &d.funcs["Fill"];
        assert_eq!(f.conv, Conv::Stdcall);
        assert_eq!(f.params[1].ty, Type::ptr(Type::int(4, true)));
        assert_eq!(d.funcs["add"].params.len(), 2);
        assert!(d.funcs.contains_key("twice"));
    }

    #[test]
    fn function_pointers_and_nested_declarators() {
        let mut d = db();
        parse(
            &mut d,
            "
            void Each(_In_opt_ void (*cb)(_Out_ int *x), _Inout_ int *n, __in DWORD k);
            typedef BOOL (CALLBACK *ENUMPROC)(HWND, LPARAM);
            BOOL WINAPI EnumThings(ENUMPROC cb, LPARAM lp);
            int (*table)[3];
            typedef int (*pick(int))(char);
            ",
            Mode::C,
        )
        .unwrap();
        let cb = d.typedefs["ENUMPROC"].bare().clone();
        let Type::Ptr(f) = cb else { panic!() };
        let Type::Fn(sig) = *f else { panic!() };
        assert_eq!(sig.conv, Conv::Stdcall);
        assert_eq!(sig.params.len(), 2);
        assert!(d.funcs["EnumThings"].params[0].ty.is_alias("ENUMPROC"));
        // A callback's parameters keep their own SAL; a DWORD keeps none.
        assert_eq!(
            proto(&d, "Each"),
            "void __cdecl Each(_In_opt_ void __cdecl (*cb)(int* x), _Inout_ int* n, DWORD k)"
        );
        let Type::Ptr(f) = d.funcs["Each"].params[0].ty.clone() else {
            panic!()
        };
        let Type::Fn(cb) = *f else { panic!() };
        assert_eq!(cb.params[0].sal.dir, Some(sal::Dir::Out));
    }

    #[test]
    fn defines_enums_and_casts() {
        let mut d = db();
        parse(
            &mut d,
            "
            #define FOO 0x10
            #define BAR (FOO << 2 | 1)
            #define NEG ((DWORD)-1)
            #define SZ sizeof(RECT)
            #define LATER(x) x
            enum color { RED, GREEN = 5, BLUE };
            typedef enum { A = BAR, B } letters;
            ",
            Mode::C,
        )
        .unwrap();
        assert_eq!(d.consts["BAR"], 0x41);
        assert_eq!(d.consts["NEG"], 0xFFFF_FFFF);
        assert_eq!(d.consts["SZ"], 16);
        assert_eq!(d.consts["BLUE"], 6);
        assert_eq!(d.consts["B"], 0x42);
        assert_eq!(d.consts["INVALID_HANDLE_VALUE"], -1);
        assert!(!d.consts.contains_key("LATER"));
    }

    #[test]
    fn errors_point_at_lines_and_parsing_goes_on() {
        let mut d = db();
        let e = parse(
            &mut d,
            "int ok(int);\nFOO_T bad(int);\nint fine(void);",
            Mode::C,
        )
        .unwrap_err();
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].line, 2);
        assert!(e[0].msg.contains("FOO_T"), "{}", e[0].msg);
        assert!(d.funcs.contains_key("ok") && d.funcs.contains_key("fine"));
    }

    #[test]
    fn cpp_parameter_lists() {
        let mut d = db();
        let (p, v) = parse_params(
            &mut d,
            "char const*, std::basic_string<char, std::char_traits<char> > const&, unsigned __int64, ns::Widget*",
            Mode::Cpp,
        )
        .unwrap();
        assert!(!v);
        assert_eq!(p.len(), 4);
        assert_eq!(p[0].ty, Type::ptr(Type::Const(Box::new(Type::Char8))));
        assert!(
            matches!(p[1].ty.pointee().map(Type::bare), Some(Type::Opaque(n)) if n.starts_with("std::basic_string"))
        );
        assert_eq!(p[2].ty, Type::int(8, false));
        assert_eq!(p[3].ty, Type::ptr(Type::Opaque("ns::Widget".into())));
    }

    #[test]
    fn single_types() {
        let mut d = db();
        assert_eq!(
            parse_type(&mut d, "const wchar_t *", Mode::C).unwrap(),
            Type::ptr(Type::Const(Box::new(Type::Char16)))
        );
        assert_eq!(
            parse_type(&mut d, "int[4]", Mode::C).unwrap(),
            Type::Array(Box::new(Type::int(4, true)), 4)
        );
        assert!(parse_type(&mut d, "int x", Mode::C).is_err());
    }

    #[test]
    fn comments_become_docs() {
        let mut d = TypeDb::new(8);
        let src = r#"
/* License text, far above: not a doc. */

/**
 *  Initialize the SDL library.
 *
 *  \param flags subsystem initialization flags
 */
int SDL_Init(unsigned flags);
#define SDL_INIT_VIDEO 0x00000020u  /**< SDL_INIT_VIDEO implies SDL_INIT_EVENTS */
/// A rectangle.
typedef struct SDL_Rect {
    int x, y; /**< the corner */
    // How wide.
    int w;
    int h;
} SDL_Rect;
typedef enum {
    SDL_WINDOW_FULLSCREEN = 0x00000001,         /**< fullscreen window */
    SDL_WINDOW_OPENGL = 0x00000002
} SDL_WindowFlags;

int Undocumented(void);
"#;
        parse(&mut d, src, Mode::C).unwrap();
        assert_eq!(
            d.docs["SDL_Init"],
            "Initialize the SDL library.\n\n\\param flags subsystem initialization flags"
        );
        assert_eq!(
            d.docs["SDL_INIT_VIDEO"],
            "SDL_INIT_VIDEO implies SDL_INIT_EVENTS"
        );
        assert_eq!(d.docs["SDL_Rect"], "A rectangle.");
        assert_eq!(d.docs["struct SDL_Rect"], "A rectangle.");
        assert_eq!(d.docs["SDL_WINDOW_FULLSCREEN"], "fullscreen window");
        assert!(!d.docs.contains_key("SDL_WINDOW_OPENGL"));
        assert!(!d.docs.contains_key("Undocumented"));
        let Type::Record(r) = d.tags["SDL_Rect"].clone() else {
            panic!()
        };
        let f = |n: &str| d.field_docs.get(&(r, n.to_owned())).cloned();
        assert_eq!(f("x").as_deref(), Some("the corner"));
        assert_eq!(f("y").as_deref(), Some("the corner"));
        assert_eq!(f("w").as_deref(), Some("How wide."));
        assert_eq!(f("h"), None);
    }
}
