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
}
