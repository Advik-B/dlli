//! Code lenses over the prototypes in `decls/<file>.h`: `▷ Call` opens the
//! export in the Form, `N runs` its history there, and `+ doc` starts a
//! doc comment when there's none. Finding the prototypes reads the whole
//! file, so it's done on a thread, again whenever the text has changed
//! since; the lenses from before stay up meanwhile.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::ctype::{Sig, Type};
use crate::editor::view::{Editor, Lens};
use crate::pe::PeDoc;
use crate::pe::model::Export;
use crate::sigs::generate::declared_as;

/// A prototype in a header.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Its first line.
    pub line: usize,
    pub name: String,
    /// A comment is right above it.
    pub doc: bool,
}

/// What clicking a lens item does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// Open export `i` in the Form.
    Call(usize),
    /// Start a doc comment above the prototype on this line.
    Doc(usize),
}

/// The exports by the names they're declared by.
type Names = Arc<HashMap<String, usize>>;

/// A thread's answer: the names, and the prototypes it found.
type Answer = Receiver<(Names, Vec<Found>)>;

#[derive(Default)]
pub struct Lenses {
    /// The file and text version `found` is for.
    at: Option<(PathBuf, u64)>,
    found: Arc<Vec<Found>>,
    /// Finding them in this file at this version.
    job: Option<(PathBuf, u64, Answer)>,
    names: Option<(PathBuf, Names)>,
    /// What the lenses were last made from: the file, its version, and the
    /// runs (history is capped, so its length alone can stay the same).
    built: Option<(PathBuf, u64, Vec<String>)>,
    /// The acts behind each lens's items, by line.
    acts: HashMap<usize, Vec<Act>>,
}

impl Lenses {
    /// Brings `ed`'s lenses up to date with its text, a frame or so behind.
    /// `runs`: the run history's export keys. True while a thread is at it.
    pub fn update(&mut self, ed: &mut Editor, doc: &PeDoc, runs: &[&str]) -> bool {
        let path = ed.path().to_owned();
        let version = ed.version();
        if let Some((p, v, rx)) = &self.job {
            match rx.try_recv() {
                Ok((names, found)) => {
                    self.at = Some((p.clone(), *v));
                    self.names = Some((doc.path.clone(), names));
                    self.found = Arc::new(found);
                    self.job = None;
                }
                Err(TryRecvError::Disconnected) => {
                    // It panicked: not again for this version.
                    self.at = Some((p.clone(), *v));
                    self.job = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let current = self.at.as_ref() == Some(&(path.clone(), version));
        if !current && self.job.is_none() {
            let text = ed.text().to_owned();
            let names = self
                .names
                .as_ref()
                .filter(|(p, _)| *p == doc.path)
                .map(|(_, n)| n.clone());
            let exports = names.is_none().then(|| doc.exports.clone());
            let (tx, rx) = mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("dlli-lenses".into())
                .spawn(move || {
                    let names =
                        names.unwrap_or_else(|| Arc::new(by_name(&exports.unwrap_or_default())));
                    let _ = tx.send((names, prototypes(&text)));
                });
            if spawned.is_ok() {
                self.job = Some((path.clone(), version, rx));
            }
        }
        // Remade when what they show changed.
        let stale = match (&self.at, &self.built) {
            (None, _) => false,
            (Some(at), Some((p, v, r))) => (p, v) != (&at.0, &at.1) || r.iter().ne(runs.iter()),
            (Some(_), None) => true,
        };
        if let (true, Some((p, v))) = (stale, self.at.clone()) {
            self.built = Some((p, v, runs.iter().map(|s| s.to_string()).collect()));
            let names = self
                .names
                .as_ref()
                .map(|(_, n)| n.clone())
                .unwrap_or_default();
            let mut counts: HashMap<&str, usize> = HashMap::new();
            for k in runs {
                *counts.entry(k).or_default() += 1;
            }
            self.acts.clear();
            let mut lenses = Vec::new();
            for f in self.found.iter() {
                let Some(&i) = names.get(&f.name) else {
                    continue;
                };
                let mut items = vec!["▷ Call".to_owned()];
                let mut acts = vec![Act::Call(i)];
                let key = key(&doc.exports[i]);
                match counts.get(key.as_str()) {
                    Some(1) => items.push("1 run".into()),
                    Some(n) => items.push(format!("{n} runs")),
                    None => {}
                }
                if items.len() > 1 {
                    acts.push(Act::Call(i));
                }
                if !f.doc {
                    items.push("+ doc".into());
                    acts.push(Act::Doc(f.line));
                }
                self.acts.insert(f.line, acts);
                lenses.push(Lens {
                    line: f.line,
                    items,
                });
            }
            ed.set_lenses(lenses);
        }
        self.job.is_some()
    }

    /// What item `k` of the lens on `line` does.
    pub fn act(&self, line: usize, k: usize) -> Option<Act> {
        self.acts.get(&line)?.get(k).copied()
    }

    /// The prototype that starts on `line`.
    pub fn at_line(&self, line: usize) -> Option<&Found> {
        self.found.iter().find(|f| f.line == line)
    }
}

/// The key runs are kept by (as `calls/*.toml` has it).
fn key(e: &Export) -> String {
    e.name.clone().unwrap_or_else(|| format!("#{}", e.ordinal))
}

fn by_name(exports: &[Export]) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for (i, e) in exports.iter().enumerate() {
        if let Some(n) = declared_as(e) {
            out.entry(n).or_insert(i);
        }
    }
    out
}

/// A doc comment to go above `sig`'s prototype, at `indent`, and where in
/// it (in chars) the summary is to be typed.
pub fn skeleton(sig: &Sig, indent: &str) -> (String, usize) {
    let mut s = format!("{indent}/**\n{indent} * ");
    let at = s.chars().count();
    s.push('\n');
    for p in &sig.params {
        if let Some(n) = &p.name {
            s.push_str(&format!("{indent} * @param {n} \n"));
        }
    }
    if !matches!(sig.ret, Type::Void) {
        s.push_str(&format!("{indent} * @return \n"));
    }
    s.push_str(&format!("{indent} */\n"));
    (s, at)
}

/// Each prototype at file scope: the line it starts on and the name it
/// declares. Comments, `#` lines, typedefs and the insides of braces are
/// passed over, and so is a line that carries on a statement from before.
pub fn prototypes(text: &str) -> Vec<Found> {
    let mut out = Vec::new();
    let mut in_comment = false;
    let mut depth = 0usize;
    // The last line with code on it left a statement open.
    let mut open = false;
    // The last line that wasn't blank ended a comment.
    let mut after_comment = false;
    for (l, raw) in text.lines().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !in_comment && trimmed.starts_with('#') {
            open = trimmed.ends_with('\\');
            after_comment = false;
            continue;
        }
        let was_in_comment = in_comment;
        let code = strip_comments(raw, &mut in_comment);
        let code = code.trim();
        if code.is_empty() {
            after_comment =
                was_in_comment || trimmed.starts_with("/*") || trimmed.starts_with("//");
            continue;
        }
        let starts = depth == 0 && !open;
        if starts
            && !code.starts_with("typedef")
            && let Some(name) = name_before_paren(code)
        {
            out.push(Found {
                line: l,
                name: name.to_owned(),
                doc: after_comment,
            });
        }
        for c in code.chars() {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        open = !code.ends_with([';', '{', '}']);
        after_comment = false;
    }
    out
}

/// `line` without its comments, carrying a `/* */` over from line to line.
fn strip_comments(line: &str, in_comment: &mut bool) -> String {
    let mut out = String::new();
    let mut rest = line;
    loop {
        if *in_comment {
            match rest.find("*/") {
                Some(i) => {
                    *in_comment = false;
                    rest = &rest[i + 2..];
                }
                None => return out,
            }
        }
        let block = rest.find("/*");
        let line_c = rest.find("//");
        match (block, line_c) {
            (Some(b), l) if l.is_none_or(|l| b < l) => {
                out.push_str(&rest[..b]);
                *in_comment = true;
                rest = &rest[b + 2..];
            }
            (_, Some(l)) => {
                out.push_str(&rest[..l]);
                return out;
            }
            _ => {
                out.push_str(rest);
                return out;
            }
        }
    }
}

/// The name a declaration like `int __stdcall Foo(int a);` declares.
fn name_before_paren(code: &str) -> Option<&str> {
    let head = code[..code.find('(')?].trim_end();
    let start = head
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    let name = &head[start..];
    // Something before it (a return type), and an identifier.
    let typed = !head[..start].trim().is_empty();
    (typed && !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit())).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctype::{Conv, Param};

    #[test]
    fn finds_prototypes_and_their_docs() {
        let text = "\
#define X(a) (a)
/** Closes it. */
BOOL __stdcall CloseHandle(HANDLE h); // dlli:winmd 1a2b

typedef int (*PFN)(int);
struct S {
    int (*f)(int);
};
int Two(int a,
        int b);
/* a
   long one */

void Bare(void);
// int NotThis(void);
void *Alloc(size_t n);
";
        let found = prototypes(text);
        let got: Vec<(usize, &str, bool)> = found
            .iter()
            .map(|f| (f.line, f.name.as_str(), f.doc))
            .collect();
        assert_eq!(
            got,
            [
                (2, "CloseHandle", true),
                (8, "Two", false),
                (13, "Bare", true),
                (15, "Alloc", true),
            ]
        );
    }

    #[test]
    fn a_skeleton_names_the_parameters() {
        let sig = Sig {
            name: "F".into(),
            conv: Conv::Cdecl,
            ret: Type::Void,
            params: vec![
                Param {
                    name: Some("a".into()),
                    ty: Type::Void,
                },
                Param {
                    name: None,
                    ty: Type::Void,
                },
            ],
            variadic: false,
        };
        let (s, at) = skeleton(&sig, "  ");
        assert_eq!(s, "  /**\n   * \n   * @param a \n   */\n");
        assert_eq!(&s.chars().take(at).collect::<String>(), "  /**\n   * ");
    }
}
