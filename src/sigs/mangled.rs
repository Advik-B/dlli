//! Signatures from mangled C++ names. MSVC names carry every parameter type
//! and the calling convention; Itanium (MinGW) names carry the parameter types.
//! Classes and structs come through by name only, as opaque types, until you
//! declare them.

use msvc_demangler::{CallingConv, Name, Params, StorageClass, Symbol};

use crate::ctype::cparse::{Mode, parse_params};
use crate::ctype::{Conv, Param, Sig, Type, TypeDb};

/// The signature in `name`, and a note when part of it is unknown.
pub fn signature(
    db: &mut TypeDb,
    name: &str,
    demangled: Option<&str>,
) -> Option<(Sig, Option<String>)> {
    let sig = if name.starts_with('?') {
        msvc(db, name)?
    } else {
        itanium(db, demangled?)?
    };
    let opaque = std::iter::once(&sig.ret)
        .chain(sig.params.iter().map(|p| &p.ty))
        .any(|t| matches!(t.bare(), Type::Opaque(_)));
    let note = opaque.then(|| "a class is passed by value: declare it (e) to call this".into());
    Some((sig, note))
}

fn conv(c: CallingConv) -> Conv {
    match c {
        CallingConv::Stdcall | CallingConv::Pascal => Conv::Stdcall,
        CallingConv::Fastcall => Conv::Fastcall,
        CallingConv::Thiscall => Conv::Thiscall,
        _ => Conv::Cdecl,
    }
}

fn name_text(n: &Name) -> String {
    match n {
        Name::NonTemplate(s) | Name::AsInterface(s) => String::from_utf8_lossy(s).into_owned(),
        Name::Template(inner, _) => format!("{}<…>", name_text(inner)),
        _ => "?".into(),
    }
}

fn symbol_text(s: &Symbol) -> String {
    let mut parts: Vec<String> = s.scope.names.iter().rev().map(name_text).collect();
    parts.push(name_text(&s.name));
    parts.join("::")
}

fn msvc(db: &mut TypeDb, name: &str) -> Option<Sig> {
    use msvc_demangler::Type as M;
    let parsed = msvc_demangler::parse(name).ok()?;
    let (conv_, params, ret, member) = match &parsed.symbol_type {
        M::NonMemberFunction(c, p, _, r) => (*c, p, r, false),
        M::MemberFunction(class, c, p, _, r) => {
            let is_static = class.contains(msvc_demangler::FuncClass::STATIC);
            (*c, p, r, !is_static)
        }
        _ => return None,
    };
    let mut ps = Vec::new();
    if member {
        // The object the method runs on.
        ps.push(Param {
            name: Some("this".into()),
            ty: Type::ptr(Type::Void),
        });
    }
    let mut variadic = false;
    for t in &args(params) {
        if matches!(t, M::VarArgs) {
            variadic = true;
            continue;
        }
        ps.push(Param {
            name: None,
            ty: ty(db, t)?,
        });
    }
    let ret = match ret.as_ref() {
        M::None => Type::Void,
        r => ty(db, r)?,
    };
    // On x64 every convention is Win64; keep thiscall for the hidden-return rule.
    let conv_ = if member { Conv::Thiscall } else { conv(conv_) };
    Some(Sig {
        name: String::new(),
        conv: conv_,
        ret,
        params: ps,
        variadic,
    })
}

fn args<'a>(p: &'a Params<'a>) -> Vec<msvc_demangler::Type<'a>> {
    let mut v = p.types.clone();
    // `(void)` is one Void parameter.
    if matches!(v.as_slice(), [msvc_demangler::Type::Void(_)]) {
        v.clear();
    }
    v
}

fn constant(t: Type, sc: &StorageClass) -> Type {
    if sc.contains(StorageClass::CONST) {
        Type::Const(Box::new(t))
    } else {
        t
    }
}

fn ty(db: &mut TypeDb, t: &msvc_demangler::Type) -> Option<Type> {
    use msvc_demangler::Type as M;
    let ptr = db.ptr as u8;
    Some(match t {
        M::Void(sc) => constant(Type::Void, sc),
        M::Bool(sc) => constant(Type::Bool, sc),
        M::Char(sc) => constant(Type::Char8, sc),
        M::Schar(sc) => constant(Type::int(1, true), sc),
        M::Uchar(sc) => constant(Type::int(1, false), sc),
        M::Short(sc) => constant(Type::int(2, true), sc),
        M::Ushort(sc) => constant(Type::int(2, false), sc),
        M::Int(sc) | M::Long(sc) => constant(Type::int(4, true), sc),
        M::Uint(sc) | M::Ulong(sc) => constant(Type::int(4, false), sc),
        M::Int64(sc) => constant(Type::int(8, true), sc),
        M::Uint64(sc) => constant(Type::int(8, false), sc),
        M::Wchar(sc) | M::Char16(sc) => constant(Type::Char16, sc),
        M::Char8(sc) => constant(Type::Char8, sc),
        M::Char32(sc) => constant(Type::int(4, false), sc),
        M::Float(sc) => constant(Type::Float, sc),
        M::Double(sc) | M::Ldouble(sc) => constant(Type::Double, sc),
        M::Nullptr => Type::ptr(Type::Void),
        M::Ptr(inner, _) | M::Ref(inner, _) | M::RValueRef(inner, _) => match inner.as_ref() {
            M::NonMemberFunction(..) | M::MemberFunction(..) => Type::ptr(Type::Void),
            i => Type::ptr(ty(db, i)?),
        },
        M::Array(n, inner, _) => Type::Array(Box::new(ty(db, inner)?), (*n).max(0) as u32),
        M::Struct(s, sc) | M::Class(s, sc) | M::Union(s, sc) => {
            let name = symbol_text(s);
            // A struct you declared (by tag or typedef) is used as is.
            let short = name.rsplit("::").next().unwrap_or(&name).to_owned();
            let known = db
                .tags
                .get(&name)
                .or_else(|| db.tags.get(&short))
                .or_else(|| db.typedefs.get(&short))
                .cloned();
            constant(known.unwrap_or(Type::Opaque(name)), sc)
        }
        M::Enum(s, sc) => {
            let name = symbol_text(s);
            let known = db.tags.get(&name).cloned();
            constant(known.unwrap_or(Type::alias(&name, Type::int(4, true))), sc)
        }
        M::Int128(_) | M::Uint128(_) => return None,
        _ => Type::int(ptr, true),
    })
}

/// `foo(int, char const*)` → the parameters; the return type isn't in an
/// Itanium name for plain functions, so it is a pointer-sized guess.
fn itanium(db: &mut TypeDb, demangled: &str) -> Option<Sig> {
    let open = demangled.find('(')?;
    let close = demangled.rfind(')')?;
    let inner = &demangled[open + 1..close];
    let (params, variadic) = if inner.trim().is_empty() || inner.trim() == "void" {
        (Vec::new(), false)
    } else {
        parse_params(db, inner, Mode::Cpp).ok()?
    };
    let ptr = db.ptr as u8;
    Some(Sig {
        name: String::new(),
        conv: Conv::Cdecl,
        ret: Type::alias("intptr_t", Type::int(ptr, true)),
        params,
        variadic,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msvc_names() {
        let mut db = TypeDb::with_prelude(8);
        let (s, note) = signature(&mut db, "?foo@@YAHHPEBD@Z", None).unwrap();
        assert_eq!(db.prototype(&s), "int __cdecl (int, const char*)");
        assert!(note.is_none());
        // A member function gets `this`, and a class by value is noted.
        let (s, note) = signature(&mut db, "?get@Widget@@QEAAHVThing@@@Z", None).unwrap();
        assert_eq!(s.conv, Conv::Thiscall);
        assert_eq!(s.params[0].name.as_deref(), Some("this"));
        assert!(matches!(s.params[1].ty, Type::Opaque(ref n) if n == "Thing"));
        assert!(note.is_some());
        // (void)
        let (s, _) = signature(&mut db, "?f@@YGXXZ", None).unwrap();
        assert_eq!((s.conv, s.params.len()), (Conv::Stdcall, 0));
    }

    #[test]
    fn itanium_names() {
        let mut db = TypeDb::with_prelude(8);
        let (s, _) = signature(&mut db, "_Z3fooiPKc", Some("foo(int, char const*)")).unwrap();
        assert_eq!(s.params.len(), 2);
        assert_eq!(
            s.params[1].ty,
            Type::ptr(Type::Const(Box::new(Type::Char8)))
        );
    }
}
