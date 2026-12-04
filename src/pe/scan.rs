//! Byte-level scans: entropy and printable strings.

use super::model::{Encoding, FoundString};

/// Shannon entropy of a byte slice, 0..=8 bits per byte.
pub fn entropy(bytes: &[u8]) -> f32 {
    if bytes.is_empty() {
        return 0.0;
    }
    let mut counts = [0u32; 256];
    for &b in bytes {
        counts[b as usize] += 1;
    }
    let n = bytes.len() as f32;
    counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = c as f32 / n;
            -p * p.log2()
        })
        .sum()
}

pub const BLOCK: usize = 256;

pub fn block_entropy(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks(BLOCK).map(entropy).collect()
}

fn printable(b: u8) -> bool {
    (0x20..0x7f).contains(&b) || b == b'\t'
}

/// ASCII and UTF-16LE runs of at least `min` printable characters, in file order.
/// `section_of` maps a file offset to a section index.
pub fn strings(
    bytes: &[u8],
    min: usize,
    section_of: impl Fn(usize) -> Option<usize>,
) -> Vec<FoundString> {
    let mut out = Vec::new();

    let mut start = 0;
    let mut run = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if printable(b) {
            if run == 0 {
                start = i;
            }
            run += 1;
        } else {
            if run >= min {
                let text = String::from_utf8_lossy(&bytes[start..i]).into_owned();
                out.push(FoundString {
                    offset: start,
                    encoding: Encoding::Ascii,
                    text,
                    section: section_of(start),
                });
            }
            run = 0;
        }
    }
    if run >= min {
        let text = String::from_utf8_lossy(&bytes[start..]).into_owned();
        out.push(FoundString {
            offset: start,
            encoding: Encoding::Ascii,
            text,
            section: section_of(start),
        });
    }

    // UTF-16LE: printable low byte, zero high byte, at both alignments.
    for align in 0..2 {
        let mut start = align;
        let mut text = String::new();
        let mut i = align;
        while i + 1 < bytes.len() {
            let (lo, hi) = (bytes[i], bytes[i + 1]);
            if hi == 0 && printable(lo) {
                if text.is_empty() {
                    start = i;
                }
                text.push(lo as char);
            } else {
                if text.len() >= min {
                    let t = std::mem::take(&mut text);
                    out.push(FoundString {
                        offset: start,
                        encoding: Encoding::Utf16,
                        text: t,
                        section: section_of(start),
                    });
                }
                text.clear();
            }
            i += 2;
        }
        if text.len() >= min {
            out.push(FoundString {
                offset: start,
                encoding: Encoding::Utf16,
                text,
                section: section_of(start),
            });
        }
    }

    out.sort_by_key(|s| s.offset);
    out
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
}
