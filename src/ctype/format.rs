//! Values as text: what the argument fields accept and the results show.

use super::{Type, TypeDb};

/// An integer as a C programmer would write it: `42`, `-1`, `0x1F`, `0b101`,
/// `'A'`, `TRUE`, a `#define` or enum name, or several of those joined by `|`.
pub fn parse_int(text: &str, db: &TypeDb) -> Result<i64, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("type a number".into());
    }
    let mut v = 0i64;
    for part in text.split('|') {
        v |= atom(part.trim(), db)?;
    }
    Ok(v)
}

fn atom(s: &str, db: &TypeDb) -> Result<i64, String> {
    if s.is_empty() {
        return Err("empty value".into());
    }
    match s {
        "true" => return Ok(1),
        "false" | "NULL" | "nullptr" => return Ok(0),
        _ => {}
    }
    let quoted = s.strip_prefix('L').unwrap_or(s);
    if let Some(inner) = quoted.strip_prefix('\'').and_then(|q| q.strip_suffix('\'')) {
        let c: Vec<char> = unescape(inner).chars().collect();
        return match c.as_slice() {
            [c] => Ok(*c as i64),
            _ => Err(format!("{s} isn't one character")),
        };
    }
    if let Some(rest) = s.strip_prefix('-') {
        return atom(rest.trim(), db).map(i64::wrapping_neg);
    }
    if let Some(rest) = s.strip_prefix('~') {
        return atom(rest.trim(), db).map(|v| !v);
    }
    if s.starts_with(|c: char| c.is_ascii_digit()) {
        let clean: String = s
            .to_ascii_lowercase()
            .chars()
            .filter(|&c| c != '_')
            .collect();
        let clean = clean.trim_end_matches(['u', 'l']);
        let parsed = if let Some(h) = clean.strip_prefix("0x") {
            u64::from_str_radix(h, 16)
        } else if let Some(b) = clean.strip_prefix("0b") {
            u64::from_str_radix(b, 2)
        } else {
            clean.parse::<u64>()
        };
        return parsed
            .map(|v| v as i64)
            .map_err(|_| format!("`{s}` isn't a number"));
    }
    db.consts
        .get(s)
        .copied()
        .ok_or_else(|| format!("`{s}` isn't a number or a known constant"))
}

pub fn parse_float(text: &str) -> Result<f64, String> {
    let t = text.trim().trim_end_matches(['f', 'F']);
    match t {
        "inf" | "INF" | "infinity" => Ok(f64::INFINITY),
        "-inf" | "-INF" => Ok(f64::NEG_INFINITY),
        "nan" | "NaN" | "NAN" => Ok(f64::NAN),
        _ => t
            .parse()
            .map_err(|_| format!("`{}` isn't a number", text.trim())),
    }
}

/// `v` (the low `bytes` of it) sign- or zero-extended.
pub fn extend(v: u64, bytes: u32, signed: bool) -> i64 {
    if bytes >= 8 {
        return v as i64;
    }
    let bits = bytes * 8;
    let masked = v & ((1u64 << bits) - 1);
    if signed && (masked >> (bits - 1)) & 1 == 1 {
        (masked | !((1u64 << bits) - 1)) as i64
    } else {
        masked as i64
    }
}

/// How an integer of type `ty` reads: by its enum constant, as TRUE/FALSE
/// for a BOOL, in hex for an HRESULT, with hex alongside big numbers.
pub fn int_text(v: i64, ty: &Type, db: &TypeDb) -> String {
    let size = db.size_of(ty).clamp(1, 8);
    match ty.bare() {
        Type::Bool => return if v != 0 { "true" } else { "false" }.into(),
        Type::Char8 | Type::Char16 => {
            let c = extend(v as u64, size, false) as u32;
            return match char::from_u32(c) {
                Some(ch) if !ch.is_control() && c != 0 => format!("'{ch}' ({c})"),
                _ => c.to_string(),
            };
        }
        Type::Enum(i) => {
            let v = extend(v as u64, size, true);
            if let Some((name, _)) = db.enums[*i].consts.iter().find(|(_, c)| *c == v) {
                return format!("{name} ({v})");
            }
            return v.to_string();
        }
        _ => {}
    }
    let signed = matches!(ty.bare(), Type::Int { signed: true, .. });
    if ty.is_alias("HRESULT") || ty.is_alias("NTSTATUS") {
        return format!("0x{:08X}", v as u32);
    }
    let n = extend(v as u64, size, signed);
    if ty.is_alias("BOOL") || ty.is_alias("BOOLEAN") {
        return match n {
            0 => "FALSE (0)".into(),
            1 => "TRUE (1)".into(),
            n => format!("TRUE ({n})"),
        };
    }
    let unsigned = extend(v as u64, size, false) as u64;
    if !(-0xFFFF..=0xFFFF).contains(&n) {
        format!("{n} (0x{unsigned:0w$X})", w = size as usize * 2)
    } else {
        n.to_string()
    }
}

/// `NULL` or `0x000001F2A3B40000`.
pub fn ptr_text(v: u64, ptr: u32) -> String {
    if v == 0 {
        "NULL".into()
    } else {
        format!("0x{:0w$X}", v, w = ptr as usize * 2)
    }
}

pub fn float_text(f: f64) -> String {
    if f.is_finite() && f == f.trunc() && f.abs() < 1e15 {
        format!("{f:.1}")
    } else {
        format!("{f}")
    }
}

/// A string as C would write it, without the quotes.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c if c.is_control() => out.push_str(&format!("\\x{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// `\n`, `\t`, `\\`, `\0`, `\xNN`, `\uNNNN` in typed text.
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some('x') | Some('u') => {
                let mut hex = String::new();
                while hex.len() < 4 && it.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                    hex.push(it.next().unwrap());
                }
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(ch) => out.push(ch),
                    None => out.push_str(&format!("\\x{hex}")),
                }
            }
            Some(c) => out.push(c),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctype::cparse::{Mode, parse};

    #[test]
    fn integers_in() {
        let mut db = TypeDb::with_prelude(8);
        parse(
            &mut db,
            "#define GENERIC_READ 0x80000000L\nenum { A = 1, B = 4 };",
            Mode::C,
        )
        .unwrap();
        assert_eq!(parse_int("42", &db), Ok(42));
        assert_eq!(parse_int("-1", &db), Ok(-1));
        assert_eq!(parse_int("0x1F", &db), Ok(31));
        assert_eq!(parse_int("0b101", &db), Ok(5));
        assert_eq!(parse_int("1_000", &db), Ok(1000));
        assert_eq!(parse_int("'A'", &db), Ok(65));
        assert_eq!(parse_int("L'\\n'", &db), Ok(10));
        assert_eq!(parse_int("TRUE", &db), Ok(1));
        assert_eq!(parse_int("GENERIC_READ", &db), Ok(0x8000_0000));
        assert_eq!(parse_int("A | B", &db), Ok(5));
        assert_eq!(parse_int("0xFFFFFFFFFFFFFFFF", &db), Ok(-1));
        assert!(parse_int("BOGUS", &db).unwrap_err().contains("BOGUS"));
        assert!(parse_int("", &db).is_err());
    }

    #[test]
    fn integers_out() {
        let db = TypeDb::with_prelude(8);
        let t = |n: &str| db.typedefs[n].clone();
        assert_eq!(int_text(1, &t("BOOL"), &db), "TRUE (1)");
        assert_eq!(int_text(0x8007_0002, &t("HRESULT"), &db), "0x80070002");
        assert_eq!(int_text(-1, &t("DWORD"), &db), "4294967295 (0xFFFFFFFF)");
        assert_eq!(int_text(-1, &t("LONG"), &db), "-1");
        assert_eq!(int_text(65, &t("WCHAR"), &db), "'A' (65)");
        assert_eq!(ptr_text(0x1000, 8), "0x0000000000001000");
        assert_eq!(ptr_text(0, 4), "NULL");
        assert_eq!(float_text(1024.0), "1024.0");
        assert_eq!(float_text(0.1), "0.1");
    }

    #[test]
    fn strings_round_trip() {
        let s = "a\tb\n\"c\"\\\0";
        assert_eq!(unescape(&escape(s)), s);
        assert_eq!(unescape("\\x41\\u00e9"), "Aé");
    }
}
