//! Byte-level scans: entropy and printable strings. A big file's take a
//! while, so they run as a background job that hands results over in file
//! order as it goes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, OnceLock};

use super::model::{Encoding, FoundString};

/// Shannon entropy of a byte slice, 0..=8 bits per byte.
pub fn entropy(bytes: &[u8]) -> f32 {
    let mut counts = [0u64; 256];
    tally(&mut counts, bytes);
    entropy_of(&counts)
}

fn tally(counts: &mut [u64; 256], bytes: &[u8]) {
    for &b in bytes {
        counts[b as usize] += 1;
    }
}

/// Entropy from byte counts, so a long run can be counted piece by piece.
fn entropy_of(counts: &[u64; 256]) -> f32 {
    let n = counts.iter().sum::<u64>() as f64;
    if n == 0.0 {
        return 0.0;
    }
    counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = (c as f64 / n) as f32;
            -p * p.log2()
        })
        .sum()
}

pub const BLOCK: usize = 256;

/// c·log2(c) for every count a block can have, so a block's entropy needs
/// no logarithms: H = log2(n) − Σ c·log2(c) / n.
fn clog2() -> &'static [f32; BLOCK + 1] {
    static T: OnceLock<[f32; BLOCK + 1]> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = [0.0; BLOCK + 1];
        for (c, v) in t.iter_mut().enumerate().skip(1) {
            *v = c as f32 * (c as f32).log2();
        }
        t
    })
}

/// The entropy of one block of at most BLOCK bytes.
fn block(b: &[u8]) -> f32 {
    let t = clog2();
    let mut counts = [0u16; 256];
    for &x in b {
        counts[x as usize] += 1;
    }
    let n = b.len() as f32;
    let s: f32 = counts.iter().map(|&c| t[c as usize]).sum();
    (n.log2() - s / n).max(0.0)
}

pub fn block_entropy(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks(BLOCK).map(block).collect()
}

fn printable(b: u8) -> bool {
    (0x20..0x7f).contains(&b) || b == b'\t'
}

/// ASCII and UTF-16LE runs of at least `min` printable characters, in file order.
/// `section_of` maps a file offset to a section index.
/// All at once, for tests; the app goes a piece at a time with `Scan`.
#[cfg(test)]
pub fn strings(
    bytes: &[u8],
    min: usize,
    section_of: impl Fn(usize) -> Option<usize>,
) -> Vec<FoundString> {
    Strings::new(bytes, min).advance(bytes.len(), &section_of)
}

/// Finds strings a piece of the file at a time. What it hands back is in
/// file order, and nothing found later goes before it.
pub struct Strings<'a> {
    bytes: &'a [u8],
    min: usize,
    /// ASCII: the next byte, and the run so far (start, length).
    at: usize,
    ascii: (usize, usize),
    /// UTF-16LE at each alignment: the next byte, and the run so far.
    wide: [(usize, usize, usize); 2],
    /// Found, but a run still open may start before them.
    held: Vec<FoundString>,
}

impl<'a> Strings<'a> {
    pub fn new(bytes: &'a [u8], min: usize) -> Self {
        Self {
            bytes,
            min,
            at: 0,
            ascii: (0, 0),
            wide: [(0, 0, 0), (1, 0, 0)],
            held: Vec::new(),
        }
    }

    /// Scans up to byte `to` and returns what's sure to come before
    /// anything still to be found.
    pub fn advance(
        &mut self,
        to: usize,
        section_of: &impl Fn(usize) -> Option<usize>,
    ) -> Vec<FoundString> {
        let bytes = self.bytes;
        let len = bytes.len();
        let to = to.min(len);
        let end = to == len;
        let min = self.min;
        let found = |held: &mut Vec<FoundString>, offset, encoding, text| {
            held.push(FoundString {
                offset,
                encoding,
                text,
                section: section_of(offset),
            })
        };

        let (mut start, mut run) = self.ascii;
        let from = self.at.min(to);
        for (k, &b) in bytes[from..to].iter().enumerate() {
            let i = from + k;
            if printable(b) {
                if run == 0 {
                    start = i;
                }
                run += 1;
            } else {
                if run >= min {
                    let text = String::from_utf8_lossy(&bytes[start..i]).into_owned();
                    found(&mut self.held, start, Encoding::Ascii, text);
                }
                run = 0;
            }
        }
        if end && run >= min {
            let text = String::from_utf8_lossy(&bytes[start..]).into_owned();
            found(&mut self.held, start, Encoding::Ascii, text);
            run = 0;
        }
        self.at = to;
        self.ascii = (start, run);

        // UTF-16LE: printable low byte, zero high byte, at both alignments.
        let wide = |start: usize, run: usize| -> String {
            (0..run).map(|k| bytes[start + 2 * k] as char).collect()
        };
        for w in &mut self.wide {
            let (mut i, mut start, mut run) = *w;
            while i + 1 < len && i < to {
                let (lo, hi) = (bytes[i], bytes[i + 1]);
                if hi == 0 && printable(lo) {
                    if run == 0 {
                        start = i;
                    }
                    run += 1;
                } else {
                    if run >= min {
                        found(&mut self.held, start, Encoding::Utf16, wide(start, run));
                    }
                    run = 0;
                }
                i += 2;
            }
            if end && run >= min {
                found(&mut self.held, start, Encoding::Utf16, wide(start, run));
                run = 0;
            }
            *w = (i, start, run);
        }

        // Hand over what no open run can come before.
        let open = [
            (self.ascii.1 > 0).then_some(self.ascii.0),
            (self.wide[0].2 > 0).then_some(self.wide[0].1),
            (self.wide[1].2 > 0).then_some(self.wide[1].1),
        ]
        .into_iter()
        .flatten()
        .min()
        .filter(|_| !end);
        self.held.sort_by_key(|s| s.offset);
        let n = match open {
            Some(o) => self.held.partition_point(|s| s.offset < o),
            None => self.held.len(),
        };
        if n == self.held.len() {
            std::mem::take(&mut self.held)
        } else {
            self.held.drain(..n).collect()
        }
    }
}

/// What a scan found in the next piece of the file.
pub struct Batch {
    pub strings: Vec<FoundString>,
    /// The entropy of the piece's blocks, following on from the last.
    pub blocks: Vec<f32>,
    /// How far into the file the scan has got.
    pub done: usize,
    /// The overlay's entropy, in the batch that finishes it.
    pub overlay: Option<f32>,
}

/// Strings and block entropy for a whole file, on a thread of their own.
/// Dropping it stops the thread.
pub struct Scan {
    rx: Receiver<Batch>,
    cancel: Arc<AtomicBool>,
    pub total: usize,
    pub done: usize,
}

/// How much a batch covers: whole blocks, and a few a second for a big file.
const STEP: usize = 1 << 20;

impl Scan {
    /// `sections` are the sections' raw (start, end) offsets, in order;
    /// `overlay` is where data past the image is (start, length), to work
    /// out its entropy; `wake` is called when there's something to take.
    pub fn start(
        bytes: Arc<[u8]>,
        sections: Vec<(usize, usize)>,
        overlay: Option<(usize, usize)>,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let total = bytes.len();
        std::thread::spawn(move || {
            let section_of = |off: usize| sections.iter().position(|&(s, e)| off >= s && off < e);
            let mut st = Strings::new(&bytes, 5);
            let mut at = 0;
            let mut over = [0u64; 256];
            loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let to = (at + STEP).min(bytes.len());
                let overlay = overlay.and_then(|(o, len)| {
                    let (a, b) = (at.max(o), to.min(o + len));
                    if a < b {
                        tally(&mut over, &bytes[a..b]);
                    }
                    (at < o + len && to >= o + len).then(|| entropy_of(&over))
                });
                let batch = Batch {
                    strings: st.advance(to, &section_of),
                    blocks: block_entropy(&bytes[at..to]),
                    done: to,
                    overlay,
                };
                at = to;
                if tx.send(batch).is_err() {
                    return;
                }
                wake();
                if at >= bytes.len() {
                    return;
                }
            }
        });
        Self {
            rx,
            cancel,
            total,
            done: 0,
        }
    }

    /// Hands what's come in to `take`. True once the whole file is done.
    pub fn poll(&mut self, mut take: impl FnMut(Batch)) -> bool {
        while let Ok(b) = self.rx.try_recv() {
            self.done = b.done;
            take(b);
        }
        self.done >= self.total
    }

    /// How far it's got, 0..=1.
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            1.0
        } else {
            self.done as f32 / self.total as f32
        }
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entropy_bounds() {
        assert_eq!(entropy(&[0; 100]), 0.0);
        let all: Vec<u8> = (0..=255).collect();
        assert!((entropy(&all) - 8.0).abs() < 1e-4);
    }

    #[test]
    fn finds_both_encodings() {
        let mut data = b"\x00\x01hello world\x00\x02".to_vec();
        data.extend("wide!".encode_utf16().flat_map(|c| c.to_le_bytes()));
        data.extend([0, 0]);
        let found = strings(&data, 5, |_| None);
        assert!(
            found
                .iter()
                .any(|s| s.text == "hello world" && s.encoding == Encoding::Ascii)
        );
        assert!(
            found
                .iter()
                .any(|s| s.text == "wide!" && s.encoding == Encoding::Utf16)
        );
    }
    /// The scanner as it was, all at once, to hold the streaming one to.
    fn reference(bytes: &[u8], min: usize) -> Vec<(usize, Encoding, String)> {
        let mut out = Vec::new();
        let (mut start, mut run) = (0, 0);
        for (i, &b) in bytes.iter().enumerate() {
            if printable(b) {
                if run == 0 {
                    start = i;
                }
                run += 1;
            } else {
                if run >= min {
                    out.push((
                        start,
                        Encoding::Ascii,
                        String::from_utf8_lossy(&bytes[start..i]).into_owned(),
                    ));
                }
                run = 0;
            }
        }
        if run >= min {
            out.push((
                start,
                Encoding::Ascii,
                String::from_utf8_lossy(&bytes[start..]).into_owned(),
            ));
        }
        for align in 0..2 {
            let (mut start, mut text, mut i) = (align, String::new(), align);
            while i + 1 < bytes.len() {
                if bytes[i + 1] == 0 && printable(bytes[i]) {
                    if text.is_empty() {
                        start = i;
                    }
                    text.push(bytes[i] as char);
                } else {
                    if text.len() >= min {
                        out.push((start, Encoding::Utf16, std::mem::take(&mut text)));
                    }
                    text.clear();
                }
                i += 2;
            }
            if text.len() >= min {
                out.push((start, Encoding::Utf16, text));
            }
        }
        out.sort_by_key(|s| s.0);
        out
    }

    fn sample() -> Vec<u8> {
        // Text, wide text at both alignments, runs across any boundary,
        // and noise between.
        let mut d = Vec::new();
        let mut x: u32 = 12345;
        for k in 0..400 {
            d.extend(format!("ascii run {k} ").bytes());
            let pad = (k % 2) as usize;
            d.extend(std::iter::repeat_n(0x01, pad));
            d.extend(
                format!("wide{k}")
                    .encode_utf16()
                    .flat_map(|c| c.to_le_bytes()),
            );
            for _ in 0..(k % 13) {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                d.push((x >> 16) as u8);
            }
        }
        d.extend(b"ends on a run");
        d
    }

    #[test]
    fn streaming_finds_what_one_pass_does() {
        let mut files = vec![sample()];
        if let Ok(k) = std::fs::read(r"C:\Windows\System32\kernel32.dll") {
            files.push(k);
        }
        for bytes in &files {
            let want = reference(bytes, 5);
            for step in [1, 7, 64, 4096, 1 << 20] {
                let mut st = Strings::new(bytes, 5);
                let mut got = Vec::new();
                let mut at = 0;
                while at < bytes.len() {
                    at = (at + step).min(bytes.len());
                    got.extend(st.advance(at, &|_| None));
                }
                let got: Vec<_> = got
                    .into_iter()
                    .map(|s| (s.offset, s.encoding, s.text))
                    .collect();
                assert_eq!(got.len(), want.len(), "step {step}");
                assert!(got == want, "step {step}: they differ");
            }
        }
    }

    #[test]
    fn block_entropy_matches_entropy() {
        let bytes = sample();
        for (k, e) in block_entropy(&bytes).into_iter().enumerate() {
            let b = &bytes[k * BLOCK..((k + 1) * BLOCK).min(bytes.len())];
            assert!(
                (e - entropy(b)).abs() < 1e-3,
                "block {k}: {e} vs {}",
                entropy(b)
            );
        }
        assert_eq!(block_entropy(&[7; 300]), vec![0.0, 0.0]);
    }

    #[test]
    fn a_scan_reports_the_whole_file() {
        let bytes: Arc<[u8]> = sample().into();
        let mut scan = Scan::start(bytes.clone(), vec![(0, 100)], None, || {});
        let (mut strings, mut blocks) = (Vec::new(), Vec::new());
        while !scan.poll(|b| {
            strings.extend(b.strings);
            blocks.extend(b.blocks);
        }) {
            std::thread::yield_now();
        }
        assert_eq!(strings.len(), reference(&bytes, 5).len());
        assert_eq!(blocks.len(), bytes.len().div_ceil(BLOCK));
        assert_eq!(strings[0].section, Some(0));
        assert!((scan.fraction() - 1.0).abs() < f32::EPSILON);
    }

    /// The overlay is counted a step at a time; the sum must come out as
    /// the entropy of the whole run.
    #[test]
    fn overlay_entropy_across_steps() {
        let mut x: u32 = 99;
        let bytes: Arc<[u8]> = (0..STEP * 3 + 777)
            .map(|i| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                // Skewed, so the answer isn't just 8.
                ((x >> 16) as u8) & if i % 3 == 0 { 0x0F } else { 0xFF }
            })
            .collect::<Vec<_>>()
            .into();
        let (at, len) = (STEP / 2 + 5, STEP * 2 + 100);
        let mut scan = Scan::start(bytes.clone(), vec![], Some((at, len)), || {});
        let mut got = Vec::new();
        while !scan.poll(|b| got.extend(b.overlay)) {
            std::thread::yield_now();
        }
        assert_eq!(got.len(), 1);
        let want = entropy(&bytes[at..at + len]);
        assert!((got[0] - want).abs() < 1e-4, "{} vs {want}", got[0]);
    }
}
