//! Native Ed25519 operations from opaque CryptoKey material.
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

/// Export the exact public point held by native Ed25519 CryptoKey authority.
/// Common exportKey owns format support, extractability and result realm admission.
pub(crate) fn export_ed25519_raw_public(key: &NativeKey) -> Result<[u8; 32], RawExportError> {
    if key.key_type != KeyType::Public || key.algorithm.name != "Ed25519" {
        return Err(RawExportError::InvalidAccess);
    }
    key.with_material(|point| point.try_into().map_err(|_| RawExportError::Operation(
        "Ed25519 public point has the wrong width.".into())))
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

/// Import captured raw public bytes into native Ed25519 CryptoKey authority.
/// Browser format dispatch and WebIDL conversion remain in the binding.
pub(crate) fn import_ed25519_raw_public(
    key_data: &[u8], extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, RawImportError> {
    if usages.iter().any(|usage| *usage != KeyUsage::Verify) {
        return Err(RawImportError::Syntax);
    }
    if key_data.len() != 32 {
        return Err(RawImportError::Data("Ed25519 raw public key must have 32 bytes.".into()));
    }
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "Ed25519".into(), hash: None, named_curve: None, length: None,
    }, usages.to_vec(), KeyMaterial::Public(key_data.to_vec())))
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

/// Generate a native Ed25519 pair with separate public and private key authority.
/// Browser WebIDL conversion, secure-context checks and Promise ownership stay in the binding.
pub(crate) fn generate_ed25519_key_pair(
    extractable: bool, usages: &[KeyUsage],
) -> Result<(NativeKey, NativeKey), GenerateError> {
    if usages.iter().any(|usage| !matches!(usage, KeyUsage::Sign | KeyUsage::Verify))
        || !usages.contains(&KeyUsage::Sign)
    {
        return Err(GenerateError::Syntax);
    }
    let pair = crate::crypto_x25519::ed25519::generate_key_pair()
        .map_err(GenerateError::Operation)?;
    let algorithm = AlgorithmMetadata {
        name: "Ed25519".into(), hash: None, named_curve: None, length: None,
    };
    let public_usages = usages.iter().copied().filter(|usage| *usage == KeyUsage::Verify).collect();
    let private_usages = usages.iter().copied().filter(|usage| *usage == KeyUsage::Sign).collect();
    Ok((NativeKey::new(true, algorithm.clone(), public_usages,
            KeyMaterial::Public(pair.public_key().to_vec())),
        NativeKey::new(extractable, algorithm, private_usages,
            KeyMaterial::Private(pair.seed().to_vec()))))
}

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

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum VerifyError {
    InvalidAccess,
}

impl VerifyError {
    pub(crate) fn name(&self) -> &'static str {
        "InvalidAccessError"
    }
}

/// Verify with the original RFC 8032 cofactorless, unbatched equation.
/// Malformed public points and signatures are boolean verification failures.
pub(crate) fn verify_ed25519(
    key: &NativeKey, message: &[u8], signature: &[u8],
) -> Result<bool, VerifyError> {
    if key.key_type != KeyType::Public || key.algorithm.name != "Ed25519" {
        return Err(VerifyError::InvalidAccess);
    }
    Ok(key.with_material(|point| match <&[u8; 32]>::try_from(point) {
        Ok(public) => crate::crypto_x25519::ed25519::verify(public, message, signature),
        Err(_) => false,
    }))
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
    fn native_raw_public_export_round_trips_generated_and_imported_keys() {
        let (generated, private) = generate_ed25519_key_pair(false,
            &[KeyUsage::Sign, KeyUsage::Verify]).unwrap();
        let raw = export_ed25519_raw_public(&generated).unwrap();
        private.with_material(|seed| {
            let seed: &[u8; 32] = seed.try_into().unwrap();
            assert_eq!(raw, crate::crypto_x25519::ed25519::public_key(seed));
        });
        let imported = import_ed25519_raw_public(&raw, false, &[KeyUsage::Verify]).unwrap();
        assert_eq!(export_ed25519_raw_public(&imported), Ok(raw));
        let signature = sign_ed25519(&private, b"raw export").unwrap();
        assert_eq!(verify_ed25519(&imported, b"raw export", &signature), Ok(true));
    }

    #[test]
    fn native_raw_public_export_refuses_private_wrong_algorithm_and_width() {
        let private = key("Ed25519", KeyMaterial::Private(vec![0; 32]));
        assert_eq!(export_ed25519_raw_public(&private).unwrap_err().name(),
            "InvalidAccessError");
        let wrong = key("ECDSA", KeyMaterial::Public(vec![0; 32]));
        assert_eq!(export_ed25519_raw_public(&wrong).unwrap_err().name(),
            "InvalidAccessError");
        let malformed = key("Ed25519", KeyMaterial::Public(vec![0; 31]));
        assert_eq!(export_ed25519_raw_public(&malformed).unwrap_err().name(),
            "OperationError");
        let point = hex::<32>("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let public = key("Ed25519", KeyMaterial::Public(point.to_vec()));
        assert_eq!(export_ed25519_raw_public(&public), Ok(point));
    }

    #[test]
    fn native_raw_public_import_verifies_original_rfc8032_signature() {
        let point = hex::<32>("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let signature = hex::<64>(concat!(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155",
            "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        ));
        let imported = import_ed25519_raw_public(&point, false, &[KeyUsage::Verify]).unwrap();
        assert_eq!(imported.key_type(), KeyType::Public);
        assert!(!imported.extractable());
        assert_eq!(imported.algorithm_view().name, "Ed25519");
        assert_eq!(imported.usages_view(), vec![KeyUsage::Verify]);
        assert_eq!(imported.with_material(|bytes| bytes.to_vec()), point.to_vec());
        assert_eq!(verify_ed25519(&imported, b"", &signature), Ok(true));
        assert_eq!(verify_ed25519(&imported, b"x", &signature), Ok(false));
    }

    #[test]
    fn native_raw_public_import_checks_usages_before_width() {
        assert_eq!(import_ed25519_raw_public(&[], true, &[KeyUsage::Sign])
            .err().unwrap().name(), "SyntaxError");
        assert_eq!(import_ed25519_raw_public(&[], true, &[KeyUsage::Verify])
            .err().unwrap().name(), "DataError");
        assert_eq!(import_ed25519_raw_public(&[0; 33], false, &[])
            .err().unwrap().name(), "DataError");
        let point = hex::<32>("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let empty = import_ed25519_raw_public(&point, true, &[]).unwrap();
        assert!(empty.extractable());
        assert!(empty.usages_view().is_empty());
    }

    #[test]
    fn native_generate_partitions_usages_and_extractability() {
        let (public, private) = generate_ed25519_key_pair(false,
            &[KeyUsage::Verify, KeyUsage::Sign]).unwrap();
        assert_eq!(public.key_type(), KeyType::Public);
        assert_eq!(private.key_type(), KeyType::Private);
        assert!(public.extractable());
        assert!(!private.extractable());
        assert_eq!(public.usages_view(), vec![KeyUsage::Verify]);
        assert_eq!(private.usages_view(), vec![KeyUsage::Sign]);
        assert_eq!(public.algorithm_view(), private.algorithm_view());
        assert_eq!(public.algorithm_view().name, "Ed25519");
        private.with_material(|seed| public.with_material(|point| {
            let seed: &[u8; 32] = seed.try_into().unwrap();
            assert_eq!(crate::crypto_x25519::ed25519::public_key(seed).as_slice(), point);
        }));
        let signature = sign_ed25519(&private, b"generated pair").unwrap();
        assert_eq!(verify_ed25519(&public, b"generated pair", &signature), Ok(true));
        assert_eq!(verify_ed25519(&public, b"changed", &signature), Ok(false));
    }

    #[test]
    fn native_generate_rejects_invalid_usages_and_varies_keys() {
        for usages in [vec![], vec![KeyUsage::Verify], vec![KeyUsage::Decrypt],
                       vec![KeyUsage::Sign, KeyUsage::Encrypt]] {
            assert_eq!(generate_ed25519_key_pair(false, &usages).err().unwrap().name(),
                "SyntaxError");
        }
        let (first_public, first_private) = generate_ed25519_key_pair(true,
            &[KeyUsage::Sign]).unwrap();
        let (second_public, _) = generate_ed25519_key_pair(true,
            &[KeyUsage::Sign]).unwrap();
        assert!(first_private.extractable());
        assert_eq!(first_public.usages_view(), vec![]);
        assert_ne!(first_public.with_material(|point| point.to_vec()),
            second_public.with_material(|point| point.to_vec()));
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

    #[test]
    fn native_public_key_verifies_original_rfc8032_and_rejects_mutations() {
        let point = hex::<32>("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let public = key("Ed25519", KeyMaterial::Public(point.to_vec()));
        let signature = hex::<64>(concat!(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155",
            "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        ));
        assert_eq!(verify_ed25519(&public, b"", &signature), Ok(true));
        assert_eq!(verify_ed25519(&public, b"\0", &signature), Ok(false));
        let mut changed = signature;
        changed[33] ^= 1;
        assert_eq!(verify_ed25519(&public, b"", &changed), Ok(false));
        assert_eq!(verify_ed25519(&public, b"", &signature[..63]), Ok(false));
    }

    #[test]
    fn native_verify_refuses_wrong_key_and_returns_false_for_bad_points() {
        let point = hex::<32>("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let public = key("Ed25519", KeyMaterial::Public(point.to_vec()));
        let signature = sign_ed25519(&key("Ed25519", KeyMaterial::Private(
            hex::<32>("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60").to_vec()
        )), b"").unwrap();
        let private = key("Ed25519", KeyMaterial::Private(vec![0; 32]));
        assert_eq!(verify_ed25519(&private, b"", &signature).unwrap_err().name(),
            "InvalidAccessError");
        let wrong = key("ECDSA", KeyMaterial::Public(point.to_vec()));
        assert_eq!(verify_ed25519(&wrong, b"", &signature).unwrap_err().name(),
            "InvalidAccessError");
        let short = key("Ed25519", KeyMaterial::Public(vec![0; 31]));
        assert_eq!(verify_ed25519(&short, b"", &signature), Ok(false));
        let mut identity = vec![0; 32];
        identity[0] = 1;
        let small = key("Ed25519", KeyMaterial::Public(identity.clone()));
        assert_eq!(verify_ed25519(&small, b"", &signature), Ok(false));
        let mut small_r = signature;
        small_r[..32].copy_from_slice(&identity);
        let genuine = key("Ed25519", KeyMaterial::Public(
            hex::<32>("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a").to_vec()
        ));
        assert_eq!(verify_ed25519(&genuine, b"", &small_r), Ok(false));
    }
}
