//! Doc comments as headers write them (Doxygen: `\param`, `\returns`,
//! `\sa` ...), split into parts, and put back together as Markdown.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc {
    /// The description: everything that isn't a tagged part.
    pub text: String,
    /// `\param name what it is`
    pub params: Vec<(String, String)>,
    pub returns: Option<String>,
    /// Other tags, by their heading: ("Since", "SDL 2.0.0"), ("See also", ...).
    pub notes: Vec<(&'static str, String)>,
}

enum Part {
    Text,
    Param(usize),
    Returns,
    Note(usize),
}

fn heading(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "sa" | "see" => "See also",
        "since" => "Since",
        "note" | "remark" | "remarks" => "Note",
        "warning" => "Warning",
        "deprecated" => "Deprecated",
        "threadsafety" => "Thread safety",
        "pre" => "Requires",
        "code" | "endcode" | "brief" | "details" => return None,
        _ => return None,
    })
}

pub fn split(doc: &str) -> Doc {
    let mut d = Doc::default();
    let mut part = Part::Text;
    let mut text: Vec<String> = Vec::new();
    for line in doc.lines() {
        let t = line.trim();
        let tagged = t.strip_prefix('\\').or_else(|| t.strip_prefix('@'));
        if let Some(rest) = tagged {
            let (tag, body) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let body = body.trim();
            match tag {
                "param" | "param[in]" | "param[out]" | "param[in,out]" | "tparam" => {
                    let (name, what) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
                    d.params.push((name.to_owned(), what.trim().to_owned()));
                    part = Part::Param(d.params.len() - 1);
                    continue;
                }
                "return" | "returns" | "retval" => {
                    d.returns = Some(body.to_owned());
                    part = Part::Returns;
                    continue;
                }
                "brief" | "details" => {
                    text.push(body.to_owned());
                    part = Part::Text;
                    continue;
                }
                "code" | "endcode" => {
                    text.push("```c".into());
                    if tag == "endcode" {
                        text.pop();
                        text.push("```".into());
                    }
                    part = Part::Text;
                    continue;
                }
                _ => {
                    if let Some(h) = heading(tag) {
                        d.notes.push((h, body.to_owned()));
                        part = Part::Note(d.notes.len() - 1);
                        continue;
                    }
                }
            }
        }
        // A blank line ends a tagged part; anything else continues it.
        if t.is_empty() {
            part = Part::Text;
            text.push(String::new());
            continue;
        }
        let add = |s: &mut String| {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(t);
        };
        match part {
            Part::Text => text.push(line.trim_end().to_owned()),
            Part::Param(i) => add(&mut d.params[i].1),
            Part::Returns => add(d.returns.get_or_insert_with(String::new)),
            Part::Note(i) => add(&mut d.notes[i].1),
        }
    }
    d.text = text.join("\n").trim().to_owned();
    d
}

impl Doc {
    /// The whole doc as Markdown, for a hover or a completion's side panel.
    pub fn markdown(&self) -> String {
        let mut s = self.text.clone();
        let section = |s: &mut String, body: String| {
            if !s.is_empty() {
                s.push_str("\n\n");
            }
            s.push_str(&body);
        };
        if !self.params.is_empty() {
            let rows: Vec<String> = self
                .params
                .iter()
                .map(|(n, w)| {
                    if w.is_empty() {
                        format!("- `{n}`")
                    } else {
                        format!("- `{n}`: {w}")
                    }
                })
                .collect();
            section(&mut s, format!("**Parameters**\n{}", rows.join("\n")));
        }
        if let Some(r) = &self.returns {
            section(&mut s, format!("**Returns** {r}"));
        }
        for (h, body) in &self.notes {
            section(&mut s, format!("**{h}** {body}"));
        }
        s
    }

    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, w)| w.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_doxygen() {
        let d = split(
            "Create a window.\n\n\\param title the title\n  of the window\n\\param x where\n\\returns the window, or NULL\n\n\\since SDL 2.0.0\n\\sa SDL_DestroyWindow",
        );
        assert_eq!(d.text, "Create a window.");
        assert_eq!(d.param("title"), Some("the title of the window"));
        assert_eq!(d.param("x"), Some("where"));
        assert_eq!(d.returns.as_deref(), Some("the window, or NULL"));
        assert_eq!(
            d.notes,
            vec![
                ("Since", "SDL 2.0.0".into()),
                ("See also", "SDL_DestroyWindow".into())
            ]
        );
        let md = d.markdown();
        assert!(
            md.contains("**Parameters**\n- `title`: the title of the window"),
            "{md}"
        );
        assert!(md.contains("**Returns** the window, or NULL"), "{md}");
    }

    #[test]
    fn plain_text_stays() {
        let d = split("Just words.\nMore words.");
        assert_eq!(d.text, "Just words.\nMore words.");
        assert!(d.params.is_empty() && d.returns.is_none());
    }
}
