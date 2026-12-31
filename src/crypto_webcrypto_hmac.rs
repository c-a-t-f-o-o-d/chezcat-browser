//! Native HMAC WebCrypto operations over authoritative secret CryptoKey material.
//! The binding owns key usage, WebIDL, Promise and realm admission.

use super::{KeyType, NativeKey};

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum SignError {
    InvalidAccess,
    Operation(String),
}

impl SignError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::InvalidAccess => "InvalidAccessError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// MAC a captured message with the genuine HMAC key and its native hash.
/// The supplied operation parameters cannot override the key's hash choice.
pub(crate) fn sign_hmac(key: &NativeKey, message: &[u8]) -> Result<Vec<u8>, SignError> {
    if key.key_type() != KeyType::Secret || key.algorithm.name != "HMAC" {
        return Err(SignError::InvalidAccess);
    }
    let hash = key.algorithm.hash.as_deref().ok_or_else(||
        SignError::Operation("HMAC native key hash is missing.".into()))?;
    key.with_material(|secret| match hash {
        "SHA-1" => crate::random::hmac_sha1::hmac_sha1(secret, message)
            .map(|mac| mac.to_vec()).map_err(SignError::Operation),
        "SHA-256" => Ok(crate::crypto_hash::hmac_sha256(secret, message).to_vec()),
        "SHA-384" => Ok(crate::random::hmac_sha384::hmac_sha384(secret, message).to_vec()),
        "SHA-512" => Ok(crate::random::hmac_sha512::hmac_sha512(secret, message).to_vec()),
        _ => Err(SignError::Operation("HMAC native key hash is unsupported.".into())),
    })
}

/// Verify the full captured signature against a MAC from native key authority.
/// The byte comparison scans the complete computed MAC without a prefix match.
pub(crate) fn verify_hmac(
    key: &NativeKey, signature: &[u8], message: &[u8],
) -> Result<bool, SignError> {
    let mac = sign_hmac(key, message)?;
    let mut mismatch = mac.len() ^ signature.len();
    for (index, byte) in mac.iter().enumerate() {
        mismatch |= usize::from(*byte ^ signature.get(index).copied().unwrap_or(0));
    }
    Ok(mismatch == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_x25519::key_authority::{AlgorithmMetadata, KeyMaterial, KeyUsage};

    fn key(name: &str, hash: Option<&str>, material: KeyMaterial) -> NativeKey {
        NativeKey::new(false, AlgorithmMetadata {
            name: name.into(), hash: hash.map(str::to_owned),
            named_curve: None, length: Some(160),
        }, vec![KeyUsage::Sign], material)
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn decode_hex(text: &str) -> Vec<u8> {
        text.as_bytes().chunks_exact(2).map(|pair| {
            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
        }).collect()
    }

    #[test]
    fn native_hmac_sign_matches_published_full_mac_vectors() {
        let cases = [
            ("SHA-1", "b617318655057264e28bc0b6fb378c8ef146be00"),
            ("SHA-256", "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"),
            ("SHA-384", "afd03944d84895626b0825f4ab46907f15f9dadbe4101ec682aa034c7cebc59cfaea9ea9076ede7f4af152e8b2fa9cb6"),
            ("SHA-512", "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854"),
        ];
        for (hash, expected) in cases {
            let key = key("HMAC", Some(hash), KeyMaterial::Secret(vec![0x0b; 20]));
            let mut public_view = key.algorithm_view();
            public_view.hash = Some("SHA-1".into());
            assert_eq!(hex(&sign_hmac(&key, b"Hi There").unwrap()), expected);
        }
    }

    #[test]
    fn native_hmac_sign_accepts_empty_message_without_a_default_hash() {
        let empty_key = key("HMAC", Some("SHA-1"), KeyMaterial::Secret(vec![]));
        assert_eq!(hex(&sign_hmac(&empty_key, b"").unwrap()),
                   "fbdb1d1b18aa6c08324b7d64b71fb76370690e1d");
        let missing_hash = key("HMAC", None, KeyMaterial::Secret(vec![0x0b; 20]));
        assert_eq!(sign_hmac(&missing_hash, b"").unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_hmac_sign_refuses_foreign_or_inconsistent_key_authority() {
        let foreign = key("AES-KW", Some("SHA-256"), KeyMaterial::Secret(vec![1; 20]));
        assert_eq!(sign_hmac(&foreign, b"text").unwrap_err().name(), "InvalidAccessError");
        let public = key("HMAC", Some("SHA-256"), KeyMaterial::Public(vec![1; 20]));
        assert_eq!(sign_hmac(&public, b"text").unwrap_err().name(), "InvalidAccessError");
        let unknown = key("HMAC", Some("SHA-3"), KeyMaterial::Secret(vec![1; 20]));
        assert_eq!(sign_hmac(&unknown, b"text").unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_hmac_verify_accepts_published_full_mac_vectors() {
        let cases = [
            ("SHA-1", "b617318655057264e28bc0b6fb378c8ef146be00"),
            ("SHA-256", "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"),
            ("SHA-384", "afd03944d84895626b0825f4ab46907f15f9dadbe4101ec682aa034c7cebc59cfaea9ea9076ede7f4af152e8b2fa9cb6"),
            ("SHA-512", "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854"),
        ];
        for (hash, expected) in cases {
            let key = key("HMAC", Some(hash), KeyMaterial::Secret(vec![0x0b; 20]));
            let signature = decode_hex(expected);
            assert_eq!(verify_hmac(&key, &signature, b"Hi There"), Ok(true));
            assert_eq!(verify_hmac(&key, &signature, b"Hi there"), Ok(false));
        }
    }

    #[test]
    fn native_hmac_verify_rejects_changed_bytes_and_every_wrong_length() {
        let key = key("HMAC", Some("SHA-256"), KeyMaterial::Secret(vec![0x0b; 20]));
        let signature = decode_hex(
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7");
        for index in [0, signature.len() / 2, signature.len() - 1] {
            let mut changed = signature.clone();
            changed[index] ^= 1;
            assert_eq!(verify_hmac(&key, &changed, b"Hi There"), Ok(false));
        }
        for length in [0, 1, 16, 31, 33, 64] {
            let mut other = signature.clone();
            other.resize(length, 0);
            assert_eq!(verify_hmac(&key, &other, b"Hi There"), Ok(false));
        }
    }

    #[test]
    fn native_hmac_verify_preserves_key_authority_refusals() {
        let foreign = key("AES-KW", Some("SHA-256"), KeyMaterial::Secret(vec![1; 20]));
        assert_eq!(verify_hmac(&foreign, &[], b"text").unwrap_err().name(),
                   "InvalidAccessError");
        let public = key("HMAC", Some("SHA-256"), KeyMaterial::Public(vec![1; 20]));
        assert_eq!(verify_hmac(&public, &[], b"text").unwrap_err().name(),
                   "InvalidAccessError");
        let missing_hash = key("HMAC", None, KeyMaterial::Secret(vec![1; 20]));
        assert_eq!(verify_hmac(&missing_hash, &[], b"text").unwrap_err().name(),
                   "OperationError");
    }
}
