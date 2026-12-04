//! Readable names for MSVC (`?foo@@YAHH@Z`) and Itanium (`_Z3fooi`, MinGW) symbols.

pub fn demangle(name: &str) -> Option<String> {
    if name.starts_with('?') {
        let flags = msvc_demangler::DemangleFlags::llvm();
        return msvc_demangler::demangle(name, flags)
            .ok()
            .filter(|d| d != name);
    }
    // MinGW 32-bit adds a leading underscore: `__Z3fooi`.
    let itanium = name
        .strip_prefix('_')
        .filter(|n| n.starts_with("_Z"))
        .unwrap_or(name);
    if itanium.starts_with("_Z") {
        let sym = cpp_demangle::Symbol::new(itanium).ok()?;
        return sym.demangle(&cpp_demangle::DemangleOptions::default()).ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::demangle;

    #[test]
    fn msvc() {
        assert_eq!(
            demangle("?foo@@YAHH@Z").as_deref(),
            Some("int __cdecl foo(int)")
        );
    }

    #[test]
    fn itanium() {
        assert_eq!(demangle("_Z3fooi").as_deref(), Some("foo(int)"));
        assert_eq!(demangle("__Z3fooi").as_deref(), Some("foo(int)"));
    }

    #[test]
    fn plain_names_stay_none() {
        assert_eq!(demangle("CreateFileW"), None);
    }
}
