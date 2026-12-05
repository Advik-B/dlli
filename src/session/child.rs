//! The child: `dlli --session`. It loads the module (running its DllMain),
//! then runs each chunk of Lua it's sent, in one Lua state, on its main
//! thread, so what a script sets up is still there for the next one. In
//! between it keeps the thread's window messages flowing, so windows the
//! module made don't hang.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{TryRecvError, channel};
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
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, INFINITE, SetEvent, TerminateProcess,
};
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
    g.set(
        "__dlli_print",
        lua.create_function(|_, text: String| {
            send(&Reply::Print {
                id: RUN.load(Ordering::SeqCst) as u64,
                text,
            });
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
    lua.load(include_str!("runtime.lua"))
        .set_name("@dlli/runtime.lua")
        .exec()?;
    // Loops that never call into dlli still look at Stop now and then.
    lua.set_hook(HookTriggers::new().every_nth_instruction(10_000), |_, _| {
        stopped()?;
        Ok(VmState::Continue)
    })
}

/// The id of the run under way, for prints.
static RUN: AtomicIsize = AtomicIsize::new(0);

fn run(lua: &Lua, id: u64, name: &str, chunk: &str) -> Reply {
    STOP.store(false, Ordering::SeqCst);
    RUN.store(id as isize, Ordering::SeqCst);
    let t0 = Instant::now();
    let micros = || t0.elapsed().as_micros() as u64;
    let fail = |message: String, traceback: String| Reply::Error {
        id,
        line: error_line(&message, name),
        message,
        traceback,
        micros: micros(),
    };
    let f = match lua.load(chunk).set_name(format!("@{name}")).into_function() {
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
                id,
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

    // Requests arrive on their own thread; the event wakes the main one.
    // SAFETY: an unnamed auto-reset event.
    let wake = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) } as isize;
    let (tx, rx) = channel::<Request>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { break };
            match serde_json::from_str::<Request>(&line) {
                Ok(Request::Stop) => STOP.store(true, Ordering::SeqCst),
                Ok(r) => {
                    if tx.send(r).is_err() {
                        break;
                    }
                }
                Err(_) => continue,
            }
            // SAFETY: the event lives as long as the process.
            unsafe { SetEvent(wake as HANDLE) };
        }
        // dlli has gone: so does this.
        drop(tx);
        unsafe { SetEvent(wake as HANDLE) };
    });

    send(&Reply::Ready {
        pid: std::process::id(),
    });
    loop {
        match rx.try_recv() {
            Ok(Request::Run { id, name, chunk }) => send(&run(&lua, id, &name, &chunk)),
            Ok(Request::Stop) => {}
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {
                pump();
                let h = wake as HANDLE;
                // SAFETY: one valid handle.
                unsafe { MsgWaitForMultipleObjects(1, &h, 0, INFINITE, QS_ALLINPUT) };
            }
        }
    }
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
