//! What the editor asks of a language: diagnostics, completion, hover,
//! signature help, go to definition, rename. Lua's answers come from the embedded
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

/// Text to put in place of `start..end`.
#[derive(Clone, Debug, PartialEq)]
pub struct Replace {
    pub start: Pos,
    pub end: Pos,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Diagnostics(Vec<Diag>),
    Completion {
        req: u64,
        items: Vec<Item>,
        incomplete: bool,
    },
    /// More about item `index` of completion `req`.
    Resolved {
        req: u64,
        index: usize,
        doc: Option<String>,
        detail: Option<String>,
    },
    Hover {
        req: u64,
        markdown: Option<String>,
    },
    Signature {
        req: u64,
        sig: Option<Signature>,
    },
    Definition {
        req: u64,
        target: Option<Target>,
    },
    /// The edits a rename makes to the open file, or why it can't be done;
    /// `elsewhere`: places in other files it would change, not made.
    Rename {
        req: u64,
        edits: Result<Vec<Replace>, String>,
        elsewhere: usize,
    },
}

pub trait Service {
    /// The file is open with this text.
    fn open(&mut self, path: &Path, text: &str);
    /// Its text is now this.
    fn change(&mut self, text: &str);
    fn complete(&mut self, at: Pos) -> u64;
    /// Asks for item `index` of completion `req` in full; None if there's
    /// nothing more to get.
    fn resolve(&mut self, req: u64, index: usize, item: &Item);
    fn hover(&mut self, at: Pos) -> u64;
    fn signature(&mut self, at: Pos) -> u64;
    fn definition(&mut self, at: Pos) -> u64;
    /// Renames what's at `at` to `to`.
    fn rename(&mut self, at: Pos, to: &str) -> u64;
    fn poll(&mut self) -> Vec<Answer>;
    /// Characters that open completion as they're typed.
    fn triggers(&self) -> &'static [char];
    /// A word on how it's doing ("starting", "no language server: ..."),
    /// when there's something to say.
    fn status(&self) -> Option<String>;
    /// The file was saved with this text.
    fn saved(&mut self, _text: &str) {}
    /// Files it reads besides the open one changed on disk.
    fn files_changed(&mut self, _paths: &[PathBuf]) {}
    /// It's working on something it'll answer through `poll`, so the
    /// editor should keep looking.
    fn waiting(&self) -> bool {
        false
    }
}
