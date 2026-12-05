//! Signatures from Windows' own API metadata, `Windows.Win32.winmd`.

use crate::ctype::{Sig, TypeDb};

pub struct Winmd;

/// The metadata, once it has been found and indexed.
pub fn global() -> Option<&'static Winmd> {
    None
}

impl Winmd {
    /// `name` as `module` exports it, its types added to `db`.
    pub fn function(&self, _db: &mut TypeDb, _module: &str, _name: &str) -> Option<Sig> {
        None
    }
}
