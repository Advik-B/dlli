//! Language servers for the editor, built into dlli: Lua through emmylua_ls
//! (`dlli --lua-ls`, LSP on stdio), so nothing needs installing beside it.

pub mod client;

pub const LUA_FLAG: &str = "--lua-ls";

/// `dlli --lua-ls`: emmylua_ls on stdin/stdout until the client says exit.
/// Works as the Lua server for an outside editor too.
pub fn lua_main() -> i32 {
    use emmylua_ls::{CmdArgs, CmdBool, Communication, LogLevel, NoneableString};
    let log = std::env::var("DLLI_LUA_LS_LOG").ok();
    let args = CmdArgs {
        communication: Communication::Stdio,
        ip: "127.0.0.1".into(),
        port: 0,
        // DLLI_LUA_LS_LOG=<file> writes the server's log there, for debugging.
        log_level: if log.is_some() { LogLevel::Debug } else { LogLevel::Error },
        log_path: NoneableString(log),
        // Keep the standard library's stubs in memory, not on disk.
        resources_path: NoneableString(None),
        load_stdlib: CmdBool(true),
        editor: None,
    };
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("dlli --lua-ls: {e}");
            return 1;
        }
    };
    match rt.block_on(emmylua_ls::run_ls(args)) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("dlli --lua-ls: {e}");
            1
        }
    }
}

/// The test binary is its own `--lua-ls` child: this runs before libtest's
/// main and takes over when started with the flag.
#[cfg(all(test, windows))]
#[used]
#[unsafe(link_section = ".CRT$XCU")]
static TEST_CHILD: extern "C" fn() = {
    extern "C" fn hook() {
        if std::env::args_os().nth(1).is_some_and(|a| a == LUA_FLAG) {
            std::process::exit(lua_main());
        }
    }
    hook
};

#[cfg(all(test, windows))]
mod tests {
    use std::process::Command;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    use super::LUA_FLAG;
    use super::client::{Client, Incoming};

    /// Waits for the reply to `id`, skipping notifications.
    fn reply(c: &Client, id: i64) -> Value {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            match c.rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(Incoming::Reply { id: got, result }) if got == id => return result.unwrap(),
                Ok(Incoming::Gone(e)) => panic!("server gone: {e}"),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => panic!("no reply to {id}"),
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn labels(v: &Value) -> Vec<String> {
        let items = v.get("items").unwrap_or(v);
        items
            .as_array()
            .map(|a| a.iter().filter_map(|i| i["label"].as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    }

    #[test]
    fn embedded_lua_server_completes() {
        let dir = std::env::temp_dir().join(format!("dlli-lua-ls-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.lua");
        // Completion is asked for just after each dot; the `x` keeps each
        // line a whole statement.
        let text = "local t = { alpha = 1, beta = 2 }\nprint(t.x)\nprint(string.x)";
        std::fs::write(&file, text).unwrap();
        let root = lsp_types::Uri::parse_from_file_path(&dir).unwrap();
        let uri = lsp_types::Uri::parse_from_file_path(&file).unwrap();

        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.arg(LUA_FLAG);
        let mut c = Client::spawn(cmd, || {}).unwrap();
        let id = c.request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": root.as_str(),
                // emmylua_ls does no setup at all for a client without workspace
                // capabilities: it would never load the standard library.
                "capabilities": {
                    "workspace": {"configuration": false},
                    "textDocument": {"completion": {"completionItem": {"snippetSupport": true}}},
                },
            }),
        );
        let caps = reply(&c, id);
        assert!(caps["capabilities"]["completionProvider"].is_object(), "{caps}");
        c.notify("initialized", json!({}));
        c.notify(
            "textDocument/didOpen",
            json!({"textDocument": {"uri": uri.as_str(), "languageId": "lua", "version": 1, "text": text}}),
        );

        // The workspace loads in the background; ask until it answers.
        let ask = |c: &mut Client, line: u32, ch: u32| {
            let id = c.request(
                "textDocument/completion",
                json!({"textDocument": {"uri": uri.as_str()}, "position": {"line": line, "character": ch}}),
            );
            labels(&reply(c, id))
        };
        let end = Instant::now() + Duration::from_secs(30);
        let fields = loop {
            let l = ask(&mut c, 1, 8);
            if l.iter().any(|s| s == "alpha") || Instant::now() > end {
                break l;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        assert!(fields.iter().any(|s| s == "alpha"), "{fields:?}");
        assert!(fields.iter().any(|s| s == "beta"), "{fields:?}");
        let end = Instant::now() + Duration::from_secs(30);
        let lib = loop {
            let l = ask(&mut c, 2, 13);
            if l.iter().any(|s| s == "format") || Instant::now() > end {
                break l;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        let globals = ask(&mut c, 2, 1);
        let hover = {
            let id = c.request(
                "textDocument/hover",
                json!({"textDocument": {"uri": uri.as_str()}, "position": {"line": 2, "character": 2}}),
            );
            reply(&c, id)
        };
        assert!(lib.iter().any(|s| s == "format"), "{lib:?}\n{globals:?}\n{hover}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
