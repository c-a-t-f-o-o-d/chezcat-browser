//! Native HKDF Derive Bits over secret and captured salt and info bytes.
//! The binding owns CryptoKey authority, algorithm normalization and result realm.

use std::sync::atomic::{compiler_fence, Ordering};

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
