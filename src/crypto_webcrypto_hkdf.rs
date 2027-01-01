//! Native HKDF Derive Bits over secret and captured salt and info bytes.
//! The binding owns CryptoKey authority, algorithm normalization and result realm.

use std::sync::atomic::{compiler_fence, Ordering};
use super::{AlgorithmMetadata, KeyMaterial, KeyUsage, NativeKey};

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum HkdfImportError {
    NotSupported,
    Syntax,
}

impl HkdfImportError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::NotSupported => "NotSupportedError",
            Self::Syntax => "SyntaxError",
        }
    }
}

/// Import captured raw HKDF input into native secret-key authority.
/// The caller owns WebIDL conversion, generic empty-usage admission and realm handling.
pub(crate) fn import_hkdf_key(
    format: &str,
    key_data: &[u8],
    extractable: bool,
    usages: &[KeyUsage],
) -> Result<NativeKey, HkdfImportError> {
    if format != "raw" {
        return Err(HkdfImportError::NotSupported);
    }
    if usages.iter().any(|usage| !matches!(usage, KeyUsage::DeriveKey | KeyUsage::DeriveBits)) {
        return Err(HkdfImportError::Syntax);
    }
    if extractable {
        return Err(HkdfImportError::Syntax);
    }
    Ok(NativeKey::new(false, AlgorithmMetadata {
        name: "HKDF".into(), hash: None, named_curve: None, length: None,
    }, usages.to_vec(), KeyMaterial::Secret(key_data.to_vec())))
}

/// The HKDF Get key length operation has no parameters and no fixed output size.
/// Its null result is consumed by the generic derived-key algorithm path.
pub(crate) fn get_hkdf_key_length() -> Option<u32> {
    None
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum HkdfError {
    NotSupported,
    Operation(String),
}

impl HkdfError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::NotSupported => "NotSupportedError",
            Self::Operation(_) => "OperationError",
        }
    }
}

struct Secret<const N: usize>([u8; N]);

impl<const N: usize> Drop for Secret<N> {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

/// Derive an exact byte-aligned number of bits from the secret key handle.
pub(crate) fn derive_hkdf_bits(
    hash: &str,
    secret: &[u8],
    salt: &[u8],
    info: &[u8],
    length_bits: Option<usize>,
) -> Result<Vec<u8>, HkdfError> {
    let bits = length_bits.ok_or_else(|| HkdfError::Operation("HKDF length is null.".into()))?;
    if bits % 8 != 0 {
        return Err(HkdfError::Operation("HKDF length is not byte aligned.".into()));
    }
    let length = bits / 8;
    match hash {
        "SHA-1" => crate::random::hkdf_sha1::hkdf_sha1(secret, Some(salt), info, length)
            .map_err(HkdfError::Operation),
        "SHA-256" => {
            let prk = Secret(crate::crypto_hash::hkdf_extract(salt, secret));
            crate::crypto_hash::hkdf_expand(&prk.0, info, length).map_err(HkdfError::Operation)
        },
        "SHA-384" => {
            let prk = Secret(crate::random::hkdf_sha384::extract(salt, secret));
            crate::random::hkdf_sha384::expand(&prk.0, info, length).map_err(HkdfError::Operation)
        },
        "SHA-512" => {
            let prk = Secret(crate::random::hkdf_sha512::extract(salt, secret));
            crate::random::hkdf_sha512::expand(&prk.0, info, length).map_err(HkdfError::Operation)
        },
        _ => Err(HkdfError::NotSupported),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_x25519::key_authority::KeyType;

    #[test]
    fn native_hkdf_get_key_length_is_null_without_a_default() {
        let length: Option<u32> = get_hkdf_key_length();
        assert_eq!(length, None);
        let key = import_hkdf_key("raw", b"input key material", false,
                                  &[KeyUsage::DeriveKey]).unwrap();
        assert_eq!(key.algorithm_view().length, None);
        assert_eq!(get_hkdf_key_length(), None);
    }

    #[test]
    fn native_hkdf_import_retains_exact_secret_and_allows_derivation() {
        let mut raw = vec![0x0b; 22];
        let key = import_hkdf_key("raw", &raw, false,
                                  &[KeyUsage::DeriveBits, KeyUsage::DeriveKey]).unwrap();
        raw.fill(0);
        assert_eq!(key.key_type(), KeyType::Secret);
        assert!(!key.extractable());
        assert_eq!(key.algorithm_view(), AlgorithmMetadata {
            name: "HKDF".into(), hash: None, named_curve: None, length: None,
        });
        assert_eq!(key.usages_view(), [KeyUsage::DeriveBits, KeyUsage::DeriveKey]);
        let mut view = key.algorithm_view();
        view.name.clear();
        let mut usages = key.usages_view();
        usages.clear();
        assert_eq!(key.algorithm_view().name, "HKDF");
        assert_eq!(key.usages_view(), [KeyUsage::DeriveBits, KeyUsage::DeriveKey]);
        let salt: Vec<u8> = (0..13).collect();
        let info: Vec<u8> = (0xf0..=0xf9).collect();
        let bits = key.with_material(|secret| {
            derive_hkdf_bits("SHA-256", secret, &salt, &info, Some(336)).unwrap()
        });
        assert_eq!(hex(&bits),
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865");
    }

    #[test]
    fn native_hkdf_import_accepts_empty_raw_at_algorithm_step() {
        let key = import_hkdf_key("raw", &[], false, &[]).unwrap();
        assert_eq!(key.key_type(), KeyType::Secret);
        assert_eq!(key.usages_view(), []);
        assert!(key.with_material(|secret| secret.is_empty()));
    }

    #[test]
    fn native_hkdf_import_refuses_in_spec_order() {
        for format in ["jwk", "pkcs8", "spki", "RAW", ""] {
            assert_eq!(import_hkdf_key(format, &[1], true, &[KeyUsage::Encrypt])
                .err().unwrap().name(), "NotSupportedError");
        }
        for usage in [KeyUsage::Encrypt, KeyUsage::Decrypt, KeyUsage::Sign,
                      KeyUsage::Verify, KeyUsage::WrapKey, KeyUsage::UnwrapKey] {
            assert_eq!(import_hkdf_key("raw", &[1], true,
                                        &[KeyUsage::DeriveBits, usage])
                .err().unwrap().name(), "SyntaxError");
        }
        assert_eq!(import_hkdf_key("raw", &[1], true, &[KeyUsage::DeriveBits])
            .err().unwrap().name(), "SyntaxError");
        assert_eq!(import_hkdf_key("raw", &[], false, &[KeyUsage::DeriveKey])
            .unwrap().usages_view(), [KeyUsage::DeriveKey]);
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn native_hkdf_derive_bits_matches_rfc5869_sha1_and_sha256() {
        let salt: Vec<u8> = (0..13).collect();
        let info: Vec<u8> = (0xf0..=0xf9).collect();
        assert_eq!(hex(&derive_hkdf_bits("SHA-1", &[0x0b; 11], &salt, &info, Some(336)).unwrap()),
            "085a01ea1b10f36933068b56efa5ad81a4f14b822f5b091568a9cdd4f155fda2c22e422478d305f3f896");
        assert_eq!(hex(&derive_hkdf_bits("SHA-256", &[0x0b; 22], &salt, &info, Some(336)).unwrap()),
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865");
        assert_eq!(hex(&derive_hkdf_bits("SHA-1", &[0x0b; 22], &[], &[], Some(336)).unwrap()),
            "0ac1af7002b3d761d1e55298da9d0506b9ae52057220a306e07b6b87e8df21d0ea00033de03984d34918");
    }

    #[test]
    fn native_hkdf_derive_bits_uses_exact_salt_info_and_sha384_sha512() {
        let secret = b"distinct input material";
        let salt = b"salt bytes";
        let info = b"caller info\0";
        assert_eq!(hex(&derive_hkdf_bits("SHA-384", secret, salt, info, Some(392)).unwrap()),
            "99640e314da8c2e90767ad318b5e4ec26b8362cf123fc4acc6c14d7f4b1fe93f2e30bdb91f9151d3338f7e12ecd6459ec2");
        assert_eq!(hex(&derive_hkdf_bits("SHA-512", secret, salt, info, Some(520)).unwrap()),
            "e1fc88ddb20b8b27bcb92d75f257a55d6c5a99be33a67a73a3b99707d816f7365d6f2d71088033ffd13eef710ddee9bffd9e8682092e148fa2a75dd6c9127fdb6b");
        for hash in ["SHA-1", "SHA-256", "SHA-384", "SHA-512"] {
            let with_info = derive_hkdf_bits(hash, secret, salt, info, Some(256)).unwrap();
            let without_info = derive_hkdf_bits(hash, secret, salt, &[], Some(256)).unwrap();
            let with_other_salt = derive_hkdf_bits(hash, secret, b"other salt", info, Some(256)).unwrap();
            assert_ne!(with_info, without_info);
            assert_ne!(with_info, with_other_salt);
            assert!(derive_hkdf_bits(hash, secret, &[], &[], Some(0)).unwrap().is_empty());
        }
    }

    #[test]
    fn native_hkdf_derive_bits_refuses_invalid_lengths_hash_and_primitive_limits() {
        for hash in ["SHA-1", "SHA-256", "SHA-384", "SHA-512"] {
            assert_eq!(derive_hkdf_bits(hash, b"secret", b"salt", b"info", None)
                .unwrap_err().name(), "OperationError");
            assert_eq!(derive_hkdf_bits(hash, b"secret", b"salt", b"info", Some(9))
                .unwrap_err().name(), "OperationError");
            assert_eq!(derive_hkdf_bits(hash, b"secret", b"salt", b"info", Some(16321 * 8))
                .unwrap_err().name(), "OperationError");
        }
        assert_eq!(derive_hkdf_bits("sha-256", b"secret", b"salt", b"info", Some(256))
            .unwrap_err(), HkdfError::NotSupported);
    }
}
