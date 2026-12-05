//! Damaged files: real modules with bytes changed, cut short or pointed at
//! nonsense, through the parser and every resource decoder. Tests build
//! with overflow checks, so arithmetic that wraps fails here too. Nothing
//! may panic: a bad file opens with warnings, or doesn't open, and says why.

use std::path::Path;
use std::sync::Arc;

use super::parse::parse;
use super::res;

/// xorshift64*: the same damage every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn u32(&mut self) -> u32 {
        self.next() as u32
    }
}

fn u32_at(b: &[u8], at: usize) -> usize {
    b.get(at..at + 4)
        .map_or(0, |s| u32::from_le_bytes(s.try_into().unwrap()) as usize)
}

/// One kind of damage to a whole file.
fn damage(b: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut v = b.to_vec();
    let pe = u32_at(b, 0x3C);
    let opt = pe + 24;
    let pe64 = b.get(opt..opt + 2) == Some(&[0x0B, 0x02]);
    let dirs = opt + if pe64 { 112 } else { 96 };
    let nsec = b.get(pe + 6).copied().unwrap_or(0) as usize;
    let sec = opt + b.get(pe + 20).copied().unwrap_or(0) as usize;
    let put = |v: &mut Vec<u8>, at: usize, x: u32| {
        if let Some(s) = v.get_mut(at..at + 4) {
            s.copy_from_slice(&x.to_le_bytes());
        }
    };
    match rng.below(6) {
        // Cut short anywhere.
        0 => v.truncate(rng.below(b.len())),
        // Noise in the headers.
        1 => {
            for _ in 0..1 + rng.below(16) {
                let at = rng.below(0x1000.min(v.len()));
                v[at] = rng.next() as u8;
            }
        }
        // Noise anywhere.
        2 => {
            for _ in 0..1 + rng.below(64) {
                let at = rng.below(v.len());
                v[at] = rng.next() as u8;
            }
        }
        // A data directory pointing anywhere, of any size.
        3 => {
            let d = dirs + rng.below(16) * 8;
            let (a, s) = match rng.below(3) {
                0 => (rng.u32(), rng.u32()),
                1 => (0xFFFF_F000 | rng.u32() & 0xFFF, 0x7FFF_FFFF),
                _ => (rng.u32() % 0x10_0000, rng.u32() % 0x1000),
            };
            put(&mut v, d, a);
            put(&mut v, d + 4, s);
        }
        // A section header with nonsense in it.
        4 if nsec > 0 => {
            let s = sec + rng.below(nsec) * 40;
            let field = [8, 12, 16, 20][rng.below(4)];
            let x = if rng.below(2) == 0 {
                rng.u32()
            } else {
                0xFFFF_FF00
            };
            put(&mut v, s + field, x);
        }
        // Inside the resource data: the directory and what it points at.
        _ => {
            let rsrc = u32_at(b, dirs + 2 * 8);
            for _ in 0..1 + rng.below(32) {
                let at = (rsrc + rng.below(0x4000)).min(v.len().saturating_sub(1));
                if let Some(x) = v.get_mut(at) {
                    *x = rng.next() as u8;
                }
            }
        }
    }
    v
}

/// Every decoder that might read `r`'s bytes.
fn decode_all(kind: &str, name: &str, b: &[u8]) {
    match kind {
        "DIALOG" => drop(res::dialog(b)),
        "MENU" => drop(res::menu(b)),
        "STRING" => drop(res::string_block(name, b)),
        "BITMAP" => drop(res::bitmap(b)),
        "ICON" => drop(res::icon(b)),
        "CURSOR" => drop(res::cursor(b)),
        "GROUP_ICON" | "GROUP_CURSOR" => drop(res::group(b)),
        _ => {
            // Anything else: try them all, as a file may lie about kinds.
            drop(res::dialog(b));
            drop(res::menu(b));
            drop(res::bitmap(b));
            drop(res::icon(b));
            drop(res::group(b));
        }
    }
}

fn exercise(path: &Path, bytes: Vec<u8>, rng: &mut Rng) {
    let Ok(doc) = parse(path, Arc::from(bytes)) else {
        return;
    };
    for _ in 0..64 {
        let rva = rng.u32();
        let _ = doc.rva_to_offset(rva);
        let _ = doc.offset_to_rva(rng.below(doc.bytes.len() * 2));
    }
    for r in doc.resources.iter().take(400) {
        let Some(at) = r.offset else { continue };
        let Some(b) = doc.bytes.get(at..at.saturating_add(r.size as usize)) else {
            continue;
        };
        decode_all(&r.kind, &r.name, b);
        // The resource itself damaged: cut, and with noise in it.
        decode_all(&r.kind, &r.name, &b[..rng.below(b.len() + 1)]);
        if !b.is_empty() {
            let mut d = b.to_vec();
            for _ in 0..1 + rng.below(8) {
                let i = rng.below(d.len());
                d[i] = rng.next() as u8;
            }
            decode_all(&r.kind, &r.name, &d);
        }
    }
}

#[cfg(windows)]
#[test]
fn damaged_files_never_panic() {
    let sys = crate::pe::deps::system_dir(true);
    let win = crate::pe::deps::windows_dir();
    let files = [
        sys.join("kernel32.dll"),
        win.join("SysWOW64").join("kernel32.dll"),
        sys.join("en-US").join("comdlg32.dll.mui"),
        sys.join("en-US").join("user32.dll.mui"),
        win.join("en-US").join("notepad.exe.mui"),
    ];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut tried = 0;
    for f in files.iter().filter(|f| f.exists()) {
        let bytes = std::fs::read(f).unwrap();
        // The file as it is, then damaged.
        exercise(f, bytes.clone(), &mut rng);
        for _ in 0..48 {
            let d = damage(&bytes, &mut rng);
            exercise(f, d, &mut rng);
            tried += 1;
        }
    }
    assert!(tried > 0, "no system files to damage");
}
