//! A language server client: JSON-RPC with `Content-Length` framing over a
//! child's stdin/stdout. Requests go out by number and their replies, and
//! the server's notifications, come back on a channel the editor polls.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

use serde_json::{Value, json};

#[derive(Debug)]
pub enum Incoming {
    Reply { id: i64, result: Result<Value, String> },
    Notify { method: String, params: Value },
    /// The server is gone: it exited, or its output stopped making sense.
    Gone(String),
}

pub struct Client {
    out: Sender<Value>,
    next: i64,
    pub rx: Receiver<Incoming>,
    child: Child,
}

fn write_msg(w: &mut ChildStdin, v: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(v)?;
    write!(w, "Content-Length: {}\r\n\r\n", body.len())?;
    w.write_all(&body)?;
    w.flush()
}

/// One message, or None at the end of the stream.
fn read_msg(r: &mut impl BufRead) -> Result<Option<Value>, String> {
    let mut len = None;
    let mut line = String::new();
    loop {
        line.clear();
        if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Ok(None);
        }
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some(n) = l.strip_prefix("Content-Length:") {
            len = n.trim().parse::<usize>().ok();
        }
    }
    let len = len.ok_or("a message without Content-Length")?;
    let mut body = vec![0; len];
    r.read_exact(&mut body).map_err(|e| e.to_string())?;
    serde_json::from_slice(&body).map(Some).map_err(|e| e.to_string())
}

/// What we answer when the server asks us something. Nothing we're asked
/// needs more than "no settings" or "fine".
fn answer(method: &str, params: &Value) -> Value {
    match method {
        "workspace/configuration" => {
            let n = params["items"].as_array().map_or(0, Vec::len);
            Value::Array(vec![Value::Null; n])
        }
        _ => Value::Null,
    }
}

impl Client {
    /// Starts the server. `wake` is called whenever something arrives (the
    /// editor asks for a repaint).
    pub fn spawn(mut cmd: Command, wake: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window when dlli has none (debug builds have one).
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        crate::jobs::tie(&child);
        let mut stdin = child.stdin.take().expect("piped");
        let stdout = child.stdout.take().expect("piped");

        let (out, out_rx) = channel::<Value>();
        std::thread::spawn(move || {
            for v in out_rx {
                if write_msg(&mut stdin, &v).is_err() {
                    break;
                }
            }
        });

        let (tx, rx) = channel();
        let replies = out.clone();
        std::thread::spawn(move || {
            let mut r = BufReader::new(stdout);
            loop {
                let msg = match read_msg(&mut r) {
                    Ok(Some(m)) => m,
                    Ok(None) => {
                        let _ = tx.send(Incoming::Gone("the server exited".into()));
                        break;
                    }
                    Err(e) => {
                        let _ = tx.send(Incoming::Gone(e));
                        break;
                    }
                };
                let method = msg["method"].as_str().map(str::to_owned);
                let id = msg.get("id").cloned();
                let event = match (method, id) {
                    // The server asks us something.
                    (Some(m), Some(id)) => {
                        let result = answer(&m, &msg["params"]);
                        let _ = replies.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
                        continue;
                    }
                    (Some(method), None) => Incoming::Notify {
                        method,
                        params: msg["params"].clone(),
                    },
                    (None, Some(id)) => {
                        let Some(id) = id.as_i64() else { continue };
                        let result = match msg.get("error") {
                            Some(e) => Err(e["message"].as_str().unwrap_or("error").to_owned()),
                            None => Ok(msg["result"].clone()),
                        };
                        Incoming::Reply { id, result }
                    }
                    (None, None) => continue,
                };
                if tx.send(event).is_err() {
                    break;
                }
                wake();
            }
        });

        Ok(Self {
            out,
            next: 1,
            rx,
            child,
        })
    }

    /// Sends a request; its reply comes back with the number returned.
    pub fn request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next;
        self.next += 1;
        let _ = self.out.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    pub fn notify(&self, method: &str, params: Value) {
        let _ = self.out.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.notify("exit", Value::Null);
        let _ = self.child.kill();
    }
}
