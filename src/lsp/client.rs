//! A language server client over a child's stdin/stdout. `lsp-server`
//! does the framing and the JSON-RPC shapes. Requests go out by number, and
//! their replies and the server's notifications come back on a channel the
//! editor polls.

use std::io::BufReader;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

use lsp_server::{Message, Notification, Request, RequestId, Response};
use serde_json::Value;

pub use lsp_server::RequestId as Id;

#[derive(Debug)]
pub enum Incoming {
    Reply {
        id: RequestId,
        result: Result<Value, String>,
    },
    Notify {
        method: String,
        params: Value,
    },
    /// The server is gone: it exited, or its output stopped making sense.
    Gone(String),
}

pub struct Client {
    out: Sender<Message>,
    next: i32,
    pub rx: Receiver<Incoming>,
    child: Child,
}

/// What we answer when the server asks us something. Nothing we're asked
/// needs more than "no settings" or "fine".
fn answer(req: &Request) -> Value {
    match req.method.as_str() {
        "workspace/configuration" => {
            let n = req.params["items"].as_array().map_or(0, Vec::len);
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

        let (out, out_rx) = channel::<Message>();
        std::thread::spawn(move || {
            for m in out_rx {
                if m.write(&mut stdin).is_err() {
                    break;
                }
            }
        });

        let (tx, rx) = channel();
        let replies = out.clone();
        std::thread::spawn(move || {
            let mut r = BufReader::new(stdout);
            loop {
                let event = match Message::read(&mut r) {
                    Ok(None) => Incoming::Gone("the server exited".into()),
                    Err(e) => Incoming::Gone(e.to_string()),
                    // The server asks us something.
                    Ok(Some(Message::Request(req))) => {
                        let _ = replies.send(Message::Response(Response::new_ok(
                            req.id.clone(),
                            answer(&req),
                        )));
                        continue;
                    }
                    Ok(Some(Message::Notification(n))) => Incoming::Notify {
                        method: n.method,
                        params: n.params,
                    },
                    Ok(Some(Message::Response(r))) => Incoming::Reply {
                        id: r.id,
                        result: match r.error {
                            Some(e) => Err(e.message),
                            None => Ok(r.result.unwrap_or(Value::Null)),
                        },
                    },
                };
                let gone = matches!(event, Incoming::Gone(_));
                if tx.send(event).is_err() {
                    break;
                }
                // Gone too: the editor says so, and may start it again.
                wake();
                if gone {
                    break;
                }
            }
        });

        Ok(Self {
            out,
            next: 1,
            rx,
            child,
        })
    }

    /// Sends a request; its reply comes back with the id returned.
    pub fn request(&mut self, method: &str, params: impl serde::Serialize) -> RequestId {
        let id = RequestId::from(self.next);
        self.next += 1;
        let _ = self.out.send(Message::Request(Request::new(
            id.clone(),
            method.to_owned(),
            params,
        )));
        id
    }

    pub fn notify(&self, method: &str, params: impl serde::Serialize) {
        let _ = self.out.send(Message::Notification(Notification::new(
            method.to_owned(),
            params,
        )));
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.notify("exit", Value::Null);
        let _ = self.child.kill();
    }
}
