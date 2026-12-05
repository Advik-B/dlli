//! What dlli and a `--session` child say to each other. Requests go in as
//! JSON lines on the child's stdin (the first one says what to load);
//! replies come back as JSON lines on a named pipe, so whatever the module
//! prints on stdout stays its own.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The first line: the module and what's known about it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    pub module: PathBuf,
    /// `\\.\pipe\...` for the replies.
    pub pipe: String,
    /// The declarations, for `ffi.cdef`.
    pub cdef: String,
    /// Every constant, wide ones too (LuaJIT's own stop at 32 bits).
    pub consts: Vec<(String, i64)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Request {
    /// Run a chunk of Lua. `name` is the file it came from (`SDL2.dll.lua`),
    /// for error messages.
    Run {
        id: u64,
        name: String,
        chunk: String,
    },
    /// Stop the run under way.
    Stop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    /// The module is loaded (its DllMain ran) and runs can start.
    Ready { pid: u32 },
    /// It couldn't be loaded; the session is over.
    LoadFailed { code: u32, message: String },
    /// `print(...)` from a script.
    Print { id: u64, text: String },
    /// A run ended; what it returned, as text.
    Done {
        id: u64,
        values: Vec<String>,
        micros: u64,
    },
    /// A run failed. `line` is where in the chunk, when known.
    Error {
        id: u64,
        message: String,
        traceback: String,
        line: Option<u32>,
        micros: u64,
    },
    /// An exception nobody caught; the process is going.
    Crashed {
        code: u32,
        addr: u64,
        module: Option<(String, u64)>,
        /// For an access violation: (0 read / 1 write / 8 execute, address).
        access: Option<(u64, u64)>,
    },
}
