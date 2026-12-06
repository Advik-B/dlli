//! Is the file signed, and by whom? Windows answers through WinTrust
//! (the verifysign crate): the signature in the file, or else the system
//! catalogs, which is how System32's files are signed. Revocation isn't
//! checked and nothing is fetched from the network, so it's quick and
//! private, but a revoked certificate still counts as signed.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signature {
    Checking,
    Signed {
        /// The signing certificate's subject: its common name, or else its
        /// organisation.
        by: String,
        issuer: Option<String>,
        thumbprint: String,
        /// Listed in a system catalog rather than signed in the file.
        catalog: bool,
    },
    Unsigned,
    /// There is a signature, and Windows rejects it: why, in words.
    Invalid(String),
}

/// Checks `path`. `embedded` says whether the file has anything in its
/// certificate table: a file that verifies without one is catalog-signed.
pub fn verify(path: &Path, embedded: bool) -> Signature {
    #[cfg(windows)]
    {
        use verifysign::{CodeSignVerifier, Error, VerifyPolicy};
        let verifier = match CodeSignVerifier::new(VerifyPolicy::new().allow_network(false)) {
            Ok(v) => v,
            Err(e) => return Signature::Invalid(format!("can't check: {e}")),
        };
        match verifier.verify_file(super::deps::native(path)) {
            Ok(ctx) => {
                let name = |n: verifysign::Name| n.common_name.or(n.organization);
                Signature::Signed {
                    by: name(ctx.subject_name()).unwrap_or_else(|| "an unnamed signer".into()),
                    issuer: name(ctx.issuer_name()),
                    thumbprint: ctx.sha1_thumbprint(),
                    catalog: !embedded,
                }
            }
            Err(Error::Unsigned) => Signature::Unsigned,
            Err(Error::OsError(code)) => Signature::Invalid(why(code)),
            Err(e) => Signature::Invalid(e.to_string()),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (path, embedded);
        Signature::Invalid("signatures are checked on Windows only".into())
    }
}

/// What WinTrust's commoner refusals mean.
fn why(code: i32) -> String {
    match code as u32 {
        0x800B_0100 => return "no signature".into(),
        0x8009_6010 => "the file was changed after it was signed",
        0x800B_0109 => "signed under a root certificate this PC doesn't trust",
        0x800B_010A => "the certificate chain is incomplete",
        0x800B_0101 => "the certificate had expired when it signed",
        0x800B_0111 => "the certificate is explicitly distrusted",
        0x800B_010C => "the certificate was revoked",
        0x8009_6004 | 0x8009_200D => "the signature is malformed",
        0x800B_0004 => "the subject isn't trusted for this action",
        _ => return format!("Windows refused it ({:#010X})", code as u32),
    }
    .into()
}

/// One file's check, on a thread of its own: hashing a big file for the
/// catalogs takes a while.
pub struct Check {
    rx: Receiver<Signature>,
}

impl Check {
    pub fn start(path: PathBuf, embedded: bool, wake: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            // Nobody waiting any more (another file was opened) is fine.
            let _ = tx.send(verify(&path, embedded));
            wake();
        });
        Self { rx }
    }

    /// The answer, once there is one.
    pub fn poll(&self) -> Option<Signature> {
        self.rx.try_recv().ok()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_system_dll_is_signed_by_microsoft() {
        // kernel32 carries its own signature; notepad is in a catalog.
        for (path, catalog) in [
            (r"C:\Windows\System32\kernel32.dll", false),
            (r"C:\Windows\System32\notepad.exe", true),
        ] {
            let doc = crate::pe::parse::load(Path::new(path)).unwrap();
            let embedded = super::super::insight::has_signature(&doc);
            assert_eq!(embedded, !catalog, "{path}");
            match verify(Path::new(path), embedded) {
                Signature::Signed { by, catalog: c, .. } => {
                    assert!(by.contains("Microsoft"), "{path}: {by}");
                    assert_eq!(c, catalog, "{path}");
                }
                other => panic!("{path}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_changed_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("dlli-sign-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("kernel32-changed.dll");
        let mut bytes = std::fs::read(r"C:\Windows\System32\kernel32.dll").unwrap();
        // A byte in the DOS stub's message: covered by the hash, harmless.
        bytes[0x50] ^= 0x20;
        std::fs::write(&path, &bytes).unwrap();
        let got = verify(&path, true);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            got,
            Signature::Invalid("the file was changed after it was signed".into())
        );
    }

    #[test]
    fn an_unsigned_file_is_unsigned() {
        let dir = std::env::temp_dir().join(format!("dlli-unsigned-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("plain.dll");
        // kernel32 with its certificate table cut off and the entry cleared.
        let doc = crate::pe::parse::load(Path::new(r"C:\Windows\System32\kernel32.dll")).unwrap();
        let d = doc.data_dirs.iter().find(|d| d.index == 4).unwrap();
        let mut bytes = doc.bytes[..d.rva as usize].to_vec();
        let entry = doc.headers[2].offset + if doc.is64 { 112 } else { 96 } + 4 * 8;
        bytes[entry..entry + 8].fill(0);
        std::fs::write(&path, &bytes).unwrap();
        // The hash leaves the signature out, so a catalog still lists it.
        let stripped = verify(&path, false);
        // Changed as well, nothing does.
        bytes[0x50] ^= 0x20;
        std::fs::write(&path, &bytes).unwrap();
        let changed = verify(&path, false);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            matches!(stripped, Signature::Signed { catalog: true, .. }),
            "{stripped:?}"
        );
        assert_eq!(changed, Signature::Unsigned);
    }
}
