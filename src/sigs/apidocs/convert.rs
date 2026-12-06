//! `apidocs.msgpack`, as the Win32Docs package has it, into dlli's own
//! file: the docs as plain text, sorted by name, in small deflated blocks
//! so a lookup reads one block and the rest stays packed. Shared with
//! `build.rs`, which bundles the result; an update is converted the same
//! way at run time.
//!
//! The file: a u32 (little-endian) length, the [`Index`] (msgpack), then
//! the blocks. A block is a deflated msgpack `Vec<(name, Doc)>`.

use std::collections::BTreeMap;
use std::io::{Read, Write};

use serde::{Deserialize, Serialize};

/// One API's docs, as plain text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Doc {
    /// Its page on learn.microsoft.com.
    pub link: String,
    pub desc: String,
    /// Parameter name and what it is.
    pub params: Vec<(String, String)>,
    /// A struct's fields, or an enum's values.
    pub fields: Vec<(String, String)>,
    pub ret: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Index {
    /// The first name in each block, sorted.
    pub firsts: Vec<String>,
    /// Each block's (offset after the index, length).
    pub blocks: Vec<(u32, u32)>,
}

/// Names in a block.
const BLOCK: usize = 128;

/// As the package stores an API: help link, description, remarks,
/// parameters, fields, return value.
type Raw = (
    Option<String>,
    Option<String>,
    Option<String>,
    BTreeMap<String, String>,
    BTreeMap<String, String>,
    Option<String>,
);

/// The package's `apidocs.msgpack` as dlli's file.
pub fn convert(msgpack: &[u8]) -> Result<Vec<u8>, String> {
    let raw: BTreeMap<String, Raw> =
        rmp_serde::from_slice(msgpack).map_err(|e| format!("apidocs.msgpack: {e}"))?;
    let docs: Vec<(String, Doc)> = raw
        .into_iter()
        .map(|(name, (link, desc, _remarks, params, fields, ret))| {
            let doc = Doc {
                link: link.unwrap_or_default(),
                desc: text(desc.as_deref().unwrap_or_default()),
                params: params
                    .iter()
                    .map(|(n, t)| (n.clone(), typeless(&text(t))))
                    .collect(),
                fields: fields
                    .iter()
                    .map(|(n, t)| (n.clone(), typeless(&text(t))))
                    .collect(),
                ret: typeless(&text(ret.as_deref().unwrap_or_default())),
            };
            (name, doc)
        })
        .collect();
    pack(&docs)
}

/// Docs sorted by name as the file.
pub fn pack(docs: &[(String, Doc)]) -> Result<Vec<u8>, String> {
    let mut index = Index::default();
    let mut blocks = Vec::new();
    for chunk in docs.chunks(BLOCK) {
        let plain = rmp_serde::to_vec(chunk).map_err(|e| e.to_string())?;
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(&plain).map_err(|e| e.to_string())?;
        let packed = z.finish().map_err(|e| e.to_string())?;
        index.firsts.push(chunk[0].0.clone());
        index
            .blocks
            .push((blocks.len() as u32, packed.len() as u32));
        blocks.extend(packed);
    }
    let head = rmp_serde::to_vec(&index).map_err(|e| e.to_string())?;
    let mut out = (head.len() as u32).to_le_bytes().to_vec();
    out.extend(head);
    out.extend(blocks);
    Ok(out)
}

/// The file's index, and where its blocks start.
pub fn index(file: &[u8]) -> Result<(Index, usize), String> {
    let len = file
        .get(..4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        .ok_or("too short")?;
    let head = file.get(4..4 + len).ok_or("too short")?;
    let index: Index = rmp_serde::from_slice(head).map_err(|e| e.to_string())?;
    Ok((index, 4 + len))
}

/// Block `i` of the file, unpacked.
pub fn block(
    file: &[u8],
    index: &Index,
    start: usize,
    i: usize,
) -> Result<Vec<(String, Doc)>, String> {
    let (at, len) = *index.blocks.get(i).ok_or("no such block")?;
    let at = start + at as usize;
    let packed = file.get(at..at + len as usize).ok_or("too short")?;
    let mut plain = Vec::new();
    flate2::read::DeflateDecoder::new(packed)
        .read_to_end(&mut plain)
        .map_err(|e| e.to_string())?;
    rmp_serde::from_slice(&plain).map_err(|e| e.to_string())
}

/// Without a first paragraph that only gives the type (`Type: DWORD`): the
/// declaration says that.
fn typeless(s: &str) -> String {
    match s.split_once("\n\n") {
        Some((first, rest)) if first.starts_with("Type: ") && !first.contains('\n') => {
            rest.to_owned()
        }
        None if s.starts_with("Type: ") && !s.contains('\n') => String::new(),
        _ => s.to_owned(),
    }
}

/// The docs' HTML as plain text: paragraphs apart by a blank line, list
/// items and table rows as `• ` lines (a table row's cells joined by ` — `).
pub fn text(html: &str) -> String {
    let mut out = String::new();
    match tl::parse(html, tl::ParserOptions::default()) {
        Ok(dom) => {
            let p = dom.parser();
            for h in dom.children() {
                walk(*h, p, &mut out);
            }
        }
        Err(_) => out.push_str(html),
    }
    tidy(&out)
}

/// Writes a node; `\n` ends a line and `\n\n` a paragraph, sorted out by
/// [`tidy`].
fn walk(h: tl::NodeHandle, p: &tl::Parser, out: &mut String) {
    let Some(node) = h.get(p) else { return };
    match node {
        tl::Node::Raw(b) => {
            let raw = b.as_utf8_str();
            let decoded = html_escape::decode_html_entities(&raw)
                .replace("\\_", " ")
                .replace('\u{a0}', " ");
            // Blank lines in the text are paragraph breaks; other
            // whitespace is a space.
            for (k, para) in decoded.split("\n\n").enumerate() {
                if k > 0 {
                    out.push_str("\n\n");
                }
                let mut words = para.split_whitespace().peekable();
                if para.starts_with(char::is_whitespace) && words.peek().is_some() {
                    out.push(' ');
                }
                let mut first = true;
                for w in words {
                    if !first {
                        out.push(' ');
                    }
                    out.push_str(w);
                    first = false;
                }
                if para.ends_with(char::is_whitespace) && !first {
                    out.push(' ');
                }
            }
        }
        tl::Node::Comment(_) => {}
        tl::Node::Tag(t) => {
            let name = t.name().as_utf8_str().to_ascii_lowercase();
            let kids = |out: &mut String| {
                for c in t.children().top().iter() {
                    walk(*c, p, out);
                }
            };
            match name.as_str() {
                "br" => out.push('\n'),
                "p" | "div" | "h3" | "blockquote" | "pre" | "ul" | "ol" | "dl" => {
                    out.push_str("\n\n");
                    kids(out);
                    out.push_str("\n\n");
                }
                "li" => {
                    out.push_str("\n• ");
                    kids(out);
                    out.push('\n');
                }
                "dt" | "dd" => {
                    out.push(' ');
                    kids(out);
                    out.push(' ');
                }
                "table" => {
                    out.push_str("\n\n");
                    for row in rows(t, p) {
                        out.push_str("\n• ");
                        out.push_str(&row);
                    }
                    out.push_str("\n\n");
                }
                "img" | "object" | "colgroup" | "col" => {}
                _ => kids(out),
            }
        }
    }
}

/// A table's rows, each its cells on one line; header rows left out.
fn rows(table: &tl::HTMLTag, p: &tl::Parser) -> Vec<String> {
    let mut rows = Vec::new();
    let mut stack: Vec<tl::NodeHandle> = table.children().top().iter().copied().collect();
    stack.reverse();
    while let Some(h) = stack.pop() {
        let Some(tl::Node::Tag(t)) = h.get(p) else {
            continue;
        };
        match t.name().as_utf8_str().to_ascii_lowercase().as_str() {
            "tr" => {
                let mut cells = Vec::new();
                for c in t.children().top().iter() {
                    let Some(tl::Node::Tag(cell)) = c.get(p) else {
                        continue;
                    };
                    if cell.name().as_utf8_str().eq_ignore_ascii_case("th") {
                        cells.clear();
                        break;
                    }
                    let mut s = String::new();
                    for k in cell.children().top().iter() {
                        walk(*k, p, &mut s);
                    }
                    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !s.is_empty() {
                        cells.push(s);
                    }
                }
                if !cells.is_empty() {
                    rows.push(cells.join(" — "));
                }
            }
            "thead" | "tbody" | "tfoot" => {
                let at = stack.len();
                stack.extend(t.children().top().iter().copied());
                stack[at..].reverse();
            }
            _ => {}
        }
    }
    rows
}

/// Lines trimmed, at most one blank line between paragraphs, no space
/// before punctuation a tag left it before.
fn tidy(s: &str) -> String {
    let mut out = String::new();
    let mut blank = false;
    for line in s.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        let line = line
            .replace(" ,", ",")
            .replace(" .", ".")
            .replace(" )", ")")
            .replace("( ", "(");
        if line.is_empty() {
            blank = !out.is_empty();
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank { "\n\n" } else { "\n" });
        }
        out.push_str(&line);
        blank = false;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_reads_as_text() {
        assert_eq!(
            text(
                "Type: <b>int</b>\n\nIf the function fails, the return value is 0. \n       <a href=\"x\">GetLastError</a> does not say why."
            ),
            "Type: int\n\nIf the function fails, the return value is 0. GetLastError does not say why."
        );
        let table = "Sharing:\n\n<table>\n<tr>\n<th>Value</th>\n<th>Meaning</th>\n</tr>\n<tr>\n<td width=\"40%\"><a id=\"x\"></a><dl>\n<dt><b>FILE_SHARE_READ</b></dt>\n<dt>0x00000001</dt>\n</dl>\n</td>\n<td width=\"60%\">\nOthers may read.\n\n</td>\n</tr>\n</table>\n\u{a0}";
        assert_eq!(
            text(table),
            "Sharing:\n\n• FILE_SHARE_READ 0x00000001 — Others may read."
        );
        assert_eq!(text("a &lt;b&gt; &amp; c<br>d"), "a <b> & c\nd");
        assert_eq!(typeless("Type: DWORD\n\nThe size."), "The size.");
        assert_eq!(typeless("Type: DWORD"), "");
    }

    #[test]
    fn a_packed_file_reads_back() {
        let docs: Vec<(String, Doc)> = (0..300)
            .map(|i| {
                let d = Doc {
                    desc: format!("number {i}"),
                    ..Doc::default()
                };
                (format!("F{i:04}"), d)
            })
            .collect();
        let file = pack(&docs).unwrap();
        let (ix, start) = index(&file).unwrap();
        assert_eq!(ix.firsts.len(), 3);
        let b = block(&file, &ix, start, 2).unwrap();
        assert_eq!(b[0], docs[256]);
    }
}
