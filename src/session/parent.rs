//! dlli's half of a script run: the child in its job, a pipe for its replies,
//! its output, and Stop down its stdin.

use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, OPEN_EXISTING, PIPE_ACCESS_INBOUND, ReadFile,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use super::wire::{Hello, Reply, Request};
use super::{CHILD_FLAG, Event};
use crate::jobs::Job;

/// A handle closed on drop.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: we own the handle.
        unsafe { CloseHandle(self.0) };
    }
}

// SAFETY: kernel handles may be used from any thread.
unsafe impl Send for Owned {}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub struct Inner {
    stdin: Option<ChildStdin>,
    child: Arc<Mutex<Child>>,
    /// Closing it ends the child and whatever it started.
    job: Option<Job>,
}

impl Inner {
    pub fn send(&mut self, r: &Request) {
        let Some(stdin) = &mut self.stdin else { return };
        let Ok(mut line) = serde_json::to_string(r) else {
            return;
        };
        line.push('\n');
        if stdin
            .write_all(line.as_bytes())
            .and_then(|_| stdin.flush())
            .is_err()
        {
            self.stdin = None;
        }
    }

    pub fn kill(&mut self) {
        self.stdin = None;
        if let Ok(mut c) = self.child.lock() {
            let _ = c.kill();
        }
        self.job = None;
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Text from the module's stdout or stderr, as it comes.
fn drain(
    mut r: impl Read + Send + 'static,
    err: bool,
    tx: Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                    if tx.send(Event::Output { err, text }).is_err() {
                        break;
                    }
                    wake();
                }
            }
        }
    });
}

/// How a crash reads: `access violation reading 0x0 in SDL2.dll+0x1a2b`.
fn crash_text(
    code: u32,
    addr: u64,
    module: Option<(String, u64)>,
    access: Option<(u64, u64)>,
) -> String {
    let mut s = format!("{} (0x{code:08X})", crate::call::runs::exception_name(code));
    if let Some((kind, at)) = access {
        let verb = match kind {
            0 => "reading",
            1 => "writing",
            8 => "executing",
            _ => "at",
        };
        s.push_str(&format!(" {verb} 0x{at:X}"));
    }
    match module {
        Some((m, off)) => s.push_str(&format!(" in {m}+0x{off:X}")),
        None if addr != 0 => s.push_str(&format!(" at 0x{addr:X}")),
        None => {}
    }
    s
}

pub fn start(
    helper: &Path,
    script: super::Script<'_>,
    wake: impl Fn() + Send + Sync + 'static,
) -> Result<(Inner, Receiver<Event>), String> {
    static N: AtomicU64 = AtomicU64::new(0);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
    let name = format!(
        r"\\.\pipe\dlli-session-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    );
    let wname = wide(&name);
    // SAFETY: a valid name; the handle is owned below.
    let server = unsafe {
        CreateNamedPipeW(
            wname.as_ptr(),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            1 << 16,
            0,
            std::ptr::null(),
        )
    };
    if server == INVALID_HANDLE_VALUE {
        let code = unsafe { GetLastError() };
        return Err(format!(
            "couldn't open a pipe: {}",
            crate::runner::error_text(code)
        ));
    }
    let server = Owned(server);
    let job = Job::new().ok_or("couldn't create a job")?;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let module = script.module;
    let folder = module
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut child = Command::new(helper)
        .arg(CHILD_FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .current_dir(&folder)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("couldn't start {}: {e}", helper.display()))?;
    job.add(&child);
    // SAFETY: a plain call. Windows the module opens may come to the front.
    unsafe { AllowSetForegroundWindow(child.id()) };

    let (tx, rx) = channel();
    if let Some(out) = child.stdout.take() {
        drain(out, false, tx.clone(), wake.clone());
    }
    if let Some(err) = child.stderr.take() {
        drain(err, true, tx.clone(), wake.clone());
    }
    let stdin = child.stdin.take();
    let child = Arc::new(Mutex::new(child));
    let mut inner = Inner {
        stdin,
        child: child.clone(),
        job: Some(job),
    };
    let hello = Hello {
        module: module.to_path_buf(),
        pipe: name,
        cdef: script.cdef.to_owned(),
        consts: script.consts,
        script: script.path.to_path_buf(),
        chunk: script.chunk.to_owned(),
        unverified: script.unverified,
        libs: script.libs,
    };
    if let Some(stdin) = &mut inner.stdin {
        let line = serde_json::to_string(&hello).map_err(|e| e.to_string())? + "\n";
        stdin
            .write_all(line.as_bytes())
            .map_err(|e| format!("couldn't start the script: {e}"))?;
    }

    // Replies, a line at a time, then the end and why.
    std::thread::spawn(move || {
        let server = server;
        let mut last_words: Option<String> = None;
        // SAFETY: our pipe; blocks until the child connects or exits.
        let ok = unsafe { ConnectNamedPipe(server.0, std::ptr::null_mut()) };
        let connected = ok != 0
            || matches!(
                unsafe { GetLastError() },
                ERROR_PIPE_CONNECTED | ERROR_NO_DATA
            );
        if connected {
            let mut pending = Vec::new();
            let mut buf = [0u8; 1 << 16];
            loop {
                let mut n = 0u32;
                // SAFETY: the buffer is ours and the length is its size.
                let ok = unsafe {
                    ReadFile(
                        server.0,
                        buf.as_mut_ptr(),
                        buf.len() as u32,
                        &mut n,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 || n == 0 {
                    break;
                }
                pending.extend_from_slice(&buf[..n as usize]);
                while let Some(i) = pending.iter().position(|&b| b == b'\n') {
                    let line: Vec<u8> = pending.drain(..=i).collect();
                    let Ok(r) = serde_json::from_slice::<Reply>(&line) else {
                        continue;
                    };
                    let e = match r {
                        Reply::Ready { pid } => Event::Ready { pid },
                        Reply::Print { text } => Event::Print(text),
                        Reply::Done { values, micros } => Event::Done { values, micros },
                        Reply::Error {
                            message,
                            traceback,
                            line,
                            micros,
                        } => Event::Error {
                            message,
                            traceback,
                            line,
                            micros,
                        },
                        Reply::LoadFailed { code, message } => {
                            last_words = Some(if code != 0 {
                                format!("couldn't load the module: {message} (error {code})")
                            } else {
                                message
                            });
                            continue;
                        }
                        Reply::Crashed {
                            code,
                            addr,
                            module,
                            access,
                        } => {
                            last_words = Some(format!(
                                "it crashed: {}",
                                crash_text(code, addr, module, access)
                            ));
                            continue;
                        }
                    };
                    if tx.send(e).is_err() {
                        return;
                    }
                    wake();
                }
            }
        }
        // The pipe closed: the child is gone, or going.
        let code = loop {
            match child.lock().map(|mut c| c.try_wait()) {
                Ok(Ok(Some(s))) => break s.code().map(|c| c as u32),
                Ok(Ok(None)) => std::thread::sleep(std::time::Duration::from_millis(20)),
                _ => break None,
            }
        };
        let why = last_words.unwrap_or_else(|| match code {
            Some(0) | None => "the process ended".into(),
            Some(c) if crate::call::runs::is_exception(c) => {
                format!("it crashed: {}", crash_text(c, 0, None, None))
            }
            Some(c) => format!(
                "the process exited with code {}",
                crate::call::runs::exit_code(c)
            ),
        });
        let _ = tx.send(Event::Ended(why));
        wake();
    });

    // A child that dies before connecting would leave the reader waiting.
    let watch = inner.child.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            match watch.lock().map(|mut c| c.try_wait()) {
                Ok(Ok(None)) => continue,
                _ => break,
            }
        }
        // SAFETY: a valid name; the handle is closed at once.
        unsafe {
            let h = CreateFileW(
                wname.as_ptr(),
                GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if h != INVALID_HANDLE_VALUE {
                CloseHandle(h);
            }
        }
    });
    Ok((inner, rx))
}
