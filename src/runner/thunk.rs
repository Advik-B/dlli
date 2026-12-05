//! Calls a function pointer with arguments only known at run time.
//!
//! Win64 has one convention and it is positional: argument i goes in the i-th
//! of rcx/rdx/r8/r9 if it is an integer and the i-th of xmm0..3 if it is a
//! float, then on the stack above 32 bytes of shadow space. Loading every
//! one of the first four slots into both registers covers any mix, and
//! varargs too. Results come back in rax or xmm0; we keep both.
//!
//! x86 has several conventions, but they all push words on the stack; fastcall
//! and thiscall put the first ones in ecx/edx. The thunk keeps its own esp,
//! so it doesn't matter whether the callee pops its arguments (stdcall) or
//! not (cdecl), and the difference tells us which it did.
//!
//! The x64 thunk carries unwind info, so an exception in the callee can be
//! dispatched through it to the unhandled-exception filter.

/// What came back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Raw {
    pub ret: u64,
    pub float: u64,
    pub popped: Option<u32>,
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod imp {
    use super::Raw;

    std::arch::global_asm!(
        ".globl dlli_call64",
        ".def dlli_call64",
        ".scl 2",
        ".type 32",
        ".endef",
        ".seh_proc dlli_call64",
        "dlli_call64:",
        // rcx = fn, rdx = args, r8 = n (at least 4), r9 = out
        "push rbp",
        ".seh_pushreg rbp",
        "push rbx",
        ".seh_pushreg rbx",
        "push rsi",
        ".seh_pushreg rsi",
        "push rdi",
        ".seh_pushreg rdi",
        "sub rsp, 8",
        ".seh_stackalloc 8",
        "mov rbp, rsp",
        ".seh_setframe rbp, 0",
        ".seh_endprologue",
        "mov rbx, r9",
        "mov r10, rcx",
        "mov rsi, rdx",
        "mov rdi, r8",
        // n * 8 bytes (the first 32 are the shadow space), 16-aligned
        "lea rax, [rdi*8 + 15]",
        "and rax, -16",
        "sub rsp, rax",
        "mov rcx, 4",
        ".Ldlli64_copy:",
        "cmp rcx, rdi",
        "jae .Ldlli64_regs",
        "mov rax, [rsi + rcx*8]",
        "mov [rsp + rcx*8], rax",
        "inc rcx",
        "jmp .Ldlli64_copy",
        ".Ldlli64_regs:",
        "mov rcx, [rsi]",
        "mov rdx, [rsi + 8]",
        "mov r8, [rsi + 16]",
        "mov r9, [rsi + 24]",
        "movq xmm0, rcx",
        "movq xmm1, rdx",
        "movq xmm2, r8",
        "movq xmm3, r9",
        "call r10",
        "mov [rbx], rax",
        "movq [rbx + 8], xmm0",
        "lea rsp, [rbp + 8]",
        "pop rdi",
        "pop rsi",
        "pop rbx",
        "pop rbp",
        "ret",
        ".seh_endproc",
    );

    unsafe extern "C" {
        fn dlli_call64(f: usize, args: *const u64, n: usize, out: *mut [u64; 2]);
    }

    /// Calls `f` with `slots` (the Win64 positional slots).
    ///
    /// # Safety
    /// `f` must be callable with these arguments; anything can happen otherwise.
    pub unsafe fn call(f: usize, slots: &[u64]) -> Raw {
        let mut args = slots.to_vec();
        args.resize(args.len().max(4), 0);
        let mut out = [0u64; 2];
        unsafe { dlli_call64(f, args.as_ptr(), args.len(), &mut out) };
        Raw {
            ret: out[0],
            float: out[1],
            popped: None,
        }
    }
}

#[cfg(all(windows, target_arch = "x86"))]
mod imp {
    use super::Raw;

    std::arch::global_asm!(
        ".globl _dlli_call32",
        "_dlli_call32:",
        // cdecl: [ebp+8] fn, +12 words, +16 n, +20 ecx, +24 edx, +28 out, +32 float_ret
        "push ebp",
        "mov ebp, esp",
        "push ebx",
        "push esi",
        "push edi",
        "mov edi, esp",
        "mov esi, [ebp + 12]",
        "mov ecx, [ebp + 16]",
        "lea eax, [ecx*4]",
        "sub esp, eax",
        "and esp, -16",
        "xor edx, edx",
        ".Ldlli32_copy:",
        "cmp edx, ecx",
        "jae .Ldlli32_go",
        "mov eax, [esi + edx*4]",
        "mov [esp + edx*4], eax",
        "inc edx",
        "jmp .Ldlli32_copy",
        ".Ldlli32_go:",
        "mov eax, [ebp + 8]",
        "mov ecx, [ebp + 20]",
        "mov edx, [ebp + 24]",
        "mov ebx, esp",
        "call eax",
        "mov ecx, [ebp + 28]",
        "mov [ecx], eax",
        "mov [ecx + 4], edx",
        "mov eax, esp",
        "sub eax, ebx",
        "mov [ecx + 8], eax",
        "cmp dword ptr [ebp + 32], 0",
        "je .Ldlli32_done",
        "fstp qword ptr [ecx + 12]",
        ".Ldlli32_done:",
        "mov esp, edi",
        "pop edi",
        "pop esi",
        "pop ebx",
        "pop ebp",
        "ret",
    );

    #[repr(C)]
    struct Out {
        eax: u32,
        edx: u32,
        popped: u32,
        st0: [u8; 8],
    }

    unsafe extern "C" {
        fn dlli_call32(
            f: usize,
            words: *const u32,
            n: usize,
            ecx: u32,
            edx: u32,
            out: *mut Out,
            float_ret: u32,
        );
    }

    /// Calls `f` with `stack` (word 0 at [esp]) and ecx/edx.
    ///
    /// # Safety
    /// `f` must be callable with these arguments; anything can happen otherwise.
    pub unsafe fn call(f: usize, stack: &[u32], ecx: u32, edx: u32, float_ret: bool) -> Raw {
        let mut out = Out {
            eax: 0,
            edx: 0,
            popped: 0,
            st0: [0; 8],
        };
        unsafe {
            dlli_call32(
                f,
                stack.as_ptr(),
                stack.len(),
                ecx,
                edx,
                &mut out,
                float_ret as u32,
            )
        };
        Raw {
            ret: out.eax as u64 | (out.edx as u64) << 32,
            float: u64::from_le_bytes(out.st0),
            popped: Some(out.popped),
        }
    }
}

#[cfg(windows)]
pub use imp::call;

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use super::call;

    extern "system" fn add3(a: i32, b: i64, c: u8) -> i64 {
        a as i64 + b + c as i64
    }

    extern "system" fn mixed(a: f64, b: i32, c: f32, d: i64, e: f64, f: i32) -> f64 {
        a + b as f64 + c as f64 + d as f64 + e + f as f64
    }

    extern "system" fn many(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64, g: u64) -> u64 {
        a + 10 * b + 100 * c + 1000 * d + 10000 * e + 100000 * f + 1000000 * g
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Three {
        a: i32,
        b: i32,
        c: i32,
    }

    // 8 bytes go by value in a register; 12 go by pointer to a copy.
    extern "system" fn by_value(p: Point, t: Three) -> i32 {
        p.x * 1000 + p.y * 100 + t.a + t.b + t.c
    }

    // More than 8 bytes come back through a hidden pointer in rcx.
    extern "system" fn ret_big(a: i32) -> Three {
        Three {
            a,
            b: a * 2,
            c: a * 3,
        }
    }

    fn addr<T>(f: T) -> usize
    where
        T: Copy,
    {
        assert_eq!(size_of::<T>(), size_of::<usize>());
        unsafe { std::mem::transmute_copy(&f) }
    }

    #[test]
    fn integers() {
        let f = addr(add3 as extern "system" fn(i32, i64, u8) -> i64);
        let r = unsafe { call(f, &[(-5i32) as u32 as u64, 1 << 40, 7]) };
        // A 32-bit argument's upper half is undefined: the callee reads ecx.
        assert_eq!(r.ret as i64, -5 + (1 << 40) + 7);
    }

    #[test]
    fn floats_mixed_with_integers() {
        let f = addr(mixed as extern "system" fn(f64, i32, f32, i64, f64, i32) -> f64);
        let slots = [
            1.5f64.to_bits(),
            2,
            (0.25f32).to_bits() as u64,
            4,
            8.0f64.to_bits(),
            16,
        ];
        let r = unsafe { call(f, &slots) };
        assert_eq!(f64::from_bits(r.float), 1.5 + 2.0 + 0.25 + 4.0 + 8.0 + 16.0);
    }

    #[test]
    fn stack_arguments() {
        let f = addr(many as extern "system" fn(u64, u64, u64, u64, u64, u64, u64) -> u64);
        let r = unsafe { call(f, &[1, 2, 3, 4, 5, 6, 7]) };
        assert_eq!(r.ret, 7654321);
    }

    #[test]
    fn structs_by_value_and_returned() {
        let f = addr(by_value as extern "system" fn(Point, Three) -> i32);
        let p = 3u64 | (4u64 << 32);
        let t = Three { a: 1, b: 2, c: 3 };
        let r = unsafe { call(f, &[p, &t as *const Three as u64]) };
        assert_eq!(r.ret as i32, 3406);

        let f = addr(ret_big as extern "system" fn(i32) -> Three);
        let mut out = Three { a: 0, b: 0, c: 0 };
        let r = unsafe { call(f, &[&mut out as *mut Three as u64, 5]) };
        assert_eq!((out.a, out.b, out.c), (5, 10, 15));
        assert_eq!(r.ret, &out as *const Three as u64);
    }
}

#[cfg(all(test, windows, target_arch = "x86"))]
mod tests32 {
    use super::call;

    extern "stdcall" fn std3(a: i32, b: i32, c: i32) -> i32 {
        a * 100 + b * 10 + c
    }

    extern "cdecl" fn cdecl3(a: i32, b: i32, c: i32) -> i32 {
        a * 100 + b * 10 + c
    }

    extern "fastcall" fn fast3(a: i32, b: i32, c: i32) -> i32 {
        a * 100 + b * 10 + c
    }

    extern "thiscall" fn this1(this: *const i32, a: i32) -> i32 {
        unsafe { *this + a }
    }

    extern "cdecl" fn wide(a: i64) -> i64 {
        a * 3
    }

    extern "cdecl" fn half(x: f64) -> f64 {
        x / 2.0
    }

    fn addr<T: Copy>(f: T) -> usize {
        assert_eq!(size_of::<T>(), size_of::<usize>());
        unsafe { std::mem::transmute_copy(&f) }
    }

    #[test]
    fn conventions_and_what_the_callee_pops() {
        let r = unsafe {
            call(
                addr(std3 as extern "stdcall" fn(i32, i32, i32) -> i32),
                &[1, 2, 3],
                0,
                0,
                false,
            )
        };
        assert_eq!((r.ret as u32 as i32, r.popped), (123, Some(12)));
        let r = unsafe {
            call(
                addr(cdecl3 as extern "cdecl" fn(i32, i32, i32) -> i32),
                &[1, 2, 3],
                0,
                0,
                false,
            )
        };
        assert_eq!((r.ret as u32 as i32, r.popped), (123, Some(0)));
        let r = unsafe {
            call(
                addr(fast3 as extern "fastcall" fn(i32, i32, i32) -> i32),
                &[3],
                1,
                2,
                false,
            )
        };
        assert_eq!((r.ret as u32 as i32, r.popped), (123, Some(4)));
        let n = 40i32;
        let r = unsafe {
            call(
                addr(this1 as extern "thiscall" fn(*const i32, i32) -> i32),
                &[2],
                &n as *const i32 as u32,
                0,
                false,
            )
        };
        assert_eq!((r.ret as u32 as i32, r.popped), (42, Some(4)));
    }

    #[test]
    fn wide_and_floating_returns() {
        let v = 0x1_0000_0001i64;
        let r = unsafe {
            call(
                addr(wide as extern "cdecl" fn(i64) -> i64),
                &[v as u32, (v >> 32) as u32],
                0,
                0,
                false,
            )
        };
        assert_eq!(r.ret as i64, v * 3);
        let b = 5.0f64.to_bits();
        let r = unsafe {
            call(
                addr(half as extern "cdecl" fn(f64) -> f64),
                &[b as u32, (b >> 32) as u32],
                0,
                0,
                true,
            )
        };
        assert_eq!(f64::from_bits(r.float), 2.5);
    }
}
