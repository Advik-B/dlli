//! String tables. Each `STRING` resource is a block of 16: block `n` holds
//! IDs `(n - 1) * 16` to `(n - 1) * 16 + 15`, each a length and that many
//! UTF-16 units (no terminator). Empty slots are IDs the program never used.

use super::Rd;

/// The strings of block `name` (`#n`), as (ID, text), empty slots left out.
pub fn string_block(name: &str, b: &[u8]) -> Result<Vec<(u32, String)>, String> {
    let n: u32 = name
        .strip_prefix('#')
        .and_then(|n| n.parse().ok())
        .filter(|n| (1..=4096).contains(n))
        .ok_or_else(|| format!("{name} isn't a string block number"))?;
    let first = (n - 1) * 16;
    let mut r = Rd {
        what: "string block",
        b,
        at: 0,
    };
    let mut out = Vec::new();
    for i in 0..16 {
        let len = r.u16().map_err(|_| "string block is cut short")? as usize;
        let units = b
            .get(r.at..r.at + len * 2)
            .ok_or("string block is cut short")?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&u| u16::from_le_bytes(u))
            .collect::<Vec<_>>();
        r.at += len * 2;
        if len > 0 {
            out.push((first + i, String::from_utf16_lossy(&units)));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::res::tests::system_mui;

    fn block(strings: &[&str]) -> Vec<u8> {
        let mut b = Vec::new();
        for s in strings
            .iter()
            .copied()
            .chain(std::iter::repeat(""))
            .take(16)
        {
            let units: Vec<u16> = s.encode_utf16().collect();
            b.extend((units.len() as u16).to_le_bytes());
            b.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        }
        b
    }

    #[test]
    fn ids_come_from_the_block_number() {
        let b = block(&["", "Open", "", "Save as…"]);
        let s = string_block("#3", &b).unwrap();
        assert_eq!(
            s,
            vec![(33, "Open".to_owned()), (35, "Save as…".to_owned())]
        );
        assert!(string_block("#0", &b).is_err());
        assert!(string_block("NAMED", &b).is_err());
        assert!(string_block("#1", &b[..b.len() - 3]).is_err());
    }

    #[test]
    fn real_string_tables_parse() {
        let doc = crate::pe::parse::load(&system_mui("regedit.exe")).unwrap();
        let mut total = 0;
        for r in doc.resources.iter().filter(|r| r.kind == "STRING") {
            let s = string_block(&r.name, &doc.bytes[r.offset.unwrap()..][..r.size as usize])
                .unwrap_or_else(|e| panic!("{}: {e}", r.name));
            total += s.len();
        }
        assert!(total > 10, "{total} strings");
    }
}
