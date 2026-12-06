//! Calls an export of the open file, for real, in a process of its own:
//! `dlli --call` (or `dlli-x86.exe --call` for 32-bit modules). Unlike the
//! live previews this runs the module's code: its DllMain, then the export.
//!
//! Each call gets a fresh child in a job of its own. When the call is over,
//! the job closes and takes anything the module started with it. A child that
//! hangs is killed at the timeout; one that crashes reports where.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

pub mod thunk;
pub mod wire;

#[cfg(windows)]
pub(crate) mod child;
#[cfg(windows)]
mod parent;

#[cfg(windows)]
pub use child::child_main;

use wire::{Reply, Request};

pub const CHILD_FLAG: &str = "--call";

/// How a call ended.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    /// The child's last word.
    Reply(Reply),
    TimedOut(Duration),
    Stopped,
    /// The child exited without saying anything, with this code. A code that
    /// looks like an exception (0xC0000005 ...) is reported as a crash.
    Vanished(u32),
    /// The child couldn't be started.
    NoStart(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub end: End,
    /// What the module printed.
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub wall: Duration,
}

#[derive(Debug)]
pub enum Event {
    /// The module loaded and the call is under way.
    Loaded,
    Finished(Box<Outcome>),
}

/// A call under way.
pub struct Running {
    pub rx: Receiver<Event>,
    stop: Arc<AtomicBool>,
    pub started: Instant,
}

impl Running {
    /// Kills the child; the outcome arrives as `Stopped`.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for Running {
    // Nobody is waiting for the answer: don't leave the child running.
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts `req` in `helper` and returns at once.
pub fn start(helper: PathBuf, req: Request, timeout: Duration) -> Running {
    let (tx, rx) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        #[cfg(windows)]
        let out = parent::run(helper, req, timeout, &flag, |e| {
            let _ = tx.send(e);
        });
        #[cfg(not(windows))]
        let out = {
            let _ = (helper, req, timeout, flag);
            Outcome {
                end: End::NoStart("calling functions needs Windows".into()),
                stdout: Vec::new(),
                stderr: Vec::new(),
                wall: Duration::ZERO,
            }
        };
        let _ = tx.send(Event::Finished(Box::new(out)));
    });
    Running {
        rx,
        stop,
        started: Instant::now(),
    }
}

/// The machine type this build of dlli runs as.
pub const fn own_machine() -> u16 {
    if cfg!(target_arch = "x86_64") {
        0x8664
    } else if cfg!(target_arch = "x86") {
        0x014c
    } else if cfg!(target_arch = "aarch64") {
        0xaa64
    } else {
        0
    }
}

/// Pointer size for a machine we can call into.
pub fn ptr_size(machine: u16) -> Option<u32> {
    match machine {
        0x8664 => Some(8),
        0x014c => Some(4),
        _ => None,
    }
}

/// The program that can call into a module for `machine`: dlli itself when
/// they match, else a sibling build (`dlli-x86.exe`, `dlli-x64.exe`).
pub fn helper(machine: u16) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("can't find dlli.exe: {e}"))?;
    if machine == own_machine() && ptr_size(machine).is_some() {
        return Ok(exe);
    }
    let name = match machine {
        0x014c => "dlli-x86.exe",
        0x8664 => "dlli-x64.exe",
        m => {
            return Err(format!(
                "can't call {} code (only x64 and x86)",
                crate::pe::model::machine_name(m)
            ));
        }
    };
    let sibling = exe.with_file_name(name);
    // In the download, dlli-x86.exe sits beside the x64 dlli.exe and calls
    // back into it.
    let main = exe.with_file_name("dlli.exe");
    if sibling.is_file() {
        Ok(sibling)
    } else if exe_machine(&main) == Some(machine) {
        Ok(main)
    } else {
        Err(format!(
            "calling {} code needs {name} next to dlli.exe: it comes with dlli's download, or build it with .\\build-helpers.ps1",
            crate::pe::model::machine_name(machine)
        ))
    }
}

/// The machine a program is built for, from its PE header.
fn exe_machine(path: &std::path::Path) -> Option<u16> {
    use std::io::Read;
    let mut head = [0u8; 1024];
    let n = std::fs::File::open(path).ok()?.read(&mut head).ok()?;
    let head = &head[..n];
    let pe = u32::from_le_bytes(head.get(0x3c..0x40)?.try_into().ok()?) as usize;
    if head.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    Some(u16::from_le_bytes(
        head.get(pe + 4..pe + 6)?.try_into().ok()?,
    ))
}

/// Windows' text for an error code: `The system cannot find the file specified.`
pub fn error_text(code: u32) -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            FORMAT_MESSAGE_FROM_HMODULE, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS,
            FormatMessageW,
        };
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        let mut buf = [0u16; 512];
        let fmt = |flags, source: *const std::ffi::c_void, buf: &mut [u16; 512]| unsafe {
            FormatMessageW(
                flags | FORMAT_MESSAGE_IGNORE_INSERTS,
                source,
                code,
                0,
                buf.as_mut_ptr(),
                buf.len() as u32,
                std::ptr::null(),
            ) as usize
        };
        let mut n = fmt(FORMAT_MESSAGE_FROM_SYSTEM, std::ptr::null(), &mut buf);
        if n == 0 {
            // NTSTATUS codes live in ntdll.
            let ntdll: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
            let h = unsafe { GetModuleHandleW(ntdll.as_ptr()) };
            if !h.is_null() {
                n = fmt(FORMAT_MESSAGE_FROM_HMODULE, h as *const _, &mut buf);
            }
        }
        let s = String::from_utf16_lossy(&buf[..n]);
        let s = s.trim().replace("\r\n", " ");
        if !s.is_empty() {
            return s;
        }
    }
    format!("error {code}")
}

/// The test binary is its own `--call` child: this runs before libtest's
/// main and takes over when started with the flag.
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

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use super::wire::*;
    use super::*;

    #[test]
    fn a_programs_machine_from_its_header() {
        let win = std::path::Path::new(r"C:\Windows");
        assert_eq!(
            exe_machine(&win.join(r"System32\notepad.exe")),
            Some(0x8664)
        );
        assert_eq!(exe_machine(&win.join(r"SysWOW64\cmd.exe")), Some(0x014c));
        assert_eq!(exe_machine(&win.join("win.ini")), None);
        assert_eq!(exe_machine(&win.join("no such file.exe")), None);
    }

    fn sys(dll: &str) -> PathBuf {
        PathBuf::from(r"C:\Windows\System32").join(dll)
    }

    fn call(
        dll: &str,
        export: &str,
        blocks: Vec<Vec<u8>>,
        slots: Vec<Slot>,
        timeout: u64,
    ) -> Outcome {
        let req = Request {
            module: sys(dll),
            export: Export::Name(export.into()),
            pipe: String::new(),
            plan: Plan {
                ptr: 8,
                blocks: blocks
                    .into_iter()
                    .map(|bytes| Block { bytes, align: 8 })
                    .collect(),
                fixups: vec![],
                abi: Abi::X64 { slots },
                follows: vec![],
            },
        };
        let run = start(test_helper(), req, Duration::from_millis(timeout));
        loop {
            match run.rx.recv().unwrap() {
                Event::Loaded => {}
                Event::Finished(o) => return *o,
            }
        }
    }

    fn done(o: &Outcome) -> (&Regs, u32, &[Vec<u8>]) {
        match &o.end {
            End::Reply(Reply::Done {
                regs,
                last_error,
                blocks,
                ..
            }) => (regs, *last_error, blocks),
            e => panic!("not done: {e:?}"),
        }
    }

    #[test]
    fn calls_with_numbers() {
        let o = call(
            "kernel32.dll",
            "MulDiv",
            vec![],
            vec![Slot::Word(10), Slot::Word(3), Slot::Word(2)],
            10_000,
        );
        assert_eq!(done(&o).0.ret as i32, 15);
    }

    #[test]
    fn fills_an_out_struct() {
        let o = call(
            "kernel32.dll",
            "GetSystemTime",
            vec![vec![0; 16]],
            vec![Slot::Addr { block: 0, add: 0 }],
            10_000,
        );
        let st = &done(&o).2[0];
        let year = u16::from_le_bytes([st[0], st[1]]);
        assert!(year >= 2024, "{year}");
    }

    #[test]
    fn passes_strings_and_reports_last_error() {
        let hello: Vec<u8> = "hello\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let o = call(
            "kernel32.dll",
            "lstrlenW",
            vec![hello],
            vec![Slot::Addr { block: 0, add: 0 }],
            10_000,
        );
        assert_eq!(done(&o).0.ret as i32, 5);

        let path: Vec<u8> = r"C:\no\such\file.txt"
            .encode_utf16()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        // CreateFileW(path, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL)
        let o = call(
            "kernel32.dll",
            "CreateFileW",
            vec![path],
            vec![
                Slot::Addr { block: 0, add: 0 },
                Slot::Word(0x8000_0000),
                Slot::Word(0),
                Slot::Word(0),
                Slot::Word(3),
                Slot::Word(0),
                Slot::Word(0),
            ],
            10_000,
        );
        let (regs, err, _) = done(&o);
        assert_eq!(regs.ret, u64::MAX);
        assert_eq!(err, 3, "{}", error_text(err));
    }

    #[test]
    fn crashes_are_located() {
        // RtlFillMemory(0x10, 4, 0) writes to page zero.
        let o = call(
            "ntdll.dll",
            "RtlFillMemory",
            vec![],
            vec![Slot::Word(0x10), Slot::Word(4), Slot::Word(0)],
            10_000,
        );
        match o.end {
            End::Reply(Reply::Crashed {
                code,
                module,
                access,
                ..
            }) => {
                assert_eq!(code, 0xC000_0005);
                assert_eq!(module.unwrap().0.to_lowercase(), "ntdll.dll");
                assert_eq!(access, Some((1, 0x10)));
            }
            e => panic!("{e:?}"),
        }
    }

    #[test]
    fn hangs_time_out() {
        let o = call(
            "kernel32.dll",
            "Sleep",
            vec![],
            vec![Slot::Word(20_000)],
            500,
        );
        assert_eq!(o.end, End::TimedOut(Duration::from_millis(500)));
        assert!(o.wall < Duration::from_secs(5));
    }

    #[test]
    fn missing_exports_and_modules() {
        let o = call("kernel32.dll", "NoSuchFunction", vec![], vec![], 10_000);
        assert!(
            matches!(
                &o.end,
                End::Reply(Reply::Failed {
                    stage: Stage::Lookup,
                    code: 127,
                    ..
                })
            ),
            "{:?}",
            o.end
        );
        let o = call("no-such-module.dll", "x", vec![], vec![], 10_000);
        assert!(
            matches!(
                &o.end,
                End::Reply(Reply::Failed {
                    stage: Stage::Load,
                    code: 126,
                    ..
                })
            ),
            "{:?}",
            o.end
        );
    }

    #[test]
    fn captures_what_the_module_prints() {
        let text = b"printed by msvcrt\0".to_vec();
        let o = call(
            "msvcrt.dll",
            "puts",
            vec![text],
            vec![Slot::Addr { block: 0, add: 0 }],
            10_000,
        );
        done(&o);
        assert_eq!(
            String::from_utf8_lossy(&o.stdout).trim_end(),
            "printed by msvcrt"
        );
    }

    #[test]
    fn the_whole_pipeline() {
        use crate::ctype::cparse::{Mode, parse};
        use crate::ctype::decode::{self, decode};
        use crate::ctype::encode::{Pointer, Value, default_value, encode};
        use crate::ctype::{Type, TypeDb};

        let mut db = TypeDb::with_prelude(8);
        parse(
            &mut db,
            "BOOL WINAPI GetComputerNameW(LPWSTR lpBuffer, LPDWORD nSize);",
            Mode::C,
        )
        .unwrap();
        let sig = db.funcs["GetComputerNameW"].clone();
        let mut args: Vec<(Type, Value)> = sig
            .params
            .iter()
            .map(|p| (p.ty.clone(), default_value(&db, &p.ty)))
            .collect();
        args[0].1 = Value::Ptr(Pointer::Buf(64));
        args[1].1 = Value::Ptr(Pointer::To(Box::new(Value::Int(64))));
        let enc = encode(&db, &sig, &args).unwrap();
        let req = Request {
            module: sys("kernel32.dll"),
            export: Export::Name("GetComputerNameW".into()),
            pipe: String::new(),
            plan: enc.plan.clone(),
        };
        let run = start(test_helper(), req, Duration::from_secs(10));
        let o = loop {
            if let Event::Finished(o) = run.rx.recv().unwrap() {
                break o;
            }
        };
        let End::Reply(Reply::Done {
            regs,
            addrs,
            blocks,
            follows,
            ..
        }) = &o.end
        else {
            panic!("{:?}", o.end)
        };
        let d = decode(
            &db,
            &sig,
            &args,
            &enc,
            decode::Reply {
                regs,
                addrs,
                blocks,
                follows,
            },
        );
        let name = std::env::var("COMPUTERNAME").unwrap();
        assert_eq!(d.ret.value, "TRUE (1)");
        assert!(
            d.params[0].value.ends_with(&format!("→ \"{name}\"")),
            "{}",
            d.params[0].value
        );
        assert!(d.params[0].changed);
        assert!(
            d.params[1]
                .value
                .ends_with(&format!("→ {}", name.encode_utf16().count())),
            "{}",
            d.params[1].value
        );
    }
}

#[cfg(all(test, windows, target_arch = "x86"))]
mod tests32 {
    use super::wire::*;
    use super::*;

    // The 32-bit DLLs: SysWOW64 on 64-bit Windows.
    fn call(dll: &str, export: &str, stack: Vec<Slot>, float_ret: bool) -> Outcome {
        let req = Request {
            module: crate::pe::deps::system_dir(false).join(dll),
            export: Export::Name(export.into()),
            pipe: String::new(),
            plan: Plan {
                ptr: 4,
                blocks: vec![],
                fixups: vec![],
                abi: Abi::X86 {
                    stack,
                    ecx: None,
                    edx: None,
                    float_ret,
                },
                follows: vec![],
            },
        };
        let run = start(test_helper(), req, Duration::from_secs(10));
        loop {
            if let Event::Finished(o) = run.rx.recv().unwrap() {
                return *o;
            }
        }
    }

    fn regs(o: &Outcome) -> &Regs {
        match &o.end {
            End::Reply(Reply::Done { regs, .. }) => regs,
            e => panic!("not done: {e:?}"),
        }
    }

    #[test]
    fn stdcall_and_cdecl() {
        let w = Slot::Word;
        let o = call("kernel32.dll", "MulDiv", vec![w(10), w(3), w(2)], false);
        assert_eq!((regs(&o).ret as u32, regs(&o).popped), (15, Some(12)));
        let o = call("msvcrt.dll", "labs", vec![w(-5i32 as u32 as u64)], false);
        assert_eq!((regs(&o).ret as u32, regs(&o).popped), (5, Some(0)));
    }

    #[test]
    fn doubles_come_back_on_the_x87_stack() {
        let two = 2.0f64.to_bits();
        let ten = 10.0f64.to_bits();
        let w = |v: u64| Slot::Word(v & 0xFFFF_FFFF);
        let o = call(
            "msvcrt.dll",
            "pow",
            vec![w(two), w(two >> 32), w(ten), w(ten >> 32)],
            true,
        );
        assert_eq!(f64::from_bits(regs(&o).float), 1024.0);
    }

    #[test]
    fn crashes_are_located() {
        let w = Slot::Word;
        let o = call(
            "ntdll.dll",
            "RtlFillMemory",
            vec![w(0x10), w(4), w(0)],
            false,
        );
        match o.end {
            End::Reply(Reply::Crashed {
                code,
                module,
                access,
                ..
            }) => {
                assert_eq!(code, 0xC000_0005);
                assert_eq!(module.unwrap().0.to_lowercase(), "ntdll.dll");
                assert_eq!(access, Some((1, 0x10)));
            }
            e => panic!("{e:?}"),
        }
    }
}

/// The helper tests call through: this test binary (see `TEST_CHILD`), or a
/// real build named by `DLLI_HELPER`, to check the shipped `--call` path.
#[cfg(all(test, windows))]
fn test_helper() -> PathBuf {
    std::env::var_os("DLLI_HELPER")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_exe().unwrap())
}

#[cfg(all(test, windows))]
mod tests_any {
    use super::wire::*;
    use super::*;
    use crate::ctype::cparse::{Mode, parse, parse_type};
    use crate::ctype::decode::{self, decode};
    use crate::ctype::encode::{Pointer, Value, encode, promote};
    use crate::ctype::{Type, TypeDb};

    /// `sprintf` with extra arguments typed as the Call panel types them,
    /// a double among them: Win64 passes it in an integer register too.
    #[test]
    fn variadic_extras() {
        let mut db = TypeDb::with_prelude(size_of::<usize>() as u32);
        parse(
            &mut db,
            "int __cdecl sprintf(char* buf, const char* fmt, ...);",
            Mode::C,
        )
        .unwrap();
        let sig = db.funcs["sprintf"].clone();
        let mut ty = |s: &str| promote(&parse_type(&mut db, s, Mode::C).unwrap());
        let (float, short, string) = (ty("float"), ty("short"), ty("const char*"));
        assert_eq!(float, Type::Double);
        let args: Vec<(Type, Value)> = vec![
            (sig.params[0].ty.clone(), Value::Ptr(Pointer::Buf(64))),
            (
                sig.params[1].ty.clone(),
                Value::Ptr(Pointer::Str("%.2f %d %s".into())),
            ),
            (float, Value::Float(1.5)),
            (short, Value::Int(-42)),
            (string, Value::Ptr(Pointer::Str("hi".into()))),
        ];
        let enc = encode(&db, &sig, &args).unwrap();
        let req = Request {
            module: crate::pe::deps::system_dir(size_of::<usize>() == 8).join("msvcrt.dll"),
            export: Export::Name("sprintf".into()),
            pipe: String::new(),
            plan: enc.plan.clone(),
        };
        let run = start(test_helper(), req, Duration::from_secs(10));
        let o = loop {
            if let Event::Finished(o) = run.rx.recv().unwrap() {
                break o;
            }
        };
        let End::Reply(Reply::Done {
            regs,
            addrs,
            blocks,
            follows,
            ..
        }) = &o.end
        else {
            panic!("{:?}", o.end)
        };
        let d = decode(
            &db,
            &sig,
            &args,
            &enc,
            decode::Reply {
                regs,
                addrs,
                blocks,
                follows,
            },
        );
        assert!(
            d.params[0].value.ends_with("→ \"1.50 -42 hi\""),
            "{}",
            d.params[0].value
        );
        assert_eq!(d.ret.value, "11");
        assert_eq!(d.params[4].name, "arg5");
    }
}
