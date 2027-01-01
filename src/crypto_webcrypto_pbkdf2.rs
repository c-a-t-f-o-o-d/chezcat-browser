//! Native PBKDF2 import and Derive Bits over held key material and captured salt bytes.
//! The binding owns parameter conversion, hash normalization, key usage and realm.

use super::{AlgorithmMetadata, KeyMaterial, KeyUsage, NativeKey};

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Pbkdf2ImportError {
    NotSupported,
    Syntax,
}

impl Pbkdf2ImportError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::NotSupported => "NotSupportedError",
            Self::Syntax => "SyntaxError",
        }
    }
}

/// Import captured raw PBKDF2 password bytes into native secret-key authority.
/// The caller owns generic empty-usage admission, conversion and realm handling.
pub(crate) fn import_pbkdf2_key(
    format: &str,
    key_data: &[u8],
    extractable: bool,
    usages: &[KeyUsage],
) -> Result<NativeKey, Pbkdf2ImportError> {
    if format != "raw" {
        return Err(Pbkdf2ImportError::NotSupported);
    }
    if usages.iter().any(|usage| !matches!(usage, KeyUsage::DeriveKey | KeyUsage::DeriveBits)) {
        return Err(Pbkdf2ImportError::Syntax);
    }
    if extractable {
        return Err(Pbkdf2ImportError::Syntax);
    }
    Ok(NativeKey::new(false, AlgorithmMetadata {
        name: "PBKDF2".into(), hash: None, named_curve: None, length: None,
    }, usages.to_vec(), KeyMaterial::Secret(key_data.to_vec())))
}

/// PBKDF2 has no fixed output size for the generic derived-key path.
pub(crate) fn get_pbkdf2_key_length() -> Option<u32> {
    None
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Pbkdf2Error {
    NotSupported,
    Operation(String),
}

impl Pbkdf2Error {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::NotSupported => "NotSupportedError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Derive a byte-aligned length from captured PBKDF2 inputs.
/// `hash` is the canonical name selected by common algorithm normalization.
pub(crate) fn derive_pbkdf2_bits(
    hash: &str,
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length_bits: Option<usize>,
) -> Result<Vec<u8>, Pbkdf2Error> {
    let bits = length_bits.ok_or_else(||
        Pbkdf2Error::Operation("PBKDF2 length is null.".into()))?;
    if bits % 8 != 0 {
        return Err(Pbkdf2Error::Operation(
            "PBKDF2 length is not byte aligned.".into()));
    }
    if iterations == 0 {
        return Err(Pbkdf2Error::Operation(
            "PBKDF2 iterations must be positive.".into()));
    }
    if !matches!(hash, "SHA-1" | "SHA-256" | "SHA-384" | "SHA-512") {
        return Err(Pbkdf2Error::NotSupported);
    }
    let length = bits / 8;
    if length == 0 {
        return Ok(Vec::new());
    }
    let derive = match hash {
        "SHA-1" => crate::random::pbkdf2_sha1::pbkdf2_sha1,
        "SHA-256" => crate::random::pbkdf2_sha256::pbkdf2_sha256,
        "SHA-384" => crate::random::pbkdf2_sha384::pbkdf2_sha384,
        "SHA-512" => crate::random::pbkdf2_sha512::pbkdf2_sha512,
        _ => unreachable!(),
    };
    derive(password, salt, iterations, length).map_err(Pbkdf2Error::Operation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_x25519::key_authority::KeyType;

    #[test]
    fn native_pbkdf2_get_key_length_is_null_without_a_default() {
        let length: Option<u32> = get_pbkdf2_key_length();
        assert_eq!(length, None);
        let key = import_pbkdf2_key("raw", b"password", false,
                                    &[KeyUsage::DeriveKey]).unwrap();
        assert_eq!(key.algorithm_view().length, None);
        assert_eq!(get_pbkdf2_key_length(), None);
    }

    #[test]
    fn native_pbkdf2_import_retains_exact_password_and_allows_derivation() {
        let mut raw = b"password\0bytes".to_vec();
        let key = import_pbkdf2_key("raw", &raw, false,
                                    &[KeyUsage::DeriveBits, KeyUsage::DeriveKey]).unwrap();
        raw.fill(0);
        assert_eq!(key.key_type(), KeyType::Secret);
        assert!(!key.extractable());
        assert_eq!(key.algorithm_view(), AlgorithmMetadata {
            name: "PBKDF2".into(), hash: None, named_curve: None, length: None,
        });
        assert_eq!(key.usages_view(), [KeyUsage::DeriveBits, KeyUsage::DeriveKey]);
        let mut view = key.algorithm_view();
        view.name.clear();
        let mut usages = key.usages_view();
        usages.clear();
        assert_eq!(key.algorithm_view().name, "PBKDF2");
        assert_eq!(key.usages_view(), [KeyUsage::DeriveBits, KeyUsage::DeriveKey]);
        let bits = key.with_material(|password| {
            derive_pbkdf2_bits("SHA-256", password, b"salt", 2, Some(256)).unwrap()
        });
        assert_eq!(bits, derive_pbkdf2_bits("SHA-256", b"password\0bytes", b"salt", 2, Some(256)).unwrap());
        assert_ne!(bits, derive_pbkdf2_bits("SHA-256", b"password", b"salt", 2, Some(256)).unwrap());
    }

    #[test]
    fn native_pbkdf2_import_accepts_empty_raw_at_algorithm_step() {
        let key = import_pbkdf2_key("raw", &[], false, &[]).unwrap();
        assert_eq!(key.key_type(), KeyType::Secret);
        assert_eq!(key.usages_view(), []);
        assert!(key.with_material(|secret| secret.is_empty()));
    }

    #[test]
    fn native_pbkdf2_import_refuses_in_spec_order() {
        for format in ["jwk", "pkcs8", "spki", "RAW", ""] {
            assert_eq!(import_pbkdf2_key(format, &[1], true, &[KeyUsage::Encrypt])
                .err().unwrap().name(), "NotSupportedError");
        }
        for usage in [KeyUsage::Encrypt, KeyUsage::Decrypt, KeyUsage::Sign,
                      KeyUsage::Verify, KeyUsage::WrapKey, KeyUsage::UnwrapKey] {
            assert_eq!(import_pbkdf2_key("raw", &[1], true,
                                          &[KeyUsage::DeriveBits, usage])
                .err().unwrap().name(), "SyntaxError");
        }
        assert_eq!(import_pbkdf2_key("raw", &[1], true, &[KeyUsage::DeriveBits])
            .err().unwrap().name(), "SyntaxError");
        assert_eq!(import_pbkdf2_key("raw", &[], false, &[KeyUsage::DeriveKey])
            .unwrap().usages_view(), [KeyUsage::DeriveKey]);
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn native_pbkdf2_derive_bits_matches_published_vectors() {
        assert_eq!(hex(&derive_pbkdf2_bits("SHA-1", b"password", b"salt", 1, Some(160)).unwrap()),
            "0c60c80f961f0e71f3a9b524af6012062fe037a6");
        assert_eq!(hex(&derive_pbkdf2_bits("SHA-1", b"password", b"salt", 2, Some(160)).unwrap()),
            "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957");
        assert_eq!(hex(&derive_pbkdf2_bits("SHA-256", b"passwd", b"salt", 1, Some(512)).unwrap()),
            "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783");
        assert_eq!(hex(&derive_pbkdf2_bits("SHA-384", b"passwd", b"salt", 1, Some(392)).unwrap()),
            "cd3443723a41cf1460cca9efeede428a8898a82d2ad4d1fc5cca08ed3f4d3cb47a62a70b3cb9ce65dcbfb9fb9d425027a8");
        assert_eq!(hex(&derive_pbkdf2_bits("SHA-512", b"passwd", b"salt", 1, Some(520)).unwrap()),
            "c74319d99499fc3e9013acff597c23c5baf0a0bec5634c46b8352b793e324723d55caa76b2b25c43402dcfdc06cdcf66f95b7d0429420b39520006749c51a04ef3");
    }

    #[test]
    fn native_pbkdf2_derive_bits_checks_length_then_count_then_empty() {
        for hash in ["SHA-1", "SHA-256", "SHA-384", "SHA-512"] {
            assert_eq!(derive_pbkdf2_bits(hash, b"p", b"s", 0, None)
                .unwrap_err(), Pbkdf2Error::Operation("PBKDF2 length is null.".into()));
            assert_eq!(derive_pbkdf2_bits(hash, b"p", b"s", 0, Some(9))
                .unwrap_err(), Pbkdf2Error::Operation("PBKDF2 length is not byte aligned.".into()));
            assert_eq!(derive_pbkdf2_bits(hash, b"p", b"s", 0, Some(0))
                .unwrap_err(), Pbkdf2Error::Operation("PBKDF2 iterations must be positive.".into()));
            assert!(derive_pbkdf2_bits(hash, b"p", b"s", 1, Some(0)).unwrap().is_empty());
        }
    }

    #[test]
    fn native_pbkdf2_derive_bits_uses_exact_inputs_and_maps_failures() {
        for hash in ["SHA-1", "SHA-256", "SHA-384", "SHA-512"] {
            let original = derive_pbkdf2_bits(hash, b"p\0q", b"s\0", 2, Some(256)).unwrap();
            assert_ne!(original, derive_pbkdf2_bits(hash, b"p", b"s\0", 2, Some(256)).unwrap());
            assert_ne!(original, derive_pbkdf2_bits(hash, b"p\0q", b"s", 2, Some(256)).unwrap());
            assert_ne!(original, derive_pbkdf2_bits(hash, b"p\0q", b"s\0", 3, Some(256)).unwrap());
            assert_eq!(derive_pbkdf2_bits(hash, b"p", b"s", 1, Some(usize::MAX - 7))
                .unwrap_err().name(), "OperationError");
        }
        assert_eq!(derive_pbkdf2_bits("SHA-3", b"p", b"s", 1, Some(0))
            .unwrap_err(), Pbkdf2Error::NotSupported);
    }
}
