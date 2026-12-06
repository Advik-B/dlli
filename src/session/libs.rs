//! `dlli.load_from`: the libraries a script loads besides the open file.
//! dlli reads the script for the ones it names in a plain string, so it can
//! declare their functions before the run (the child doesn't parse C), and
//! both sides find a name the same way.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A library the script names, as the child is told of it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lib {
    /// As the script wrote it: `"SDL2_mixer.dll"`.
    pub name: String,
    /// Where it was found.
    pub path: PathBuf,
    /// Its exports left out of the cdef: their declaration is a guess.
    pub unverified: Vec<String>,
}

/// The names given to `dlli.load_from` in plain strings, with the line
/// (from 0) of each. Comments are skipped; a name built at run time can't
/// be seen.
pub fn literals(chunk: &str) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    let mut long_comment = false;
    for (n, line) in chunk.lines().enumerate() {
        let mut code = line;
        if long_comment {
            match code.find("]]") {
                Some(i) => {
                    code = &code[i + 2..];
                    long_comment = false;
                }
                None => continue,
            }
        }
        let mut rest = strip_comment(code, &mut long_comment);
        while let Some(i) = rest.find("load_from") {
            rest = &rest[i + "load_from".len()..];
            let after = rest.trim_start();
            let after = after.strip_prefix('(').unwrap_or(after).trim_start();
            if let Some(s) = string(after) {
                out.push((s, n as u32));
            }
        }
    }
    out
}

/// `line` up to a `--` comment that isn't inside a string. Notes a long
/// comment (`--[[`) that goes on past the line.
fn strip_comment<'a>(line: &'a str, long: &mut bool) -> &'a str {
    let b = line.as_bytes();
    let mut quote = None;
    let mut i = 0;
    while i < b.len() {
        match (quote, b[i]) {
            (Some(_), b'\\') => i += 1,
            (Some(q), c) if c == q => quote = None,
            (None, b'"' | b'\'') => quote = Some(b[i]),
            (None, b'-') if b.get(i + 1) == Some(&b'-') => {
                if line[i + 2..].starts_with("[[") && !line[i + 4..].contains("]]") {
                    *long = true;
                }
                return &line[..i];
            }
            _ => {}
        }
        i += 1;
    }
    line
}

/// The Lua string at the start of `s`: `"..."`, `'...'` or `[[...]]`.
fn string(s: &str) -> Option<String> {
    if let Some(body) = s.strip_prefix("[[") {
        return body.find("]]").map(|e| body[..e].to_owned());
    }
    let q = s.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let mut out = String::new();
    let mut chars = s[1..].chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                c => out.push(c),
            },
            c if c == q => return Some(out),
            c => out.push(c),
        }
    }
    None
}

/// Where `name` is, as `dlli.load_from` looks: a full path as it is;
/// otherwise beside the script, beside the open file, in System32 (for the
/// process's bitness), then along PATH. `.dll` is added to a name without
/// an extension, as LoadLibrary does.
pub fn find(name: &str, script: &Path, module: &Path, is64: bool) -> Option<PathBuf> {
    let mut want = PathBuf::from(name);
    if want.extension().is_none() {
        want.set_extension("dll");
    }
    if want.is_absolute() {
        return want.is_file().then_some(want);
    }
    let mut dirs: Vec<PathBuf> = [script.parent(), module.parent()]
        .into_iter()
        .flatten()
        .map(Path::to_path_buf)
        .collect();
    dirs.push(crate::pe::deps::system_dir(is64));
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.into_iter()
        .map(|d| d.join(&want))
        .find(|p| p.is_file())
}

/// The machine a PE file is built for, from its headers.
pub fn machine(path: &Path) -> Option<u16> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut mz = [0u8; 64];
    f.read_exact(&mut mz).ok()?;
    if &mz[..2] != b"MZ" {
        return None;
    }
    let at = u32::from_le_bytes(mz[60..64].try_into().ok()?);
    f.seek(SeekFrom::Start(u64::from(at))).ok()?;
    let mut pe = [0u8; 6];
    f.read_exact(&mut pe).ok()?;
    (&pe[..4] == b"PE\0\0").then(|| u16::from_le_bytes([pe[4], pe[5]]))
}

fn bits(machine: u16) -> String {
    match machine {
        0x014c => "32-bit".into(),
        0x8664 => "64-bit".into(),
        m => crate::pe::model::machine_name(m).to_owned(),
    }
}

/// Why `lib` (built for `has`) can't load in a process for `want`, if it can't.
pub fn mismatch(lib: &Path, has: u16, want: u16) -> Option<String> {
    (has != want).then(|| {
        let name = lib.file_name().map_or_else(
            || lib.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        format!(
            "{name} is {}; this script runs in a {} process (the open file's)",
            bits(has),
            bits(want)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_names_scripts_load() {
        let s = r#"local mix = dlli.load_from("SDL2_mixer.dll")
-- dlli.load_from("commented.dll")
local img = dlli.load_from 'sub\\SDL2_image'   -- a comment
local ttf = dlli.load_from([[C:\SDK\SDL2_ttf.dll]])
local x = dlli.load_from(name)
--[[ dlli.load_from("long.dll")
]] local y = dlli.load_from("after.dll")
"#;
        assert_eq!(
            literals(s),
            [
                ("SDL2_mixer.dll".to_owned(), 0),
                ("sub\\SDL2_image".to_owned(), 2),
                ("C:\\SDK\\SDL2_ttf.dll".to_owned(), 3),
                ("after.dll".to_owned(), 6),
            ]
        );
    }

    #[test]
    fn finds_a_library_by_name_and_reads_its_machine() {
        let sys = crate::pe::deps::system_dir(cfg!(target_pointer_width = "64"));
        let script = Path::new("C:\\nowhere\\x.lua");
        let Some(found) = find(
            "kernel32",
            script,
            script,
            cfg!(target_pointer_width = "64"),
        ) else {
            return;
        };
        assert_eq!(found, sys.join("kernel32.dll"));
        let m = machine(&found).unwrap();
        assert_eq!(mismatch(&found, m, m), None);
        let other = if m == 0x8664 { 0x014c } else { 0x8664 };
        assert!(
            mismatch(&found, other, m)
                .unwrap()
                .starts_with("kernel32.dll is ")
        );
        assert_eq!(find("no-such-library-anywhere", script, script, true), None);
    }
}
