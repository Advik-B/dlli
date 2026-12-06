//! SAL annotations on a pointer parameter (`_In_`, `_Out_writes_(n)`,
//! `_Inout_opt_`): which way its data goes, whether it can be NULL, and
//! which argument gives its buffer's size. Windows metadata has them,
//! headers dlli writes carry them, and `cparse` reads them back.

use super::Param;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    In,
    Out,
    InOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Const(u32),
    /// Another parameter, by index; through it when that's a pointer (`*nSize`).
    Param(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub count: Count,
    /// In bytes, not elements.
    pub bytes: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sal {
    pub dir: Option<Dir>,
    pub opt: bool,
    pub size: Option<Size>,
}

impl Sal {
    /// What the Call sheet tags the argument with.
    pub fn tag(&self) -> Option<&'static str> {
        Some(match self.dir? {
            Dir::In => "in",
            Dir::Out => "out",
            Dir::InOut => "in out",
        })
    }

    /// The annotation with a space after it, as it goes before the
    /// parameter in `params`; empty without a direction.
    pub fn spell(&self, params: &[Param]) -> String {
        let Some(dir) = self.dir else {
            return String::new();
        };
        let size = self.size.and_then(|s| {
            let arg = match s.count {
                Count::Const(n) => n.to_string(),
                Count::Param(k) => {
                    let p = params.get(k)?;
                    let name = p.name.as_deref()?;
                    if p.ty.pointee().is_some() {
                        format!("*{name}")
                    } else {
                        name.to_owned()
                    }
                }
            };
            Some((arg, s.bytes))
        });
        let mut s = String::from(match dir {
            Dir::In => "_In_",
            Dir::Out => "_Out_",
            Dir::InOut => "_Inout_",
        });
        if let Some((_, bytes)) = &size {
            s.push_str(match dir {
                Dir::In => "reads_",
                Dir::Out => "writes_",
                Dir::InOut => "updates_",
            });
            if *bytes {
                s.push_str("bytes_");
            }
        }
        if self.opt {
            s.push_str("opt_");
        }
        match size {
            Some((arg, _)) => format!("{s}({arg}) "),
            None => s + " ",
        }
    }
}

/// A size as written, before the parameter it names is known.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Name(String),
    Const(u32),
}

/// What one annotation says.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub dir: Dir,
    pub opt: bool,
    /// The size and whether it's in bytes.
    pub size: Option<(Arg, bool)>,
}

/// Reads the annotation `word`, with `arg` its first argument when that's
/// a name, `*name` or a number. None for one that gives no direction.
pub fn read(word: &str, arg: Option<Arg>) -> Option<Part> {
    const DIRS: &[(&str, Dir)] = &[
        ("_Inout_", Dir::InOut),
        ("_In_", Dir::In),
        ("_Out_", Dir::Out),
        ("__inout", Dir::InOut),
        ("__in", Dir::In),
        ("__out", Dir::Out),
    ];
    // `_Outptr_`, `_Outref_`: the size, if any, is the result's.
    if word.starts_with("_Outptr_") || word.starts_with("_Outref_") {
        return Some(Part {
            dir: Dir::Out,
            opt: word.split('_').any(|w| w == "opt"),
            size: None,
        });
    }
    let (rest, dir) = DIRS.iter().find_map(|(p, d)| {
        let rest = word.strip_prefix(p)?;
        // Not `__inline`, `__int64`...
        (p.ends_with('_') || rest.is_empty() || rest.starts_with('_')).then_some((rest, *d))
    })?;
    let words: Vec<&str> = rest.split('_').collect();
    let has = |w: &str| words.contains(&w);
    let sized = ["reads", "writes", "updates", "ecount", "bcount"]
        .iter()
        .any(|w| has(w))
        && !has("ptr");
    let bytes = has("bytes") || has("bcount");
    Some(Part {
        dir,
        opt: has("opt"),
        size: if sized { arg.map(|a| (a, bytes)) } else { None },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctype::Type;

    #[test]
    fn annotations_read_and_spell() {
        let p = |w: &str, a: Option<Arg>| read(w, a);
        let n = || Some(Arg::Name("n".into()));
        assert_eq!(
            p("_Out_writes_to_opt_", n()),
            Some(Part {
                dir: Dir::Out,
                opt: true,
                size: Some((Arg::Name("n".into()), false))
            })
        );
        assert!(p("_In_reads_bytes_", n()).unwrap().size.unwrap().1);
        assert!(p("__out_bcount_opt", n()).unwrap().size.unwrap().1);
        assert_eq!(p("_Inout_", None).unwrap().dir, Dir::InOut);
        assert_eq!(p("_In_range_", n()).unwrap().size, None);
        assert_eq!(p("_Outptr_result_buffer_", n()).unwrap().size, None);
        assert_eq!(p("__inline", None), None);
        assert_eq!(p("_Success_", None), None);

        let params = [
            Param {
                name: Some("buf".into()),
                ty: Type::ptr(Type::Char16),
                sal: Sal::default(),
            },
            Param {
                name: Some("size".into()),
                ty: Type::ptr(Type::int(4, false)),
                sal: Sal::default(),
            },
        ];
        let sal = Sal {
            dir: Some(Dir::Out),
            opt: true,
            size: Some(Size {
                count: Count::Param(1),
                bytes: false,
            }),
        };
        assert_eq!(sal.spell(&params), "_Out_writes_opt_(*size) ");
        let sal = Sal {
            dir: Some(Dir::In),
            opt: false,
            size: Some(Size {
                count: Count::Const(16),
                bytes: true,
            }),
        };
        assert_eq!(sal.spell(&params), "_In_reads_bytes_(16) ");
        assert_eq!(Sal::default().spell(&params), "");
    }
}
