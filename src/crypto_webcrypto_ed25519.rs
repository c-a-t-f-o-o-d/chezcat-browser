//! Native Ed25519 operations from opaque CryptoKey material.
//! Browser binding owns WebIDL conversion, usage admission, promises and realms.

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

/// Sign the captured message with pure RFC 8032 Ed25519 using the native seed.
pub(crate) fn sign_ed25519(key: &NativeKey, message: &[u8]) -> Result<[u8; 64], SignError> {
    if key.key_type != KeyType::Private || key.algorithm.name != "Ed25519" {
        return Err(SignError::InvalidAccess);
    }
    key.with_material(|material| {
        let seed: &[u8; 32] = material.try_into().map_err(|_| SignError::Operation(
            "Ed25519 private seed has the wrong width.".into()))?;
        Ok(crate::crypto_x25519::ed25519::sign(seed, message))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_x25519::key_authority::{AlgorithmMetadata, KeyMaterial, KeyUsage};

    fn key(name: &str, material: KeyMaterial) -> NativeKey {
        NativeKey::new(false, AlgorithmMetadata {
            name: name.into(), hash: None, named_curve: None, length: None,
        }, vec![KeyUsage::Sign], material)
    }

    fn hex<const N: usize>(source: &str) -> [u8; N] {
        assert_eq!(source.len(), N * 2);
        std::array::from_fn(|index| {
            u8::from_str_radix(&source[index * 2..index * 2 + 2], 16).unwrap()
        })
    }

    #[test]
    fn native_private_key_signs_original_rfc8032_messages() {
        let first_seed = hex::<32>("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
        let first = key("Ed25519", KeyMaterial::Private(first_seed.to_vec()));
        let first_expected = hex::<64>(concat!(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155",
            "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        ));
        assert_eq!(sign_ed25519(&first, b""), Ok(first_expected));
        assert_eq!(sign_ed25519(&first, b""), Ok(first_expected));
        assert_ne!(sign_ed25519(&first, b"\0"), Ok(first_expected));

        let second_seed = hex::<32>("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb");
        let second = key("Ed25519", KeyMaterial::Private(second_seed.to_vec()));
        let second_expected = hex::<64>(concat!(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da",
            "085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"
        ));
        assert_eq!(sign_ed25519(&second, b"\x72"), Ok(second_expected));
    }

    #[test]
    fn native_sign_refuses_public_wrong_algorithm_and_bad_seed_width() {
        let public = key("Ed25519", KeyMaterial::Public(vec![0; 32]));
        assert_eq!(sign_ed25519(&public, b"x").unwrap_err().name(), "InvalidAccessError");
        let wrong = key("ECDSA", KeyMaterial::Private(vec![0; 32]));
        assert_eq!(sign_ed25519(&wrong, b"x").unwrap_err().name(), "InvalidAccessError");
        let short = key("Ed25519", KeyMaterial::Private(vec![0; 31]));
        assert_eq!(sign_ed25519(&short, b"x").unwrap_err().name(), "OperationError");
    }
}
