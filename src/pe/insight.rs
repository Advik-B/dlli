//! What Overview says beyond the headers: the imphash, the Rich header's
//! tools, TLS callbacks and data past the last section (overlay).

use md5::{Digest, Md5};

use super::imphash_ords;
use super::model::PeDoc;
use super::scan;

/// The imphash, as pefile (and YARA, and VirusTotal) work it out: each
/// import (not delay-loaded ones) as `module.function`, lowercase, the
/// module's .dll/.ocx/.sys dropped, imports by ordinal named from pefile's
/// tables for oleaut32 and ws2_32/wsock32 or else `ordN`; joined by commas
/// and MD5'd. None when nothing is imported.
pub fn imphash(doc: &PeDoc) -> Option<String> {
    let mut parts = Vec::new();
    for m in doc.imports.iter().filter(|m| !m.delay) {
        let dll = m.name.to_lowercase();
        let lib = match dll.rsplit_once('.') {
            Some((stem, "dll" | "ocx" | "sys")) => stem,
            _ => dll.as_str(),
        };
        let table = match dll.as_str() {
            "oleaut32.dll" => Some(imphash_ords::OLEAUT32),
            "ws2_32.dll" | "wsock32.dll" => Some(imphash_ords::WS2_32),
            _ => None,
        };
        for f in &m.functions {
            let name = match (&f.name, f.ordinal) {
                (Some(n), _) => n.to_lowercase(),
                (None, Some(o)) => table
                    .and_then(|t| t.iter().find(|(k, _)| *k == o))
                    .map_or_else(|| format!("ord{o}"), |(_, n)| n.to_lowercase()),
                (None, None) => continue,
            };
            parts.push(format!("{lib}.{name}"));
        }
    }
    if parts.is_empty() {
        return None;
    }
    let digest = Md5::digest(parts.join(",").as_bytes());
    Some(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Data past the end of the last section's bytes, and past the signature
/// when that comes after them: where it starts and how long it is.
pub fn overlay(doc: &PeDoc) -> Option<(usize, usize)> {
    let mut end = doc
        .sections
        .iter()
        .map(|s| s.raw_offset as usize + s.raw_size as usize)
        .max()?;
    // The certificate table's "RVA" is a file offset.
    if let Some(d) = doc.data_dirs.iter().find(|d| d.index == 4 && d.size != 0) {
        let (at, len) = (d.rva as usize, d.size as usize);
        if at >= end {
            end = end.max(at + len);
        }
    }
    let len = doc.bytes.len().checked_sub(end)?;
    (len > 0).then_some((end, len))
}

pub fn overlay_entropy(doc: &PeDoc, at: usize, len: usize) -> f32 {
    scan::entropy(&doc.bytes[at..at + len])
}

/// One tool in the Rich header: what built some of the objects linked in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    pub product: u16,
    pub build: u16,
    pub count: u32,
}

impl Tool {
    /// What the product id stands for, where it's known: Visual Studio
    /// 2015 and later (VC++ 14.x) number their tools from 0xFF.
    pub fn name(&self) -> Option<&'static str> {
        Some(match self.product {
            0x0000 => "Unmarked objects",
            0x0001 => "Imports",
            0x00FF => "Resources (cvtres 14)",
            0x0100 => "Exports (14)",
            0x0101 => "Import library (14)",
            0x0102 => "Linker 14",
            0x0103 => "MASM 14",
            0x0104 => "C (cl 19)",
            0x0105 => "C++ (cl 19)",
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(p: &str) -> PeDoc {
        crate::pe::parse::load(std::path::Path::new(p)).unwrap()
    }

    /// The imphash `dumpbin /imports` gives, worked out the same way in
    /// PowerShell: another reading of the imports, by pefile's rules.
    #[test]
    fn imphash_matches_an_independent_reckoning() {
        let expect = include_str!("imphash_expected.txt");
        let mut checked = 0;
        for line in expect
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        {
            let mut f = line.split('\t');
            let (path, size, hash) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
            // Gone, or updated by Windows since: its hash would be another.
            match std::fs::metadata(path) {
                Ok(m) if m.len().to_string() == size => {}
                _ => continue,
            }
            let doc = load(path);
            assert_eq!(imphash(&doc).as_deref(), Some(hash), "{path}");
            checked += 1;
        }
        assert!(
            checked > 0,
            "none of the files in imphash_expected.txt are as they were"
        );
    }

    #[test]
    fn ordinals_name_from_the_frozen_table() {
        let mut doc = load(r"C:\Windows\System32\kernel32.dll");
        doc.imports = vec![crate::pe::model::ImportModule {
            name: "OLEAUT32.dll".into(),
            delay: false,
            functions: vec![crate::pe::model::ImportFn {
                name: None,
                ordinal: Some(2),
                hint: None,
                demangled: None,
                iat_rva: 0,
            }],
        }];
        let a = imphash(&doc).unwrap();
        doc.imports[0].functions[0].name = Some("SysAllocString".into());
        doc.imports[0].functions[0].ordinal = None;
        assert_eq!(imphash(&doc).unwrap(), a);
        // Not in a table: ordN.
        doc.imports[0].name = "foo.dll".into();
        doc.imports[0].functions[0].name = None;
        doc.imports[0].functions[0].ordinal = Some(7);
        let digest = Md5::digest(b"foo.ord7");
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(imphash(&doc).unwrap(), hex);
    }

    #[test]
    fn no_overlay_in_a_system_dll() {
        let doc = load(r"C:\Windows\System32\kernel32.dll");
        assert_eq!(overlay(&doc), None);
    }
}
