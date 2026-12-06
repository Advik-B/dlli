//! One `TypeDb` from two: what a script needs when it loads more than one
//! library. LuaJIT has one cdef namespace for the whole process, so a type
//! both libraries declare must come out once.

use std::collections::HashMap;

use super::{Sig, Type, TypeDb};

/// Where the other db's records and enums went in this one.
struct Map<'a> {
    from: &'a TypeDb,
    records: HashMap<usize, usize>,
    enums: HashMap<usize, usize>,
}

impl TypeDb {
    /// Takes in what `other` declares that this doesn't. A typedef or tag
    /// this one has already stands for its own type (C has one namespace
    /// for each), so only what's new is copied. Returns the functions both
    /// declare differently: this one's are kept.
    pub fn absorb(&mut self, other: &TypeDb) -> Vec<String> {
        let mut m = Map {
            from: other,
            records: HashMap::new(),
            enums: HashMap::new(),
        };
        let mut names: Vec<&String> = other.typedefs.keys().collect();
        names.sort();
        for n in names {
            if !self.typedefs.contains_key(n) {
                let t = self.remap(&mut m, &other.typedefs[n]);
                self.typedefs.insert(n.clone(), t);
            }
        }
        let mut tags: Vec<&String> = other.tags.keys().collect();
        tags.sort();
        for n in tags {
            let t = self.remap(&mut m, &other.tags[n]);
            self.tags.entry(n.clone()).or_insert(t);
        }
        let mut clashes = Vec::new();
        let mut funcs: Vec<&String> = other.funcs.keys().collect();
        funcs.sort();
        for n in funcs {
            let s = self.remap_sig(&mut m, &other.funcs[n]);
            match self.funcs.get(n) {
                Some(mine) if *mine != s && self.prototype(mine) != self.prototype(&s) => {
                    clashes.push(n.clone());
                }
                Some(_) => {}
                None => {
                    self.funcs.insert(n.clone(), s);
                }
            }
        }
        for (n, v) in &other.consts {
            self.consts.entry(n.clone()).or_insert(*v);
        }
        for (n, d) in &other.docs {
            self.docs.entry(n.clone()).or_insert_with(|| d.clone());
        }
        for ((i, f), d) in &other.field_docs {
            if let Some(&j) = m.records.get(i) {
                self.field_docs
                    .entry((j, f.clone()))
                    .or_insert_with(|| d.clone());
            }
        }
        clashes
    }

    fn remap(&mut self, m: &mut Map<'_>, t: &Type) -> Type {
        match t {
            Type::Ptr(x) => Type::Ptr(Box::new(self.remap(m, x))),
            Type::Array(x, n) => Type::Array(Box::new(self.remap(m, x)), *n),
            Type::Const(x) => Type::Const(Box::new(self.remap(m, x))),
            Type::Fn(s) => Type::Fn(Box::new(self.remap_sig(m, s))),
            // A name this one has means this one's type.
            Type::Alias(n, x) => match self.typedefs.get(n) {
                Some(mine) => mine.clone(),
                None => Type::Alias(n.clone(), Box::new(self.remap(m, x))),
            },
            Type::Record(i) => Type::Record(self.absorb_record(m, *i)),
            Type::Enum(i) => Type::Enum(self.absorb_enum(m, *i)),
            t => t.clone(),
        }
    }

    fn remap_sig(&mut self, m: &mut Map<'_>, s: &Sig) -> Sig {
        let mut s = s.clone();
        s.ret = self.remap(m, &s.ret);
        for p in &mut s.params {
            p.ty = self.remap(m, &p.ty);
        }
        s
    }

    /// Where record `i` of the other db is here, copied over if it isn't.
    fn absorb_record(&mut self, m: &mut Map<'_>, i: usize) -> usize {
        if let Some(&j) = m.records.get(&i) {
            return j;
        }
        let r = &m.from.records[i];
        let mine = r.name.as_ref().and_then(|n| match self.tags.get(n) {
            Some(Type::Record(j)) if self.records[*j].kind == r.kind => Some(*j),
            _ => None,
        });
        // This one only has it declared, and the other has its fields.
        let fill = match mine {
            Some(j) => {
                m.records.insert(i, j);
                if self.records[j].complete || !r.complete {
                    return j;
                }
                j
            }
            None => {
                let j = self.records.len();
                // Fields come after, so a struct can point at itself.
                let mut copy = r.clone();
                copy.fields.clear();
                self.records.push(copy);
                m.records.insert(i, j);
                if let Some(n) = &r.name {
                    self.tags.entry(n.clone()).or_insert(Type::Record(j));
                }
                j
            }
        };
        let fields = r.fields.clone();
        let fields = fields
            .into_iter()
            .map(|mut f| {
                f.ty = self.remap(m, &f.ty);
                f
            })
            .collect();
        let r = &m.from.records[i];
        self.records[fill] = super::Record {
            fields,
            ..r.clone()
        };
        fill
    }

    fn absorb_enum(&mut self, m: &mut Map<'_>, i: usize) -> usize {
        if let Some(&j) = m.enums.get(&i) {
            return j;
        }
        let e = &m.from.enums[i];
        let mine = e.name.as_ref().and_then(|n| match self.tags.get(n) {
            Some(Type::Enum(j)) => Some(*j),
            _ => None,
        });
        let j = match mine {
            Some(j) => j,
            None => {
                let j = self.enums.len();
                self.enums.push(e.clone());
                if let Some(n) = &e.name {
                    self.tags.entry(n.clone()).or_insert(Type::Enum(j));
                }
                j
            }
        };
        m.enums.insert(i, j);
        j
    }
}

#[cfg(test)]
mod tests {
    use crate::ctype::cdef::cdef;
    use crate::ctype::cparse::{self, Mode};
    use crate::ctype::{Type, TypeDb};

    fn db(src: &str) -> TypeDb {
        let mut db = TypeDb::with_prelude(8);
        cparse::parse(&mut db, src, Mode::C).unwrap();
        db
    }

    #[test]
    fn types_both_declare_come_out_once() {
        let mut a = db("typedef struct { int x, y; } Point;
             struct Node { struct Node* next; Point at; };
             enum Mode { A, B };
             int area(Point* p);");
        let b = db("typedef struct { int x, y; } Point;
             struct Node { struct Node* next; Point at; };
             struct Only { struct Node* n; enum Mode m; };
             enum Mode { A, B };
             void walk(struct Node* n, struct Only* o);
             int area(Point* p);
             long area2(int);");
        let (records, enums) = (a.records.len(), a.enums.len());
        let clashes = a.absorb(&b);
        assert!(clashes.is_empty(), "{clashes:?}");
        // Only `struct Only` is new.
        assert_eq!(a.records.len(), records + 1);
        assert_eq!(a.enums.len(), enums);
        let walk = &a.funcs["walk"];
        let Type::Ptr(n) = &walk.params[0].ty else {
            panic!()
        };
        assert_eq!(a.record(n).and_then(|r| r.name.as_deref()), Some("Node"));
        let Type::Ptr(o) = &walk.params[1].ty else {
            panic!()
        };
        let only = a.record(o).unwrap();
        assert_eq!(
            a.record(&only.fields[0].ty.pointee().unwrap().clone())
                .and_then(|r| r.name.as_deref()),
            Some("Node")
        );
        // And LuaJIT takes it whole.
        let lua = crate::session::new_lua().unwrap();
        let ffi: mlua::Table = lua.load("return require('ffi')").eval().unwrap();
        let def: mlua::Function = ffi.get("cdef").unwrap();
        def.call::<()>(cdef(&a).as_str()).unwrap();
    }

    #[test]
    fn a_function_declared_twice_differently_keeps_the_first() {
        let mut a = db("int f(int);");
        let b = db("long long f(int, int); int g(void);");
        assert_eq!(a.absorb(&b), ["f"]);
        assert_eq!(a.funcs["f"].params.len(), 1);
        assert!(a.funcs.contains_key("g"));
    }

    #[test]
    fn a_struct_only_declared_here_takes_the_others_fields() {
        let mut a = db("struct S; void f(struct S*);");
        let b = db("struct S { int x; };");
        a.absorb(&b);
        let Type::Record(i) = a.tags["S"] else {
            panic!()
        };
        assert!(a.records[i].complete);
        assert_eq!(a.records[i].fields.len(), 1);
    }
}
