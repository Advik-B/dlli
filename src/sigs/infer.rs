//! What an export takes and returns, read from its machine code: for a DLL
//! nothing else describes. It reads what the calling convention can tell
//! apart: how many parameters, each an integer or a float, and whether it
//! returns an integer, a float or nothing. Integer or pointer, and which
//! struct, it can't tell.
//!
//! Each export is walked from its entry, along every branch and through tail
//! jumps, for a few hundred instructions. On x64 a parameter is a register
//! read before anything writes it (rcx, rdx, r8, r9; xmm0 to xmm3 for
//! floats; the slot gives the position) or a read of the caller's stack above
//! the home area. The return is whatever last wrote rax or xmm0 on the way to
//! each `ret`. On x86, `ret N` gives stdcall's bytes, and reads above the
//! return address give cdecl's.
//!
//! Exports that are `jmp [slot]` into a table the DLL fills itself (SDL's
//! dynamic API) are read through the table: the code that fills it says
//! which function each slot gets.

use std::collections::{HashMap, HashSet};

use iced_x86::{
    Decoder, DecoderOptions, FlowControl, Instruction, InstructionInfoFactory, MemorySize,
    Mnemonic, OpAccess, OpKind, Register, UsedMemory, UsedRegister,
};

use crate::ctype::Conv;
use crate::pe::PeDoc;

/// One parameter or a return, as the convention passes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Int32,
    /// Pointer-sized on x64, or a 64-bit integer.
    Int64,
    Float,
    Double,
}

impl Kind {
    pub fn is_float(self) -> bool {
        matches!(self, Kind::Float | Kind::Double)
    }
}

/// What an export takes and returns.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub params: Vec<Kind>,
    /// None when it returns nothing.
    pub ret: Option<Kind>,
    pub variadic: bool,
    pub conv: Conv,
}

/// Instructions walked from each export, most.
const BUDGET: usize = 600;
/// Instructions walked in a function an export calls, most.
const CALL_BUDGET: usize = 300;
/// How deep calls are followed.
const CALL_DEPTH: u8 = 2;
/// Imports that never return: a path that calls one ends there.
const NO_RETURN: [&str; 14] = [
    "ExitProcess",
    "ExitThread",
    "TerminateProcess",
    "FreeLibraryAndExitThread",
    "RaiseFailFastException",
    "RtlExitUserThread",
    "RtlExitUserProcess",
    "RtlRaiseStatus",
    "abort",
    "exit",
    "_exit",
    "_invalid_parameter_noinfo_noreturn",
    "_CxxThrowException",
    "longjmp",
];

/// Parameters on the stack, most.
const MAX_STACK: i64 = 16;

/// The shape of every export the code says something about, by RVA.
pub fn infer(doc: &PeDoc) -> HashMap<u32, Shape> {
    let Some(img) = Image::of(doc) else {
        return HashMap::new();
    };
    let rvas: Vec<u32> = doc.exports.iter().filter_map(|e| e.rva).collect();
    let mut a = Analyzer::new(&img);
    a.find_tables(&rvas);
    let mut out = HashMap::new();
    for rva in rvas {
        if out.contains_key(&rva) || !img.is_code(rva) {
            continue;
        }
        if let Some(s) = a.shape(rva) {
            out.insert(rva, s);
        }
    }
    out
}

/// The parts of a PE file the walk reads.
pub struct Image<'a> {
    base: u64,
    /// 64 or 32.
    bits: u32,
    chunks: Vec<Chunk<'a>>,
    /// IAT slots: a jump through one leaves the image.
    imports: HashSet<u32>,
    /// The IAT slots of imports that never return (`ExitProcess`).
    no_return: HashSet<u32>,
    /// Where functions start (x64's .pdata, the exports): a jump to one is
    /// a tail call.
    starts: HashSet<u32>,
    /// Control Flow Guard's pointers: a call through one is any indirect
    /// call, not one through a function pointer of the library's.
    cfg: HashSet<u32>,
}

struct Chunk<'a> {
    rva: u32,
    /// In memory, which may run past `bytes` (data left zero).
    size: u32,
    bytes: &'a [u8],
    exec: bool,
    writable: bool,
}

impl<'a> Image<'a> {
    /// None for anything but x64 and x86 code, and for hybrid files, whose
    /// exports may be ARM64.
    pub fn of(doc: &'a PeDoc) -> Option<Self> {
        let bits = match doc.machine {
            0x8664 => 64,
            0x014c => 32,
            _ => return None,
        };
        if doc.hybrid.is_some() {
            return None;
        }
        let mut chunks = Vec::new();
        for s in &doc.sections {
            let start = s.raw_offset as usize;
            let len = if s.vsize == 0 {
                s.raw_size
            } else {
                s.raw_size.min(s.vsize)
            } as usize;
            let end = start.saturating_add(len).min(doc.bytes.len()).max(start);
            if start > doc.bytes.len() {
                continue;
            }
            chunks.push(Chunk {
                rva: s.va,
                size: s.vsize.max(s.raw_size),
                bytes: &doc.bytes[start..end],
                exec: s.executable(),
                writable: s.writable(),
            });
        }
        let imports = doc
            .imports
            .iter()
            .flat_map(|m| m.functions.iter().map(|f| f.iat_rva))
            .collect();
        let no_return = doc
            .imports
            .iter()
            .flat_map(|m| &m.functions)
            .filter(|f| f.name.as_deref().is_some_and(|n| NO_RETURN.contains(&n)))
            .map(|f| f.iat_rva)
            .collect();
        let mut img = Self {
            base: doc.image_base,
            bits,
            chunks,
            imports,
            no_return,
            starts: doc.exports.iter().filter_map(|e| e.rva).collect(),
            cfg: doc.cfg_slots.iter().copied().collect(),
        };
        if bits == 64
            && let Some(d) = doc.data_dirs.iter().find(|d| d.index == 3)
        {
            img.read_pdata(d.rva, d.size);
        }
        Some(img)
    }

    /// The functions x64's exception directory lists, but for the parts of
    /// one that continue another (chained unwind info).
    fn read_pdata(&mut self, rva: u32, size: u32) {
        let Some(b) = self.bytes(rva) else { return };
        let b = &b[..b.len().min(size as usize)];
        let mut starts = Vec::new();
        for e in b.as_chunks::<12>().0 {
            let begin = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
            let unwind = u32::from_le_bytes([e[8], e[9], e[10], e[11]]);
            // UNW_FLAG_CHAININFO
            let chained = self
                .bytes(unwind)
                .and_then(|u| u.first())
                .is_some_and(|f| (f >> 3) & 4 != 0);
            if !chained {
                starts.push(begin);
            }
        }
        self.starts.extend(starts);
    }

    #[cfg(test)]
    fn new(bits: u32, base: u64) -> Self {
        Self {
            base,
            bits,
            chunks: Vec::new(),
            imports: HashSet::new(),
            no_return: HashSet::new(),
            starts: HashSet::new(),
            cfg: HashSet::new(),
        }
    }

    fn chunk(&self, rva: u32) -> Option<&Chunk<'a>> {
        self.chunks
            .iter()
            .find(|c| rva >= c.rva && ((rva - c.rva) as usize) < c.bytes.len())
    }

    /// The bytes from `rva` to the end of its section.
    fn bytes(&self, rva: u32) -> Option<&'a [u8]> {
        let c = self.chunk(rva)?;
        Some(&c.bytes[(rva - c.rva) as usize..])
    }

    /// The section `rva` is in, counting what's left zero past its bytes.
    fn section(&self, rva: u32) -> Option<&Chunk<'a>> {
        self.chunks
            .iter()
            .find(|c| rva >= c.rva && rva - c.rva < c.size)
    }

    fn is_code(&self, rva: u32) -> bool {
        self.chunk(rva).is_some_and(|c| c.exec)
    }

    fn is_data(&self, rva: u32) -> bool {
        self.section(rva).is_some_and(|c| c.writable && !c.exec)
    }

    fn rva(&self, va: u64) -> Option<u32> {
        u32::try_from(va.checked_sub(self.base)?).ok()
    }

    /// A pointer stored at `rva`, as an RVA.
    fn pointer(&self, rva: u32) -> Option<u32> {
        let b = self.bytes(rva)?;
        let va = if self.bits == 64 {
            u64::from_le_bytes(b.get(..8)?.try_into().ok()?)
        } else {
            u64::from(u32::from_le_bytes(b.get(..4)?.try_into().ok()?))
        };
        self.rva(va)
    }
}

/// Bits of the registers the walk keeps track of.
const ARG_GP: [Register; 4] = [Register::RCX, Register::RDX, Register::R8, Register::R9];
/// rcx, rdx, r8, r9: bits 0 to 3; xmm0 to xmm3: bits 4 to 7; rax: bit 8.
const RAX: u16 = 1 << 8;
const XMM0: u16 = 1 << 4;
/// What a call may leave anything in.
const VOLATILE: u16 = 0x1ff;

/// The bit of a register the walk tracks, by its full register.
fn bit(r: Register) -> Option<u16> {
    if r.is_xmm() || r.is_ymm() || r.is_zmm() {
        let n = r.number();
        return (n < 4).then(|| XMM0 << n);
    }
    if !r.is_gpr() {
        return None;
    }
    match r.full_register() {
        Register::RCX => Some(1),
        Register::RDX => Some(2),
        Register::R8 => Some(4),
        Register::R9 => Some(8),
        Register::RAX => Some(RAX),
        _ => None,
    }
}

/// What last wrote rax or xmm0 on the way to a `ret`, as a set.
mod w {
    /// Nothing since the entry, or a call to a function that returns
    /// nothing: whatever's there isn't a result.
    pub const GARBAGE: u16 = 1;
    pub const INT32: u16 = 2;
    pub const INT64: u16 = 4;
    pub const FLOAT: u16 = 8;
    pub const DOUBLE: u16 = 16;
    /// A call to something outside, whose result isn't known.
    pub const UNKNOWN: u16 = 32;
    /// What a call returned, left as it was.
    pub const CALL_INT32: u16 = 64;
    pub const CALL_INT64: u16 = 128;
    /// What a call returned, looked at since (`test eax, eax`, `[rax]`):
    /// likelier a value used than one handed on.
    pub const USED: u16 = 256;
    /// As it was at the entry: written by nothing on the way.
    pub const ENTRY: u16 = 512;
    /// The first parameter, rcx, as it came: the hidden pointer to a struct
    /// returned by value, which the function hands back.
    pub const ARG0: u16 = 1024;
    /// xmm0 compared since it was written (`comiss xmm0, ...`): a float
    /// looked at for a branch, less likely the result.
    pub const COMPARED: u16 = 2048;
    /// What a call through a function pointer kept in data returned
    /// (GLFW's platform table, GL's entry points, a callback): C libraries
    /// call these to do things more than to ask for values.
    pub const PTR: u16 = 4096;
    /// What a call's result can be.
    pub const FROM_CALL: u16 = UNKNOWN | CALL_INT32 | CALL_INT64 | PTR;
    /// Not a result.
    pub const NOT: u16 = GARBAGE | ENTRY;
}

/// rax's bits for a call that returns `ret`.
fn call_rax(ret: Ret) -> u16 {
    match ret {
        Ret::Void => w::GARBAGE,
        Ret::Is(k) if k.is_float() => w::GARBAGE,
        Ret::Is(Kind::Int32) => w::CALL_INT32,
        Ret::Is(_) => w::CALL_INT64,
        Ret::Unknown => w::UNKNOWN,
    }
}

/// xmm0's bits for a call that returns `ret`.
fn call_xmm0(ret: Ret) -> u16 {
    match ret {
        Ret::Is(k) if k.is_float() => kind_bit(k),
        Ret::Unknown => w::UNKNOWN,
        _ => w::GARBAGE,
    }
}

fn kind_bit(k: Kind) -> u16 {
    match k {
        Kind::Int32 => w::INT32,
        Kind::Int64 => w::INT64,
        Kind::Float => w::FLOAT,
        Kind::Double => w::DOUBLE,
    }
}

/// Where a path has got to.
#[derive(Clone, Debug, PartialEq)]
struct State {
    /// Bits written on every path here.
    written: u16,
    /// Bytes below the entry's stack pointer, while known.
    depth: Option<i64>,
    /// Registers that hold the stack pointer at a known depth: a frame.
    frames: Vec<(Register, i64)>,
    /// What may have last written rax, and xmm0, and which of them was
    /// written last ([`w`] sets, the last as INT64 for rax and FLOAT for xmm0).
    rax: u16,
    xmm0: u16,
    last: u16,
    /// Registers holding the image's base, for a switch's jump table.
    bases: Vec<Register>,
    /// Registers holding rcx as it came (`mov rbx, rcx`).
    arg0: Vec<Register>,
    /// Registers holding a function pointer read from data (a callback),
    /// and the slot it was read from.
    fptrs: Vec<(Register, u32)>,
    /// A jump table just read from (its RVA), and how many entries the
    /// last compare allows.
    table: Option<u32>,
    bound: Option<u32>,
}

impl State {
    fn entry() -> Self {
        Self {
            written: 0,
            depth: Some(0),
            frames: Vec::new(),
            rax: w::ENTRY,
            xmm0: w::ENTRY,
            last: 0,
            bases: Vec::new(),
            arg0: vec![Register::RCX],
            fptrs: Vec::new(),
            table: None,
            bound: None,
        }
    }

    /// `other` joined in; whether that changed anything.
    fn join(&mut self, other: &State) -> bool {
        let before = self.clone();
        self.written &= other.written;
        if self.depth != other.depth {
            self.depth = None;
        }
        self.frames.retain(|f| other.frames.contains(f));
        self.rax |= other.rax;
        self.xmm0 |= other.xmm0;
        self.last |= other.last;
        self.bases.retain(|r| other.bases.contains(r));
        self.arg0.retain(|r| other.arg0.contains(r));
        self.fptrs.retain(|r| other.fptrs.contains(r));
        if self.table != other.table {
            self.table = None;
        }
        if self.bound != other.bound {
            self.bound = None;
        }
        *self != before
    }

    /// The depth a frame register or the stack pointer says `base` is at.
    fn depth_of(&self, base: Register) -> Option<i64> {
        if base == Register::RSP || base == Register::ESP {
            return self.depth;
        }
        self.frames.iter().find(|f| f.0 == base).map(|f| f.1)
    }

    fn set_frame(&mut self, r: Register, depth: Option<i64>) {
        self.frames.retain(|f| f.0 != r);
        if let Some(d) = depth {
            self.frames.push((r, d));
        }
    }
}

/// What a walk found.
#[derive(Default)]
struct Walk {
    /// Each register bit's kind where it was read before being written.
    regs: [Option<Kind>; 8],
    /// Stack parameters by slot (above the home area on x64), by kind.
    stack: HashMap<u32, Kind>,
    /// At the `ret`s, joined.
    rax: u16,
    xmm0: u16,
    /// `ret`s where xmm0, or rax, was written last.
    last_float: usize,
    last_int: usize,
    /// Register bits whose kind is only a guess (a packed move of a float).
    weak: u8,
    rets: usize,
    /// `ret N`'s N.
    pops: Option<u16>,
    /// Home slots stored from their own register: bit k for slot k.
    spilled: u8,
    /// The home or stack slot whose address is taken (va_start).
    home_lea: Option<u32>,
    /// Every path was walked, within the budget.
    complete: bool,
    /// rax and xmm0 at its own `ret`s (not those of functions it jumps to).
    own_rax: u16,
    own_xmm0: u16,
}

impl Walk {
    /// How many fixed parameters, when it's variadic: va_start takes the
    /// address of the first home slot past them, and the registers from
    /// there were spilled to their home.
    fn variadic(&self) -> Option<usize> {
        let fixed = self.home_lea? as usize;
        let rest = (fixed.min(4)..4).fold(0u8, |m, k| m | 1 << k);
        (fixed >= 4 || (fixed >= 1 && self.spilled & rest == rest)).then_some(fixed)
    }

    fn read(&mut self, b: u16, k: Kind) {
        self.read_as(b, k, false);
    }

    /// A read of register bit `b` as `k`; `weak` when the instruction only
    /// hints at it, so a later read can say otherwise.
    fn read_as(&mut self, b: u16, k: Kind, weak: bool) {
        let i = b.trailing_zeros() as usize;
        if i >= 8 {
            return;
        }
        let was_weak = self.weak & (1 << i) != 0;
        match (self.regs[i], weak) {
            (None, _) => {
                self.regs[i] = Some(k);
                if weak {
                    self.weak |= 1 << i;
                }
            }
            (Some(_), true) => {}
            (Some(_), false) if was_weak => {
                self.regs[i] = Some(k);
                self.weak &= !(1 << i);
            }
            (old, false) => self.regs[i] = Some(widest(old, k)),
        }
    }

    /// At a `ret`, where `last` says which of rax and xmm0 was written last.
    fn last(&mut self, last: u16) {
        match last {
            w::FLOAT => self.last_float += 1,
            w::INT64 => self.last_int += 1,
            _ => {}
        }
    }
}

fn widest(old: Option<Kind>, new: Kind) -> Kind {
    match (old, new) {
        (Some(Kind::Int64), _) | (_, Kind::Int64) => Kind::Int64,
        (Some(o), _) if o.is_float() == new.is_float() => o,
        _ => new,
    }
}

/// What a call to a function does, for its caller.
#[derive(Clone, Copy)]
struct Summary {
    /// Register bits it reads as parameters, and their kinds.
    reads: [Option<Kind>; 8],
    ret: Ret,
    /// Bytes it pops (x86 stdcall).
    pops: Option<u16>,
    /// It leaves rax, and xmm0, as they were (`__security_check_cookie`).
    keeps_rax: bool,
    keeps_xmm0: bool,
    /// Walked to the end without a `ret`: it never returns (`abort`,
    /// `__report_gsfailure`).
    no_return: bool,
}

impl Summary {
    /// rax and xmm0 after it returns, and which was written last, from
    /// what they were before.
    fn after(&self, rax: u16, xmm0: u16, last: u16) -> (u16, u16, u16) {
        let float = matches!(self.ret, Ret::Is(k) if k.is_float());
        (
            if self.keeps_rax {
                rax
            } else {
                call_rax(self.ret)
            },
            if self.keeps_xmm0 {
                xmm0
            } else {
                call_xmm0(self.ret)
            },
            match (self.keeps_rax, self.keeps_xmm0) {
                (true, true) => last,
                _ if float => w::FLOAT,
                _ => w::INT64,
            },
        )
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ret {
    Void,
    Is(Kind),
    Unknown,
}

struct Decoded {
    ins: Instruction,
    regs: Vec<UsedRegister>,
    mems: Vec<UsedMemory>,
}

struct Analyzer<'a> {
    img: &'a Image<'a>,
    factory: InstructionInfoFactory,
    decoded: HashMap<u32, Option<usize>>,
    cache: Vec<Decoded>,
    /// Table slots, and the function each is filled with.
    slots: HashMap<u32, u32>,
    /// Calls' summaries; None while one is being worked out.
    summaries: HashMap<u32, Option<Summary>>,
}

impl<'a> Analyzer<'a> {
    fn new(img: &'a Image<'a>) -> Self {
        Self {
            img,
            factory: InstructionInfoFactory::new(),
            decoded: HashMap::new(),
            cache: Vec::new(),
            slots: HashMap::new(),
            summaries: HashMap::new(),
        }
    }

    fn decode(&mut self, rva: u32) -> Option<usize> {
        if let Some(&d) = self.decoded.get(&rva) {
            return d;
        }
        let d = self.decode_new(rva);
        self.decoded.insert(rva, d);
        d
    }

    fn decode_new(&mut self, rva: u32) -> Option<usize> {
        if !self.img.is_code(rva) {
            return None;
        }
        let bytes = self.img.bytes(rva)?;
        let ip = self.img.base.checked_add(u64::from(rva))?;
        let mut d = Decoder::with_ip(self.img.bits, bytes, ip, DecoderOptions::NONE);
        let ins = d.decode();
        if ins.is_invalid() {
            return None;
        }
        let info = self.factory.info(&ins);
        self.cache.push(Decoded {
            ins,
            regs: info.used_registers().to_vec(),
            mems: info.used_memory().to_vec(),
        });
        Some(self.cache.len() - 1)
    }

    /// The function a `jmp`/`call` through memory goes to, when it's a
    /// table slot the DLL fills. Some(None) when it's an import.
    fn through(&self, ins: &Instruction) -> Option<Option<u32>> {
        self.resolve(self.slot_of(ins)?)
    }

    /// What a pointer slot holds: Some(None) for an import, the function
    /// for one the code fills or the file holds, None when it can't tell.
    fn resolve(&self, slot: u32) -> Option<Option<u32>> {
        if self.img.imports.contains(&slot) {
            return Some(None);
        }
        // Filled by code, or else what the file has there.
        let t = self.slots.get(&slot).copied().or_else(|| {
            self.img
                .pointer(slot)
                .filter(|&t| self.img.is_data(slot) && self.img.is_code(t))
        })?;
        Some(Some(t))
    }

    /// Whether `ins` calls or jumps through a function pointer kept at a
    /// fixed place in data (not an import's, nor Control Flow Guard's).
    fn through_pointer(&self, ins: &Instruction) -> bool {
        self.slot_of(ins).is_some_and(|s| {
            self.img.is_data(s) && !self.img.imports.contains(&s) && !self.img.cfg.contains(&s)
        })
    }

    /// Whether `ins` is `mov r64, [slot]` from a pointer kept in data, as
    /// a callback is read before it's called.
    fn loads_pointer(&self, ins: &Instruction) -> Option<u32> {
        if !(ins.mnemonic() == Mnemonic::Mov
            && ins.op0_kind() == OpKind::Register
            && ins.op0_register().size() == 8
            && ins.op1_kind() == OpKind::Memory
            && ins.is_ip_rel_memory_operand())
        {
            return None;
        }
        self.img.rva(ins.ip_rel_memory_address()).filter(|&s| {
            self.img.is_data(s) && !self.img.imports.contains(&s) && !self.img.cfg.contains(&s)
        })
    }

    /// The slot `jmp [slot]` or `call [slot]` reads.
    fn slot_of(&self, ins: &Instruction) -> Option<u32> {
        if ins.op_count() != 1 || ins.op0_kind() != OpKind::Memory {
            return None;
        }
        if ins.is_ip_rel_memory_operand() {
            return self.img.rva(ins.ip_rel_memory_address());
        }
        if ins.memory_base() == Register::None && ins.memory_index() == Register::None {
            return self.img.rva(ins.memory_displacement64());
        }
        None
    }

    /// When enough exports are `jmp [slot]` into writable data, which
    /// function each slot is filled with: from code storing a function's
    /// address there, or else the slot's own value in the file.
    fn find_tables(&mut self, exports: &[u32]) {
        let mut thunks = Vec::new();
        for &rva in exports {
            let Some(i) = self.decode(rva) else { continue };
            let ins = self.cache[i].ins;
            if ins.mnemonic() != Mnemonic::Jmp {
                continue;
            }
            if let Some(slot) = self.slot_of(&ins)
                && self.img.is_data(slot)
                && !self.img.imports.contains(&slot)
            {
                thunks.push(slot);
            }
        }
        if thunks.len() < 8 {
            return;
        }
        // What a register holds: a function's address, or what it loaded
        // from the image (rva, bytes); and when.
        #[derive(Clone, Copy)]
        enum Held {
            /// An address in the image.
            Address(u32),
            /// What was loaded from one: (rva, bytes).
            Loaded(u32, u32),
            Imm(u64),
        }
        let mut found: HashMap<u32, u32> = HashMap::new();
        let ptr = if self.img.bits == 64 { 8 } else { 4 };
        for c in self.img.chunks.iter().filter(|c| c.exec) {
            let ip = self.img.base.saturating_add(u64::from(c.rva));
            let mut d = Decoder::with_ip(self.img.bits, c.bytes, ip, DecoderOptions::NONE);
            let mut held: HashMap<Register, (Held, usize)> = HashMap::new();
            let mut ins = Instruction::default();
            let mut n = 0usize;
            while d.can_decode() {
                d.decode_out(&mut ins);
                n += 1;
                if ins.is_invalid() {
                    continue;
                }
                let r0 = if ins.op0_kind() == OpKind::Register {
                    ins.op0_register()
                } else {
                    Register::None
                };
                let fixed = self.fixed_address(&ins);
                let moves = matches!(
                    ins.mnemonic(),
                    Mnemonic::Mov
                        | Mnemonic::Movups
                        | Mnemonic::Movaps
                        | Mnemonic::Movdqu
                        | Mnemonic::Movdqa
                        | Mnemonic::Vmovups
                        | Mnemonic::Vmovaps
                        | Mnemonic::Vmovdqu
                        | Mnemonic::Vmovdqa
                );
                let get = |held: &HashMap<Register, (Held, usize)>, r: Register| {
                    held.get(&r.full_register())
                        .filter(|(_, at)| n - at <= 12)
                        .map(|(h, _)| *h)
                };
                // A copy of pointers between two fixed places: memcpy(dst, src, n).
                if matches!(
                    ins.flow_control(),
                    FlowControl::Call | FlowControl::IndirectCall
                ) {
                    let args = if ptr == 8 {
                        (
                            get(&held, Register::RCX),
                            get(&held, Register::RDX),
                            get(&held, Register::R8),
                        )
                    } else {
                        (None, None, None)
                    };
                    if let (
                        Some(Held::Address(dst)),
                        Some(Held::Address(src)),
                        Some(Held::Imm(size)),
                    ) = args
                        && self.img.is_data(dst)
                        && size <= 0x1000
                    {
                        for off in (0..size as u32).step_by(ptr) {
                            if let Some(t) = self
                                .img
                                .pointer(src.saturating_add(off))
                                .filter(|&t| self.img.is_code(t))
                            {
                                found.entry(dst.saturating_add(off)).or_insert(t);
                            }
                        }
                    }
                    held.clear();
                    continue;
                }
                match (ins.mnemonic(), fixed) {
                    (Mnemonic::Lea, Some(t)) => {
                        held.insert(r0.full_register(), (Held::Address(t), n));
                        continue;
                    }
                    (Mnemonic::Mov, None)
                        if r0 != Register::None && ins.op1_kind() == OpKind::Register =>
                    {
                        match get(&held, ins.op1_register()) {
                            Some(h) => held.insert(r0.full_register(), (h, n)),
                            None => held.remove(&r0.full_register()),
                        };
                        continue;
                    }
                    (Mnemonic::Mov, None)
                        if r0 != Register::None
                            && matches!(
                                ins.op1_kind(),
                                OpKind::Immediate32 | OpKind::Immediate32to64 | OpKind::Immediate64
                            ) =>
                    {
                        held.insert(r0.full_register(), (Held::Imm(ins.immediate(1)), n));
                        continue;
                    }
                    // Conditional: may leave it as it was.
                    _ if ins.condition_code() != iced_x86::ConditionCode::None
                        && ins.flow_control() == FlowControl::Next
                        && r0.size() >= 2 =>
                    {
                        continue;
                    }
                    (_, Some(src)) if moves && r0 != Register::None => {
                        let size = ins.memory_size().size() as u32;
                        held.insert(r0.full_register(), (Held::Loaded(src, size), n));
                        continue;
                    }
                    (_, Some(slot)) if moves && self.img.is_data(slot) => {
                        let what = match ins.op1_kind() {
                            OpKind::Register => get(&held, ins.op1_register()),
                            OpKind::Immediate32 if ptr == 4 => self
                                .img
                                .rva(u64::from(ins.immediate32()))
                                .map(Held::Address),
                            _ => None,
                        };
                        match what {
                            Some(Held::Address(t)) if self.img.is_code(t) => {
                                found.entry(slot).or_insert(t);
                            }
                            Some(Held::Loaded(src, size)) => {
                                for off in (0..size).step_by(ptr) {
                                    if let Some(t) = self
                                        .img
                                        .pointer(src.saturating_add(off))
                                        .filter(|&t| self.img.is_code(t))
                                    {
                                        found.entry(slot.saturating_add(off)).or_insert(t);
                                    }
                                }
                            }
                            _ => {}
                        }
                        continue;
                    }
                    _ => {}
                }
                if r0 != Register::None {
                    held.remove(&r0.full_register());
                }
            }
        }
        self.slots = found;
    }

    /// The address a `[rip+X]` or `[X]` operand names, as an RVA.
    fn fixed_address(&self, ins: &Instruction) -> Option<u32> {
        if ins.is_ip_rel_memory_operand() {
            return self.img.rva(ins.ip_rel_memory_address());
        }
        let mem = (0..ins.op_count()).any(|k| ins.op_kind(k) == OpKind::Memory);
        if mem && ins.memory_base() == Register::None && ins.memory_index() == Register::None {
            return self.img.rva(ins.memory_displacement64());
        }
        None
    }

    /// An export's shape; None when its code says nothing.
    fn shape(&mut self, rva: u32) -> Option<Shape> {
        let walk = self.walk(rva, 0, BUDGET);
        let x64 = self.img.bits == 64;
        let ret = ret_of(&walk);
        let mut variadic = false;
        let mut params = Vec::new();
        if x64 {
            let mut slots: Vec<Option<Kind>> = (0..4)
                .map(|k| match (walk.regs[k], walk.regs[4 + k]) {
                    (Some(g), _) => Some(g),
                    (None, Some(f)) => Some(f),
                    (None, None) => None,
                })
                .collect();
            let high = walk.stack.keys().max().map(|&k| k as usize + 1);
            if let Some(h) = high {
                slots.resize(4 + h, None);
                for (&k, &kind) in &walk.stack {
                    slots[4 + k as usize] = Some(kind);
                }
            }
            let fixed = walk.variadic();
            if let Some(fixed) = fixed {
                variadic = true;
                slots.resize(fixed, None);
            }
            let used = fixed
                .unwrap_or_else(|| slots.iter().rposition(Option::is_some).map_or(0, |i| i + 1));
            params = slots[..used]
                .iter()
                .map(|k| k.unwrap_or(Kind::Int64))
                .collect();
        } else {
            let popped = walk.pops.map_or(0, |b| u32::from(b) / 4).min(64);
            let read = walk.stack.keys().max().map_or(0, |&k| k + 1);
            let mut k = 0;
            while k < popped.max(read) {
                let kind = walk.stack.get(&k).copied().unwrap_or(Kind::Int32);
                params.push(kind);
                k += if matches!(kind, Kind::Double | Kind::Int64) {
                    2
                } else {
                    1
                };
            }
        }
        if params.is_empty() && ret == Ret::Unknown {
            return None;
        }
        Some(Shape {
            params,
            ret: match ret {
                Ret::Void => None,
                Ret::Is(k) => Some(k),
                Ret::Unknown => Some(if x64 { Kind::Int64 } else { Kind::Int32 }),
            },
            variadic,
            conv: if !x64 && walk.pops.is_some_and(|p| p > 0) {
                Conv::Stdcall
            } else {
                Conv::Cdecl
            },
        })
    }

    /// What calling `rva` does, worked out once.
    fn summary(&mut self, rva: u32, level: u8) -> Option<Summary> {
        if let Some(s) = self.summaries.get(&rva) {
            return *s;
        }
        if level > CALL_DEPTH {
            return None;
        }
        self.summaries.insert(rva, None);
        let walk = self.walk(rva, level, CALL_BUDGET);
        // A variadic function's spills of the registers past its fixed
        // parameters aren't parameters its caller passes.
        let mut reads = walk.regs;
        if let Some(fixed) = walk.variadic() {
            for k in fixed.min(4)..4 {
                reads[k] = None;
                reads[4 + k] = None;
            }
        }
        let s = Summary {
            reads,
            ret: ret_of(&walk),
            pops: walk.pops,
            // Its own `ret`s, as a jump elsewhere on failure
            // (`__security_check_cookie`) needn't keep them.
            keeps_rax: keeps(walk.own_rax) && keeps(walk.rax),
            keeps_xmm0: keeps(walk.own_xmm0) && keeps(walk.xmm0),
            no_return: walk.complete && walk.rets == 0,
        };
        self.summaries.insert(rva, Some(s));
        Some(s)
    }

    fn walk(&mut self, entry: u32, level: u8, budget: usize) -> Walk {
        let x64 = self.img.bits == 64;
        let ptr: i64 = if x64 { 8 } else { 4 };
        let sp = if x64 { Register::RSP } else { Register::ESP };
        let mut out = Walk::default();
        let mut states: HashMap<u32, State> = HashMap::new();
        states.insert(entry, State::entry());
        let mut work = vec![entry];
        let mut steps = 0;
        out.complete = true;
        while let Some(at) = work.pop() {
            if steps >= budget {
                out.complete = false;
                break;
            }
            steps += 1;
            let Some(i) = self.decode(at) else { continue };
            let mut st = states[&at].clone();
            let ins = self.cache[i].ins;
            let next = at.wrapping_add(ins.len() as u32);
            // Registers read before written, then written.
            let sse = self.cache[i]
                .regs
                .iter()
                .any(|u| u.register().is_xmm() || u.register().is_ymm());
            let xmm_kind = if sse {
                float_kinds(&ins)
            } else {
                (None, None, false)
            };
            let idiom = write_only(&ins);
            // `mov r64, r64` from a register holding rcx as it came.
            let copies_arg0 = x64
                && ins.mnemonic() == Mnemonic::Mov
                && ins.op0_kind() == OpKind::Register
                && ins.op1_kind() == OpKind::Register
                && ins.op0_register().size() == 8
                && st.arg0.contains(&ins.op1_register());
            let mut writes = 0u16;
            for u in &self.cache[i].regs {
                if u.register().is_gpr()
                    && !matches!(u.access(), OpAccess::Read | OpAccess::CondRead)
                {
                    let full = u.register().full_register();
                    st.bases.retain(|&r| r != full);
                    st.arg0.retain(|&r| r != full);
                    st.fptrs.retain(|f| f.0 != full);
                }
                let Some(b) = bit(u.register()) else { continue };
                let reads = matches!(
                    u.access(),
                    OpAccess::Read
                        | OpAccess::CondRead
                        | OpAccess::ReadWrite
                        | OpAccess::ReadCondWrite
                ) && !(idiom
                    && u.register().full_register() == ins.op0_register().full_register());
                if reads && b == RAX && st.rax & w::FROM_CALL != 0 {
                    st.rax = (st.rax & !w::FROM_CALL) | w::USED;
                }
                // A callback read from data, checked for NULL: not a result.
                if reads
                    && b == RAX
                    && st.fptrs.iter().any(|f| f.0 == Register::RAX)
                    && matches!(ins.mnemonic(), Mnemonic::Test | Mnemonic::Cmp)
                {
                    st.rax = w::USED;
                }
                if reads && st.written & b == 0 {
                    if (XMM0..RAX).contains(&b) {
                        let weak = !xmm_kind.2 || xmm_kind.0.is_none();
                        out.read_as(b, xmm_kind.0.unwrap_or(Kind::Float), weak);
                    } else if u.register().size() == 8 {
                        out.read(b, Kind::Int64);
                    } else {
                        out.read(b, Kind::Int32);
                    }
                }
                if matches!(u.access(), OpAccess::Write | OpAccess::ReadWrite) {
                    writes |= b;
                    if b == RAX {
                        // A 32-bit write shows as rax: the instruction says how wide.
                        let wide = ins.op0_kind() == OpKind::Register
                            && ins.op0_register().full_register() == Register::RAX
                            && ins.op0_register().size() == 8;
                        st.rax = if copies_arg0 {
                            w::ARG0
                        } else if wide {
                            w::INT64
                        } else {
                            w::INT32
                        };
                        st.last = w::INT64;
                    }
                    if b == XMM0 {
                        st.xmm0 = match xmm_kind.1 {
                            Some(k) => kind_bit(k),
                            // A copy from another register keeps a result;
                            // a load from memory is a copy of memory.
                            None if is_reg_move(&ins) => w::FLOAT,
                            None => w::GARBAGE,
                        };
                        st.last = w::FLOAT;
                    }
                }
            }
            st.written |= writes;
            // The stack cookie (`mov rax, [__security_cookie]; xor rax, rsp`):
            // only it is mixed with the stack pointer.
            if ins.mnemonic() == Mnemonic::Xor
                && ins.op0_kind() == OpKind::Register
                && ins.op0_register().full_register() == Register::RAX
                && ins.op1_kind() == OpKind::Register
                && (ins.op1_register().full_register() == Register::RSP
                    || (!x64 && ins.op1_register() == Register::EBP))
            {
                st.rax = w::GARBAGE;
            }
            // A float worked out and stored (`movss [rax+8], xmm0`): put
            // away, not handed back.
            if ins.op0_kind() == OpKind::Memory
                && ins.op1_kind() == OpKind::Register
                && ins.op1_register() == Register::XMM0
                && matches!(ins.mnemonic(), Mnemonic::Movss | Mnemonic::Movsd)
                && st.xmm0 & (w::FLOAT | w::DOUBLE) != 0
            {
                st.xmm0 = w::GARBAGE;
            }
            if matches!(
                ins.mnemonic(),
                Mnemonic::Comiss | Mnemonic::Ucomiss | Mnemonic::Comisd | Mnemonic::Ucomisd
            ) && (0..ins.op_count())
                .any(|k| ins.op_kind(k) == OpKind::Register && ins.op_register(k) == Register::XMM0)
            {
                st.xmm0 |= w::COMPARED;
            }
            if copies_arg0 {
                st.arg0.push(ins.op0_register());
            }
            if x64 && let Some(slot) = self.loads_pointer(&ins) {
                st.fptrs.push((ins.op0_register().full_register(), slot));
            }
            self.switch_state(&mut st, &ins);
            // va_start: the address of a home or stack slot taken.
            if x64 && ins.mnemonic() == Mnemonic::Lea && ins.memory_index() == Register::None {
                let e = st
                    .depth_of(ins.memory_base())
                    .and_then(|d| (ins.memory_displacement64() as i64).checked_sub(d));
                match e {
                    Some(e) if (0x10..0x28).contains(&e) && e % 8 == 0 => {
                        out.home_lea.get_or_insert(((e - 8) / 8) as u32);
                    }
                    Some(e) if e >= 0x28 && e % 8 == 0 => {
                        out.home_lea.get_or_insert((4 + (e - 0x28) / 8) as u32);
                    }
                    _ => {}
                }
            }
            // The stack: parameters read, home slots spilled.
            for m in &self.cache[i].mems {
                let Some(d) = st.depth_of(m.base()) else {
                    continue;
                };
                if m.index() != Register::None {
                    continue;
                }
                let disp = m.displacement() as i64;
                let Some(e) = disp.checked_sub(d) else {
                    continue;
                };
                let first = if x64 { 0x28 } else { 4 };
                let reads = matches!(
                    m.access(),
                    OpAccess::Read | OpAccess::CondRead | OpAccess::ReadWrite
                );
                if x64
                    && (8..0x28).contains(&e)
                    && e % 8 == 0
                    && m.access() == OpAccess::Write
                    && ins.op1_kind() == OpKind::Register
                {
                    let k = ((e - 8) / 8) as usize;
                    if ins.op1_register().full_register() == ARG_GP[k] {
                        out.spilled |= 1 << k;
                    }
                }
                // Further up is the caller's own frame, not parameters.
                if reads && e >= first && (e - first) % ptr == 0 && (e - first) / ptr < MAX_STACK {
                    let k = ((e - first) / ptr) as u32;
                    let kind = stack_kind(&ins, m.memory_size(), xmm_kind.0);
                    out.stack.entry(k).or_insert(kind);
                }
            }
            // The stack pointer and frames.
            track_stack(&mut st, &ins, sp, ptr);
            // Where it goes.
            let mut succ: Vec<(u32, State)> = Vec::new();
            match ins.flow_control() {
                FlowControl::Next | FlowControl::XbeginXabortXend => succ.push((next, st)),
                FlowControl::ConditionalBranch => {
                    if let Some(t) = self.target(&ins) {
                        succ.push((t, st.clone()));
                    }
                    succ.push((next, st));
                }
                FlowControl::UnconditionalBranch => match self.target(&ins) {
                    Some(t) if at != entry && t != entry && self.img.starts.contains(&t) => {
                        self.tail_call(&mut out, &st, Some(t), level, w::UNKNOWN);
                    }
                    Some(t) => succ.push((t, st)),
                    None => {}
                },
                FlowControl::IndirectBranch => match self.through(&ins) {
                    // A thunk: its function is the export's.
                    Some(Some(t)) if at == entry => succ.push((t, st)),
                    Some(Some(t)) => self.tail_call(&mut out, &st, Some(t), level, w::UNKNOWN),
                    Some(None)
                        if self
                            .slot_of(&ins)
                            .is_some_and(|s| self.img.no_return.contains(&s)) => {}
                    // To an import: whatever it returns.
                    Some(None) => {
                        out.rets += 1;
                        out.rax |= w::UNKNOWN;
                        out.xmm0 |= w::UNKNOWN;
                    }
                    // A switch's jump table, when it can be read.
                    // `jmp rax` with a pointer read from a slot it can follow.
                    None if let Some(t) = calls_fptr(&st, &ins)
                        .and_then(|s| self.resolve(s))
                        .flatten() =>
                    {
                        self.tail_call(&mut out, &st, Some(t), level, w::UNKNOWN);
                    }
                    None => {
                        let targets = self.switch_targets(&st, &ins);
                        // A function pointer (GLFW's platform table, GL's
                        // entry points): a tail call to something unknown.
                        if targets.is_empty() {
                            out.complete = false;
                        }
                        // A thunk through an empty slot says nothing.
                        if targets.is_empty() && at != entry {
                            let r = if self.through_pointer(&ins) || calls_fptr(&st, &ins).is_some()
                            {
                                w::PTR
                            } else {
                                w::UNKNOWN
                            };
                            self.tail_call(&mut out, &st, None, level, r);
                        }
                        for t in targets {
                            succ.push((t, st.clone()));
                        }
                    }
                },
                FlowControl::Call | FlowControl::IndirectCall => {
                    let fptr = calls_fptr(&st, &ins);
                    let callee = if ins.flow_control() == FlowControl::Call {
                        self.target(&ins)
                    } else {
                        self.through(&ins)
                            .flatten()
                            .or_else(|| fptr.and_then(|s| self.resolve(s)).flatten())
                    };
                    let s = callee.and_then(|c| self.summary(c, level + 1));
                    let exits = self
                        .slot_of(&ins)
                        .is_some_and(|s| self.img.no_return.contains(&s));
                    if exits || s.is_some_and(|s| s.no_return) {
                        continue;
                    }
                    let via_fptr = fptr.is_some();
                    let mut after = st;
                    match s {
                        Some(s) => {
                            for (b, k) in s.reads.iter().enumerate() {
                                if let Some(k) = k
                                    && after.written & (1 << b) == 0
                                {
                                    out.read(1 << b, *k);
                                }
                            }
                            (after.rax, after.xmm0, after.last) =
                                s.after(after.rax, after.xmm0, after.last);
                            if !x64 {
                                after.depth = match (after.depth, s.pops) {
                                    (Some(d), Some(p)) => Some(d - i64::from(p)),
                                    _ => None,
                                };
                            }
                        }
                        None => {
                            // Not an import, nor code it can find: a pointer.
                            let r = if callee.is_none() && (self.through_pointer(&ins) || via_fptr)
                            {
                                w::PTR
                            } else {
                                w::UNKNOWN
                            };
                            (after.rax, after.xmm0) = (r, r);
                            after.last = w::INT64;
                            if !x64 {
                                after.depth = None;
                            }
                        }
                    }
                    after.written |= VOLATILE;
                    succ.push((next, after));
                }
                FlowControl::Return => {
                    out.rets += 1;
                    out.rax |= st.rax;
                    out.xmm0 |= st.xmm0;
                    out.own_rax |= st.rax;
                    out.own_xmm0 |= st.xmm0;
                    out.last(st.last);
                    if ins.op_count() == 1 {
                        out.pops = Some(out.pops.unwrap_or(0).max(ins.immediate16()));
                    } else {
                        out.pops.get_or_insert(0);
                    }
                }
                _ => {}
            }
            for (t, s) in succ {
                match states.get_mut(&t) {
                    Some(old) => {
                        if old.join(&s) {
                            work.push(t);
                        }
                    }
                    None => {
                        states.insert(t, s);
                        work.push(t);
                    }
                }
            }
        }
        out
    }

    /// Notes what a switch's jump goes by: a register given the image's
    /// base, a table read with it, the compare that bounds the index.
    fn switch_state(&self, st: &mut State, ins: &Instruction) {
        let r0 = if ins.op0_kind() == OpKind::Register {
            ins.op0_register()
        } else {
            Register::None
        };
        match ins.mnemonic() {
            Mnemonic::Lea if self.fixed_address(ins) == Some(0) => {
                st.bases.push(r0.full_register());
            }
            Mnemonic::Cmp if r0 != Register::None => {
                if let OpKind::Immediate8to32
                | OpKind::Immediate8to64
                | OpKind::Immediate32
                | OpKind::Immediate32to64
                | OpKind::Immediate8 = ins.op1_kind()
                {
                    let n = ins.immediate(1) as u32;
                    st.bound = (n < 1024).then(|| n + 1);
                }
            }
            Mnemonic::Mov | Mnemonic::Movsxd
                if ins.op1_kind() == OpKind::Memory
                    && ins.memory_index() != Register::None
                    && ins.memory_index_scale() == 4
                    && st.bases.contains(&ins.memory_base()) =>
            {
                st.table = Some(ins.memory_displacement64() as u32);
            }
            // Two levels: a byte per case maps the index to an entry.
            Mnemonic::Movzx
                if ins.op1_kind() == OpKind::Memory
                    && ins.memory_size().size() == 1
                    && ins.memory_index() != Register::None
                    && ins.memory_index_scale() == 1
                    && st.bases.contains(&ins.memory_base()) =>
            {
                let at = ins.memory_displacement64() as u32;
                st.bound = st.bound.and_then(|n| {
                    let b = self.img.bytes(at)?;
                    let max = b.get(..n as usize)?.iter().max()?;
                    Some(u32::from(*max) + 1)
                });
            }
            _ => {}
        }
    }

    /// Where a switch's `jmp reg` (x64) or `jmp [table+reg*4]` (x86) may go.
    fn switch_targets(&self, st: &State, ins: &Instruction) -> Vec<u32> {
        let (table, absolute) = match ins.op0_kind() {
            OpKind::Register if self.img.bits == 64 => match st.table {
                Some(t) => (t, false),
                None => return Vec::new(),
            },
            OpKind::Memory
                if self.img.bits == 32
                    && ins.memory_base() == Register::None
                    && ins.memory_index_scale() == 4 =>
            {
                match self.img.rva(ins.memory_displacement64()) {
                    Some(t) => (t, true),
                    None => return Vec::new(),
                }
            }
            _ => return Vec::new(),
        };
        let mut out = Vec::new();
        let Some(b) = self.img.bytes(table) else {
            return out;
        };
        let entries = b.as_chunks::<4>().0;
        for e in entries
            .iter()
            .take(st.bound.unwrap_or(64).min(512) as usize)
        {
            let v = u32::from_le_bytes(*e);
            let t = if absolute {
                self.img.rva(u64::from(v))
            } else {
                Some(v)
            };
            match t.filter(|&t| self.img.is_code(t)) {
                Some(t) => {
                    if !out.contains(&t) {
                        out.push(t);
                    }
                }
                None => break,
            }
        }
        out
    }

    /// A jump to `callee` (None: one not known) in place of a `ret`;
    /// `unknown` is what it leaves when it can't be read.
    fn tail_call(
        &mut self,
        out: &mut Walk,
        st: &State,
        callee: Option<u32>,
        level: u8,
        unknown: u16,
    ) {
        let s = callee.and_then(|c| self.summary(c, level + 1));
        if s.is_some_and(|s| s.no_return) {
            return;
        }
        out.rets += 1;
        let Some(s) = s else {
            out.rax |= unknown;
            out.xmm0 |= unknown;
            return;
        };
        for (b, k) in s.reads.iter().enumerate() {
            if let Some(k) = k
                && st.written & (1 << b) == 0
            {
                out.read(1 << b, *k);
            }
        }
        let (rax, xmm0, last) = s.after(st.rax, st.xmm0, st.last);
        out.rax |= rax;
        out.xmm0 |= xmm0;
        out.last(last);
        if s.pops.is_some() {
            out.pops = out.pops.max(s.pops);
        }
    }

    /// A direct branch's target, when it's code in the image.
    fn target(&self, ins: &Instruction) -> Option<u32> {
        if !matches!(
            ins.op0_kind(),
            OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64
        ) {
            return None;
        }
        self.img
            .rva(ins.near_branch_target())
            .filter(|&t| self.img.is_code(t))
    }
}

/// Whether a register a function's own `ret`s see is as it was at the
/// entry: on one path at least, and on the others, if any, what a call to an
/// import left (which may well be nothing).
fn keeps(at_rets: u16) -> bool {
    let at_rets = at_rets & !w::COMPARED;
    at_rets & w::ENTRY != 0 && at_rets & !(w::ENTRY | w::UNKNOWN | w::PTR) == 0
}

/// From what wrote rax and xmm0 at each `ret`.
fn ret_of(walk: &Walk) -> Ret {
    if walk.rets == 0 {
        return Ret::Unknown;
    }
    // The hidden pointer handed back: a struct returned by value.
    if walk.rax & w::ARG0 != 0 && walk.rax & (w::NOT | w::INT32) == 0 {
        return Ret::Is(Kind::Int64);
    }
    let ints = walk.rax & (w::INT32 | w::INT64 | w::CALL_INT32 | w::CALL_INT64 | w::ARG0);
    let floats = walk.xmm0 & (w::FLOAT | w::DOUBLE);
    // A path that left rax as it found it can't be returning an integer.
    let int_ok = ints != 0 && walk.rax & w::NOT == 0;
    let float_ok = floats != 0 && walk.xmm0 & w::NOT == 0;
    let int = || {
        Ret::Is(if ints & (w::INT64 | w::CALL_INT64 | w::ARG0) != 0 {
            Kind::Int64
        } else {
            Kind::Int32
        })
    };
    let float = || {
        Ret::Is(if floats & w::FLOAT != 0 {
            Kind::Float
        } else {
            Kind::Double
        })
    };
    match (int_ok, float_ok) {
        (true, true) if walk.xmm0 & w::COMPARED == 0 && walk.last_float > walk.last_int => float(),
        (true, _) => int(),
        (false, true) => float(),
        _ if walk.rax & w::NOT != 0 && walk.xmm0 & w::NOT != 0 => Ret::Void,
        // A call's result looked at and left: likelier void.
        _ if walk.rax & w::USED != 0 && walk.rax & w::UNKNOWN == 0 => Ret::Void,
        // Only calls through function pointers before the `ret`s.
        _ if walk.rax & w::PTR != 0 && walk.rax & w::UNKNOWN == 0 => Ret::Void,
        _ => Ret::Unknown,
    }
}

/// The slot of the function pointer `call r`/`jmp r` goes through, when
/// `r` holds one read from data.
fn calls_fptr(st: &State, ins: &Instruction) -> Option<u32> {
    if ins.op0_kind() != OpKind::Register {
        return None;
    }
    let r = ins.op0_register().full_register();
    st.fptrs.iter().find(|f| f.0 == r).map(|f| f.1)
}

/// Moves the stack pointer and frame registers as `ins` does.
fn track_stack(st: &mut State, ins: &Instruction, sp: Register, ptr: i64) {
    let r0 = if ins.op0_kind() == OpKind::Register {
        ins.op0_register()
    } else {
        Register::None
    };
    let imm = || match ins.op1_kind() {
        OpKind::Immediate8to64 | OpKind::Immediate32to64 => Some(ins.immediate64() as i64),
        OpKind::Immediate8to32 | OpKind::Immediate32 => Some(i64::from(ins.immediate32() as i32)),
        OpKind::Immediate8 => Some(i64::from(ins.immediate8() as i8)),
        _ => None,
    };
    match ins.mnemonic() {
        Mnemonic::Sub | Mnemonic::Add if r0 == sp => {
            st.depth = match (st.depth, imm()) {
                (Some(d), Some(v)) if ins.mnemonic() == Mnemonic::Sub => d.checked_add(v),
                (Some(d), Some(v)) => d.checked_sub(v),
                _ => None,
            };
            return;
        }
        Mnemonic::Mov if r0 != Register::None && ins.op1_kind() == OpKind::Register => {
            let from = ins.op1_register();
            if r0 == sp {
                st.depth = st.depth_of(from);
            } else {
                let d = st.depth_of(from);
                st.set_frame(r0, d);
            }
            return;
        }
        Mnemonic::Lea if r0 != Register::None && ins.memory_index() == Register::None => {
            let d = st
                .depth_of(ins.memory_base())
                .and_then(|d| d.checked_sub(ins.memory_displacement64() as i64));
            if r0 == sp {
                st.depth = d;
            } else {
                st.set_frame(r0, d);
            }
            return;
        }
        Mnemonic::Leave => {
            // mov rsp, rbp; pop rbp
            let fp = if sp == Register::RSP {
                Register::RBP
            } else {
                Register::EBP
            };
            st.depth = st.depth_of(fp).and_then(|d| d.checked_sub(ptr));
            st.set_frame(fp, None);
            return;
        }
        _ => {}
    }
    let inc = ins.stack_pointer_increment();
    if inc != 0
        && !matches!(
            ins.flow_control(),
            FlowControl::Call | FlowControl::IndirectCall | FlowControl::Return
        )
    {
        st.depth = st.depth.and_then(|d| d.checked_sub(i64::from(inc)));
    } else if r0 == sp && inc == 0 {
        st.depth = None;
    }
    // Anything else written to a frame register ends the frame.
    if r0 != Register::None && r0 != sp && st.frames.iter().any(|f| f.0 == r0) {
        st.set_frame(r0, None);
    }
    if ins.mnemonic() == Mnemonic::Pop && r0 != Register::None {
        st.set_frame(r0, None);
    }
}

/// The kinds of float an SSE/AVX instruction reads and writes: from its
/// name's `ss`/`sd` and conversions' `ss2sd`, `si2ss` and such. None for
/// packed and bitwise ones, which say nothing.
fn float_kinds(ins: &Instruction) -> (Option<Kind>, Option<Kind>, bool) {
    let m = ins.mnemonic();
    if matches!(m, Mnemonic::Xorps | Mnemonic::Vxorps) && write_only(ins) {
        return (None, Some(Kind::Float), true);
    }
    if matches!(m, Mnemonic::Xorpd | Mnemonic::Vxorpd) && write_only(ins) {
        return (None, Some(Kind::Double), true);
    }
    let name = format!("{m:?}").to_ascii_lowercase();
    let kind = |s: &str| {
        if s.ends_with("ss") || s.ends_with("ps") {
            Some(Kind::Float)
        } else if s.ends_with("sd") || s.ends_with("pd") {
            Some(Kind::Double)
        } else {
            None
        }
    };
    if let Some((from, to)) = name
        .strip_prefix('v')
        .unwrap_or(&name)
        .strip_prefix("cvt")
        .and_then(|r| r.split_once('2'))
    {
        let from = from.trim_start_matches('t');
        let pair = |s: &str| match s {
            "ss" | "ps" => Some(Kind::Float),
            "sd" | "pd" => Some(Kind::Double),
            _ => None,
        };
        return (pair(from), pair(to), true);
    }
    let scalar = name.ends_with("ss") || name.ends_with("sd");
    if !scalar {
        // Packed: a hint at a read's kind, but no result.
        return (kind(&name), None, false);
    }
    // movsd the string instruction has no xmm operands; nothing reads it as one.
    let k = kind(&name);
    (k, k, true)
}

/// `xor r, r`, `or r, -1`, `sbb r, r` and such: what the register held
/// doesn't matter (but for `sbb`'s carry).
fn write_only(ins: &Instruction) -> bool {
    let regs = |a: u32, b: u32| {
        ins.op_kind(a) == OpKind::Register
            && ins.op_kind(b) == OpKind::Register
            && ins.op_register(a) == ins.op_register(b)
    };
    let same = match ins.op_count() {
        2 => regs(0, 1),
        3 => regs(1, 2),
        _ => false,
    };
    let imm = || {
        matches!(
            ins.op1_kind(),
            OpKind::Immediate8
                | OpKind::Immediate8to32
                | OpKind::Immediate8to64
                | OpKind::Immediate32
                | OpKind::Immediate32to64
        )
        .then(|| ins.immediate(1))
    };
    let ones = || {
        let size = ins.op0_register().size();
        let mask = if size >= 8 {
            u64::MAX
        } else {
            (1u64 << (size * 8)) - 1
        };
        imm().is_some_and(|v| v & mask == mask)
    };
    match ins.mnemonic() {
        Mnemonic::Or => ins.op0_kind() == OpKind::Register && ones(),
        Mnemonic::And => ins.op0_kind() == OpKind::Register && imm() == Some(0),
        Mnemonic::Xor
        | Mnemonic::Sub
        | Mnemonic::Sbb
        | Mnemonic::Pxor
        | Mnemonic::Vpxor
        | Mnemonic::Xorps
        | Mnemonic::Vxorps
        | Mnemonic::Xorpd
        | Mnemonic::Vxorpd
        | Mnemonic::Pcmpeqb
        | Mnemonic::Pcmpeqw
        | Mnemonic::Pcmpeqd
        | Mnemonic::Psubb
        | Mnemonic::Psubd
        | Mnemonic::Psubq => same,
        _ => false,
    }
}

/// `movaps xmm0, xmm6` and the like: a register copied into another.
fn is_reg_move(ins: &Instruction) -> bool {
    ins.op_count() == 2 && ins.op0_kind() == OpKind::Register && ins.op1_kind() == OpKind::Register
}

/// The kind of a stack parameter, from the instruction that reads it.
fn stack_kind(ins: &Instruction, size: MemorySize, xmm: Option<Kind>) -> Kind {
    let to_xmm = ins.op0_kind() == OpKind::Register && ins.op0_register().is_xmm();
    let x87 = matches!(ins.mnemonic(), Mnemonic::Fld);
    if to_xmm || x87 {
        if let Some(k) = xmm.filter(|_| to_xmm) {
            return k;
        }
        return if size.size() == 8 {
            Kind::Double
        } else {
            Kind::Float
        };
    }
    if size.size() == 8 {
        Kind::Int64
    } else {
        Kind::Int32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x1_8000_0000;

    /// An image of hand-assembled functions at the RVAs given, and writable
    /// data at 0x8000.
    fn image(bits: u32, funcs: &[(u32, &'static [u8])], data: &'static [u8]) -> Image<'static> {
        let mut img = Image::new(bits, BASE);
        for &(rva, bytes) in funcs {
            img.chunks.push(Chunk {
                rva,
                size: bytes.len() as u32,
                bytes,
                exec: true,
                writable: false,
            });
        }
        img.chunks.push(Chunk {
            rva: 0x8000,
            size: data.len() as u32,
            bytes: data,
            exec: false,
            writable: true,
        });
        img
    }

    fn shape(img: &Image, rva: u32) -> Option<Shape> {
        Analyzer::new(img).shape(rva)
    }

    fn short(s: &Shape) -> String {
        let k = |k: &Kind| match k {
            Kind::Int32 => "i",
            Kind::Int64 => "I",
            Kind::Float => "f",
            Kind::Double => "d",
        };
        format!(
            "{} {}{}",
            s.ret.as_ref().map_or("v", k),
            if s.params.is_empty() {
                "-".to_owned()
            } else {
                s.params.iter().map(k).collect()
            },
            if s.variadic { " ..." } else { "" }
        )
    }

    fn one(bits: u32, code: &'static [u8]) -> String {
        let img = image(bits, &[(0x1000, code)], &[0; 16]);
        shape(&img, 0x1000).map_or("none".into(), |s| short(&s))
    }

    #[test]
    fn integer_arguments() {
        // lea eax, [rcx+rdx]; ret
        assert_eq!(one(64, &[0x8d, 0x04, 0x11, 0xc3]), "i ii");
        // mov rax, r8; ret: the second is never read, but r8 is the third.
        assert_eq!(one(64, &[0x4c, 0x89, 0xc0, 0xc3]), "I III");
        // xor ecx, ecx writes rcx without reading it: no parameters.
        // xor ecx, ecx; mov eax, ecx; ret
        assert_eq!(one(64, &[0x31, 0xc9, 0x89, 0xc8, 0xc3]), "i -");
    }

    #[test]
    fn float_arguments() {
        // A float second argument is in xmm1: mov eax, ecx; cvttss2si edx, xmm1; add eax, edx; ret
        assert_eq!(
            one(64, &[0x89, 0xc8, 0xf3, 0x0f, 0x2c, 0xd1, 0x01, 0xd0, 0xc3]),
            "i if"
        );
        // addsd xmm0, xmm1; ret
        assert_eq!(one(64, &[0xf2, 0x0f, 0x58, 0xc1, 0xc3]), "d dd");
        // movss xmm0, xmm0 isn't needed: mulss xmm0, xmm0; ret
        assert_eq!(one(64, &[0xf3, 0x0f, 0x59, 0xc0, 0xc3]), "f f");
    }

    #[test]
    fn stack_arguments() {
        // sub rsp, 28h; mov eax, [rsp+50h] (the 5th: 0x28 + 0x28); add rsp, 28h; ret
        let code = &[
            0x48, 0x83, 0xec, 0x28, 0x8b, 0x44, 0x24, 0x50, 0x48, 0x83, 0xc4, 0x28, 0xc3,
        ];
        assert_eq!(one(64, code), "i IIIIi");
        // push rbx; mov rax, [rsp+38h] (the 6th: 0x30 + 8 pushed); pop rbx; ret
        let code = &[0x53, 0x48, 0x8b, 0x44, 0x24, 0x38, 0x5b, 0xc3];
        assert_eq!(one(64, code), "I IIIIII");
    }

    #[test]
    fn returns() {
        // mov [rcx], edx; ret: void, as rax was never written.
        assert_eq!(one(64, &[0x89, 0x11, 0xc3]), "v Ii");
        // mov eax, [rcx]; ret
        assert_eq!(one(64, &[0x8b, 0x01, 0xc3]), "i I");
        // mov rax, [rcx]; ret
        assert_eq!(one(64, &[0x48, 0x8b, 0x01, 0xc3]), "I I");
        // test ecx, ecx; je +6; mov eax, 1; ret; ret: one path leaves rax as it was.
        let code = &[
            0x85, 0xc9, 0x74, 0x06, 0xb8, 0x01, 0x00, 0x00, 0x00, 0xc3, 0xc3,
        ];
        assert_eq!(one(64, code), "v i");
        // cvtsi2ss xmm0, ecx; ret
        assert_eq!(one(64, &[0xf3, 0x0f, 0x2a, 0xc1, 0xc3]), "f i");
        // cvtsi2sd xmm0, ecx; ret
        assert_eq!(one(64, &[0xf2, 0x0f, 0x2a, 0xc1, 0xc3]), "d i");
        // movups xmm0, [rdx]; movups [rcx], xmm0; ret: a copy, not a result.
        let code = &[0x0f, 0x10, 0x02, 0x0f, 0x11, 0x01, 0xc3];
        assert_eq!(one(64, code), "v II");
    }

    #[test]
    fn what_is_and_isnt_a_result() {
        // mov rax, rcx; cvtsi2ss xmm0, r8d; ret: the hidden pointer to a
        // returned struct, handed back, outweighs a float worked out last.
        let code = &[0x48, 0x89, 0xc8, 0xf3, 0x41, 0x0f, 0x2a, 0xc0, 0xc3];
        assert_eq!(one(64, code), "I IIi");
        // cvtsi2ss xmm0, edx; movss [rcx], xmm0; ret: a float stored away.
        let code = &[0xf3, 0x0f, 0x2a, 0xc2, 0xf3, 0x0f, 0x11, 0x01, 0xc3];
        assert_eq!(one(64, code), "v Ii");
        // xor eax, eax; movss xmm0, [rcx]; comiss xmm0, [rdx]; ret: a float
        // only compared, so the int is the result.
        let code = &[0x31, 0xc0, 0xf3, 0x0f, 0x10, 0x01, 0x0f, 0x2f, 0x02, 0xc3];
        assert_eq!(one(64, code), "i II");
        // mov rax, [rip+cookie]; xor rax, rsp; mov [rcx], edx; ret: the
        // stack cookie isn't a result.
        let mut code = vec![0x48, 0x8b, 0x05];
        code.extend((0x8000i32 - 0x1007).to_le_bytes());
        code.extend([0x48, 0x31, 0xe0, 0x89, 0x11, 0xc3]);
        assert_eq!(one(64, Box::leak(code.into_boxed_slice())), "v Ii");
    }

    #[test]
    fn calls_through_function_pointers() {
        // mov [rcx], edx; jmp [rip+slot]: a tail call through a pointer the
        // library keeps in data (GLFW's platform table, GL's entry points).
        let mut jump = vec![0x89, 0x11, 0xff, 0x25];
        jump.extend((0x8000i32 - 0x1008).to_le_bytes());
        let jump: &'static [u8] = Box::leak(jump.into_boxed_slice());
        assert_eq!(one(64, jump), "v Ii");
        // The same through Control Flow Guard's pointer: any call at all.
        let mut img = image(64, &[(0x1000, jump)], &[0; 16]);
        img.cfg.insert(0x8000);
        assert_eq!(short(&shape(&img, 0x1000).unwrap()), "I Ii");
        // mov rax, [rip+slot]; test rax, rax; je +2; call rax; ret: a
        // callback, called when it's set.
        let mut code = vec![0x48, 0x8b, 0x05];
        code.extend((0x8000i32 - 0x1007).to_le_bytes());
        code.extend([0x48, 0x85, 0xc0, 0x74, 0x02, 0xff, 0xd0, 0xc3]);
        assert_eq!(one(64, Box::leak(code.into_boxed_slice())), "v -");
    }

    #[test]
    fn variadic() {
        // As MSVC starts a printf-like function with one fixed argument:
        // mov [rsp+10h], rdx; mov [rsp+18h], r8; mov [rsp+20h], r9;
        // sub rsp, 28h; lea rdx, [rsp+38h] (home slot 1); call 0; add rsp, 28h; ret
        let code: &[u8] = &[
            0x48, 0x89, 0x54, 0x24, 0x10, 0x4c, 0x89, 0x44, 0x24, 0x18, 0x4c, 0x89, 0x4c, 0x24,
            0x20, 0x48, 0x83, 0xec, 0x28, 0x48, 0x8d, 0x54, 0x24, 0x38, 0xff, 0x15, 0x00, 0x00,
            0x00, 0x00, 0x48, 0x83, 0xc4, 0x28, 0xc3,
        ];
        assert_eq!(one(64, code), "I I ...");
    }

    #[test]
    fn tail_calls_and_calls() {
        // 0x1000: mov r8d, 1; jmp 0x2000 (a tail call keeps rcx and rdx)
        let first: &[u8] = &[
            0x41, 0xb8, 0x01, 0x00, 0x00, 0x00, 0xe9, 0xf5, 0x0f, 0x00, 0x00,
        ];
        // 0x2000: lea eax, [rcx+rdx]; add eax, r8d; ret
        let second: &[u8] = &[0x8d, 0x04, 0x11, 0x44, 0x01, 0xc0, 0xc3];
        // 0x3000: sub rsp, 28h; call 0x2000; add rsp, 28h; ret: passes rcx, rdx and r8 through.
        let caller: &[u8] = &[
            0x48, 0x83, 0xec, 0x28, 0xe8, 0xf7, 0xef, 0xff, 0xff, 0x48, 0x83, 0xc4, 0x28, 0xc3,
        ];
        let mut img = image(
            64,
            &[(0x1000, first), (0x2000, second), (0x3000, caller)],
            &[0; 16],
        );
        assert_eq!(short(&shape(&img, 0x1000).unwrap()), "i ii");
        assert_eq!(short(&shape(&img, 0x3000).unwrap()), "i iii");
        // The same, with 0x2000 known as a function's start: read as a call.
        img.starts.insert(0x2000);
        assert_eq!(short(&shape(&img, 0x1000).unwrap()), "i ii");
    }

    #[test]
    fn through_a_table() {
        // Exports 0x1000.. are `jmp [rip+slot]`; slot k at 0x8000 + 8k.
        // The code at 0x2000 fills slot 0 with 0x3000: lea rax, [rip+...]; mov [rip+...], rax; ret
        // 0x3000: mulss xmm0, xmm1; ret
        const THUNKS: usize = 8;
        let mut thunks: Vec<(u32, &'static [u8])> = Vec::new();
        for k in 0..THUNKS as u32 {
            let rva = 0x1000 + 0x10 * k;
            let rel = (0x8000 + 8 * k) as i32 - (rva as i32 + 6);
            let mut b = vec![0xff, 0x25];
            b.extend(rel.to_le_bytes());
            thunks.push((rva, Box::leak(b.into_boxed_slice())));
        }
        let lea_rel = (0x3000i32 - (0x2000 + 7)).to_le_bytes();
        let mov_rel = (0x8000i32 - (0x2007 + 7)).to_le_bytes();
        let mut fill = vec![0x48, 0x8d, 0x05];
        fill.extend(lea_rel);
        fill.extend([0x48, 0x89, 0x05]);
        fill.extend(mov_rel);
        fill.push(0xc3);
        let mut funcs = thunks.clone();
        funcs.push((0x2000, Box::leak(fill.into_boxed_slice())));
        funcs.push((0x3000, &[0xf3, 0x0f, 0x59, 0xc1, 0xc3]));
        // Slot 1's value in the file points at 0x3000 too (as SDL's
        // defaults do before the table is filled).
        let mut data = vec![0u8; 8 * THUNKS];
        data[8..16].copy_from_slice(&(BASE + 0x3000).to_le_bytes());
        let img = image(64, &funcs, Box::leak(data.into_boxed_slice()));
        let mut a = Analyzer::new(&img);
        let exports: Vec<u32> = thunks.iter().map(|t| t.0).collect();
        a.find_tables(&exports);
        assert_eq!(a.slots.get(&0x8000), Some(&0x3000));
        assert_eq!(short(&a.shape(0x1000).unwrap()), "f ff");
        assert_eq!(short(&a.shape(0x1010).unwrap()), "f ff");
        // An empty slot says nothing.
        assert!(a.shape(0x1020).is_none());
    }

    #[test]
    fn x86_conventions() {
        // mov eax, [esp+4]; add eax, [esp+8]; ret 8: stdcall, two.
        let code: &[u8] = &[
            0x8b, 0x44, 0x24, 0x04, 0x03, 0x44, 0x24, 0x08, 0xc2, 0x08, 0x00,
        ];
        let img = image(32, &[(0x1000, code)], &[0; 16]);
        let s = shape(&img, 0x1000).unwrap();
        assert_eq!((short(&s), s.conv), ("i ii".to_owned(), Conv::Stdcall));
        // push ebp; mov ebp, esp; mov eax, [ebp+0Ch]; pop ebp; ret: cdecl, two.
        let code: &[u8] = &[0x55, 0x89, 0xe5, 0x8b, 0x45, 0x0c, 0x5d, 0xc3];
        let img = image(32, &[(0x1000, code)], &[0; 16]);
        let s = shape(&img, 0x1000).unwrap();
        assert_eq!((short(&s), s.conv), ("i ii".to_owned(), Conv::Cdecl));
    }

    /// How many of a library's functions are read right.
    struct Score {
        n: usize,
        count: usize,
        whole: usize,
        /// Functions that return something read as void: the costly miss,
        /// as the Call sheet then hides the result.
        lost: usize,
    }

    /// Reads `dlls` in `examples/<dir>` and scores them against its
    /// `shapes.txt`, made from the library's own headers. None when a DLL
    /// isn't there or is still a Git LFS pointer.
    fn score(dir: &str, dlls: &[&str]) -> Option<Score> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(dir);
        // (shape, or None when the export wasn't read) by name.
        let mut got: HashMap<String, Option<Shape>> = HashMap::new();
        for dll in dlls {
            let path = dir.join(dll);
            if !std::fs::read(&path).is_ok_and(|b| b.starts_with(b"MZ")) {
                eprintln!("no {} (run git lfs pull): skipped", path.display());
                return None;
            }
            let doc = crate::pe::parse::load(&path).unwrap();
            let start = std::time::Instant::now();
            let shapes = infer(&doc);
            eprintln!(
                "{dll}: read {} of {} exports in {} ms",
                shapes.len(),
                doc.exports.len(),
                start.elapsed().as_millis()
            );
            for e in &doc.exports {
                if let (Some(name), Some(rva)) = (&e.name, e.rva) {
                    got.insert(name.clone(), shapes.get(&rva).cloned());
                }
            }
        }
        let truth = std::fs::read_to_string(dir.join("shapes.txt")).unwrap();
        let (mut n, mut count, mut kinds, mut ret, mut whole, mut lost) = (0, 0, 0, 0, 0, 0);
        let mut wrong = Vec::new();
        for line in truth.lines().filter(|l| !l.starts_with('#')) {
            let mut f = line.split_whitespace();
            let (Some(name), Some(want_ret), Some(want_params)) = (f.next(), f.next(), f.next())
            else {
                continue;
            };
            let Some(shape) = got.get(name) else {
                continue;
            };
            n += 1;
            let want_params = want_params.trim_start_matches('-');
            let (got_ret, got_params) = match shape {
                Some(s) => (
                    match s.ret {
                        None => "v",
                        Some(k) if k.is_float() => "f",
                        Some(_) => "i",
                    },
                    s.params
                        .iter()
                        .map(|k| if k.is_float() { 'f' } else { 'i' })
                        .collect::<String>(),
                ),
                None => ("i", String::new()),
            };
            let c = got_params.len() == want_params.len();
            let k = got_params == want_params;
            let r = got_ret == want_ret;
            count += usize::from(c);
            kinds += usize::from(k);
            ret += usize::from(r);
            whole += usize::from(k && r);
            lost += usize::from(want_ret != "v" && got_ret == "v");
            if !(k && r) {
                wrong.push(format!(
                    "{name}: want {want_ret} {want_params}  got {got_ret} {got_params}"
                ));
            }
        }
        let pct = |x: usize| 100.0 * x as f64 / n.max(1) as f64;
        eprintln!("{n} scored");
        eprintln!("  parameter count right : {count} ({:.1}%)", pct(count));
        eprintln!("  parameter kinds right : {kinds} ({:.1}%)", pct(kinds));
        eprintln!("  return kind right     : {ret} ({:.1}%)", pct(ret));
        eprintln!("  whole shape right     : {whole} ({:.1}%)", pct(whole));
        eprintln!("  results lost (void)   : {lost}");
        wrong.sort();
        for w in wrong.iter().take(40) {
            eprintln!("    {w}");
        }
        Some(Score {
            n,
            count,
            whole,
            lost,
        })
    }

    /// SDL2 2.28.5 (`examples/sdl2`), the library the rules were tuned on.
    #[test]
    fn sdl2_shapes() {
        let Some(s) = score("sdl2", &["SDL2.dll"]) else {
            return;
        };
        assert!(s.n > 800, "only {} scored", s.n);
        // 806, 708 and 7 when this was written.
        assert!(s.count >= 780, "parameter counts: {}", s.count);
        assert!(s.whole >= 690, "whole shapes: {}", s.whole);
        assert!(s.lost <= 9, "results read as void: {}", s.lost);
    }

    /// GLFW 3.4, which the rules weren't tuned on.
    #[test]
    fn glfw_shapes() {
        let Some(s) = score("glfw", &["glfw3.dll"]) else {
            return;
        };
        assert!(s.n > 100, "only {} scored", s.n);
        // 111, 111 and 0 when this was written.
        assert!(s.count >= 105, "parameter counts: {}", s.count);
        assert!(s.whole >= 105, "whole shapes: {}", s.whole);
        assert!(s.lost <= 2, "results read as void: {}", s.lost);
    }

    /// raylib 5.5, which the rules weren't tuned on.
    #[test]
    fn raylib_shapes() {
        let Some(s) = score("raylib", &["raylib.dll"]) else {
            return;
        };
        assert!(s.n > 500, "only {} scored", s.n);
        // 550, 450 and 3 when this was written.
        assert!(s.count >= 530, "parameter counts: {}", s.count);
        assert!(s.whole >= 435, "whole shapes: {}", s.whole);
        assert!(s.lost <= 5, "results read as void: {}", s.lost);
    }

    /// CSFML 2.6.1, SFML's C binding, which the rules weren't tuned on.
    #[test]
    fn csfml_shapes() {
        let dlls = ["system", "window", "graphics", "audio", "network"]
            .map(|m| format!("csfml-{m}-2.dll"));
        let Some(s) = score("csfml", &dlls.each_ref().map(String::as_str)) else {
            return;
        };
        assert!(s.n > 700, "only {} scored", s.n);
        // 775, 597 and 40 when this was written.
        assert!(s.count >= 750, "parameter counts: {}", s.count);
        assert!(s.whole >= 580, "whole shapes: {}", s.whole);
        assert!(s.lost <= 42, "results read as void: {}", s.lost);
    }

    /// Writes `shapes.txt` lines for the functions a header declares, as
    /// the x64 convention passes them: a struct of 1, 2, 4 or 8 bytes in a
    /// register, a bigger one by address, and a bigger one returned through
    /// a hidden first parameter. The header must be preprocessed already
    /// (`cl /EP`). `DLLI_SHAPES_FROM=<file.i> cargo test shapes_from_a_header
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn shapes_from_a_header() {
        use crate::ctype::{TypeDb, cparse};
        let Ok(path) = std::env::var("DLLI_SHAPES_FROM") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let mut db = TypeDb::with_prelude(8);
        if let Err(e) = cparse::parse(&mut db, &text, cparse::Mode::C) {
            for e in e.iter().take(10) {
                eprintln!("{e}");
            }
        }
        let by_address = |t: &crate::ctype::Type| {
            matches!(t.bare(), crate::ctype::Type::Record(_))
                && !matches!(db.size_of(t), 1 | 2 | 4 | 8)
        };
        let kind = |t: &crate::ctype::Type| match t.bare() {
            crate::ctype::Type::Float | crate::ctype::Type::Double => 'f',
            _ => 'i',
        };
        let mut names: Vec<&String> = db.funcs.keys().collect();
        names.sort();
        for n in names {
            let s = &db.funcs[n];
            let mut params = String::new();
            let ret = match s.ret.bare() {
                crate::ctype::Type::Void => 'v',
                _ if by_address(&s.ret) => {
                    params.push('i');
                    'i'
                }
                _ => kind(&s.ret),
            };
            params.extend(s.params.iter().map(|p| kind(&p.ty)));
            if params.is_empty() {
                params.push('-');
            }
            let dots = if s.variadic { " ..." } else { "" };
            println!("{n} {ret} {params}{dots}");
        }
    }

    /// Exports of Windows DLLs that weren't used to tune the rules, scored
    /// against Windows metadata, next to what the plain guess scores. Returns
    /// early without System32 or the metadata.
    #[test]
    fn windows_shapes() {
        windows_shapes_in(r"C:\Windows\System32", 8);
    }

    /// The same for 32-bit code.
    #[test]
    fn windows_shapes_x86() {
        windows_shapes_in(r"C:\Windows\SysWOW64", 4);
    }

    fn windows_shapes_in(dir: &str, ptr: u32) {
        const DLLS: [&str; 8] = [
            "ws2_32.dll",
            "winhttp.dll",
            "dbghelp.dll",
            "version.dll",
            "dwmapi.dll",
            "imm32.dll",
            "winmm.dll",
            "crypt32.dll",
        ];
        let sys = std::path::Path::new(dir);
        if let Ok(doc) = crate::pe::parse::load(&sys.join("kernel32.dll")) {
            let start = std::time::Instant::now();
            let shapes = infer(&doc);
            eprintln!(
                "kernel32.dll: {} of {} exports read in {} ms",
                shapes.len(),
                doc.exports.len(),
                start.elapsed().as_millis()
            );
        }
        let (mut n, mut code, mut guess, mut read, mut lost) = (0, 0, 0, 0, 0);
        for name in DLLS {
            let Ok(doc) = crate::pe::parse::load(&sys.join(name)) else {
                eprintln!("{name}: not there");
                continue;
            };
            let start = std::time::Instant::now();
            while super::super::winmd::status(ptr) == super::super::winmd::Status::Loading
                && start.elapsed().as_secs() < 120
            {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let Some(w) = super::super::winmd::global(ptr) else {
                eprintln!("no Windows metadata: skipped");
                return;
            };
            let start = std::time::Instant::now();
            let shapes = infer(&doc);
            let ms = start.elapsed().as_millis();
            let (mut dn, mut dcode, mut dguess, mut dread) = (0, 0, 0, 0);
            let mut wrong = Vec::new();
            for e in &doc.exports {
                let (Some(ename), Some(rva)) = (&e.name, e.rva) else {
                    continue;
                };
                let mut db = crate::ctype::TypeDb::with_prelude(ptr);
                let Some((sig, _)) = w.function(&mut db, &doc.file_name, true, ename) else {
                    continue;
                };
                let k = |t: &crate::ctype::Type| if t.is_float() { 'f' } else { 'i' };
                let want_ret = match sig.ret.bare() {
                    crate::ctype::Type::Void => 'v',
                    t => k(t),
                };
                let want: String = sig.params.iter().map(|p| k(&p.ty)).collect();
                dn += 1;
                // The guess: intptr_t, no parameters.
                if want_ret == 'i' && want.is_empty() {
                    dguess += 1;
                }
                let Some(s) = shapes.get(&rva) else {
                    if want_ret == 'i' && want.is_empty() {
                        dcode += 1;
                    }
                    continue;
                };
                dread += 1;
                let got_ret = match s.ret {
                    None => 'v',
                    Some(k) if k.is_float() => 'f',
                    Some(_) => 'i',
                };
                let got: String = s
                    .params
                    .iter()
                    .map(|k| if k.is_float() { 'f' } else { 'i' })
                    .collect();
                lost += usize::from(want_ret != 'v' && got_ret == 'v');
                if got_ret == want_ret && got == want && s.variadic == sig.variadic {
                    dcode += 1;
                } else {
                    wrong.push(format!(
                        "{ename}: want {want_ret} {want}  got {got_ret} {got}"
                    ));
                }
            }
            eprintln!(
                "{name}: {dn} known, {dread} read in {ms} ms; whole shape right: code {dcode}, guess {dguess}"
            );
            for w in wrong.iter().take(6) {
                eprintln!("    {w}");
            }
            (n, code, guess, read) = (n + dn, code + dcode, guess + dguess, read + dread);
        }
        if n > 0 {
            let pct = |x: usize| 100.0 * x as f64 / n as f64;
            eprintln!(
                "all: {n} known, {read} read; whole shape right: code {code} ({:.1}%), guess {guess} ({:.1}%); results lost (void) {lost}",
                pct(code),
                pct(guess)
            );
            // Well over 70% when this was written; Windows' own builds change.
            assert!(code * 2 > n, "only {code} of {n}");
        }
    }
}
