//! What the editor asks of a language: diagnostics, completion, hover,
//! signature help, go to definition. Lua's answers come from the embedded
//! language server; C's from dlli's own parser. Requests return at once
//! with a number, and answers come back from `poll` carrying it.

use std::path::{Path, PathBuf};

use super::text::Pos;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Info,
    Hint,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diag {
    pub start: Pos,
    pub end: Pos,
    pub severity: Severity,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Function,
    Field,
    Variable,
    Constant,
    Keyword,
    Type,
    Module,
    Snippet,
    Text,
}

impl ItemKind {
    /// From LSP's numbers.
    pub fn from_lsp(n: u64) -> Self {
        match n {
            2 | 3 | 4 => ItemKind::Function,
            5 | 10 => ItemKind::Field,
            6 | 18 => ItemKind::Variable,
            12 | 20 | 21 => ItemKind::Constant,
            14 => ItemKind::Keyword,
            7 | 8 | 13 | 22 | 25 => ItemKind::Type,
            9 | 19 => ItemKind::Module,
            15 => ItemKind::Snippet,
            _ => ItemKind::Text,
        }
    }

    /// Two cells for the list.
    pub fn badge(self) -> &'static str {
        match self {
            ItemKind::Function => "ƒ ",
            ItemKind::Field => "◇ ",
            ItemKind::Variable => "v ",
            ItemKind::Constant => "# ",
            ItemKind::Keyword => "k ",
            ItemKind::Type => "T ",
            ItemKind::Module => "▣ ",
            ItemKind::Snippet => "» ",
            ItemKind::Text => "· ",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub label: String,
    pub kind: ItemKind,
    /// A type or signature, shown dim beside the label.
    pub detail: Option<String>,
    /// Markdown, for the panel beside the list.
    pub doc: Option<String>,
    /// What accepting it writes. With `snippet`, `${1:x}` and `$0` marks.
    pub insert: String,
    pub snippet: bool,
    /// What it replaces; None: the word before the cursor.
    pub replace: Option<(Pos, Pos)>,
    /// What typing is matched against.
    pub filter: String,
    pub sort: String,
    /// For the server, to fill in `doc` later.
    pub data: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    pub label: String,
    /// Each parameter's place in `label`, in chars.
    pub params: Vec<(usize, usize)>,
    pub param_docs: Vec<Option<String>>,
    pub active: usize,
    pub doc: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub path: PathBuf,
    pub pos: Pos,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Diagnostics(Vec<Diag>),
    Completion { req: u64, items: Vec<Item>, incomplete: bool },
    /// More about item `index` of completion `req`.
    Resolved { req: u64, index: usize, doc: Option<String>, detail: Option<String> },
    Hover { req: u64, markdown: Option<String> },
    Signature { req: u64, sig: Option<Signature> },
    Definition { req: u64, target: Option<Target> },
}

pub trait Service {
    /// The file is open with this text.
    fn open(&mut self, path: &Path, text: &str);
    /// Its text is now this.
    fn change(&mut self, text: &str);
    fn complete(&mut self, at: Pos) -> u64;
    /// Asks for item `index` of completion `req` in full; None if there's
    /// nothing more to get.
    fn resolve(&mut self, req: u64, index: usize, item: &Item) -> Option<u64>;
    fn hover(&mut self, at: Pos) -> u64;
    fn signature(&mut self, at: Pos) -> u64;
    fn definition(&mut self, at: Pos) -> u64;
    fn poll(&mut self) -> Vec<Answer>;
    /// Characters that open completion as they're typed.
    fn triggers(&self) -> &'static [char];
    /// A word on how it's doing ("starting", "no language server: ..."),
    /// when there's something to say.
    fn status(&self) -> Option<String>;
}
