//! Scripts: a Lua file run against the open module, the way `luajit
//! script.lua` would run it. Each run is a process of its own,
//! `dlli --session` (or `dlli-x86.exe --session` for 32-bit modules), in a
//! job: it loads the module, runs the script from the top, and exits when
//! the script ends. Nothing lasts from one run to the next, and when a run
//! is stopped, so is anything the module started.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

pub mod libs;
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

/// What a run says, as it happens.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The module loaded; the script is starting.
    Ready { pid: u32 },
    /// `print` from the script.
    Print(String),
    /// What the module wrote to stdout (`err` false) or stderr.
    Output { err: bool, text: String },
    /// The script ran to its end and returned these.
    Done { values: Vec<String>, micros: u64 },
    Error {
        message: String,
        traceback: String,
        line: Option<u32>,
        micros: u64,
    },
    /// The process is gone, and why. Always the last event.
    Ended(String),
}

/// What a script runs with.
pub struct Script<'a> {
    /// The module it calls into.
    pub module: &'a Path,
    /// The declarations, for `ffi.cdef`, and every constant.
    pub cdef: &'a str,
    pub consts: Vec<(String, i64)>,
    /// The script's file and its text.
    pub path: &'a Path,
    pub chunk: &'a str,
    /// Exports left out of `cdef` because their declaration is a guess.
    pub unverified: Vec<String>,
    /// The libraries it names to `dlli.load_from`, their declarations
    /// already in `cdef`.
    pub libs: Vec<libs::Lib>,
}

/// A script running. Dropping it ends the process.
pub struct Run {
    pub rx: Receiver<Event>,
    #[cfg(windows)]
    inner: parent::Inner,
    pub module: PathBuf,
}

impl Run {
    /// Starts `script` in `helper`. `wake` is called when something arrives.
    pub fn start(
        helper: PathBuf,
        script: Script<'_>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        #[cfg(windows)]
        {
            let module = script.module.to_path_buf();
            let (inner, rx) = parent::start(&helper, script, wake)?;
            Ok(Self { rx, inner, module })
        }
        #[cfg(not(windows))]
        {
            let _ = (helper, script, wake);
            Err("scripts need Windows".into())
        }
    }

    /// Asks the script to stop. One stuck in native code can't hear it;
    /// [`Run::kill`] ends those.
    pub fn stop(&mut self) {
        #[cfg(windows)]
        self.inner.send(&wire::Request::Stop);
    }

    /// Ends the process now.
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

        /// Every event of one run of `chunk` against this build's kernel32,
        /// up to `Ended`. `stop_after` asks it to stop after that long.
        fn run(chunk: &str, stop_after: Option<Duration>) -> Vec<Event> {
            run_with(chunk, stop_after, Vec::new(), Vec::new())
        }

        /// As `run`, with these exports left out as guesses, and these
        /// libraries named to `dlli.load_from`.
        fn run_with(
            chunk: &str,
            stop_after: Option<Duration>,
            unverified: Vec<String>,
            libs: Vec<libs::Lib>,
        ) -> Vec<Event> {
            // This build's own kernel32: the 32-bit one lives in SysWOW64.
            let dir = if cfg!(target_pointer_width = "64") {
                "System32"
            } else {
                "SysWOW64"
            };
            let module = PathBuf::from(format!(r"C:\Windows\{dir}\kernel32.dll"));
            let cdef = "unsigned int __stdcall GetTickCount(void);
                static const int SIXTEEN = 16;
                typedef struct PT { int x, y; } PT;
                typedef enum { RED = 1, GREEN = 2 } COLOR;
                typedef struct BOX { PT a; const char *s; char name[8]; int n[3];
                    COLOR c; unsigned char raw[2]; long long big; } BOX;
                unsigned long __stdcall GetModuleFileNameW(void *m, wchar_t *name, unsigned long n);
                int __stdcall SetCurrentDirectoryW(const wchar_t *path);
                int __stdcall GetSystemMetrics(int nIndex);
            ";
            let consts = [
                ("SIXTEEN", 16),
                ("WIDE", 1 << 40),
                ("F_A", 1),
                ("F_B", 2),
                ("F_AB", 3),
                ("F_C", 4),
            ]
            .map(|(n, v)| (n.to_owned(), v))
            .to_vec();
            let script = std::env::temp_dir().join("dlli-test").join("t.lua");
            let exe = std::env::current_exe().unwrap();
            let mut r = Run::start(
                exe,
                Script {
                    module: &module,
                    cdef,
                    consts,
                    path: &script,
                    chunk,
                    unverified,
                    libs,
                },
                || {},
            )
            .unwrap();
            let started = std::time::Instant::now();
            let mut asked = false;
            let mut events = Vec::new();
            loop {
                if let Some(after) = stop_after
                    && !asked
                    && started.elapsed() > after
                {
                    r.stop();
                    asked = true;
                }
                match r.rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(e @ Event::Ended(_)) => {
                        events.push(e);
                        return events;
                    }
                    Ok(e) => events.push(e),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        assert!(started.elapsed() < Duration::from_secs(20), "{events:?}");
                    }
                    Err(e) => panic!("{e}: {events:?}"),
                }
            }
        }

        /// The event that says how the script ended.
        fn end(events: &[Event]) -> &Event {
            events
                .iter()
                .find(|e| matches!(e, Event::Done { .. } | Event::Error { .. }))
                .unwrap_or_else(|| panic!("no end: {events:?}"))
        }

        #[test]
        fn a_script_runs_once_and_its_process_ends() {
            let events = run(
                "local k = dlli.load()\nT = k.GetTickCount()\nprint('tick', T > 0)\nprint(arg[0])\nreturn k.SIXTEEN, k.WIDE",
                None,
            );
            assert!(matches!(events[0], Event::Ready { .. }), "{events:?}");
            let prints: Vec<&str> = events
                .iter()
                .filter_map(|e| match e {
                    Event::Print(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(prints[0], "tick\ttrue");
            assert!(prints[1].ends_with(r"dlli-test\t.lua"), "{prints:?}");
            let Event::Done { values, .. } = end(&events) else {
                panic!("{events:?}")
            };
            assert_eq!(values, &["16".to_owned(), "1099511627776".to_owned()]);
            assert_eq!(
                events.last(),
                Some(&Event::Ended("the process ended".into()))
            );
        }

        #[test]
        fn other_libraries_load_by_name() {
            let sys = crate::pe::deps::system_dir(cfg!(target_pointer_width = "64"));
            let lib = libs::Lib {
                name: "user32.dll".into(),
                path: sys.join("user32.dll"),
                unverified: Vec::new(),
            };
            let events = run_with(
                r#"
                local u = dlli.load_from("user32.dll")
                assert(u == dlli.load_from("user32.dll"), "loaded once")
                local ok, err = pcall(dlli.load_from, "no-such-library-anywhere")
                assert(not ok and err:find("can't find no%-such%-library%-anywhere"), err)
                if jit.arch == "x64" then
                    ok, err = pcall(dlli.load_from, [[C:\Windows\SysWOW64\user32.dll]])
                    assert(not ok and err:find("is 32%-bit; this script runs in a 64%-bit process"), err)
                end
                return u.GetSystemMetrics(0) > 0, tostring(u):find("user32") ~= nil
                "#,
                None,
                Vec::new(),
                vec![lib],
            );
            let Event::Done { values, .. } = end(&events) else {
                panic!("{events:?}")
            };
            assert_eq!(values, &["true".to_owned(), "true".to_owned()]);
        }

        #[test]
        fn guessed_and_undeclared_exports_say_so() {
            let events = run_with(
                "local k = dlli.load()
return k.GetLastError()",
                None,
                vec!["GetLastError".into()],
                Vec::new(),
            );
            let Event::Error { message, line, .. } = end(&events) else {
                panic!("{events:?}")
            };
            assert!(
                message.contains("GetLastError: dlli only guessed"),
                "{message}"
            );
            assert!(message.contains(r"decls\kernel32.dll.h"), "{message}");
            assert_eq!(*line, Some(2));
            let events = run(
                "local k = dlli.load()
return k.Nope",
                None,
            );
            let Event::Error { message, line, .. } = end(&events) else {
                panic!("{events:?}")
            };
            assert!(
                message.contains(r"Nope isn't declared: add it to decls\kernel32.dll.h"),
                "{message}"
            );
            assert_eq!(*line, Some(2));
        }

        /// What the run returned, as dlli shows it.
        fn values(events: &[Event]) -> Vec<String> {
            match end(events) {
                Event::Done { values, .. } => values.clone(),
                e => panic!("{e:?}"),
            }
        }

        #[test]
        fn helpers_for_text_flags_and_errors() {
            let v = values(&run(
                r#"local k = dlli.load()
local buf, n = dlli.buffer(260, true)
local got = k.GetModuleFileNameW(nil, buf, n)
local path = dlli.string(buf)
assert(#path == got and path:lower():find("%.exe$"), path)
assert(dlli.string(dlli.wstr("héllo €")) == "héllo €")
assert(dlli.string(nil) == nil)
assert(k.SetCurrentDirectoryW(dlli.wstr([[Z:\dlli\nowhere]])) == 0)
local code, msg = dlli.last_error()
local two = dlli.out("int", 2)
two[1] = 5
return code ~= 0 and #msg > 0, dlli.flags(7, "F_"), dlli.flags(9, "F_"),
    dlli.name(3, "F_"), dlli.flags(0, "F_"), two[1], dlli.hex("AB\0")"#,
                None,
            ));
            assert_eq!(
                v[..6],
                [
                    "true",
                    r#""F_A | F_B | F_C""#,
                    r#""F_A | 0x8""#,
                    r#""F_AB""#,
                    r#""0""#,
                    "5"
                ]
            );
            assert!(v[6].starts_with(r#""00000000  41 42 00 "#), "{}", v[6]);
            assert!(v[6].ends_with(r#" AB.""#), "{}", v[6]);
        }

        #[test]
        fn structs_show_their_fields() {
            let v = values(&run(
                r#"dlli.load()
local b = ffi.new("BOX")
b.a.x, b.a.y = 1, 2
ffi.copy(b.name, "hi")
b.n[0], b.n[1], b.n[2] = 7, 8, 9
b.c = 2
b.raw[0] = 255
b.big = 2^40
return b, ffi.new("int64_t", 5), ffi.new("PT *")"#,
                None,
            ));
            assert_eq!(
                v,
                [
                    r#"BOX { a = PT { x = 1, y = 2 }, s = NULL, name = "hi", n = { 7, 8, 9 }, c = GREEN (2), raw = { 255, 0 }, big = 1099511627776 }"#,
                    "5",
                    "NULL",
                ]
            );
        }

        #[test]
        fn nothing_lasts_from_one_run_to_the_next() {
            run("T = 1", None);
            let events = run("return T == nil", None);
            let Event::Done { values, .. } = end(&events) else {
                panic!("{events:?}")
            };
            assert_eq!(values, &["true".to_owned()]);
        }

        #[test]
        fn errors_say_where() {
            let events = run("local x = 1\nerror('boom')", None);
            let Event::Error { message, line, .. } = end(&events) else {
                panic!("{events:?}")
            };
            assert!(message.contains("boom"), "{message}");
            assert_eq!(*line, Some(2));
            let events = run("local = 1", None);
            let Event::Error { line, .. } = end(&events) else {
                panic!("{events:?}")
            };
            assert_eq!(*line, Some(1));
        }

        #[test]
        fn stop_ends_a_loop() {
            for chunk in [
                "local n = 0\nwhile true do n = n + 1 end",
                "while true do dlli.sleep(1000) end",
            ] {
                let events = run(chunk, Some(Duration::from_millis(300)));
                assert!(
                    matches!(end(&events), Event::Error { message, .. } if message == "stopped"),
                    "{events:?}"
                );
            }
        }
    }
}

/// The SDL hello world in `examples/sdl2` against LÖVE's SDL2.dll. It
/// opens a window for two seconds, so it only runs when asked:
/// `cargo test sdl_hello -- --ignored`.
#[cfg(all(test, windows, target_pointer_width = "64"))]
mod sdl {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::{Event, Run, Script};
    use crate::ctype::cparse::{self, Mode};
    use crate::ctype::{TypeDb, cdef};

    const SDL2: &str = r"D:\SDK\LOVE\SDL2.dll";

    #[test]
    #[ignore = "opens a window; needs LÖVE's SDL2.dll"]
    fn sdl_hello() {
        let module = PathBuf::from(SDL2);
        if !module.is_file() {
            eprintln!("skipped: {SDL2} isn't there");
            return;
        }
        if cfg!(target_pointer_width = "32") {
            eprintln!("skipped: {SDL2} is x64 and this test is x86");
            return;
        }
        let mut db = TypeDb::with_prelude(8);
        cparse::parse(
            &mut db,
            include_str!("../../examples/sdl2/SDL2.dll.h"),
            Mode::C,
        )
        .unwrap();
        let exe = std::env::current_exe().unwrap();
        let r = Run::start(
            exe,
            Script {
                module: &module,
                cdef: &cdef::cdef(&db),
                consts: cdef::consts(&db).into_iter().collect(),
                path: Path::new("hello.lua"),
                chunk: include_str!("../../examples/sdl2/hello.lua"),
                unverified: Vec::new(),
                libs: Vec::new(),
            },
            || {},
        )
        .unwrap();
        let mut prints = Vec::new();
        let end = loop {
            match r
                .rx
                .recv_timeout(Duration::from_secs(30))
                .expect("an event")
            {
                Event::Print(text) => prints.push(text),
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
