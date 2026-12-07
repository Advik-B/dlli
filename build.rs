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

/// Icon sizes Windows asks for: small (16) and large (32) icons at each
/// display scale from 100% to 300%, and Explorer's bigger views. An image
/// of the exact size keeps the pixels square; scaled, they smear.
const ICON_SIZES: &[usize] = &[16, 20, 24, 28, 32, 36, 40, 48, 56, 64, 72, 80, 96, 128, 256];

/// Microsoft's docs for the Win32 API, built in beside the metadata.
///
/// The newest `Microsoft.Windows.SDK.Win32Docs` package is fetched from
/// NuGet once, its `apidocs.msgpack` converted as dlli reads it
/// (`src/sigs/apidocs/convert.rs`) and kept in OUT_DIR as `apidocs.bin`,
/// with its version in `apidocs.version`. Set `DLLI_WIN32DOCS` to an
/// `apidocs.msgpack` or the `.nupkg` to build offline. When neither works
/// dlli builds without the docs and can download them at run time.
mod win32docs {
    use std::io::Read;
    use std::path::Path;
    use std::{env, fs};

    #[path = "../src/sigs/apidocs/convert.rs"]
    #[allow(dead_code)]
    mod convert;

    const PACKAGE: &str = "microsoft.windows.sdk.win32docs";
    const FLAT: &str = "https://api.nuget.org/v3-flatcontainer";

    pub fn bundle(out: &Path) {
        println!("cargo:rerun-if-env-changed=DLLI_WIN32DOCS");
        println!("cargo:rerun-if-changed=src/sigs/apidocs/convert.rs");
        let bin = out.join("apidocs.bin");
        let ver = out.join("apidocs.version");
        let local = env::var_os("DLLI_WIN32DOCS");
        // The converter is part of the cache: a change to it converts again.
        let stamp = out.join("apidocs.stamp");
        let conv = fs::read("src/sigs/apidocs/convert.rs").unwrap_or_default();
        let sum = format!(
            "{:x}",
            conv.iter()
                .fold(0u64, |h, b| h.rotate_left(5) ^ u64::from(*b))
        );
        let fresh = fs::read_to_string(&stamp).is_ok_and(|s| s == sum);
        let have = fs::metadata(&bin).is_ok_and(|m| m.len() > 0) && ver.is_file() && fresh;
        if local.is_none() && have {
            return;
        }
        let got = match local {
            Some(p) => fs::read(&p)
                .map_err(|e| format!("DLLI_WIN32DOCS {}: {e}", Path::new(&p).display()))
                .and_then(|b| {
                    if b.starts_with(b"PK") {
                        msgpack_of(b)
                    } else {
                        Ok(b)
                    }
                })
                .map(|b| (b, "local".to_owned())),
            None => fetch(),
        }
        .and_then(|(b, v)| convert::convert(&b).map(|c| (c, v)));
        let (data, version) = got.unwrap_or_else(|e| {
            println!("cargo:warning=building without Win32 API docs: {e}");
            (Vec::new(), String::new())
        });
        fs::write(&bin, data).unwrap();
        fs::write(&ver, version).unwrap();
        fs::write(&stamp, sum).unwrap();
    }

    fn msgpack_of(pkg: Vec<u8>) -> Result<Vec<u8>, String> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(pkg)).map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        zip.by_name("apidocs.msgpack")
            .map_err(|e| e.to_string())?
            .read_to_end(&mut raw)
            .map_err(|e| e.to_string())?;
        Ok(raw)
    }

    fn fetch() -> Result<(Vec<u8>, String), String> {
        let agent = super::winmd::agent();
        let index: serde_json::Value = agent
            .get(format!("{FLAT}/{PACKAGE}/index.json"))
            .call()
            .and_then(|mut r| r.body_mut().read_to_string())
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))?;
        let version = index["versions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str())
            .max_by_key(|v| super::winmd::key(v))
            .ok_or("NuGet lists no versions")?
            .to_owned();
        let url = format!("{FLAT}/{PACKAGE}/{version}/{PACKAGE}.{version}.nupkg");
        let mut pkg = Vec::new();
        agent
            .get(&url)
            .call()
            .map_err(|e| e.to_string())?
            .body_mut()
            .with_config()
            .limit(200 << 20)
            .reader()
            .read_to_end(&mut pkg)
            .map_err(|e| e.to_string())?;
        Ok((msgpack_of(pkg)?, version))
    }
}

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

        // The app icon, linked in as icon resource 1 (link.exe takes a
        // .res as it is, so no resource compiler is needed).
        println!("cargo:rerun-if-changed=assets/dlli.svg");
        let icon = SvgIcon::parse(&fs::read_to_string("assets/dlli.svg").unwrap());
        let images: Vec<_> = ICON_SIZES
            .iter()
            .map(|&s| (s, icon_dib(&icon.at(s), s)))
            .collect();
        let res = out.join("dlli.res");
        fs::write(&res, icon_res(&images)).unwrap();
        println!("cargo:rustc-link-arg-bins={}", res.display());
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

    winmd::bundle(out);
    win32docs::bundle(out);
    git_commit();
}

/// The commit dlli is built from, as `DLLI_GIT`, for System info.
/// "unknown" without git. It reruns when HEAD moves, not on every edit.
fn git_commit() {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    if let Some(dir) = git(&["rev-parse", "--git-dir"]) {
        let dir = Path::new(&dir);
        // A path that doesn't exist would rerun this every build.
        let mut watch = vec![dir.join("HEAD"), dir.join("packed-refs")];
        if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
            watch.push(dir.join(r));
        }
        for p in watch.into_iter().filter(|p| p.exists()) {
            println!("cargo:rerun-if-changed={}", p.display());
        }
    }
    let hash = git(&["rev-parse", "--short=10", "HEAD"]).unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=DLLI_GIT={hash}");
}

/// Windows' API metadata, built into dlli so the Call panel knows the
/// signatures of Windows' own DLLs from the start.
///
/// The newest `Microsoft.Windows.SDK.Win32Metadata` package is fetched from
/// NuGet once and kept in OUT_DIR. `Windows.Win32.winmd` goes in as the
/// package stores it (deflated), as `winmd.bin`, with its version in
/// `winmd.version`. Set `DLLI_WINMD` to a `.winmd` file to build offline
/// with that one instead. When neither works dlli builds without metadata
/// and can download it at run time.
mod winmd {
    use std::io::Read;
    use std::path::Path;
    use std::{env, fs};

    const PACKAGE: &str = "microsoft.windows.sdk.win32metadata";
    const FLAT: &str = "https://api.nuget.org/v3-flatcontainer";
    const FILE: &str = "Windows.Win32.winmd";

    pub fn bundle(out: &Path) {
        println!("cargo:rerun-if-env-changed=DLLI_WINMD");
        let bin = out.join("winmd.bin");
        let ver = out.join("winmd.version");
        let local = env::var_os("DLLI_WINMD");
        // An empty file is a fetch that failed: try again.
        let have = fs::metadata(&bin).is_ok_and(|m| m.len() > 0) && ver.is_file();
        if local.is_none() && have {
            return;
        }
        let got = match local {
            // Format byte 0: the winmd as is.
            Some(p) => fs::read(&p)
                .map(|b| (prefixed(0, b), "local".to_owned()))
                .map_err(|e| format!("DLLI_WINMD {}: {e}", Path::new(&p).display())),
            None => fetch(),
        };
        let (data, version) = got.unwrap_or_else(|e| {
            println!("cargo:warning=building without Windows API metadata: {e}");
            (Vec::new(), String::new())
        });
        fs::write(&bin, data).unwrap();
        fs::write(&ver, version).unwrap();
    }

    fn prefixed(kind: u8, mut b: Vec<u8>) -> Vec<u8> {
        b.insert(0, kind);
        b
    }

    pub fn agent() -> ureq::Agent {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .user_agent("dlli-build")
            .build()
            .into()
    }

    /// Numbers of `71.0.45-preview`, for comparing.
    pub fn key(v: &str) -> Vec<u64> {
        v.split(['.', '-']).map_while(|p| p.parse().ok()).collect()
    }

    fn fetch() -> Result<(Vec<u8>, String), String> {
        let agent = agent();
        let index: serde_json::Value = agent
            .get(format!("{FLAT}/{PACKAGE}/index.json"))
            .call()
            .and_then(|mut r| r.body_mut().read_to_string())
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))?;
        let version = index["versions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str())
            .max_by_key(|v| key(v))
            .ok_or("NuGet lists no versions")?
            .to_owned();
        let url = format!("{FLAT}/{PACKAGE}/{version}/{PACKAGE}.{version}.nupkg");
        let mut pkg = Vec::new();
        agent
            .get(&url)
            .call()
            .map_err(|e| e.to_string())?
            .body_mut()
            .with_config()
            .limit(200 << 20)
            .reader()
            .read_to_end(&mut pkg)
            .map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(pkg)).map_err(|e| e.to_string())?;
        let name = zip
            .file_names()
            .filter_map(Result::ok)
            .find(|n| n.ends_with(FILE))
            .map(|n| n.into_owned())
            .ok_or("the package has no Windows.Win32.winmd")?;
        let mut raw = zip
            .by_name_raw(name.as_bytes())
            .map_err(|e| e.to_string())?;
        let deflated = raw.compression() == zip::CompressionMethod::Deflated;
        let mut data = Vec::new();
        raw.read_to_end(&mut data).map_err(|e| e.to_string())?;
        drop(raw);
        if deflated {
            // Format byte 1: a raw deflate stream.
            return Ok((prefixed(1, data), version));
        }
        let mut plain = Vec::new();
        zip.by_name(&name)
            .and_then(|mut f| Ok(f.read_to_end(&mut plain)?))
            .map_err(|e| e.to_string())?;
        Ok((prefixed(0, plain), version))
    }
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

/// `assets/dlli.svg`, drawn by resvg. Text and embedded bitmaps aren't
/// drawn (resvg is built without them, so the icon can't depend on the
/// fonts of the machine building it): outline text before exporting.
struct SvgIcon {
    tree: resvg::usvg::Tree,
    /// The side of the drawing's own grid, in viewBox units: 32 for pixel
    /// art drawn one unit a pixel, often 24 or 512 for other icons.
    grid: usize,
}

impl SvgIcon {
    fn parse(svg: &str) -> Self {
        let tree = resvg::usvg::Tree::from_str(svg, &Default::default())
            .unwrap_or_else(|e| panic!("assets/dlli.svg: {e}"));
        let size = tree.size();
        let grid = view_box_side(svg).unwrap_or(size.width().max(size.height()));
        Self {
            tree,
            grid: (grid.ceil() as usize).clamp(1, 2048),
        }
    }

    /// The icon at `s` × `s`, premultiplied RGBA, row by row, centred if the
    /// drawing isn't square. At its grid size or larger it is drawn straight
    /// at `s`, so it keeps the edges the SVG asks for (crispEdges pixel art
    /// stays crisp). Smaller, it is drawn at its grid size and each icon
    /// pixel is the average of what it covers, so 1-unit lines fade rather
    /// than vanish or land unevenly.
    fn at(&self, s: usize) -> Vec<[f32; 4]> {
        use resvg::tiny_skia::{Pixmap, Transform};
        let n = s.max(self.grid);
        let mut canvas = Pixmap::new(n as u32, n as u32).unwrap();
        let (w, h) = (self.tree.size().width(), self.tree.size().height());
        let k = n as f32 / w.max(h);
        let at = Transform::from_row(
            k,
            0.0,
            0.0,
            k,
            (n as f32 - w * k) / 2.0,
            (n as f32 - h * k) / 2.0,
        );
        resvg::render(&self.tree, at, &mut canvas.as_mut());
        let px: Vec<[f32; 4]> = canvas
            .data()
            .chunks(4)
            .map(|p| [0, 1, 2, 3].map(|i| p[i] as f32 / 255.0))
            .collect();
        if n == s { px } else { shrink(&px, n, s) }
    }
}

/// The viewBox's longer side, read off the root element (usvg folds the
/// viewBox into a transform and doesn't give it back).
fn view_box_side(svg: &str) -> Option<f32> {
    let root = &svg[svg.find("<svg")?..];
    let root = &root[..root.find('>')?];
    let at = root.find("viewBox=")? + "viewBox=".len();
    let quote = root[at..].chars().next()?;
    let value = root[at + 1..].split(quote).next()?;
    let v: Vec<f32> = value
        .split([' ', ','])
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().ok())
        .collect::<Option<_>>()?;
    (v.len() == 4 && v[2] > 0.0 && v[3] > 0.0).then(|| v[2].max(v[3]))
}

/// `px` (`side` × `side`) shrunk to `s` × `s`: each pixel the average of
/// the area it covers.
fn shrink(px: &[[f32; 4]], side: usize, s: usize) -> Vec<[f32; 4]> {
    let k = side as f32 / s as f32; // drawn pixels per icon pixel
    let mut out = Vec::with_capacity(s * s);
    for y in 0..s {
        for x in 0..s {
            let (x0, y0) = (x as f32 * k, y as f32 * k);
            let (x1, y1) = (x0 + k, y0 + k);
            let mut sum = [0.0; 4];
            for sy in y0 as usize..(y1.ceil() as usize).min(side) {
                let wy = y1.min(sy as f32 + 1.0) - y0.max(sy as f32);
                for sx in x0 as usize..(x1.ceil() as usize).min(side) {
                    let w = wy * (x1.min(sx as f32 + 1.0) - x0.max(sx as f32));
                    for (acc, v) in sum.iter_mut().zip(px[sy * side + sx]) {
                        *acc += v * w;
                    }
                }
            }
            out.push(sum.map(|v| v / (k * k)));
        }
    }
    out
}

/// One icon image as an icon resource holds it: a 32-bit DIB of twice the
/// height (colour, bottom row first, then the 1-bit transparency mask).
fn icon_dib(px: &[[f32; 4]], s: usize) -> Vec<u8> {
    let mask_row = s.div_ceil(32) * 4;
    let mut dib = Vec::new();
    for v in [40, s as i32, 2 * s as i32] {
        dib.extend(v.to_le_bytes());
    }
    dib.extend(1u16.to_le_bytes()); // planes
    dib.extend(32u16.to_le_bytes()); // bits per pixel
    dib.extend(0u32.to_le_bytes()); // BI_RGB
    dib.extend(((s * s * 4 + s * mask_row) as u32).to_le_bytes());
    dib.extend([0u8; 16]);
    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    for row in px.chunks(s).rev() {
        for &[r, g, b, a] in row {
            // Icons hold straight alpha.
            let un = |c: f32| if a > 0.0 { c / a } else { 0.0 };
            dib.extend([byte(un(b)), byte(un(g)), byte(un(r)), byte(a)]);
        }
    }
    for row in px.chunks(s).rev() {
        let mut bits = vec![0u8; mask_row];
        for (x, p) in row.iter().enumerate() {
            if byte(p[3]) == 0 {
                bits[x / 8] |= 0x80 >> (x % 8);
            }
        }
        dib.extend(bits);
    }
    dib
}

/// A .res file holding the images as icons 1…n and, in group 1, the icon
/// that names them all (what Explorer and `LoadImage` look up).
fn icon_res(images: &[(usize, Vec<u8>)]) -> Vec<u8> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    fn entry(res: &mut Vec<u8>, kind: u16, id: u16, flags: u16, lang: u16, data: &[u8]) {
        res.extend((data.len() as u32).to_le_bytes());
        res.extend(32u32.to_le_bytes()); // header size
        for v in [0xffff, kind, 0xffff, id] {
            res.extend(u16::to_le_bytes(v));
        }
        res.extend(0u32.to_le_bytes()); // data version
        res.extend(flags.to_le_bytes());
        res.extend(lang.to_le_bytes());
        res.extend([0u8; 8]); // version, characteristics
        res.extend(data);
        res.resize(res.len().next_multiple_of(4), 0);
    }
    let mut res = Vec::new();
    entry(&mut res, 0, 0, 0, 0, &[]); // every .res starts with an empty entry
    let mut group = Vec::new();
    for v in [0u16, 1, images.len() as u16] {
        group.extend(v.to_le_bytes());
    }
    for (i, (s, dib)) in images.iter().enumerate() {
        let id = i as u16 + 1;
        // Moveable, discardable; English (US), as rc.exe writes.
        entry(&mut res, RT_ICON, id, 0x1010, 0x0409, dib);
        let side = if *s >= 256 { 0 } else { *s as u8 }; // 0 means 256
        group.extend([side, side, 0, 0]);
        for v in [1u16, 32] {
            group.extend(v.to_le_bytes());
        }
        group.extend((dib.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
    }
    entry(&mut res, RT_GROUP_ICON, 1, 0x1030, 0x0409, &group);
    res
}
