//! The child: `dlli --call`, the request on stdin. It loads the module, lays
//! out the blocks, makes the one call and reports back over the pipe. Its
//! stdout and stderr belong to the module.

use std::ffi::{CString, c_void};
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;

use windows_sys::Win32::Foundation::{
    GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, SetLastError,
};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING, WriteFile};
use windows_sys::Win32::System::Diagnostics::Debug::{
    EXCEPTION_POINTERS, ReadProcessMemory, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX,
    SEM_NOOPENFILEERRORBOX, SetErrorMode, SetUnhandledExceptionFilter,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW, GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH,
    LoadLibraryExW,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc, VirtualProtect,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

use super::thunk;
use super::wire::{
    Abi, At, Export, Fetch, Fetched, Follow, Message, Regs, Reply, Request, Slot, Stage,
};

const PAGE: usize = 4096;

/// The reply pipe, for the exception filter too.
static PIPE: AtomicIsize = AtomicIsize::new(0);

fn send(r: Reply) {
    put(&Message::End(r));
}

fn put(m: &Message) {
    let h = PIPE.load(Ordering::SeqCst);
    if h == 0 {
        return;
    }
    let Ok(mut line) = serde_json::to_string(m) else {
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

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

fn fail(stage: Stage, code: u32, message: impl Into<String>) -> i32 {
    send(Reply::Failed {
        stage,
        code,
        message: message.into(),
    });
    1
}

pub fn child_main() -> i32 {
    let mut text = String::new();
    if std::io::stdin().read_to_string(&mut text).is_err() {
        return 2;
    }
    let req: Request = match serde_json::from_str(&text) {
        Ok(r) => r,
        Err(_) => return 2,
    };
    let pipe = wide(std::ffi::OsStr::new(&req.pipe));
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
        send(Reply::Failed {
            stage: Stage::Request,
            code: 0,
            message: format!("dlli's helper failed: {info}"),
        });
    }));
    if req.plan.ptr as usize != size_of::<usize>() {
        return fail(
            Stage::Request,
            0,
            format!(
                "this helper is {}-bit but the call was laid out for {}-bit",
                (usize::BITS as usize),
                req.plan.ptr * 8
            ),
        );
    }

    // SAFETY: process-wide settings for a process that exists for this one call.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        SetUnhandledExceptionFilter(Some(crashed));
    }

    let path = wide(crate::pe::deps::native(&req.module).as_os_str());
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
        return fail(Stage::Load, code, super::error_text(code));
    }
    put(&Message::Loaded);

    // SAFETY: the module is loaded; the name is NUL-terminated or an ordinal.
    let f = match &req.export {
        Export::Name(n) => {
            let Ok(c) = CString::new(n.as_bytes()) else {
                return fail(Stage::Lookup, 0, "the export's name has a NUL in it");
            };
            unsafe { GetProcAddress(module, c.as_ptr().cast()) }
        }
        Export::Ordinal(o) => unsafe { GetProcAddress(module, *o as usize as *const u8) },
    };
    let Some(f) = f else {
        let code = unsafe { GetLastError() };
        return fail(Stage::Lookup, code, super::error_text(code));
    };
    let f = f as usize;

    let plan = &req.plan;
    let mut addrs = Vec::with_capacity(plan.blocks.len());
    for b in &plan.blocks {
        match alloc(b.bytes.len(), b.align as usize) {
            Some(p) => {
                // SAFETY: `alloc` gave us at least this many writable bytes.
                unsafe { std::ptr::copy_nonoverlapping(b.bytes.as_ptr(), p, b.bytes.len()) };
                addrs.push(p as usize);
            }
            None => return fail(Stage::Request, 0, "out of memory for the arguments"),
        }
    }
    let ptr = size_of::<usize>();
    for x in &plan.fixups {
        let (Some(b), Some(&base), Some(&target)) = (
            plan.blocks.get(x.block),
            addrs.get(x.block),
            addrs.get(x.target),
        ) else {
            return fail(Stage::Request, 0, "a fixup names a block that isn't there");
        };
        if x.offset as usize + ptr > b.bytes.len() {
            return fail(Stage::Request, 0, "a fixup is outside its block");
        }
        let v = target + x.add as usize;
        // SAFETY: checked against the block's length just above.
        unsafe {
            std::ptr::write_unaligned((base + x.offset as usize) as *mut usize, v);
        }
    }
    let slot = |s: &Slot| -> u64 {
        match *s {
            Slot::Word(w) => w,
            Slot::Addr { block, add } => addrs
                .get(block)
                .map(|a| (*a + add as usize) as u64)
                .unwrap_or(0),
        }
    };

    let t0 = Instant::now();
    let (raw, last_error) = match &plan.abi {
        #[cfg(target_arch = "x86_64")]
        Abi::X64 { slots } => {
            let words: Vec<u64> = slots.iter().map(slot).collect();
            // SAFETY: this is the point of the whole exercise.
            unsafe {
                SetLastError(0);
                let raw = thunk::call(f, &words);
                (raw, GetLastError())
            }
        }
        #[cfg(target_arch = "x86")]
        Abi::X86 {
            stack,
            ecx,
            edx,
            float_ret,
        } => {
            let words: Vec<u32> = stack.iter().map(|s| slot(s) as u32).collect();
            let ecx = ecx.as_ref().map(|s| slot(s) as u32).unwrap_or(0);
            let edx = edx.as_ref().map(|s| slot(s) as u32).unwrap_or(0);
            // SAFETY: this is the point of the whole exercise.
            unsafe {
                SetLastError(0);
                let raw = thunk::call(f, &words, ecx, edx, *float_ret);
                (raw, GetLastError())
            }
        }
        #[allow(unreachable_patterns)]
        _ => {
            return fail(
                Stage::Request,
                0,
                "the call was laid out for another architecture",
            );
        }
    };
    let micros = t0.elapsed().as_micros() as u64;

    let blocks: Vec<Vec<u8>> = plan
        .blocks
        .iter()
        .zip(&addrs)
        .map(|(b, &a)| read(a as u64, b.bytes.len()).unwrap_or_default())
        .collect();
    let ret = if ptr == 4 {
        raw.ret & 0xFFFF_FFFF
    } else {
        raw.ret
    };
    let follows = plan
        .follows
        .iter()
        .map(|fl| follow(fl, ret, &blocks, None))
        .collect();
    send(Reply::Done {
        regs: Regs {
            ret: raw.ret,
            float: raw.float,
            popped: raw.popped,
        },
        last_error,
        micros,
        addrs: addrs.iter().map(|&a| a as u64).collect(),
        blocks,
        follows,
    });
    // A normal exit, so the module's CRT flushes what it printed.
    0
}

/// `len` bytes (aligned to `align`) that end right where a guard page
/// begins, so writing past the end faults at once.
fn alloc(len: usize, align: usize) -> Option<*mut u8> {
    let align = align.clamp(1, PAGE).next_power_of_two();
    let span = len.div_ceil(align) * align;
    let pages = span.div_ceil(PAGE).max(1);
    // SAFETY: a fresh allocation; we only touch what we allocated.
    unsafe {
        let base = VirtualAlloc(
            std::ptr::null(),
            (pages + 1) * PAGE,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut u8;
        if base.is_null() {
            return None;
        }
        let mut old = 0;
        VirtualProtect(
            base.add(pages * PAGE) as *const c_void,
            PAGE,
            PAGE_NOACCESS,
            &mut old,
        );
        Some(base.add(pages * PAGE - span))
    }
}

/// Reads our own memory without faulting.
fn read(addr: u64, len: usize) -> Option<Vec<u8>> {
    if addr == 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: ReadProcessMemory checks the source; the buffer is ours.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            addr as usize as *const c_void,
            buf.as_mut_ptr().cast(),
            len,
            &mut got,
        )
    };
    (ok != 0 && got == len).then_some(buf)
}

/// A NUL-terminated string of `unit`-byte characters, at most `max` bytes,
/// read a page at a time so one unreadable page doesn't lose the rest.
fn read_str(addr: u64, unit: usize, max: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut at = addr;
    while out.len() < max {
        let to_page = PAGE - (at as usize % PAGE);
        let n = to_page.min(max - out.len()).max(unit);
        let chunk = match read(at, n) {
            Some(c) => c,
            None if out.is_empty() => return None,
            None => break,
        };
        for c in chunk.chunks(unit) {
            if c.len() < unit || c.iter().all(|&b| b == 0) {
                return Some(out);
            }
            out.extend_from_slice(c);
        }
        at += n as u64;
    }
    Some(out)
}

fn follow(f: &Follow, ret: u64, blocks: &[Vec<u8>], parent: Option<&[u8]>) -> Fetched {
    let ptr = size_of::<usize>();
    let word = |b: &[u8], off: u32| -> u64 {
        let off = off as usize;
        b.get(off..off + ptr)
            .map(|s| {
                let mut w = [0u8; 8];
                w[..ptr].copy_from_slice(s);
                u64::from_le_bytes(w)
            })
            .unwrap_or(0)
    };
    let addr = match f.at {
        At::Ret => ret,
        At::Block { block, offset } => blocks.get(block).map(|b| word(b, offset)).unwrap_or(0),
        At::Parent { offset } => parent.map(|p| word(p, offset)).unwrap_or(0),
    };
    let bytes = if addr == 0 {
        None
    } else {
        match f.fetch {
            Fetch::Bytes(n) => read(addr, n as usize),
            Fetch::Str8(max) => read_str(addr, 1, max as usize),
            Fetch::Str16(max) => read_str(addr, 2, max as usize),
        }
    };
    let then = match &bytes {
        Some(b) => f
            .then
            .iter()
            .map(|c| follow(c, ret, blocks, Some(b)))
            .collect(),
        None => Vec::new(),
    };
    Fetched { addr, bytes, then }
}

/// The module a code address is in: (file name, offset).
pub(crate) fn module_of(addr: u64) -> Option<(String, u64)> {
    let mut h = std::ptr::null_mut();
    // SAFETY: FROM_ADDRESS takes any address; the buffer is ours.
    unsafe {
        if GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            addr as usize as *const u16,
            &mut h,
        ) == 0
        {
            return None;
        }
        let mut buf = [0u16; 520];
        let n = GetModuleFileNameW(h, buf.as_mut_ptr(), buf.len() as u32) as usize;
        let path = String::from_utf16_lossy(&buf[..n]);
        let name = path.rsplit('\\').next().unwrap_or(&path).to_owned();
        Some((name, addr - h as u64))
    }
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
        send(Reply::Crashed {
            code,
            addr,
            module: module_of(addr),
            access,
        });
        TerminateProcess(GetCurrentProcess(), code);
    }
    1
}
