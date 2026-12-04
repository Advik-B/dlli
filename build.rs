//! Turns the design system's web assets into things egui can use:
//! - `TUI/fonts/*.woff2` -> TTF (egui can't read WOFF2). GPOS is always
//!   stripped so kerning stays off and every glyph keeps its cell. JetBrains
//!   Mono comes twice: `<name>.ttf` keeps GSUB (its ligatures are cell-width),
//!   `<name>-plain.ttf` drops it too, for hex dumps and other raw data.
//! - `TUI/tokens.json` -> `tokens.rs` with a `Palette` per theme, durations
//!   and easing curves.

use std::{env, fmt::Write as _, fs, path::Path};

const FONTS: &[&str] = &[
    "JetBrainsMono-Regular",
    "JetBrainsMono-Bold",
    "JetBrainsMono-Italic",
    "JetBrainsMono-BoldItalic",
    "TUIBraille",
    "TUISymbols",
    "TUISymbols-MD",
];

const THEMES: &[(&str, &str)] = &[
    ("dark", "DARK"),
    ("light", "LIGHT"),
    ("phosphor", "PHOSPHOR"),
];

fn main() {
    let out = env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);

    // Common Controls v6, so native dialog previews get themed controls
    // (the default activation context gives the Windows 95 look).
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' \
             version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }

    for name in FONTS {
        let src = format!("TUI/fonts/{name}.woff2");
        println!("cargo:rerun-if-changed={src}");
        let woff = fs::read(&src).unwrap_or_else(|e| panic!("{src}: {e}"));
        let ttf = wuff::decompress_woff2(&woff).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        fs::write(
            out.join(format!("{name}.ttf")),
            drop_tables(&ttf, &[*b"GPOS"]),
        )
        .unwrap();
        if name.starts_with("JetBrainsMono") {
            let plain = drop_tables(&ttf, &[*b"GSUB", *b"GPOS"]);
            fs::write(out.join(format!("{name}-plain.ttf")), plain).unwrap();
        }
    }

    println!("cargo:rerun-if-changed=TUI/tokens.json");
    let json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string("TUI/tokens.json").unwrap()).unwrap();
    fs::write(out.join("tokens.rs"), tokens_rs(&json)).unwrap();
}

/// Rewrites an sfnt without the given tables. Checksums are left as they are;
/// no rasteriser we use checks them.
fn drop_tables(font: &[u8], drop: &[[u8; 4]]) -> Vec<u8> {
    let u16_at = |o: usize| u16::from_be_bytes([font[o], font[o + 1]]);
    let u32_at = |o: usize| u32::from_be_bytes(font[o..o + 4].try_into().unwrap());

    let num = u16_at(4) as usize;
    let mut tables = Vec::new();
    for i in 0..num {
        let rec = 12 + i * 16;
        let tag: [u8; 4] = font[rec..rec + 4].try_into().unwrap();
        if drop.contains(&tag) {
            continue;
        }
        let (sum, off, len) = (
            u32_at(rec + 4),
            u32_at(rec + 8) as usize,
            u32_at(rec + 12) as usize,
        );
        tables.push((tag, sum, &font[off..off + len]));
    }

    let n = tables.len() as u16;
    let mut pow = 1u16;
    let mut log = 0u16;
    while pow * 2 <= n {
        pow *= 2;
        log += 1;
    }
    let search = pow * 16;

    let mut out = Vec::with_capacity(font.len());
    out.extend_from_slice(&font[0..4]);
    for v in [n, search, log, n * 16 - search] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    let mut offset = 12 + tables.len() * 16;
    for (tag, sum, data) in &tables {
        out.extend_from_slice(tag);
        out.extend_from_slice(&sum.to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        offset += data.len().next_multiple_of(4);
    }
    for (_, _, data) in &tables {
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

fn ident(name: &str) -> String {
    name.replace('-', "_")
}

/// `#rrggbb` or `rgba(r, g, b, a)` -> `Color32` expression.
fn color(v: &str) -> String {
    let v = v.trim();
    if let Some(hex) = v.strip_prefix('#') {
        let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        return format!("Color32::from_rgb({}, {}, {})", p(0), p(2), p(4));
    }
    let inner = v.split_once('(').unwrap().1.trim_end_matches(')');
    let parts: Vec<f32> = inner
        .split(',')
        .map(|s| s.trim().parse().unwrap())
        .collect();
    // Premultiplied, because that constructor is const.
    let a = parts[3];
    let pm = |c: f32| (c * a).round() as u8;
    format!(
        "Color32::from_rgba_premultiplied({}, {}, {}, {})",
        pm(parts[0]),
        pm(parts[1]),
        pm(parts[2]),
        (a * 255.0).round() as u8
    )
}

/// The `rgba(...)` part of a CSS box-shadow value.
fn shadow_color(v: &str) -> String {
    let start = v.find("rgba").unwrap();
    color(&v[start..])
}

fn tokens_rs(json: &serde_json::Value) -> String {
    let colors = json["color"]["tokens"].as_array().unwrap();
    let shadows = json["shadow"]["tokens"].as_array().unwrap();
    let mut s = String::from("// @generated by build.rs from TUI/tokens.json\n\n");

    s.push_str("#[derive(Clone, Copy, Debug, PartialEq)]\npub struct Palette {\n");
    for t in colors {
        writeln!(
            s,
            "    pub {}: Color32,",
            ident(t["name"].as_str().unwrap())
        )
        .unwrap();
    }
    for t in shadows {
        writeln!(
            s,
            "    pub {}: Color32,",
            ident(t["name"].as_str().unwrap())
        )
        .unwrap();
    }
    s.push_str("}\n\n");

    for (key, konst) in THEMES {
        writeln!(s, "pub const {konst}: Palette = Palette {{").unwrap();
        for t in colors {
            let v = resolve(colors, t, key);
            writeln!(
                s,
                "    {}: {},",
                ident(t["name"].as_str().unwrap()),
                color(v)
            )
            .unwrap();
        }
        for t in shadows {
            let v = t["value"][key].as_str().unwrap();
            writeln!(
                s,
                "    {}: {},",
                ident(t["name"].as_str().unwrap()),
                shadow_color(v)
            )
            .unwrap();
        }
        s.push_str("};\n\n");
    }

    for t in json["duration"]["tokens"].as_array().unwrap() {
        let ms: f32 = t["value"]
            .as_str()
            .unwrap()
            .trim_end_matches("ms")
            .parse()
            .unwrap();
        let name = ident(t["name"].as_str().unwrap()).to_uppercase();
        writeln!(s, "pub const {name}: f32 = {:?};", ms / 1000.0).unwrap();
    }
    s.push('\n');

    for t in json["easing"]["tokens"].as_array().unwrap() {
        let v = t["value"].as_str().unwrap();
        let name = ident(t["name"].as_str().unwrap()).to_uppercase();
        if let Some(inner) = v.strip_prefix("cubic-bezier(") {
            let p: Vec<f32> = inner
                .trim_end_matches(')')
                .split(',')
                .map(|x| x.trim().parse().unwrap())
                .collect();
            writeln!(
                s,
                "pub const {name}: [f32; 4] = [{:?}, {:?}, {:?}, {:?}];",
                p[0], p[1], p[2], p[3]
            )
            .unwrap();
        }
    }
    s
}

/// A theme value, following `{other-token}` aliases.
fn resolve<'a>(colors: &'a [serde_json::Value], t: &'a serde_json::Value, key: &str) -> &'a str {
    let v = t["value"][key].as_str().unwrap();
    match v.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
        Some(target) => {
            let other = colors
                .iter()
                .find(|c| c["name"] == target)
                .unwrap_or_else(|| panic!("unknown token {target}"));
            resolve(colors, other, key)
        }
        None => v,
    }
}
