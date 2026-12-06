//! What dlli and a `--session` child say to each other. The script goes in
//! as one JSON line on the child's stdin, and Stop can follow it; replies
//! come back as JSON lines on a named pipe, so whatever the module prints
//! on stdout stays its own.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The first line: the module, what's known about it, and the script.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    pub module: PathBuf,
    /// `\\.\pipe\...` for the replies.
    pub pipe: String,
    /// The declarations, for `ffi.cdef`.
    pub cdef: String,
    /// Every constant, wide ones too (LuaJIT's own stop at 32 bits).
    pub consts: Vec<(String, i64)>,
    /// Where the script lives (`scripts\SDL2.dll.lua`): its name in error
    /// messages, `arg[0]`, and the folder `require` looks in first.
    pub script: PathBuf,
    /// Its text, as saved.
    pub chunk: String,
    /// Exports dlli only guessed the declaration of (or read from their
    /// code), so it leaves them out: calling one says why.
    #[serde(default)]
    pub unverified: Vec<String>,
    /// The libraries the script names to `dlli.load_from`, declared in
    /// `cdef` with the module.
    #[serde(default)]
    pub libs: Vec<super::libs::Lib>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Request {
    /// Stop the script.
    Stop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    /// The module is loaded (its DllMain ran) and the script is starting.
    Ready { pid: u32 },
    /// It couldn't be loaded; the process is over.
    LoadFailed { code: u32, message: String },
    /// `print(...)` from the script.
    Print { text: String },
    /// The script ran to its end; what it returned, as text.
    Done { values: Vec<String>, micros: u64 },
    /// The script failed. `line` is where in it, when known.
    Error {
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
