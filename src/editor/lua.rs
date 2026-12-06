//! Lua through the language server built into dlli (`dlli --lua-ls`).
//!
//! Scripts live in `scripts\` beside dlli.exe. dlli keeps that folder set up
//! for the server: `.emmyrc.json` (LuaJIT, and `.dlli` as a library), and
//! in `.dlli\` the `dlli` API and the open file's library as type stubs.
//! An outside editor pointed at the folder (with `dlli --lua-ls` as its
//! Lua server) sees the same.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::service::{Answer, Diag, Item, ItemKind, Replace, Service, Severity, Signature, Target};
use super::text::{Lines, Pos};
use crate::lsp::LUA_FLAG;
use crate::lsp::client::{Client, Id, Incoming};
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit, DiagnosticSeverity,
    Documentation, GotoDefinitionResponse, Hover, HoverContents, InsertTextFormat, MarkedString,
    ParameterLabel, PublishDiagnosticsParams, SignatureHelp,
};

/// `scripts` beside dlli.exe.
pub fn scripts_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("scripts")))
}

/// Writes the files the server reads: the settings, the `dlli` API, and
/// `stub` (the open file's library). Only files whose text changed are
/// written, so nothing is touched when nothing changed.
pub fn set_up(dir: &Path, stub: &str) -> std::io::Result<Vec<PathBuf>> {
    set_up_with(dir, stub, &[], "")
}

/// As [`set_up`], with the stubs of the libraries the script names to
/// `dlli.load_from` (file stem, stub), and `---@overload` lines for
/// `dlli.load_from` that give each name its library's class.
pub fn set_up_with(
    dir: &Path,
    stub: &str,
    libs: &[(String, String)],
    overloads: &str,
) -> std::io::Result<Vec<PathBuf>> {
    let lib = dir.join(".dlli");
    std::fs::create_dir_all(&lib)?;
    let rc = json!({
        "$schema": "https://raw.githubusercontent.com/EmmyLuaLs/emmylua-analyzer-rust/refs/heads/main/crates/emmylua_code_analysis/resources/schema.json",
        "runtime": {"version": "LuaJIT"},
        "workspace": {"library": [lib.to_string_lossy()], "ignoreDir": [".dlli"]},
        "diagnostics": {"globals": ["dlli", "ffi"]},
    });
    let files = [
        (
            dir.join(".emmyrc.json"),
            serde_json::to_string_pretty(&rc).unwrap_or_default(),
        ),
        (
            lib.join("dlli.lua"),
            crate::session::API_META.replace("---@load_from_overloads\n", overloads),
        ),
        (lib.join("lib.lua"), stub.to_owned()),
    ];
    let mut changed = Vec::new();
    // Libraries' stubs: these, and none left from names the script dropped.
    let keep: Vec<PathBuf> = libs
        .iter()
        .map(|(stem, _)| lib.join(format!("lib-{stem}.lua")))
        .collect();
    if let Ok(entries) = std::fs::read_dir(&lib) {
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("lib-") && name.ends_with(".lua") && !keep.contains(&p) {
                let _ = std::fs::remove_file(&p);
                changed.push(p);
            }
        }
    }
    let files = files
        .into_iter()
        .chain(keep.into_iter().zip(libs.iter().map(|(_, s)| s.clone())));
    for (path, text) in files {
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&path, text)?;
            changed.push(path);
        }
    }
    Ok(changed)
}

fn uri(p: &Path) -> String {
    lsp_types::Uri::parse_from_file_path(p)
        .map(|u| u.as_str().to_owned())
        .unwrap_or_default()
}

fn pos(p: lsp_types::Position) -> Pos {
    Pos {
        line: p.line,
        col: p.character,
    }
}

fn lsp_pos(p: Pos) -> Value {
    json!({"line": p.line, "character": p.col})
}

/// A reply as the type it should be; None for null or a shape we don't know.
fn typed<T: serde::de::DeserializeOwned>(v: Value) -> Option<T> {
    serde_json::from_value(v).ok()
}

fn nonempty(s: String) -> Option<String> {
    let s = s.trim().to_owned();
    (!s.is_empty()).then_some(s)
}

fn doc(d: Option<Documentation>) -> Option<String> {
    nonempty(match d? {
        Documentation::String(s) => s,
        Documentation::MarkupContent(m) => m.value,
    })
}

fn marked(m: MarkedString) -> String {
    match m {
        MarkedString::String(s) => s,
        MarkedString::LanguageString(l) => format!("```{}\n{}\n```", l.language, l.value),
    }
}

fn hover(h: Hover) -> Option<String> {
    nonempty(match h.contents {
        HoverContents::Scalar(m) => marked(m),
        HoverContents::Array(ms) => ms.into_iter().map(marked).collect::<Vec<_>>().join("\n\n"),
        HoverContents::Markup(m) => m.value,
    })
}

fn kind(k: Option<CompletionItemKind>) -> ItemKind {
    type K = CompletionItemKind;
    match k.unwrap_or(K::TEXT) {
        K::METHOD | K::FUNCTION | K::CONSTRUCTOR => ItemKind::Function,
        K::FIELD | K::PROPERTY => ItemKind::Field,
        K::VARIABLE | K::REFERENCE => ItemKind::Variable,
        K::VALUE | K::ENUM_MEMBER | K::CONSTANT => ItemKind::Constant,
        K::KEYWORD => ItemKind::Keyword,
        K::CLASS | K::INTERFACE | K::ENUM | K::STRUCT | K::TYPE_PARAMETER => ItemKind::Type,
        K::MODULE | K::FOLDER => ItemKind::Module,
        K::SNIPPET => ItemKind::Snippet,
        _ => ItemKind::Text,
    }
}

fn item(it: CompletionItem) -> Item {
    let data = serde_json::to_value(&it).ok();
    let label = it.label;
    let (insert, replace) = match it.text_edit {
        Some(CompletionTextEdit::Edit(e)) => {
            (e.new_text, Some((pos(e.range.start), pos(e.range.end))))
        }
        Some(CompletionTextEdit::InsertAndReplace(e)) => {
            (e.new_text, Some((pos(e.replace.start), pos(e.replace.end))))
        }
        None => (it.insert_text.unwrap_or_else(|| label.clone()), None),
    };
    let details = it.label_details.unwrap_or_default();
    Item {
        kind: kind(it.kind),
        detail: it.detail.or(details.detail).or(details.description),
        doc: doc(it.documentation),
        snippet: it.insert_text_format == Some(InsertTextFormat::SNIPPET),
        insert,
        replace,
        filter: it.filter_text.unwrap_or_else(|| label.clone()),
        sort: it.sort_text.unwrap_or_else(|| label.clone()),
        data,
        label,
    }
}

fn signature(h: SignatureHelp) -> Option<Signature> {
    let k = h.active_signature.unwrap_or(0) as usize;
    let active_top = h.active_parameter;
    let mut sigs = h.signatures;
    let s = if k < sigs.len() {
        sigs.swap_remove(k)
    } else {
        sigs.into_iter().next()?
    };
    let label = s.label;
    // Offsets are UTF-16 units into the label.
    let units = Lines::new(&label);
    let mut params = Vec::new();
    let mut param_docs = Vec::new();
    for p in s.parameters.unwrap_or_default() {
        let place = match p.label {
            ParameterLabel::LabelOffsets([a, b]) => {
                let at = |u: u32| units.index(Pos { line: 0, col: u });
                (at(a), at(b))
            }
            ParameterLabel::Simple(name) => match label.find(&name) {
                Some(b) => {
                    let a = label[..b].chars().count();
                    (a, a + name.chars().count())
                }
                None => (0, 0),
            },
        };
        params.push(place);
        param_docs.push(doc(p.documentation));
    }
    let active = s.active_parameter.or(active_top).unwrap_or(0) as usize;
    Some(Signature {
        label,
        params,
        param_docs,
        active,
        doc: doc(s.documentation),
    })
}

fn target(r: GotoDefinitionResponse) -> Option<Target> {
    let (uri, at) = match r {
        GotoDefinitionResponse::Scalar(l) => (l.uri, l.range.start),
        GotoDefinitionResponse::Array(ls) => {
            let l = ls.into_iter().next()?;
            (l.uri, l.range.start)
        }
        GotoDefinitionResponse::Link(ls) => {
            let l = ls.into_iter().next()?;
            (l.target_uri, l.target_selection_range.start)
        }
    };
    Some(Target {
        path: uri.get_file_path()?,
        pos: pos(at),
    })
}

/// The edits a rename's `WorkspaceEdit` makes to `uri`, and how many it
/// would make to other files.
fn rename_edits(v: &Value, uri: &str) -> (Vec<Replace>, usize) {
    let mut mine = Vec::new();
    let mut other = 0;
    let mut take = |doc: &str, edits: &Value| {
        for e in edits.as_array().into_iter().flatten() {
            let at = |k: &str| {
                e.get("range")
                    .and_then(|r| r.get(k))
                    .and_then(|x| typed::<lsp_types::Position>(x.clone()))
                    .map(pos)
            };
            let text = e.get("newText").and_then(Value::as_str);
            match (at("start"), at("end"), text) {
                (Some(start), Some(end), Some(t)) if doc == uri => mine.push(Replace {
                    start,
                    end,
                    text: t.to_owned(),
                }),
                (.., Some(_)) => other += 1,
                _ => {}
            }
        }
    };
    if let Some(ch) = v.get("changes").and_then(Value::as_object) {
        for (doc, edits) in ch {
            take(doc, edits);
        }
    }
    for d in v
        .get("documentChanges")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(doc) = d.pointer("/textDocument/uri").and_then(Value::as_str) {
            take(doc, &d["edits"]);
        }
    }
    (mine, other)
}

fn diags(p: PublishDiagnosticsParams) -> Vec<Diag> {
    p.diagnostics
        .into_iter()
        .map(|d| Diag {
            start: pos(d.range.start),
            end: pos(d.range.end),
            severity: match d.severity {
                Some(DiagnosticSeverity::ERROR) => Severity::Error,
                Some(DiagnosticSeverity::WARNING) => Severity::Warning,
                Some(DiagnosticSeverity::INFORMATION) => Severity::Info,
                _ => Severity::Hint,
            },
            message: d.message,
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Want {
    Completion,
    Resolve(u64, usize),
    Hover,
    Signature,
    Definition,
    Rename,
}

/// A message held back until the server has answered `initialize`:
/// (method, params, and for a request, ours and what it's for).
type Queued = (String, Value, Option<(u64, Want)>);

/// Times the server is started again after it stops, before giving up.
const RESTARTS: u32 = 3;
/// Running this long counts as working: the restarts are counted afresh.
const STABLE: Duration = Duration::from_secs(60);

pub struct LuaService {
    client: Option<Client>,
    /// Requests sent, by the server's number: (ours, what).
    sent: Vec<(Id, u64, Want)>,
    /// Waiting for the server to answer `initialize`.
    init: Option<Id>,
    queued: VecDeque<Queued>,
    next: u64,
    uri: String,
    version: i64,
    out: Vec<Answer>,
    error: Option<String>,
    dir: PathBuf,
    wake: Arc<dyn Fn() + Send + Sync>,
    /// The open file's text as the server last heard it, to open it again
    /// in a server that was restarted.
    text: String,
    started: Instant,
    restarts: u32,
    restart_at: Option<Instant>,
}

impl LuaService {
    /// Starts the server on `dir` (the scripts folder). `wake` asks for a
    /// repaint when it has something to say.
    pub fn start(dir: &Path, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let mut s = Self {
            client: None,
            sent: Vec::new(),
            init: None,
            queued: VecDeque::new(),
            next: 1,
            uri: String::new(),
            version: 0,
            out: Vec::new(),
            error: None,
            dir: dir.to_path_buf(),
            wake: Arc::new(wake),
            text: String::new(),
            started: Instant::now(),
            restarts: 0,
            restart_at: None,
        };
        s.spawn();
        s
    }

    /// Starts the server process and asks it to `initialize`.
    fn spawn(&mut self) {
        let s = self;
        let dir = s.dir.clone();
        let dir = dir.as_path();
        s.started = Instant::now();
        s.sent.clear();
        s.queued.clear();
        let wake = {
            let w = s.wake.clone();
            move || w()
        };
        let exe = match std::env::current_exe() {
            Ok(e) => e,
            Err(e) => {
                s.error = Some(format!("error: can't find dlli.exe: {e}"));
                return;
            }
        };
        let mut cmd = Command::new(exe);
        cmd.arg(LUA_FLAG).current_dir(dir);
        match Client::spawn(cmd, wake) {
            Ok(mut c) => {
                let id = c.request(
                    "initialize",
                    json!({
                        "processId": std::process::id(),
                        "clientInfo": {"name": "dlli"},
                        "rootUri": uri(dir),
                        "workspaceFolders": [{"uri": uri(dir), "name": "scripts"}],
                        "capabilities": {
                            // emmylua_ls sets nothing up for a client without these.
                            "workspace": {"configuration": false, "workspaceFolders": true,
                                          "didChangeWatchedFiles": {"dynamicRegistration": false}},
                            "textDocument": {
                                "synchronization": {"didSave": true},
                                "completion": {
                                    "completionItem": {
                                        "snippetSupport": true,
                                        "documentationFormat": ["markdown", "plaintext"],
                                        "labelDetailsSupport": true,
                                        "resolveSupport": {"properties": ["documentation", "detail"]},
                                    },
                                    "contextSupport": true,
                                },
                                "hover": {"contentFormat": ["markdown", "plaintext"]},
                                "rename": {"prepareSupport": false},
                                "signatureHelp": {"signatureInformation": {
                                    "documentationFormat": ["markdown", "plaintext"],
                                    "parameterInformation": {"labelOffsetSupport": true},
                                    "activeParameterSupport": true,
                                }},
                                "definition": {"linkSupport": true},
                                "publishDiagnostics": {"relatedInformation": false},
                            },
                        },
                    }),
                );
                s.init = Some(id);
                s.client = Some(c);
            }
            Err(e) => s.error = Some(format!("error: the Lua language server didn't start: {e}")),
        }
    }

    fn send(&mut self, method: &str, params: Value, want: Option<(u64, Want)>) {
        let Some(c) = &mut self.client else { return };
        if self.init.is_some() {
            self.queued.push_back((method.to_owned(), params, want));
            return;
        }
        match want {
            Some((ours, w)) => {
                let id = c.request(method, params);
                self.sent.push((id, ours, w));
            }
            None => c.notify(method, params),
        }
    }

    fn ask(&mut self, method: &str, params: Value, w: Want) -> u64 {
        let ours = self.next;
        self.next += 1;
        self.send(method, params, Some((ours, w)));
        ours
    }

    fn at(&self, p: Pos) -> Value {
        json!({"textDocument": {"uri": self.uri}, "position": lsp_pos(p)})
    }

    fn take(&mut self, m: Incoming) {
        match m {
            Incoming::Reply { id, result } if self.init.as_ref() == Some(&id) => {
                self.init = None;
                if let Err(e) = result {
                    self.error = Some(format!(
                        "error: the Lua language server failed to start: {e}"
                    ));
                    return;
                }
                if let Some(c) = &self.client {
                    c.notify("initialized", json!({}));
                }
                while let Some((m, p, w)) = self.queued.pop_front() {
                    self.send(&m, p, w);
                }
            }
            Incoming::Reply { id, result } => {
                let Some(k) = self.sent.iter().position(|s| s.0 == id) else {
                    return;
                };
                let (_, req, want) = self.sent.remove(k);
                let (v, refused) = match result {
                    Ok(v) => (v, None),
                    Err(e) => (Value::Null, Some(e)),
                };
                self.out.push(match want {
                    Want::Completion => {
                        let (items, incomplete) = match typed(v) {
                            Some(CompletionResponse::Array(items)) => (items, false),
                            Some(CompletionResponse::List(l)) => (l.items, l.is_incomplete),
                            None => (Vec::new(), false),
                        };
                        Answer::Completion {
                            req,
                            items: items.into_iter().map(item).collect(),
                            incomplete,
                        }
                    }
                    Want::Resolve(of, index) => {
                        let it: Option<CompletionItem> = typed(v);
                        let (doc, detail) = it
                            .map(|i| (doc(i.documentation), i.detail))
                            .unwrap_or_default();
                        Answer::Resolved {
                            req: of,
                            index,
                            doc,
                            detail,
                        }
                    }
                    Want::Hover => Answer::Hover {
                        req,
                        markdown: typed(v).and_then(hover),
                    },
                    Want::Signature => Answer::Signature {
                        req,
                        sig: typed(v).and_then(signature),
                    },
                    Want::Definition => Answer::Definition {
                        req,
                        target: typed(v).and_then(target),
                    },
                    Want::Rename => {
                        let (edits, elsewhere) = rename_edits(&v, &self.uri);
                        let edits = match refused {
                            Some(e) => Err(e),
                            None if edits.is_empty() && elsewhere == 0 => {
                                Err("there's nothing here to rename".into())
                            }
                            None => Ok(edits),
                        };
                        Answer::Rename {
                            req,
                            edits,
                            elsewhere,
                        }
                    }
                });
            }
            Incoming::Notify { method, params } if method == "textDocument/publishDiagnostics" => {
                let Some(p) = typed::<PublishDiagnosticsParams>(params) else {
                    return;
                };
                if p.uri.as_str() == self.uri {
                    self.out.push(Answer::Diagnostics(diags(p)));
                }
            }
            Incoming::Notify { .. } => {}
            Incoming::Gone(e) => {
                self.client = None;
                self.init = None;
                if self.started.elapsed() > STABLE {
                    self.restarts = 0;
                }
                if self.restarts < RESTARTS {
                    self.restarts += 1;
                    let wait = Duration::from_secs(1 << (self.restarts - 1));
                    self.restart_at = Some(Instant::now() + wait);
                    self.error = Some(format!(
                        "the Lua language server stopped; restarting ({}/{RESTARTS})…",
                        self.restarts
                    ));
                    let w = self.wake.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(wait);
                        w();
                    });
                } else {
                    self.error = Some(format!(
                        "error: the Lua language server keeps stopping ({e})"
                    ));
                }
            }
        }
    }
}

impl Service for LuaService {
    fn open(&mut self, path: &Path, text: &str) {
        if !self.uri.is_empty() {
            let old = std::mem::take(&mut self.uri);
            self.send(
                "textDocument/didClose",
                json!({"textDocument": {"uri": old}}),
                None,
            );
        }
        self.uri = uri(path);
        self.version = 1;
        self.text = text.to_owned();
        let doc = json!({"textDocument": {"uri": self.uri, "languageId": "lua", "version": 1, "text": text}});
        self.send("textDocument/didOpen", doc, None);
    }

    fn change(&mut self, text: &str) {
        self.version += 1;
        self.text = text.to_owned();
        let p = json!({
            "textDocument": {"uri": self.uri, "version": self.version},
            "contentChanges": [{"text": text}],
        });
        self.send("textDocument/didChange", p, None);
    }

    fn complete(&mut self, at: Pos) -> u64 {
        self.ask("textDocument/completion", self.at(at), Want::Completion)
    }

    fn resolve(&mut self, req: u64, index: usize, item: &Item) {
        if let Some(data) = item.data.clone() {
            self.ask("completionItem/resolve", data, Want::Resolve(req, index));
        }
    }

    fn hover(&mut self, at: Pos) -> u64 {
        self.ask("textDocument/hover", self.at(at), Want::Hover)
    }

    fn signature(&mut self, at: Pos) -> u64 {
        self.ask("textDocument/signatureHelp", self.at(at), Want::Signature)
    }

    fn definition(&mut self, at: Pos) -> u64 {
        self.ask("textDocument/definition", self.at(at), Want::Definition)
    }

    fn rename(&mut self, at: Pos, to: &str) -> u64 {
        let mut p = self.at(at);
        p["newName"] = json!(to);
        self.ask("textDocument/rename", p, Want::Rename)
    }

    fn poll(&mut self) -> Vec<Answer> {
        if self.restart_at.is_some_and(|t| Instant::now() >= t) {
            self.restart_at = None;
            self.error = None;
            self.spawn();
            // The new server knows nothing yet: open the file in it again.
            if self.client.is_some() && !self.uri.is_empty() {
                self.version = 1;
                let doc = json!({"textDocument": {"uri": self.uri, "languageId": "lua", "version": 1, "text": self.text}});
                self.send("textDocument/didOpen", doc, None);
            }
        }
        let mut got = Vec::new();
        if let Some(c) = &self.client {
            while let Ok(m) = c.rx.try_recv() {
                got.push(m);
            }
        }
        for m in got {
            self.take(m);
        }
        std::mem::take(&mut self.out)
    }

    fn saved(&mut self, text: &str) {
        self.send(
            "textDocument/didSave",
            json!({"textDocument": {"uri": self.uri}, "text": text}),
            None,
        );
    }

    /// The stubs in `.dlli` were written again.
    fn files_changed(&mut self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let changes: Vec<Value> = paths
            .iter()
            .map(|p| json!({"uri": uri(p), "type": 2}))
            .collect();
        self.send(
            "workspace/didChangeWatchedFiles",
            json!({"changes": changes}),
            None,
        );
    }

    fn triggers(&self) -> &'static [char] {
        &['.', ':']
    }

    fn status(&self) -> Option<String> {
        if let Some(e) = &self.error {
            return Some(e.clone());
        }
        self.init
            .as_ref()
            .map(|_| "starting the Lua language server".to_owned())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::ctype::TypeDb;
    use crate::ctype::cparse::{self, Mode};

    /// Polls until `f` picks an answer out, or gives up.
    fn wait<T>(s: &mut LuaService, mut f: impl FnMut(Answer) -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            for a in s.poll() {
                if let Some(t) = f(a) {
                    return t;
                }
            }
            assert!(Instant::now() < end, "no answer; status {:?}", s.status());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn completes_from_the_stub() {
        let mut db = TypeDb::with_prelude(8);
        cparse::parse(
            &mut db,
            include_str!("../../examples/sdl2/SDL2.dll.h"),
            Mode::C,
        )
        .unwrap();
        let dir = std::env::temp_dir().join(format!("dlli-lua-svc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let changed = set_up(&dir, &crate::ctype::luameta::stub(&db, "SDL2.dll")).unwrap();
        assert_eq!(changed.len(), 3);
        assert!(
            set_up(&dir, &crate::ctype::luameta::stub(&db, "SDL2.dll"))
                .unwrap()
                .is_empty(),
            "nothing rewritten"
        );

        let file = dir.join("SDL2.dll.lua");
        let text = "local sdl = dlli.load()\nsdl.SDL_Cr\nlocal r = ffi.new('SDL_Rect')\n";
        std::fs::write(&file, text).unwrap();
        let mut s = LuaService::start(&dir, || {});
        s.open(&file, text);

        // Ask until the workspace has loaded the stub.
        let items = loop {
            let req = s.complete(Pos { line: 1, col: 10 });
            let items = wait(&mut s, |a| match a {
                Answer::Completion { req: r, items, .. } if r == req => Some(items),
                _ => None,
            });
            if items.iter().any(|i| i.label == "SDL_CreateWindow") {
                break items;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        let w = items
            .iter()
            .find(|i| i.label == "SDL_CreateWindow")
            .unwrap();
        let req = s.complete(Pos { line: 1, col: 10 });
        let k = items
            .iter()
            .position(|i| i.label == "SDL_CreateWindow")
            .unwrap();
        let doc = match &w.doc {
            Some(d) => d.clone(),
            None => {
                s.resolve(req, k, w);
                wait(&mut s, |a| match a {
                    Answer::Resolved { req: r, doc, .. } if r == req => doc,
                    _ => None,
                })
            }
        };
        assert!(
            doc.contains("Create a window with the specified position"),
            "{doc}"
        );

        let req = s.hover(Pos { line: 0, col: 18 });
        let md = wait(&mut s, |a| match a {
            Answer::Hover { req: r, markdown } if r == req => Some(markdown),
            _ => None,
        });
        let md = md.unwrap_or_default();
        assert!(
            md.contains("declares everything to LuaJIT"),
            "dlli.load's doc: {md}"
        );

        // Renaming a local: where it's declared and where it's used.
        let text = "local sdl = dlli.load()\nlocal r = 1\nprint(r + r)\n";
        s.change(text);
        let req = s.rename(Pos { line: 1, col: 6 }, "rect");
        let (edits, elsewhere) = wait(&mut s, |a| match a {
            Answer::Rename {
                req: r,
                edits,
                elsewhere,
            } if r == req => Some((edits, elsewhere)),
            _ => None,
        });
        let mut at: Vec<(u32, u32)> = edits
            .unwrap()
            .iter()
            .map(|e| {
                assert_eq!(e.text, "rect");
                (e.start.line, e.start.col)
            })
            .collect();
        at.sort();
        assert_eq!(at, vec![(1, 6), (2, 6), (2, 10)]);
        assert_eq!(elsewhere, 0);
        // The server works in `dir`: the folder goes once the server has.
        drop(s);
        let until = Instant::now() + Duration::from_secs(5);
        while std::fs::remove_dir_all(&dir).is_err() && dir.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
