//! Previews in a process of their own. dlli starts itself again with
//! `--preview`, writes the request to the child's stdin and reads one line
//! back: `ok` once the window is up, or `error: …`. The children sit in a job
//! that closes with dlli, so no preview outlives it.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

use super::Request;

pub const CHILD_FLAG: &str = "--preview";

/// Starts a child for `req`, tells `opened` whether its window came up, then
/// waits for the child to finish.
pub fn run(req: &Request, opened: impl FnOnce(Result<(), String>)) {
    match start(req) {
        Ok(mut child) => {
            opened(Ok(()));
            let _ = child.wait();
        }
        Err(e) => opened(Err(e)),
    }
}

fn start(req: &Request) -> Result<std::process::Child, String> {
    let wire = req.to_wire()?;
    let exe = std::env::current_exe().map_err(|e| format!("can't find dlli.exe: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg(CHILD_FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window when dlli has none (debug builds have one).
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("couldn't start a preview process: {e}"))?;
    #[cfg(windows)]
    win::adopt(&child);

    let sent = child.stdin.take().map(|mut i| i.write_all(wire.as_bytes()));
    let mut line = String::new();
    if let Some(out) = child.stdout.take() {
        let _ = BufReader::new(out).read_line(&mut line);
    }
    match line.trim_end() {
        "ok" => Ok(child),
        l if l.starts_with("error: ") => {
            let _ = child.wait();
            Err(l["error: ".len()..].to_owned())
        }
        _ => {
            let status = child.wait().map(|s| s.to_string()).unwrap_or_default();
            Err(match sent {
                Some(Err(e)) => format!("couldn't hand the dialog over: {e}"),
                _ => format!("the preview process stopped ({status})"),
            })
        }
    }
}

/// The child: `dlli --preview`, the request on stdin. Returns the exit code.
pub fn child_main() -> i32 {
    let say = |line: String| {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    };
    let mut text = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut text) {
        say(format!("error: couldn't read the request: {e}"));
        return 1;
    }
    let req = match Request::from_wire(&text) {
        Ok(r) => r,
        Err(e) => {
            say(format!("error: {e}"));
            return 1;
        }
    };
    #[cfg(windows)]
    {
        win::dpi_aware();
        super::frame::run(req, |r| match r {
            Ok(()) => say("ok".into()),
            Err(e) => say(format!("error: {e}")),
        });
        0
    }
    #[cfg(not(windows))]
    {
        let _ = req;
        say("error: live previews need Windows".into());
        1
    }
}

#[cfg(windows)]
mod win {
    use std::os::windows::io::AsRawHandle;
    use std::sync::OnceLock;

    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

    /// A handle as a number, so it can live in a static.
    struct Job(isize);

    /// One job for all previews, never closed: Windows closes it when dlli
    /// exits, and the job kills what is left in it.
    fn job() -> Option<isize> {
        static JOB: OnceLock<Option<Job>> = OnceLock::new();
        JOB.get_or_init(|| unsafe {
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
            Some(Job(job as isize))
        })
        .as_ref()
        .map(|j| j.0)
    }

    pub fn adopt(child: &std::process::Child) {
        // SAFETY: the child's handle is open for as long as `child` lives.
        unsafe {
            if let Some(job) = job() {
                AssignProcessToJobObject(job as _, child.as_raw_handle());
            }
            // dlli has the foreground (a click or a key opened this), so it may
            // hand it on; without this the window opens behind dlli.
            AllowSetForegroundWindow(child.id());
        }
    }

    /// dlli's main process gets this from winit; the child must ask itself,
    /// or Windows stretches the dialog as a bitmap and it blurs.
    pub fn dpi_aware() {
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }
}
