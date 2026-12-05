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

use serde_json::{Value, json};

use super::service::{Answer, Diag, Item, ItemKind, Service, Severity, Signature, Target};
use super::text::Pos;
use crate::lsp::LUA_FLAG;
use crate::lsp::client::{Client, Incoming};

/// `scripts` beside dlli.exe.
pub fn scripts_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("scripts")))
}

/// Writes the files the server reads: the settings, the `dlli` API, and
/// `stub` (the open file's library). Only files whose text changed are
/// written, so nothing is touched when nothing changed.
pub fn set_up(dir: &Path, stub: &str) -> std::io::Result<Vec<PathBuf>> {
    let lib = dir.join(".dlli");
    std::fs::create_dir_all(&lib)?;
    let rc = json!({
        "$schema": "https://raw.githubusercontent.com/EmmyLuaLs/emmylua-analyzer-rust/refs/heads/main/crates/emmylua_code_analysis/resources/schema.json",
        "runtime": {"version": "LuaJIT"},
        "workspace": {"library": [lib.to_string_lossy()], "ignoreDir": [".dlli"]},
        "diagnostics": {"globals": ["dlli", "ffi"]},
    });
    let files = [
        (dir.join(".emmyrc.json"), serde_json::to_string_pretty(&rc).unwrap_or_default()),
        (lib.join("dlli.lua"), crate::session::API_META.to_owned()),
        (lib.join("lib.lua"), stub.to_owned()),
    ];
    let mut changed = Vec::new();
    for (path, text) in files {
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&path, text)?;
            changed.push(path);
        }
    }
    Ok(changed)
}

fn uri(p: &Path) -> String {
    lsp_types::Uri::parse_from_file_path(p).map(|u| u.as_str().to_owned()).unwrap_or_default()
}

fn pos(v: &Value) -> Pos {
    Pos { line: v["line"].as_u64().unwrap_or(0) as u32, col: v["character"].as_u64().unwrap_or(0) as u32 }
}

fn lsp_pos(p: Pos) -> Value {
    json!({"line": p.line, "character": p.col})
}

/// MarkupContent, a MarkedString, or a list of them, as Markdown.
fn markdown(v: &Value) -> Option<String> {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Object(o) if o.contains_key("kind") => o.get("value")?.as_str()?.to_owned(),
        Value::Object(o) => {
            let lang = o.get("language").and_then(Value::as_str).unwrap_or("");
            format!("```{lang}\n{}\n```", o.get("value")?.as_str()?)
        }
        Value::Array(a) => a.iter().filter_map(markdown).collect::<Vec<_>>().join("\n\n"),
        _ => return None,
    };
    let s = s.trim().to_owned();
    (!s.is_empty()).then_some(s)
}

fn item(v: &Value) -> Item {
    let label = v["label"].as_str().unwrap_or_default().to_owned();
    let edit = &v["textEdit"];
    let (insert, replace) = if edit.is_object() {
        let range = if edit["range"].is_object() { &edit["range"] } else { &edit["replace"] };
        (
            edit["newText"].as_str().unwrap_or(&label).to_owned(),
            range.is_object().then(|| (pos(&range["start"]), pos(&range["end"]))),
        )
    } else {
        (v["insertText"].as_str().unwrap_or(&label).to_owned(), None)
    };
    let detail = v["detail"]
        .as_str()
        .or_else(|| v["labelDetails"]["detail"].as_str())
        .or_else(|| v["labelDetails"]["description"].as_str())
        .map(str::to_owned);
    Item {
        kind: ItemKind::from_lsp(v["kind"].as_u64().unwrap_or(1)),
        detail,
        doc: markdown(&v["documentation"]),
        snippet: v["insertTextFormat"].as_u64() == Some(2),
        insert,
        replace,
        filter: v["filterText"].as_str().unwrap_or(&label).to_owned(),
        sort: v["sortText"].as_str().unwrap_or(&label).to_owned(),
        data: Some(v.clone()),
        label,
    }
}

fn signature(v: &Value) -> Option<Signature> {
    let sigs = v["signatures"].as_array()?;
    let k = v["activeSignature"].as_u64().unwrap_or(0) as usize;
    let s = sigs.get(k).or(sigs.first())?;
    let label = s["label"].as_str()?.to_owned();
    let chars: Vec<char> = label.chars().collect();
    let mut params = Vec::new();
    let mut param_docs = Vec::new();
    for p in s["parameters"].as_array().into_iter().flatten() {
        let place = match &p["label"] {
            Value::Array(a) if a.len() == 2 => {
                // UTF-16 offsets into the label.
                let (a, b) = (a[0].as_u64().unwrap_or(0) as usize, a[1].as_u64().unwrap_or(0) as usize);
                let to_char = |u: usize| {
                    let mut units = 0;
                    chars.iter().position(|c| {
                        let here = units >= u;
                        units += c.len_utf16();
                        here
                    }).unwrap_or(chars.len())
                };
                Some((to_char(a), to_char(b)))
            }
            Value::String(name) => {
                let at = label.find(name.as_str()).map(|b| label[..b].chars().count());
                at.map(|a| (a, a + name.chars().count()))
            }
            _ => None,
        };
        params.push(place.unwrap_or((0, 0)));
        param_docs.push(markdown(&p["documentation"]));
    }
    let active = s["activeParameter"].as_u64().or(v["activeParameter"].as_u64()).unwrap_or(0) as usize;
    Some(Signature { label, params, param_docs, active, doc: markdown(&s["documentation"]) })
}

fn target(v: &Value) -> Option<Target> {
    let v = match v {
        Value::Array(a) => a.first()?,
        v => v,
    };
    let (u, range) = if v["targetUri"].is_string() {
        (v["targetUri"].as_str()?, &v["targetSelectionRange"])
    } else {
        (v["uri"].as_str()?, &v["range"])
    };
    let path = u.parse::<lsp_types::Uri>().ok()?.get_file_path()?;
    Some(Target { path, pos: pos(&range["start"]) })
}

#[derive(Clone, Copy)]
enum Want {
    Completion,
    Resolve(u64, usize),
    Hover,
    Signature,
    Definition,
}

pub struct LuaService {
    client: Option<Client>,
    /// Requests sent, by the server's number: (ours, what).
    sent: Vec<(i64, u64, Want)>,
    /// Waiting for the server to answer `initialize`.
    init: Option<i64>,
    queued: VecDeque<(String, Value, Option<(u64, Want)>)>,
    next: u64,
    uri: String,
    version: i64,
    out: Vec<Answer>,
    error: Option<String>,
}

impl LuaService {
    /// Starts the server on `dir` (the scripts folder). `wake` asks for a
    /// repaint when it has something to say.
    pub fn start(dir: &Path, wake: impl Fn() + Send + 'static) -> Self {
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
        };
        let exe = match std::env::current_exe() {
            Ok(e) => e,
            Err(e) => {
                s.error = Some(format!("can't find dlli.exe: {e}"));
                return s;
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
            Err(e) => s.error = Some(format!("the Lua language server didn't start: {e}")),
        }
        s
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

    /// Tells the server files it reads changed on disk (the stubs).
    pub fn files_changed(&mut self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let changes: Vec<Value> = paths.iter().map(|p| json!({"uri": uri(p), "type": 2})).collect();
        self.send("workspace/didChangeWatchedFiles", json!({"changes": changes}), None);
    }

    pub fn saved(&mut self, text: &str) {
        self.send("textDocument/didSave", json!({"textDocument": {"uri": self.uri}, "text": text}), None);
    }

    fn take(&mut self, m: Incoming) {
        match m {
            Incoming::Reply { id, result } if Some(id) == self.init => {
                self.init = None;
                if let Err(e) = result {
                    self.error = Some(format!("the Lua language server failed to start: {e}"));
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
                let Some(k) = self.sent.iter().position(|s| s.0 == id) else { return };
                let (_, req, want) = self.sent.remove(k);
                let v = result.unwrap_or(Value::Null);
                self.out.push(match want {
                    Want::Completion => {
                        let items = v.get("items").unwrap_or(&v);
                        Answer::Completion {
                            req,
                            items: items.as_array().map(|a| a.iter().map(item).collect()).unwrap_or_default(),
                            incomplete: v["isIncomplete"].as_bool().unwrap_or(false),
                        }
                    }
                    Want::Resolve(of, index) => Answer::Resolved {
                        req: of,
                        index,
                        doc: markdown(&v["documentation"]),
                        detail: v["detail"].as_str().map(str::to_owned),
                    },
                    Want::Hover => Answer::Hover { req, markdown: markdown(&v["contents"]) },
                    Want::Signature => Answer::Signature { req, sig: signature(&v) },
                    Want::Definition => Answer::Definition { req, target: target(&v) },
                });
            }
            Incoming::Notify { method, params } if method == "textDocument/publishDiagnostics" => {
                if params["uri"].as_str() != Some(self.uri.as_str()) {
                    return;
                }
                let diags = params["diagnostics"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|d| Diag {
                        start: pos(&d["range"]["start"]),
                        end: pos(&d["range"]["end"]),
                        severity: match d["severity"].as_u64() {
                            Some(1) => Severity::Error,
                            Some(2) => Severity::Warning,
                            Some(3) => Severity::Info,
                            _ => Severity::Hint,
                        },
                        message: d["message"].as_str().unwrap_or_default().to_owned(),
                    })
                    .collect();
                self.out.push(Answer::Diagnostics(diags));
            }
            Incoming::Notify { .. } => {}
            Incoming::Gone(e) => {
                self.error = Some(format!("the Lua language server stopped: {e}"));
                self.client = None;
            }
        }
    }
}

impl Service for LuaService {
    fn open(&mut self, path: &Path, text: &str) {
        if !self.uri.is_empty() {
            let old = std::mem::take(&mut self.uri);
            self.send("textDocument/didClose", json!({"textDocument": {"uri": old}}), None);
        }
        self.uri = uri(path);
        self.version = 1;
        let doc = json!({"textDocument": {"uri": self.uri, "languageId": "lua", "version": 1, "text": text}});
        self.send("textDocument/didOpen", doc, None);
    }

    fn change(&mut self, text: &str) {
        self.version += 1;
        let p = json!({
            "textDocument": {"uri": self.uri, "version": self.version},
            "contentChanges": [{"text": text}],
        });
        self.send("textDocument/didChange", p, None);
    }

    fn complete(&mut self, at: Pos) -> u64 {
        self.ask("textDocument/completion", self.at(at), Want::Completion)
    }

    fn resolve(&mut self, req: u64, index: usize, item: &Item) -> Option<u64> {
        let data = item.data.clone()?;
        Some(self.ask("completionItem/resolve", data, Want::Resolve(req, index)))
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

    fn poll(&mut self) -> Vec<Answer> {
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

    fn triggers(&self) -> &'static [char] {
        &['.', ':']
    }

    fn status(&self) -> Option<String> {
        if let Some(e) = &self.error {
            return Some(e.clone());
        }
        self.init.map(|_| "starting the Lua language server".to_owned())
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
        cparse::parse(&mut db, include_str!("../../examples/sdl2/SDL2.dll.h"), Mode::C).unwrap();
        let dir = std::env::temp_dir().join(format!("dlli-lua-svc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let changed = set_up(&dir, &crate::ctype::luameta::stub(&db, "SDL2.dll")).unwrap();
        assert_eq!(changed.len(), 3);
        assert!(set_up(&dir, &crate::ctype::luameta::stub(&db, "SDL2.dll")).unwrap().is_empty(), "nothing rewritten");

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
        let w = items.iter().find(|i| i.label == "SDL_CreateWindow").unwrap();
        let req = s.complete(Pos { line: 1, col: 10 });
        let k = items.iter().position(|i| i.label == "SDL_CreateWindow").unwrap();
        let doc = match &w.doc {
            Some(d) => d.clone(),
            None => {
                let r = s.resolve(req, k, w).expect("resolvable");
                wait(&mut s, |a| match a {
                    Answer::Resolved { req, doc, .. } if req == r || req > 0 => doc,
                    _ => None,
                })
            }
        };
        assert!(doc.contains("Create a window with the specified position"), "{doc}");

        let req = s.hover(Pos { line: 0, col: 18 });
        let md = wait(&mut s, |a| match a {
            Answer::Hover { req: r, markdown } if r == req => Some(markdown),
            _ => None,
        });
        let md = md.unwrap_or_default();
        assert!(md.contains("declares everything to LuaJIT"), "dlli.load's doc: {md}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
