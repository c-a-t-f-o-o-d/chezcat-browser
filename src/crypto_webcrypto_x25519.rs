//! Native X25519 operations from opaque CryptoKey material.
//! Browser binding owns WebIDL conversion, usage admission, promises and realms.

use super::{AlgorithmMetadata, KeyMaterial, KeyType, KeyUsage, NativeKey};

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum RawExportError {
    InvalidAccess,
    Operation(String),
}

impl RawExportError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::InvalidAccess => "InvalidAccessError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Export the actual public coordinate held by native X25519 CryptoKey authority.
/// Common exportKey owns format support, extractability and result realm admission.
pub(crate) fn export_x25519_raw_public(key: &NativeKey) -> Result<[u8; 32], RawExportError> {
    if key.key_type != KeyType::Public || key.algorithm.name != "X25519" {
        return Err(RawExportError::InvalidAccess);
    }
    key.with_material(|coordinate| coordinate.try_into().map_err(|_| RawExportError::Operation(
        "X25519 public coordinate has the wrong width.".into())))
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum RawImportError {
    Syntax,
    Data(String),
}

impl RawImportError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Syntax => "SyntaxError",
            Self::Data(_) => "DataError",
        }
    }
}

/// Import captured raw public coordinates into native X25519 CryptoKey authority.
/// Browser format dispatch and WebIDL conversion remain in the binding.
pub(crate) fn import_x25519_raw_public(
    key_data: &[u8], extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, RawImportError> {
    if !usages.is_empty() {
        return Err(RawImportError::Syntax);
    }
    if key_data.len() != 32 {
        return Err(RawImportError::Data("X25519 raw public key must have 32 bytes.".into()));
    }
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "X25519".into(), hash: None, named_curve: None, length: None,
    }, Vec::new(), KeyMaterial::Public(key_data.to_vec())))
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum GenerateError {
    Syntax,
    Operation(String),
}

impl GenerateError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Syntax => "SyntaxError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Generate native X25519 keys from the original OS-backed key-pair producer.
/// Browser WebIDL, secure context and Promise ownership stay in the binding.
pub(crate) fn generate_x25519_key_pair(
    extractable: bool, usages: &[KeyUsage],
) -> Result<(NativeKey, NativeKey), GenerateError> {
    if usages.iter().any(|usage| !matches!(usage, KeyUsage::DeriveKey | KeyUsage::DeriveBits))
        || usages.is_empty()
    {
        return Err(GenerateError::Syntax);
    }
    let pair = crate::crypto_x25519::generate_key_pair().map_err(GenerateError::Operation)?;
    let algorithm = AlgorithmMetadata {
        name: "X25519".into(), hash: None, named_curve: None, length: None,
    };
    Ok((NativeKey::new(true, algorithm.clone(), Vec::new(),
            KeyMaterial::Public(pair.public_key().to_vec())),
        NativeKey::new(extractable, algorithm, usages.to_vec(),
            KeyMaterial::Private(pair.private_key().to_vec()))))
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum DeriveError {
    InvalidAccess,
    NotSupported,
    Operation(String),
}

impl DeriveError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::InvalidAccess => "InvalidAccessError",
            Self::NotSupported => "NotSupportedError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Derive an X25519 secret from actual private and peer-public key slots.
/// For non-byte lengths, preserve the leading requested bits in the last octet.
pub(crate) fn derive_x25519_bits(
    base: &NativeKey, peer: &NativeKey, length_bits: Option<usize>,
) -> Result<Vec<u8>, DeriveError> {
    if base.key_type != KeyType::Private {
        return Err(DeriveError::InvalidAccess);
    }
    if peer.key_type != KeyType::Public {
        return Err(DeriveError::InvalidAccess);
    }
    if peer.algorithm.name != base.algorithm.name {
        return Err(DeriveError::InvalidAccess);
    }
    if base.algorithm.name != "X25519" {
        return Err(DeriveError::NotSupported);
    }
    base.with_material(|private| peer.with_material(|public| {
        let scalar: &[u8; 32] = private.try_into().map_err(|_| DeriveError::Operation(
            "X25519 private scalar has the wrong width.".into()))?;
        let coordinate: &[u8; 32] = public.try_into().map_err(|_| DeriveError::Operation(
            "X25519 public coordinate has the wrong width.".into()))?;
        let mut secret = crate::crypto_x25519::shared_secret(scalar, coordinate)
            .map_err(DeriveError::Operation)?;
        let bits = length_bits.unwrap_or(secret.len() * 8);
        if bits > secret.len() * 8 {
            secret.fill(0);
            return Err(DeriveError::Operation("Requested X25519 length exceeds the secret.".into()));
        }
        let bytes = bits.div_ceil(8);
        let mut result = secret[..bytes].to_vec();
        if bits % 8 != 0 {
            result[bytes - 1] &= 0xff << (8 - bits % 8);
        }
        secret.fill(0);
        Ok(result)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_x25519::key_authority::{AlgorithmMetadata, KeyMaterial, KeyUsage};

    fn key(name: &str, material: KeyMaterial) -> NativeKey {
        let usages = if matches!(&material, KeyMaterial::Private(_)) {
            vec![KeyUsage::DeriveBits]
        } else {
            vec![]
        };
        NativeKey::new(false, AlgorithmMetadata {
            name: name.into(), hash: None, named_curve: None, length: None,
        }, usages, material)
    }

    fn hex<const N: usize>(source: &str) -> [u8; N] {
        assert_eq!(source.len(), N * 2);
        std::array::from_fn(|index| {
            u8::from_str_radix(&source[index * 2..index * 2 + 2], 16).unwrap()
        })
    }

    #[test]
    fn native_x25519_raw_export_round_trips_generated_and_imported_keys() {
        let (public, private) = generate_x25519_key_pair(false,
            &[KeyUsage::DeriveBits]).unwrap();
        let raw = export_x25519_raw_public(&public).unwrap();
        private.with_material(|scalar| {
            let scalar: &[u8; 32] = scalar.try_into().unwrap();
            assert_eq!(raw, crate::crypto_x25519::public_key(scalar));
        });
        let imported = import_x25519_raw_public(&raw, false, &[]).unwrap();
        assert_eq!(export_x25519_raw_public(&imported), Ok(raw));
        assert_eq!(derive_x25519_bits(&private, &imported, None),
            derive_x25519_bits(&private, &public, None));
    }

    #[test]
    fn native_x25519_raw_export_refuses_private_wrong_algorithm_and_width() {
        let private = key("X25519", KeyMaterial::Private(vec![0; 32]));
        assert_eq!(export_x25519_raw_public(&private).unwrap_err().name(),
            "InvalidAccessError");
        let wrong = key("Ed25519", KeyMaterial::Public(vec![0; 32]));
        assert_eq!(export_x25519_raw_public(&wrong).unwrap_err().name(),
            "InvalidAccessError");
        let malformed = key("X25519", KeyMaterial::Public(vec![0; 31]));
        assert_eq!(export_x25519_raw_public(&malformed).unwrap_err().name(),
            "OperationError");
        let coordinate = hex::<32>("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
        let public = key("X25519", KeyMaterial::Public(coordinate.to_vec()));
        assert_eq!(export_x25519_raw_public(&public), Ok(coordinate));
    }

    #[test]
    fn native_x25519_raw_import_agrees_with_generated_private_key() {
        let (alice_public, alice_private) = generate_x25519_key_pair(false,
            &[KeyUsage::DeriveBits]).unwrap();
        let (bob_public, bob_private) = generate_x25519_key_pair(false,
            &[KeyUsage::DeriveBits]).unwrap();
        let raw = bob_public.with_material(|coordinate| coordinate.to_vec());
        let imported = import_x25519_raw_public(&raw, false, &[]).unwrap();
        assert_eq!(imported.key_type(), KeyType::Public);
        assert_eq!(imported.algorithm_view().name, "X25519");
        assert!(!imported.extractable());
        assert!(imported.usages_view().is_empty());
        assert_eq!(imported.with_material(|point| point.to_vec()), raw);
        assert_eq!(derive_x25519_bits(&alice_private, &imported, None),
            derive_x25519_bits(&bob_private, &alice_public, None));
    }

    #[test]
    fn native_x25519_raw_import_checks_usage_before_width() {
        assert_eq!(import_x25519_raw_public(&[], true, &[KeyUsage::DeriveBits])
            .err().unwrap().name(), "SyntaxError");
        assert_eq!(import_x25519_raw_public(&[], true, &[])
            .err().unwrap().name(), "DataError");
        assert_eq!(import_x25519_raw_public(&[0; 33], false, &[])
            .err().unwrap().name(), "DataError");
        let raw = hex::<32>("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
        let imported = import_x25519_raw_public(&raw, true, &[]).unwrap();
        assert!(imported.extractable());
        assert_eq!(imported.with_material(|point| point.to_vec()), raw.to_vec());
    }

    #[test]
    fn native_x25519_generation_partitions_authority_and_agrees() {
        let (alice_public, alice_private) = generate_x25519_key_pair(false,
            &[KeyUsage::DeriveKey, KeyUsage::DeriveBits]).unwrap();
        let (bob_public, bob_private) = generate_x25519_key_pair(true,
            &[KeyUsage::DeriveBits]).unwrap();
        assert_eq!(alice_public.key_type(), KeyType::Public);
        assert_eq!(alice_private.key_type(), KeyType::Private);
        assert!(alice_public.extractable());
        assert!(!alice_private.extractable());
        assert!(bob_private.extractable());
        assert!(alice_public.usages_view().is_empty());
        assert_eq!(alice_private.usages_view(),
            vec![KeyUsage::DeriveKey, KeyUsage::DeriveBits]);
        assert_eq!(alice_public.algorithm_view(), alice_private.algorithm_view());
        assert_eq!(alice_public.algorithm_view().name, "X25519");
        alice_private.with_material(|secret| alice_public.with_material(|point| {
            let secret: &[u8; 32] = secret.try_into().unwrap();
            assert_eq!(crate::crypto_x25519::public_key(secret).as_slice(), point);
        }));
        let first = derive_x25519_bits(&alice_private, &bob_public, None).unwrap();
        let second = derive_x25519_bits(&bob_private, &alice_public, None).unwrap();
        assert_eq!(first, second);
        assert_ne!(first, vec![0; 32]);
    }

    #[test]
    fn native_x25519_generation_rejects_usages_and_varies_pairs() {
        for usages in [vec![], vec![KeyUsage::Sign],
                       vec![KeyUsage::DeriveBits, KeyUsage::Encrypt]] {
            assert_eq!(generate_x25519_key_pair(false, &usages)
                .err().unwrap().name(), "SyntaxError");
        }
        let (first, _) = generate_x25519_key_pair(false, &[KeyUsage::DeriveBits]).unwrap();
        let (second, _) = generate_x25519_key_pair(false, &[KeyUsage::DeriveBits]).unwrap();
        assert_ne!(first.with_material(|point| point.to_vec()),
            second.with_material(|point| point.to_vec()));
    }

    #[test]
    fn native_x25519_matches_rfc7748_agreement_and_bit_prefixes() {
        let alice = hex::<32>("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
        let bob = hex::<32>("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb");
        let alice_public = hex::<32>("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a");
        let bob_public = hex::<32>("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
        let expected = hex::<32>("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
        let alice_key = key("X25519", KeyMaterial::Private(alice.to_vec()));
        let bob_key = key("X25519", KeyMaterial::Private(bob.to_vec()));
        let alice_peer = key("X25519", KeyMaterial::Public(alice_public.to_vec()));
        let bob_peer = key("X25519", KeyMaterial::Public(bob_public.to_vec()));
        assert_eq!(derive_x25519_bits(&alice_key, &bob_peer, None), Ok(expected.to_vec()));
        assert_eq!(derive_x25519_bits(&bob_key, &alice_peer, None), Ok(expected.to_vec()));
        assert_eq!(derive_x25519_bits(&alice_key, &bob_peer, Some(0)), Ok(vec![]));
        assert_eq!(derive_x25519_bits(&alice_key, &bob_peer, Some(16)), Ok(expected[..2].to_vec()));
        assert_eq!(derive_x25519_bits(&alice_key, &bob_peer, Some(1)), Ok(vec![expected[0] & 0x80]));
        assert_eq!(derive_x25519_bits(&alice_key, &bob_peer, Some(255)).unwrap().len(), 32);
        assert_eq!(derive_x25519_bits(&alice_key, &bob_peer, Some(256)), Ok(expected.to_vec()));
        assert_eq!(derive_x25519_bits(&alice_key, &bob_peer, Some(257))
            .unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_x25519_refuses_wrong_keys_widths_and_zero_secret() {
        let private = key("X25519", KeyMaterial::Private(vec![7; 32]));
        let public = key("X25519", KeyMaterial::Public(vec![9; 32]));
        assert_eq!(derive_x25519_bits(&public, &public, None).unwrap_err().name(),
            "InvalidAccessError");
        assert_eq!(derive_x25519_bits(&private, &private, None).unwrap_err().name(),
            "InvalidAccessError");
        let wrong = key("ECDH", KeyMaterial::Public(vec![9; 32]));
        assert_eq!(derive_x25519_bits(&private, &wrong, None).unwrap_err().name(),
            "InvalidAccessError");
        let unsupported_private = key("Other", KeyMaterial::Private(vec![7; 32]));
        let unsupported_peer = key("Other", KeyMaterial::Public(vec![9; 32]));
        assert_eq!(derive_x25519_bits(&unsupported_private, &unsupported_peer, None)
            .unwrap_err().name(), "NotSupportedError");
        let bad_private = key("X25519", KeyMaterial::Private(vec![7; 31]));
        assert_eq!(derive_x25519_bits(&bad_private, &public, None).unwrap_err().name(),
            "OperationError");
        let bad_public = key("X25519", KeyMaterial::Public(vec![9; 31]));
        assert_eq!(derive_x25519_bits(&private, &bad_public, None).unwrap_err().name(),
            "OperationError");
        let zero = key("X25519", KeyMaterial::Public(vec![0; 32]));
        assert_eq!(derive_x25519_bits(&private, &zero, None).unwrap_err().name(),
            "OperationError");
    }
}
