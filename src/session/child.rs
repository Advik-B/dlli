//! The child: `dlli --session`. It runs one script the way `luajit` would:
//! it loads the module (running its DllMain), runs the script from the top
//! on its main thread, closes the Lua state (so `ffi.gc` finalizers run)
//! and exits, which lets the module clean up as it does at any exit.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use mlua::{HookTriggers, Lua, Value, VmState};
use windows_sys::Win32::Foundation::{GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING, WriteFile};
use windows_sys::Win32::System::Diagnostics::Debug::{
    EXCEPTION_POINTERS, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX,
    SetErrorMode, SetUnhandledExceptionFilter,
};
use windows_sys::Win32::System::LibraryLoader::{
    LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW, SetDllDirectoryW,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    TranslateMessage,
};

use super::wire::{Hello, Reply, Request};

/// The reply pipe, for the exception filter too.
static PIPE: AtomicIsize = AtomicIsize::new(0);
/// Set by dlli's Stop; the run under way ends at its next check.
static STOP: AtomicBool = AtomicBool::new(false);

const STOPPED: &str = "stopped";

fn send(r: &Reply) {
    let h = PIPE.load(Ordering::SeqCst);
    if h == 0 {
        return;
    }
    let Ok(mut line) = serde_json::to_string(r) else {
        return;
    };
    line.push('\n');
    let b = line.as_bytes();
    let mut off = 0;
    while off < b.len() {
        let mut n = 0u32;
        // SAFETY: the buffer outlives the call; the handle is our pipe.
        let ok = unsafe {
            WriteFile(
                h as HANDLE,
                b[off..].as_ptr(),
                (b.len() - off).min(1 << 20) as u32,
                &mut n,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || n == 0 {
            return;
        }
        off += n as usize;
    }
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// Runs the window messages waiting for this thread; how many there were.
fn pump() -> u32 {
    let mut n = 0;
    // SAFETY: a zeroed MSG is a valid out buffer.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            n += 1;
        }
    }
    n
}

fn stopped() -> mlua::Result<()> {
    if STOP.load(Ordering::SeqCst) {
        Err(mlua::Error::RuntimeError(STOPPED.into()))
    } else {
        Ok(())
    }
}

/// The line in `name` an error message points at: `SDL2.dll.lua:12: ...`.
pub fn error_line(message: &str, name: &str) -> Option<u32> {
    let at = message.find(&format!("{name}:"))? + name.len() + 1;
    let digits: String = message[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn set_up(lua: &Lua, hello: &Hello) -> mlua::Result<()> {
    let g = lua.globals();
    g.set(
        "__dlli_module",
        crate::pe::deps::native(&hello.module)
            .to_string_lossy()
            .into_owned(),
    )?;
    g.set("__dlli_cdef", hello.cdef.as_str())?;
    let consts = lua.create_table()?;
    for (n, v) in &hello.consts {
        consts.set(n.as_str(), *v)?;
    }
    g.set("__dlli_consts", consts)?;
    let unverified = lua.create_table()?;
    for n in &hello.unverified {
        unverified.set(n.as_str(), true)?;
    }
    g.set("__dlli_unverified", unverified)?;
    // The libraries dlli read the script for: name -> {path, unverified}.
    let libs = lua.create_table()?;
    for l in &hello.libs {
        let t = lua.create_table()?;
        t.set("path", l.path.to_string_lossy().into_owned())?;
        let unverified = lua.create_table()?;
        for n in &l.unverified {
            unverified.set(n.as_str(), true)?;
        }
        t.set("unverified", unverified)?;
        libs.set(l.name.as_str(), t)?;
    }
    g.set("__dlli_libs", libs)?;
    // Where a name given to dlli.load_from is, as dlli looked for it.
    let (script, module) = (hello.script.clone(), hello.module.clone());
    g.set(
        "__dlli_find",
        lua.create_function(move |_, name: String| {
            let is64 = cfg!(target_pointer_width = "64");
            Ok(
                match super::libs::find(&name, &script, &crate::pe::deps::native(&module), is64) {
                    Some(p) => (Some(p.to_string_lossy().into_owned()), None),
                    None => (
                        None,
                        Some(format!(
                            "dlli.load_from: can't find {name} beside the script, beside the open file, in System32 or on PATH"
                        )),
                    ),
                },
            )
        })?,
    )?;
    // Loads a library for dlli.load_from: its own neighbours from its
    // folder, and a clear word when it's built for the other bitness.
    g.set(
        "__dlli_load_library",
        lua.create_function(|_, path: String| {
            let p = std::path::Path::new(&path);
            let want = if cfg!(target_pointer_width = "64") {
                0x8664
            } else {
                0x014c
            };
            if let Some(why) =
                super::libs::machine(p).and_then(|m| super::libs::mismatch(p, m, want))
            {
                return Ok((false, Some(why)));
            }
            let w = wide(p.as_os_str());
            // SAFETY: a valid wide string. This runs the library's DllMain.
            let h = unsafe {
                LoadLibraryExW(
                    w.as_ptr(),
                    std::ptr::null_mut(),
                    LOAD_WITH_ALTERED_SEARCH_PATH,
                )
            };
            if h.is_null() {
                let code = unsafe { GetLastError() };
                return Ok((
                    false,
                    Some(format!(
                        "dlli.load_from: {path} didn't load: {}",
                        crate::runner::error_text(code)
                    )),
                ));
            }
            Ok((true, None))
        })?,
    )?;
    g.set(
        "__dlli_print",
        lua.create_function(|_, text: String| {
            send(&Reply::Print { text });
            Ok(())
        })?,
    )?;
    g.set(
        "__dlli_pump",
        lua.create_function(|_, ()| {
            stopped()?;
            Ok(pump())
        })?,
    )?;
    g.set(
        "__dlli_sleep",
        lua.create_function(|_, ms: f64| {
            let end = Instant::now() + Duration::from_secs_f64(ms.max(0.0) / 1000.0);
            loop {
                stopped()?;
                pump();
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Ok(());
                }
                // Wake for messages, and every 50 ms to look at Stop.
                let wait = left.min(Duration::from_millis(50)).as_millis() as u32;
                // SAFETY: no handles; only the message queue.
                unsafe { MsgWaitForMultipleObjects(0, std::ptr::null(), 0, wait, QS_ALLINPUT) };
            }
        })?,
    )?;
    g.set(
        "__dlli_last_error",
        lua.create_function(|_, code: Option<u32>| {
            // SAFETY: a plain call. LuaJIT keeps the code a C call left
            // through its own work, so it's the script's call's.
            let code = code.unwrap_or_else(|| unsafe { GetLastError() });
            Ok((code, crate::runner::error_text(code)))
        })?,
    )?;
    g.set(
        "__dlli_to16",
        lua.create_function(|lua, s: mlua::LuaString| {
            let s = s.to_string_lossy();
            let bytes: Vec<u8> = s
                .encode_utf16()
                .chain(std::iter::once(0))
                .flat_map(u16::to_le_bytes)
                .collect();
            lua.create_string(bytes)
        })?,
    )?;
    g.set(
        "__dlli_from16",
        lua.create_function(|_, b: mlua::LuaString| {
            let bytes = b.as_bytes();
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            Ok(String::from_utf16_lossy(&units))
        })?,
    )?;
    lua.load(include_str!("runtime.lua"))
        .set_name("@dlli/runtime.lua")
        .exec()?;
    // As `luajit script.lua` has them: `arg[0]` is the script, and
    // `require` finds the modules beside it first.
    let script = hello.script.to_string_lossy().into_owned();
    let arg = lua.create_table()?;
    arg.set(0, script.as_str())?;
    g.set("arg", arg)?;
    if let Some(dir) = hello.script.parent() {
        let package: mlua::Table = g.get("package")?;
        let path: String = package.get("path")?;
        let d = dir.to_string_lossy();
        package.set("path", format!(r"{d}\?.lua;{d}\?\init.lua;{path}"))?;
    }
    // Loops that never call into dlli still look at Stop now and then.
    lua.set_hook(HookTriggers::new().every_nth_instruction(10_000), |_, _| {
        stopped()?;
        Ok(VmState::Continue)
    })
}

/// Runs the script from the top; how it ended.
fn run(lua: &Lua, hello: &Hello) -> Reply {
    let name = hello
        .script
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "script.lua".into());
    let name = name.as_str();
    let t0 = Instant::now();
    let micros = || t0.elapsed().as_micros() as u64;
    let fail = |message: String, traceback: String| Reply::Error {
        line: error_line(&message, name),
        message,
        traceback,
        micros: micros(),
    };
    let f = match lua
        .load(hello.chunk.as_str())
        .set_name(format!("@{name}"))
        .into_function()
    {
        Ok(f) => f,
        Err(mlua::Error::SyntaxError { message, .. }) => return fail(message, String::new()),
        Err(e) => return fail(e.to_string(), String::new()),
    };
    let runner: mlua::Function = match lua.globals().get("__dlli_run") {
        Ok(r) => r,
        Err(e) => return fail(e.to_string(), String::new()),
    };
    match runner.call::<(bool, Value, Value)>(f) {
        Ok((true, values, _)) => {
            let values = match values {
                Value::Table(t) => t
                    .sequence_values::<String>()
                    .filter_map(Result::ok)
                    .collect(),
                _ => Vec::new(),
            };
            Reply::Done {
                values,
                micros: micros(),
            }
        }
        Ok((false, message, traceback)) => {
            let text = |v: Value| v.to_string().unwrap_or_default();
            let message = text(message);
            // A hook's error comes back as the callback's: say it plainly.
            let message = if message.contains(STOPPED) && STOP.load(Ordering::SeqCst) {
                STOPPED.to_owned()
            } else {
                message
            };
            fail(message, text(traceback).trim().to_owned())
        }
        Err(e) => fail(e.to_string(), String::new()),
    }
}

pub fn child_main() -> i32 {
    // Stdin is buffered once for the process, so the thread below reads on
    // from where this line ends.
    let mut first = String::new();
    if std::io::stdin().read_line(&mut first).is_err() {
        return 2;
    }
    let Ok(hello) = serde_json::from_str::<Hello>(&first) else {
        return 2;
    };

    let pipe = wide(OsStr::new(&hello.pipe));
    // SAFETY: plain Win32 calls with valid pointers.
    let h = unsafe {
        CreateFileW(
            pipe.as_ptr(),
            GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return 3;
    }
    PIPE.store(h as isize, Ordering::SeqCst);
    std::panic::set_hook(Box::new(|info| {
        send(&Reply::LoadFailed {
            code: 0,
            message: format!("dlli's helper failed: {info}"),
        });
    }));
    // SAFETY: process-wide settings for a process that is ours.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        SetUnhandledExceptionFilter(Some(crashed));
    }

    let native = crate::pe::deps::native(&hello.module);
    if let Some(dir) = native.parent() {
        // Its neighbours (SDL2.dll's, say) load from its folder.
        let dir = wide(dir.as_os_str());
        // SAFETY: a valid wide string.
        unsafe { SetDllDirectoryW(dir.as_ptr()) };
    }
    let path = wide(native.as_os_str());
    // SAFETY: a valid wide string. This runs the module's DllMain.
    let module = unsafe {
        LoadLibraryExW(
            path.as_ptr(),
            std::ptr::null_mut(),
            LOAD_WITH_ALTERED_SEARCH_PATH,
        )
    };
    if module.is_null() {
        let code = unsafe { GetLastError() };
        send(&Reply::LoadFailed {
            code,
            message: crate::runner::error_text(code),
        });
        return 1;
    }

    let lua = match super::new_lua() {
        Ok(l) => l,
        Err(e) => {
            send(&Reply::LoadFailed {
                code: 0,
                message: e.to_string(),
            });
            return 1;
        }
    };
    if let Err(e) = set_up(&lua, &hello) {
        send(&Reply::LoadFailed {
            code: 0,
            message: format!("dlli's script runtime: {e}"),
        });
        return 1;
    }

    // Stop arrives on its own thread while the script has the main one.
    std::thread::spawn(|| {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { break };
            if let Ok(Request::Stop) = serde_json::from_str::<Request>(&line) {
                STOP.store(true, Ordering::SeqCst);
            }
        }
        // dlli has gone: the script stops too.
        STOP.store(true, Ordering::SeqCst);
    });

    send(&Reply::Ready {
        pid: std::process::id(),
    });
    send(&run(&lua, &hello));
    // Closing the state runs the script's finalizers (ffi.gc), as at the
    // end of any script; then the process exits and the module unloads.
    drop(lua);
    0
}

/// Last stop for an exception nobody handled: say where, then go.
unsafe extern "system" fn crashed(info: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows hands the filter a valid record.
    unsafe {
        let rec = &*(*info).ExceptionRecord;
        let code = rec.ExceptionCode as u32;
        let addr = rec.ExceptionAddress as u64;
        let access = ((code == 0xC000_0005 || code == 0xC000_0006) && rec.NumberParameters >= 2)
            .then(|| {
                (
                    rec.ExceptionInformation[0] as u64,
                    rec.ExceptionInformation[1] as u64,
                )
            });
        send(&Reply::Crashed {
            code,
            addr,
            module: crate::runner::child::module_of(addr),
            access,
        });
        TerminateProcess(GetCurrentProcess(), code);
    }
    1
}
