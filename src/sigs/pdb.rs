//! Signatures and struct layouts from the module's PDB.

use crate::ctype::{Sig, TypeDb};
use crate::pe::PeDoc;

pub struct Symbols;

impl Symbols {
    /// The PDB that belongs to `doc`, if one can be found.
    pub fn open(_doc: &PeDoc) -> Result<Option<Self>, String> {
        Ok(None)
    }

    /// The function at `rva`, its types added to `db`.
    pub fn function(&self, _db: &mut TypeDb, _rva: u32) -> Result<Option<Sig>, String> {
        Ok(None)
    }
}
