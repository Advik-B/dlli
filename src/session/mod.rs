//! Sessions: one live child per module that runs LuaJIT scripts against it,
//! so state (an `SDL_Init`, a handle) lasts from one run to the next.
//!
//! The child is `dlli --session` (or `dlli-x86.exe --session` for 32-bit
//! modules), in a job of its own: when the session ends, so does anything
//! the module started. Unlike the Call form's one-shot children, it stays
//! up until it's restarted, closed, or the module takes it down.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

pub mod wire;

#[cfg(windows)]
mod child;
#[cfg(windows)]
mod parent;

#[cfg(windows)]
pub use child::child_main;

pub const CHILD_FLAG: &str = "--session";

/// The `dlli` table as Lua type annotations, for the language server.
/// Written beside the scripts so an outside editor sees it too.
pub const API_META: &str = include_str!("dlli.meta.lua");

/// A Lua state with LuaJIT's `ffi` library, which can call any native code,
/// and `debug` (for tracebacks).
pub fn new_lua() -> mlua::Result<mlua::Lua> {
    // SAFETY: the FFI library is the point: scripts call into the module.
    let lua = unsafe {
        mlua::Lua::unsafe_new_with(
            mlua::StdLib::ALL_SAFE | mlua::StdLib::FFI | mlua::StdLib::DEBUG,
            mlua::LuaOptions::default(),
        )
    };
    Ok(lua)
}

/// What a session says, as it happens.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The module loaded; runs can start.
    Ready { pid: u32 },
    /// `print` from run `id`.
    Print { id: u64, text: String },
    /// What the module wrote to stdout (`err` false) or stderr.
    Output { err: bool, text: String },
    Done {
        id: u64,
        values: Vec<String>,
        micros: u64,
    },
    Error {
        id: u64,
        message: String,
        traceback: String,
        line: Option<u32>,
        micros: u64,
    },
    /// The session is over, and why.
    Ended(String),
}

/// A session under way. Dropping it ends the child.
pub struct Session {
    pub rx: Receiver<Event>,
    #[cfg(windows)]
    inner: parent::Inner,
    next: u64,
    /// The declarations it started with (scripts see these until a restart).
    pub cdef: String,
    pub module: PathBuf,
}

impl Session {
    /// Starts a session for `module` in `helper`. `wake` is called when
    /// something arrives.
    pub fn start(
        helper: PathBuf,
        module: PathBuf,
        cdef: String,
        consts: Vec<(String, i64)>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        #[cfg(windows)]
        {
            let (inner, rx) = parent::start(&helper, &module, &cdef, consts, wake)?;
            Ok(Self {
                rx,
                inner,
                next: 1,
                cdef,
                module,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (helper, module, cdef, consts, wake);
            Err("scripts need Windows".into())
        }
    }

    /// Runs a chunk; its events carry the id returned.
    pub fn run(&mut self, name: &str, chunk: &str) -> u64 {
        let id = self.next;
        self.next += 1;
        #[cfg(windows)]
        self.inner.send(&wire::Request::Run {
            id,
            name: name.to_owned(),
            chunk: chunk.to_owned(),
        });
        #[cfg(not(windows))]
        let _ = (name, chunk);
        id
    }

    /// Asks the run under way to stop. A script stuck in native code
    /// can't hear it; [`Session::kill`] ends those.
    pub fn stop(&mut self) {
        #[cfg(windows)]
        self.inner.send(&wire::Request::Stop);
    }

    /// Ends the session now.
    pub fn kill(&mut self) {
        #[cfg(windows)]
        self.inner.kill();
    }
}

/// The test binary is its own `--session` child: this runs before
/// libtest's main and takes over when started with the flag.
#[cfg(all(test, windows))]
#[used]
#[unsafe(link_section = ".CRT$XCU")]
static TEST_CHILD: extern "C" fn() = {
    extern "C" fn hook() {
        if std::env::args_os().nth(1).is_some_and(|a| a == CHILD_FLAG) {
            std::process::exit(child::child_main());
        }
    }
    hook
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_calls_into_windows() {
        let lua = new_lua().unwrap();
        let (n, size): (u32, u32) = lua
            .load(
                r#"
                local ffi = require("ffi")
                ffi.cdef[[
                    unsigned long __stdcall GetTickCount(void);
                    typedef struct { int left, top, right, bottom; } RECT;
                ]]
                return ffi.C.GetTickCount(), ffi.sizeof("RECT")
                "#,
            )
            .eval()
            .unwrap();
        assert!(n > 0);
        assert_eq!(size, 16);
    }

    #[cfg(windows)]
    mod live {
        use std::time::Duration;

        use super::super::*;

        fn next(s: &Session) -> Event {
            s.rx.recv_timeout(Duration::from_secs(20))
                .expect("an event")
        }

        /// Waits for the end of run `id`, collecting its prints.
        fn finish(s: &Session, id: u64) -> (Event, Vec<String>) {
            let mut prints = Vec::new();
            loop {
                match next(s) {
                    Event::Print { id: i, text } if i == id => prints.push(text),
                    e @ (Event::Done { id: i, .. } | Event::Error { id: i, .. }) if i == id => {
                        return (e, prints);
                    }
                    e @ Event::Ended(_) => return (e, prints),
                    _ => {}
                }
            }
        }

        fn kernel32() -> Session {
            // This build's own kernel32: the 32-bit one lives in SysWOW64.
            let dir = if cfg!(target_pointer_width = "64") {
                "System32"
            } else {
                "SysWOW64"
            };
            let module = PathBuf::from(format!(r"C:\Windows\{dir}\kernel32.dll"));
            let cdef =
                "unsigned int __stdcall GetTickCount(void);\nstatic const int SIXTEEN = 16;\n"
                    .to_owned();
            let consts = vec![("SIXTEEN".to_owned(), 16), ("WIDE".to_owned(), 1 << 40)];
            let exe = std::env::current_exe().unwrap();
            let s = Session::start(exe, module, cdef, consts, || {}).unwrap();
            let first = next(&s);
            assert!(matches!(first, Event::Ready { .. }), "{first:?}");
            s
        }

        #[test]
        fn state_lasts_between_runs() {
            let mut s = kernel32();
            let id = s.run("t.lua", "local k = dlli.load()\nT = k.GetTickCount()\nprint('tick', T > 0)\nreturn k.SIXTEEN, k.WIDE");
            let (e, prints) = finish(&s, id);
            assert_eq!(prints, vec!["tick\ttrue".to_owned()]);
            let Event::Done { values, .. } = e else {
                panic!("{e:?}")
            };
            assert_eq!(values, vec!["16".to_owned(), "1099511627776".to_owned()]);
            let id = s.run("t.lua", "return T ~= nil, 'still here'");
            let (e, _) = finish(&s, id);
            let Event::Done { values, .. } = e else {
                panic!("{e:?}")
            };
            assert_eq!(values, vec!["true".to_owned(), "\"still here\"".to_owned()]);
        }

        #[test]
        fn errors_say_where() {
            let mut s = kernel32();
            let id = s.run("t.lua", "local x = 1\nerror('boom')");
            let (e, _) = finish(&s, id);
            let Event::Error { message, line, .. } = e else {
                panic!("{e:?}")
            };
            assert!(message.contains("boom"), "{message}");
            assert_eq!(line, Some(2));
            let id = s.run("t.lua", "local = 1");
            let (e, _) = finish(&s, id);
            let Event::Error { line, .. } = e else {
                panic!("{e:?}")
            };
            assert_eq!(line, Some(1));
            // The session is still fine.
            let id = s.run("t.lua", "return 1");
            assert!(matches!(finish(&s, id).0, Event::Done { .. }));
        }

        #[test]
        fn stop_ends_a_loop() {
            let mut s = kernel32();
            let busy = s.run("t.lua", "local n = 0\nwhile true do n = n + 1 end");
            std::thread::sleep(Duration::from_millis(300));
            s.stop();
            let (e, _) = finish(&s, busy);
            let Event::Error { message, .. } = e else {
                panic!("{e:?}")
            };
            assert_eq!(message, "stopped");
            let sleepy = s.run("t.lua", "while true do dlli.sleep(1000) end");
            std::thread::sleep(Duration::from_millis(300));
            s.stop();
            let (e, _) = finish(&s, sleepy);
            assert!(
                matches!(e, Event::Error { ref message, .. } if message == "stopped"),
                "{e:?}"
            );
        }
    }
}

/// The SDL hello world in `examples/sdl2`, through a session, against
/// LÖVE's SDL2.dll. It opens a window for two seconds, so it only runs
/// when asked: `cargo test sdl_hello -- --ignored`.
#[cfg(all(test, windows, target_pointer_width = "64"))]
mod sdl {
    use std::path::PathBuf;
    use std::time::Duration;

    use super::{Event, Session};
    use crate::ctype::cparse::{self, Mode};
    use crate::ctype::{TypeDb, cdef};

    const SDL2: &str = r"D:\SDK\LOVE\SDL2.dll";

    #[test]
    #[ignore = "opens a window; needs LÖVE's SDL2.dll"]
    fn sdl_hello() {
        let module = PathBuf::from(SDL2);
        assert!(module.is_file(), "{SDL2} isn't there");
        let mut db = TypeDb::with_prelude(8);
        cparse::parse(
            &mut db,
            include_str!("../../examples/sdl2/SDL2.dll.h"),
            Mode::C,
        )
        .unwrap();
        let consts = cdef::consts(&db).into_iter().collect();
        let exe = std::env::current_exe().unwrap();
        let mut s = Session::start(exe, module, cdef::cdef(&db), consts, || {}).unwrap();
        let next = |s: &Session| {
            s.rx.recv_timeout(Duration::from_secs(30))
                .expect("an event")
        };
        let e = next(&s);
        assert!(matches!(e, Event::Ready { .. }), "{e:?}");

        let id = s.run("hello.lua", include_str!("../../examples/sdl2/hello.lua"));
        let mut prints = Vec::new();
        let end = loop {
            match next(&s) {
                Event::Print { id: i, text } if i == id => prints.push(text),
                e @ (Event::Done { .. } | Event::Error { .. } | Event::Ended(_)) => break e,
                _ => {}
            }
        };
        let Event::Done { values, .. } = end else {
            panic!("{end:?}\n{prints:?}")
        };
        let frames: u32 = values[0].parse().unwrap();
        assert!(frames > 20, "only {frames} frames");
        assert_eq!(&values[1..], ["480", "320"]);
        assert_eq!(
            prints,
            vec![format!("drew {frames} frames in a 480x320 window")]
        );
    }
}
