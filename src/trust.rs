//! Explicit browser-owned trust data. No OS root-store lookup or downloads.
use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use crate::{crypto_hash, x509};

pub struct Store {
    certificates: Vec<Vec<u8>>,
    description: String,
    report_description: String,
    failure: Option<String>,
    hsts: Arc<crate::http::hsts::Store>,
    /// Tells this store from every other one.
    identity: Arc<()>,
}

impl Store {
    pub fn unavailable(message: String) -> Self {
        Self {
            certificates: Vec::new(),
            description: "No usable trust file".into(),
            report_description: "No usable trust file".into(),
            failure: Some(message),
            hsts: Arc::new(crate::http::hsts::Store::memory()),
            identity: Arc::default(),
        }
    }

    pub fn unconfigured() -> Self {
        Self::unavailable("HTTPS requires an explicit local PEM trust file.".into())
    }

    pub fn from_file(path: &Path) -> Result<Self, String> {
        Self::from_file_after_check(path, || {})
    }

    fn from_file_after_check(path: &Path, after_check: impl FnOnce()) -> Result<Self, String> {
        const MAX_FILE: u64 = 2 * 1024 * 1024;
        #[cfg(windows)]
        let selected_path = std::fs::canonicalize(path)
            .map_err(|error| format!("Cannot resolve selected trust file: {error}"))?;
        after_check();
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt;
            // Inspect the selected final entry itself. A linked pathname must
            // not delegate HTTPS trust authority to a different PEM file.
            std::fs::OpenOptions::new().read(true)
                .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
                .open(path)
        };
        #[cfg(not(windows))]
        let file = std::fs::File::open(path);
        let file = file.map_err(|e| format!("Cannot open trust file {}: {e}", path.display()))?;
        let metadata = file.metadata().map_err(|e| e.to_string())?;
        #[cfg(windows)]
        if {
            use std::os::windows::fs::MetadataExt;
            metadata.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
        } {
            return Err("The trust-file path must name a regular PEM file.".into());
        }
        if !metadata.is_file() {
            return Err("The trust-file path must name a regular PEM file.".into());
        }
        #[cfg(windows)]
        ensure_trust_identity(&file, &selected_path)?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Cannot read trust file: {e}"))?;
        if bytes.len() as u64 > MAX_FILE {
            return Err("Trust files are limited to 2 MiB.".into());
        }
        let certificates = x509::parse_pem_certificates(&bytes)?;
        if certificates.is_empty() || certificates.len() > x509::MAX_ROOTS {
            return Err(format!("A trust file must contain between 1 and {} certificates.", x509::MAX_ROOTS));
        }
        let mut seen = HashSet::new();
        let certificates: Vec<_> = certificates
            .into_iter()
            .filter(|der| seen.insert(crypto_hash::sha256(der)))
            .collect();
        let fingerprint = hex(&crypto_hash::sha256(&bytes));
        Ok(Self {
            description: format!(
                "{} ({} certificate(s), PEM SHA-256 {})",
                path.display(), certificates.len(), fingerprint
            ),
            report_description: format!(
                "Configured PEM ({} certificate(s), PEM SHA-256 {}; local path omitted)",
                certificates.len(), fingerprint
            ),
            certificates,
            failure: None,
            hsts: Arc::new(crate::http::hsts::Store::memory()),
            identity: Arc::default(),
        })
    }

    /// The browser owner selects one separate transport-security container
    /// before sharing this immutable network trust context with workers.
    pub(crate) fn with_hsts_store(mut self, store: Arc<crate::http::hsts::Store>) -> Self {
        self.hsts = store;
        self
    }

    /// A connection that one store accepted serves no request of another.
    pub(crate) fn identity(&self) -> &Arc<()> { &self.identity }

    pub(crate) fn hsts_store(&self) -> Arc<crate::http::hsts::Store> {
        self.hsts.clone()
    }

    pub fn roots(&self) -> Result<&[Vec<u8>], String> {
        if let Some(failure) = &self.failure {
            return Err(format!("HTTPS trust configuration: {failure}"));
        }
        Ok(&self.certificates)
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn report_description(&self) -> &str {
        &self.report_description
    }
}

#[cfg(windows)]
fn ensure_trust_identity(file: &std::fs::File, selected: &Path) -> Result<(), String> {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFinalPathNameByHandleW(
            file: *mut c_void,
            path: *mut u16,
            length: u32,
            flags: u32,
        ) -> u32;
    }
    let mut path = vec![0u16; 512];
    loop {
        // FILE_NAME_NORMALIZED | VOLUME_NAME_DOS matches fs::canonicalize.
        let length = unsafe {
            GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, 0)
        } as usize;
        if length == 0 {
            return Err(format!("Cannot resolve opened trust file: {}", std::io::Error::last_os_error()));
        }
        if length < path.len() {
            let actual = std::path::PathBuf::from(OsString::from_wide(&path[..length]));
            if actual != selected {
                return Err("The opened trust path changed before loading roots.".into());
            }
            return Ok(());
        }
        if length > 32768 {
            return Err("The opened trust path is too long.".into());
        }
        path.resize(length + 1, 0);
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        result.push(DIGITS[(byte >> 4) as usize] as char);
        result.push(DIGITS[(byte & 15) as usize] as char);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
    struct OwnedFile(PathBuf);
    impl OwnedFile {
        fn new(bytes: &[u8]) -> Self {
            let path = std::env::temp_dir().join(format!("chezcat-custom-trust-{}-{}-{}.pem",
                std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
                NEXT_FILE.fetch_add(1, Ordering::Relaxed)));
            let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).unwrap();
            file.write_all(bytes).unwrap();
            Self(path)
        }
    }
    impl Drop for OwnedFile { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }

    #[cfg(windows)]
    #[test]
    fn custom_trust_rejects_final_file_symlink_but_accepts_regular_pem() {
        use std::os::windows::fs::symlink_file;
        let root = OwnedFile::new(include_bytes!("../tools/https-demo/ca.pem"));
        let regular = Store::from_file(&root.0).unwrap();
        assert_eq!(regular.roots().unwrap().len(), 1);
        let link = root.0.with_extension("link.pem");
        if let Err(error) = symlink_file(&root.0, &link) {
            // Some Windows runners do not grant symlink creation. The tested
            // production boundary still rejects links when they can exist.
            if error.kind() == std::io::ErrorKind::PermissionDenied
                || error.raw_os_error() == Some(1314) { return; }
            panic!("Cannot create trust-file symlink fixture: {error}");
        }
        let _link = OwnedFile(link.clone());
        assert!(Store::from_file(&link).is_err(),
            "a final-path symlink must not delegate selected trust authority");
    }

    #[cfg(windows)]
    #[test]
    fn custom_trust_does_not_follow_replaced_ancestor_directory() {
        use std::cell::Cell;
        use std::os::windows::fs::symlink_dir;
        let folder = std::env::temp_dir().join(format!(
            "chezcat-trust-ancestor-{}-{}", std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&folder).unwrap();
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let _fixture = Fixture(folder.clone());
        let site = folder.join("site");
        let private = folder.join("private");
        std::fs::create_dir(&site).unwrap();
        std::fs::create_dir(&private).unwrap();
        let selected = site.join("roots.pem");
        let alternate = private.join("roots.pem");
        std::fs::write(&selected, include_bytes!("../tools/https-demo/ca.pem")).unwrap();
        std::fs::write(&alternate, include_bytes!("../tools/https-demo/server-chain.pem")).unwrap();
        let selected_roots = Store::from_file(&selected).unwrap().roots().unwrap().to_vec();
        let alternate_roots = Store::from_file(&alternate).unwrap().roots().unwrap().to_vec();
        assert_ne!(selected_roots, alternate_roots);
        let swapped = Cell::new(false);
        let loaded = Store::from_file_after_check(&selected, || {
            std::fs::remove_file(&selected).unwrap();
            std::fs::remove_dir(&site).unwrap();
            match symlink_dir(&private, &site) {
                Ok(()) => swapped.set(true),
                Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied
                    || error.raw_os_error() == Some(1314) => {},
                Err(error) => panic!("Cannot create trust ancestor symlink fixture: {error}"),
            }
        });
        if !swapped.get() { return; }
        assert!(matches!(loaded, Err(ref error) if error.contains("opened trust path changed")),
            "trust loader accepted an alternate certificate set after ancestor replacement");
    }

    #[test]
    fn custom_trust_accepts_more_than_128_raw_pem_roots_and_verifies_real_path() {
        // Real original signed certificates, not synthetic DER or signed-root claims.
        // This proves raw PEM capacity and deduplication, not 129 unique authorities.
        let original = include_bytes!("../tools/https-demo/ca.pem");
        let bytes = original.repeat(129);
        assert!(bytes.len() < 2 * 1024 * 1024);
        assert_eq!(x509::parse_pem_certificates(&bytes).unwrap().len(), 129);
        let file = OwnedFile::new(&bytes);
        let store = Store::from_file(&file.0).unwrap();
        let roots = store.roots().unwrap();
        assert_eq!(roots.len(), 1);
        assert_eq!(roots, x509::parse_pem_certificates(original).unwrap());
        assert!(store.description().contains("1 certificate(s)"));
        assert!(store.description().contains(&hex(&crypto_hash::sha256(&bytes))));
        assert!(store.report_description().contains("1 certificate(s)"));
        assert!(store.report_description().contains(&hex(&crypto_hash::sha256(&bytes))));
        assert!(!store.report_description().contains(&file.0.display().to_string()));
        let chain = x509::parse_pem_certificates(include_bytes!("../tools/https-demo/server-chain.pem")).unwrap();
        let now = UNIX_EPOCH + Duration::from_secs(1_794_182_400);
        x509::verify_server(&chain, roots, "localhost", now).unwrap();
        assert!(x509::verify_server(&chain, roots, "wrong.invalid", now).is_err());

        // Exercise the verifier's increased raw root allowance as well. It still
        // selects and cryptographically validates the actual demo authority.
        let repeated = vec![roots[0].clone(); 129];
        x509::verify_server(&chain, &repeated, "localhost", now).unwrap();

        // All custom roots are parsed before any path succeeds: an unsupported
        // extra DER object is not silently ignored behind the valid first root.
        let mut unsupported = roots.to_vec();
        unsupported.push(vec![0x30, 0]);
        let error = x509::verify_server(&chain, &unsupported, "localhost", now).unwrap_err();
        assert!(error.contains("Trusted root 2:"), "{error}");

        let malformed = OwnedFile::new(b"-----BEGIN CERTIFICATE-----\nnot base64%\n-----END CERTIFICATE-----\n");
        assert!(Store::from_file(&malformed.0).is_err());
    }
}
