//! What the parent and the `--call` child say to each other. The request goes
//! in as one JSON document on stdin; replies come back as JSON lines on a
//! named pipe, so whatever the module prints on stdout stays its own.
//!
//! Everything here is already in machine terms: blocks of bytes, where their
//! addresses go, and register or stack words. The child knows no C types.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Export {
    Name(String),
    Ordinal(u16),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub module: PathBuf,
    pub export: Export,
    /// `\\.\pipe\...` for the replies.
    pub pipe: String,
    pub plan: Plan,
}

/// Memory the child allocates, each block followed by a guard page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Block {
    #[serde(with = "hex")]
    pub bytes: Vec<u8>,
    pub align: u32,
}

/// Write the address of `target` (plus `add`) at `offset` in `block`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fixup {
    pub block: usize,
    pub offset: u32,
    pub target: usize,
    pub add: u32,
}

/// One register or stack word.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Slot {
    Word(u64),
    Addr { block: usize, add: u32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Abi {
    /// Win64: slot i goes in the i-th register pair (rcx/xmm0 ...), then the stack.
    X64 { slots: Vec<Slot> },
    /// 32-bit: stack words in push order reversed (word 0 is at [esp]), and
    /// ecx/edx for fastcall and thiscall.
    X86 {
        stack: Vec<Slot>,
        ecx: Option<Slot>,
        edx: Option<Slot>,
        /// The return comes back on the x87 stack.
        float_ret: bool,
    },
}

/// Where a pointer to follow after the call lives.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum At {
    /// The return value (rax / eax).
    Ret,
    /// Inside one of the blocks.
    Block { block: usize, offset: u32 },
    /// Inside the memory the enclosing follow fetched.
    Parent { offset: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Fetch {
    Bytes(u32),
    /// NUL-terminated, 1- or 2-byte units, at most this many bytes.
    Str8(u32),
    Str16(u32),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Follow {
    pub at: At,
    pub fetch: Fetch,
    pub then: Vec<Follow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The pointer size the parent laid things out for; the child checks it.
    pub ptr: u32,
    pub blocks: Vec<Block>,
    pub fixups: Vec<Fixup>,
    pub abi: Abi,
    pub follows: Vec<Follow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fetched {
    /// The pointer's value.
    pub addr: u64,
    /// None when the memory couldn't be read (or the pointer was NULL).
    #[serde(with = "hex_opt")]
    pub bytes: Option<Vec<u8>>,
    pub then: Vec<Fetched>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Stage {
    Request,
    Load,
    Lookup,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Regs {
    /// rax / eax (edx in the high half on x86).
    pub ret: u64,
    /// xmm0's low 64 bits on x64; st0 as a double on x86.
    pub float: u64,
    /// Bytes the callee popped (x86 only).
    pub popped: Option<u32>,
}

/// What the child writes back on its pipe, a line of JSON each.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Message {
    /// The module is loaded; the call comes next.
    Loaded,
    /// Its last word.
    End(Reply),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    Failed {
        stage: Stage,
        code: u32,
        message: String,
    },
    Done {
        regs: Regs,
        last_error: u32,
        micros: u64,
        /// Where each block ended up.
        addrs: Vec<u64>,
        /// Every block after the call.
        #[serde(with = "hex_vec")]
        blocks: Vec<Vec<u8>>,
        follows: Vec<Fetched>,
    },
    Crashed {
        code: u32,
        addr: u64,
        /// The module the faulting address is in, and its offset there.
        module: Option<(String, u64)>,
        /// For an access violation: (0 read, 1 write, 8 execute) and the address touched.
        access: Option<(u64, u64)>,
    },
}

fn to_hex(b: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(b.len() * 2);
    for &x in b {
        s.push(D[(x >> 4) as usize] as char);
        s.push(D[(x & 15) as usize] as char);
    }
    s
}

fn from_hex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err("odd hex length".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

mod hex {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&super::to_hex(b))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        super::from_hex(&s).map_err(serde::de::Error::custom)
    }
}

mod hex_opt {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(b: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        match b {
            Some(b) => s.serialize_some(&super::to_hex(b)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        Option::<String>::deserialize(d)?
            .map(|s| super::from_hex(&s).map_err(serde::de::Error::custom))
            .transpose()
    }
}

mod hex_vec {
    use serde::{Deserialize, Deserializer, Serializer, ser::SerializeSeq};

    pub fn serialize<S: Serializer>(v: &[Vec<u8>], s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(v.len()))?;
        for b in v {
            seq.serialize_element(&super::to_hex(b))?;
        }
        seq.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Vec<u8>>, D::Error> {
        Vec::<String>::deserialize(d)?
            .iter()
            .map(|s| super::from_hex(s).map_err(serde::de::Error::custom))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_replies_round_trip() {
        let req = Request {
            module: PathBuf::from(r"C:\Windows\System32\kernel32.dll"),
            export: Export::Name("GetSystemTime".into()),
            pipe: r"\\.\pipe\dlli-call-1-1".into(),
            plan: Plan {
                ptr: 8,
                blocks: vec![Block {
                    bytes: vec![0, 1, 0xfe, 0xff],
                    align: 2,
                }],
                fixups: vec![],
                abi: Abi::X64 {
                    slots: vec![Slot::Addr { block: 0, add: 0 }, Slot::Word(7)],
                },
                follows: vec![Follow {
                    at: At::Ret,
                    fetch: Fetch::Str16(512),
                    then: vec![],
                }],
            },
        };
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains("\"0001feff\""));
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), req);

        let reply = Reply::Done {
            regs: Regs {
                ret: 1,
                float: 0,
                popped: None,
            },
            last_error: 0,
            micros: 3,
            addrs: vec![0x1000],
            blocks: vec![vec![9, 9]],
            follows: vec![Fetched {
                addr: 5,
                bytes: None,
                then: vec![],
            }],
        };
        let line = serde_json::to_string(&reply).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<Reply>(&line).unwrap(), reply);
    }
}
