//! The parent's half of a call: a pipe for replies, a job for the child,
//! the request on its stdin, and a watch on the clock.

use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, OPEN_EXISTING, PIPE_ACCESS_INBOUND, ReadFile,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use super::wire::{Message, Reply, Request};
use super::{CHILD_FLAG, End, Event, Outcome};

/// What the module may print before we stop keeping it.
const OUTPUT_MAX: usize = 1 << 20;
/// How long a child that has answered may take to exit.
const GRACE: Duration = Duration::from_secs(2);
/// How long the helper may take to start: the call's time-out counts from
/// when it has, as Windows may hold a new download's helper to scan it first.
const START_LIMIT: Duration = Duration::from_secs(60);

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

fn job() -> Option<Owned> {
    // SAFETY: plain Win32 calls with valid pointers.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        Some(Owned(job))
    }
}

fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = r.read(&mut buf) {
            if n == 0 {
                break;
            }
            if out.len() < OUTPUT_MAX {
                out.extend_from_slice(&buf[..n.min(OUTPUT_MAX - out.len())]);
            }
        }
        out
    })
}

pub fn run(
    helper: PathBuf,
    mut req: Request,
    timeout: Duration,
    stop: &AtomicBool,
    mut event: impl FnMut(Event),
) -> Outcome {
    static N: AtomicU64 = AtomicU64::new(0);
    let t0 = Instant::now();
    let finish = |end: End, stdout, stderr| Outcome {
        end,
        stdout,
        stderr,
        wall: t0.elapsed(),
    };
    let name = format!(
        r"\\.\pipe\dlli-call-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    );
    req.pipe = name.clone();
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
        return finish(
            End::NoStart(format!("couldn't open a pipe: {}", super::error_text(code))),
            Vec::new(),
            Vec::new(),
        );
    }
    let server = Owned(server);
    let Some(job) = job() else {
        return finish(
            End::NoStart("couldn't create a job".into()),
            Vec::new(),
            Vec::new(),
        );
    };
    let json = match serde_json::to_string(&req) {
        Ok(j) => j,
        Err(e) => return finish(End::NoStart(e.to_string()), Vec::new(), Vec::new()),
    };

    // Replies, a line at a time, from the pipe. Listening starts before the
    // child does, so one that answers and quits at once isn't missed.
    let (ptx, prx) = channel::<Message>();
    // When the child has connected: it's running and about to load the module.
    let (ctx, crx) = channel::<Instant>();
    let reader = std::thread::spawn(move || {
        let server = server;
        // SAFETY: our pipe; blocks until the child connects (or we do, to unblock it).
        let ok = unsafe { ConnectNamedPipe(server.0, std::ptr::null_mut()) };
        // Already connected, or connected and gone (its words are still buffered).
        if ok == 0
            && !matches!(
                unsafe { GetLastError() },
                ERROR_PIPE_CONNECTED | ERROR_NO_DATA
            )
        {
            return;
        }
        let _ = ctx.send(Instant::now());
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
                if let Ok(r) = serde_json::from_slice::<Message>(&line) {
                    let _ = ptx.send(r);
                }
            }
        }
    });

    // No console window when dlli has none (debug builds have one).
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = match Command::new(&helper)
        .arg(CHILD_FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .current_dir(req.module.parent().unwrap_or(std::path::Path::new(".")))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            unblock(&wname);
            let _ = reader.join();
            return finish(
                End::NoStart(format!("couldn't start {}: {e}", helper.display())),
                Vec::new(),
                Vec::new(),
            );
        }
    };
    // SAFETY: the child's handle is open while `child` lives.
    unsafe {
        AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE);
        // The function may open a window; let it come to the front.
        AllowSetForegroundWindow(child.id());
    }
    let out = child.stdout.take().map(drain);
    let err = child.stderr.take().map(drain);
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(json.as_bytes());
    }

    let mut begun: Option<Instant> = None;
    let mut last: Option<Reply> = None;
    let mut answered_at: Option<Instant> = None;
    let mut forced: Option<End> = None;
    let mut exit = None;
    let mut take = |m: Message, last: &mut Option<Reply>, answered: &mut Option<Instant>| match m {
        Message::Loaded => event(Event::Loaded),
        Message::End(r) => {
            *last = Some(r);
            answered.get_or_insert_with(Instant::now);
        }
    };
    loop {
        while let Ok(r) = prx.try_recv() {
            take(r, &mut last, &mut answered_at);
        }
        if let Ok(Some(status)) = child.try_wait() {
            exit = status.code().map(|c| c as u32);
            break;
        }
        let now = Instant::now();
        if let Ok(t) = crx.try_recv() {
            begun.get_or_insert(t);
        }
        if stop.load(Ordering::SeqCst) {
            forced = Some(End::Stopped);
            break;
        }
        match answered_at {
            // It answered but won't exit: DllMain or the CRT hanging on the way out.
            Some(t) if now > t + GRACE => break,
            Some(_) => {}
            None => match begun {
                Some(b) if !timeout.is_zero() && now > b + timeout => {
                    forced = Some(End::TimedOut(timeout));
                    break;
                }
                None if now > t0 + START_LIMIT => {
                    forced = Some(End::NoStart(format!(
                        "{} didn't start within {} s",
                        helper.display(),
                        START_LIMIT.as_secs()
                    )));
                    break;
                }
                _ => {}
            },
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();

    unblock(&wname);
    let _ = reader.join();
    while let Ok(r) = prx.try_recv() {
        take(r, &mut last, &mut answered_at);
    }
    // Closing the job ends anything the module started, which also closes
    // their copies of the output pipes.
    drop(job);
    let stdout = out.and_then(|h| h.join().ok()).unwrap_or_default();
    let stderr = err.and_then(|h| h.join().ok()).unwrap_or_default();

    let end = match (last, forced) {
        (Some(r), _) => End::Reply(r),
        (None, Some(f)) => f,
        (None, None) => End::Vanished(exit.unwrap_or(0)),
    };
    finish(end, stdout, stderr)
}

/// Connects to our own pipe so a reader still waiting for the child stops.
fn unblock(name: &[u16]) {
    // SAFETY: a valid name; the handle is closed at once.
    unsafe {
        let h = CreateFileW(
            name.as_ptr(),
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
}
