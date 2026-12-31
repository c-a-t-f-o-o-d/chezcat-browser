//! Native public SPKI slice of RSASSA-PKCS1-v1_5, RSA-PSS and RSA-OAEP.
//! The browser binding owns WebIDL format conversion, JWK, promises and realms.

use super::{AlgorithmMetadata, KeyMaterial, KeyType, KeyUsage, NativeKey};
use crate::crypto_rsa::{self, Hash};
use crate::x509::crypto_der::keyformat::{decode_rsa_spki, encode_rsa_spki};

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum FormatError {
    SyntaxError,
    DataError(String),
    InvalidAccessError,
    OperationError(String),
}

impl FormatError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::SyntaxError => "SyntaxError",
            Self::DataError(_) => "DataError",
            Self::InvalidAccessError => "InvalidAccessError",
            Self::OperationError(_) => "OperationError",
        }
    }
}

fn hash_name(hash: Hash) -> &'static str {
    match hash {
        Hash::Sha256 => "SHA-256",
        Hash::Sha384 => "SHA-384",
        Hash::Sha512 => "SHA-512",
    }
}

pub(crate) fn import_public_spki(
    spki: &[u8],
    hash: Hash,
    extractable: bool,
    usages: Vec<KeyUsage>,
) -> Result<NativeKey, FormatError> {
    import_public_spki_for("RSASSA-PKCS1-v1_5", spki, hash, extractable, usages,
        &[KeyUsage::Verify])
}

pub(crate) fn import_pss_public_spki(
    spki: &[u8], hash: Hash, extractable: bool, usages: Vec<KeyUsage>,
) -> Result<NativeKey, FormatError> {
    import_public_spki_for("RSA-PSS", spki, hash, extractable, usages,
        &[KeyUsage::Verify])
}

pub(crate) fn import_oaep_public_spki(
    spki: &[u8], hash: Hash, extractable: bool, usages: Vec<KeyUsage>,
) -> Result<NativeKey, FormatError> {
    import_public_spki_for("RSA-OAEP", spki, hash, extractable, usages,
        &[KeyUsage::Encrypt, KeyUsage::WrapKey])
}

fn import_public_spki_for(
    algorithm: &str, spki: &[u8], hash: Hash, extractable: bool,
    usages: Vec<KeyUsage>, allowed: &[KeyUsage],
) -> Result<NativeKey, FormatError> {
    if usages.iter().any(|usage| !allowed.contains(usage)) {
        return Err(FormatError::SyntaxError);
    }
    let public = decode_rsa_spki(spki).map_err(FormatError::DataError)?;
    crypto_rsa::validate_key(public.modulus, public.exponent).map_err(FormatError::DataError)?;
    let bits = (public.modulus.len() - 1) * 8 +
        (8 - public.modulus[0].leading_zeros() as usize);
    let canonical = encode_rsa_spki(public.modulus, public.exponent)
        .map_err(FormatError::DataError)?;
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: algorithm.into(),
        hash: Some(hash_name(hash).into()), named_curve: None,
        length: Some(u16::try_from(bits).expect("validated RSA size fits u16")),
    }, usages, KeyMaterial::Public(canonical)))
}

pub(crate) fn export_public_spki(key: &NativeKey) -> Result<Vec<u8>, FormatError> {
    export_public_spki_for("RSASSA-PKCS1-v1_5", key)
}

pub(crate) fn export_pss_public_spki(key: &NativeKey) -> Result<Vec<u8>, FormatError> {
    export_public_spki_for("RSA-PSS", key)
}

pub(crate) fn export_oaep_public_spki(key: &NativeKey) -> Result<Vec<u8>, FormatError> {
    export_public_spki_for("RSA-OAEP", key)
}

fn export_public_spki_for(algorithm: &str, key: &NativeKey) -> Result<Vec<u8>, FormatError> {
    if key.key_type != KeyType::Public || key.algorithm.name != algorithm || !key.extractable {
        return Err(FormatError::InvalidAccessError);
    }
    key.with_material(|material| {
        let public = decode_rsa_spki(material).map_err(FormatError::OperationError)?;
        crypto_rsa::validate_key(public.modulus, public.exponent)
            .map_err(FormatError::OperationError)?;
        encode_rsa_spki(public.modulus, public.exponent).map_err(FormatError::OperationError)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut n = vec![0x81; 256];
        n[255] = 0x83;
        encode_rsa_spki(&n, &[1, 0, 1]).unwrap()
    }

    #[test]
    fn public_spki_import_export_roundtrip_uses_native_key_metadata() {
        let encoded = sample();
        let key = import_public_spki(&encoded, Hash::Sha256, true,
            vec![KeyUsage::Verify]).unwrap();
        assert_eq!(key.key_type(), KeyType::Public);
        assert_eq!(key.usages_view(), vec![KeyUsage::Verify]);
        assert_eq!(key.algorithm_view().hash.as_deref(), Some("SHA-256"));
        assert_eq!(key.algorithm_view().length, Some(2048));
        assert_eq!(export_public_spki(&key).unwrap(), encoded);
        let mut mutable_view = key.algorithm_view();
        mutable_view.hash = Some("SHA-512".into());
        assert_eq!(key.algorithm_view().hash.as_deref(), Some("SHA-256"));
    }

    #[test]
    fn wrong_usage_refuses_before_der_and_bad_der_refuses_as_data_error() {
        assert_eq!(import_public_spki(&[0], Hash::Sha256, true,
            vec![KeyUsage::Sign]).err().unwrap().name(), "SyntaxError");
        let mut trailing = sample();
        trailing.push(0);
        assert_eq!(import_public_spki(&trailing, Hash::Sha256, true,
            vec![KeyUsage::Verify]).err().unwrap().name(), "DataError");
        let encoded = sample();
        assert_eq!(import_public_spki(&encoded[..encoded.len() - 1], Hash::Sha256,
            true, vec![]).err().unwrap().name(), "DataError");
        let mut wrong_oid = encoded;
        let oid = [0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7,
                   0x0d, 0x01, 0x01, 0x01];
        let offset = wrong_oid.windows(oid.len()).position(|window| window == oid).unwrap();
        wrong_oid[offset + oid.len() - 1] ^= 1;
        assert_eq!(import_public_spki(&wrong_oid, Hash::Sha256, true,
            vec![]).err().unwrap().name(), "DataError");
    }

    #[test]
    fn export_refuses_private_or_unreadable_public_material() {
        let algorithm = AlgorithmMetadata { name: "RSASSA-PKCS1-v1_5".into(),
            hash: Some("SHA-256".into()), named_curve: None, length: Some(2048) };
        let private = NativeKey::new(false, algorithm.clone(), vec![KeyUsage::Sign],
            KeyMaterial::Private(vec![1, 2, 3]));
        assert_eq!(export_public_spki(&private).unwrap_err().name(), "InvalidAccessError");
        let invalid = NativeKey::new(true, algorithm, vec![KeyUsage::Verify],
            KeyMaterial::Public(vec![1, 2, 3]));
        assert_eq!(export_public_spki(&invalid).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn pss_public_spki_import_export_is_algorithm_bound() {
        let encoded = sample();
        let key = import_pss_public_spki(&encoded, Hash::Sha384, true,
            vec![KeyUsage::Verify]).unwrap();
        assert_eq!(key.key_type(), KeyType::Public);
        assert_eq!(key.algorithm_view().name, "RSA-PSS");
        assert_eq!(key.algorithm_view().hash.as_deref(), Some("SHA-384"));
        assert_eq!(key.algorithm_view().length, Some(2048));
        assert_eq!(key.usages_view(), vec![KeyUsage::Verify]);
        assert_eq!(export_pss_public_spki(&key).unwrap(), encoded);
        assert_eq!(export_public_spki(&key).unwrap_err().name(), "InvalidAccessError");
        let rsassa = import_public_spki(&encoded, Hash::Sha256, true, vec![]).unwrap();
        assert_eq!(export_pss_public_spki(&rsassa).unwrap_err().name(), "InvalidAccessError");
    }

    #[test]
    fn pss_import_refuses_wrong_usage_and_malformed_spki() {
        assert_eq!(import_pss_public_spki(&[0], Hash::Sha256, true,
            vec![KeyUsage::Sign]).err().unwrap().name(), "SyntaxError");
        let mut trailing = sample();
        trailing.push(0);
        assert_eq!(import_pss_public_spki(&trailing, Hash::Sha256, true,
            vec![KeyUsage::Verify]).err().unwrap().name(), "DataError");
        let encoded = sample();
        assert_eq!(import_pss_public_spki(&encoded[..encoded.len() - 1], Hash::Sha256,
            true, vec![]).err().unwrap().name(), "DataError");
    }

    #[test]
    fn pss_export_refuses_nonextractable_and_invalid_material() {
        let encoded = sample();
        let sealed = import_pss_public_spki(&encoded, Hash::Sha512, false,
            vec![KeyUsage::Verify]).unwrap();
        assert_eq!(export_pss_public_spki(&sealed).unwrap_err().name(), "InvalidAccessError");
        let invalid = NativeKey::new(true, AlgorithmMetadata {
            name: "RSA-PSS".into(), hash: Some("SHA-256".into()),
            named_curve: None, length: Some(2048),
        }, vec![KeyUsage::Verify], KeyMaterial::Public(vec![1, 2, 3]));
        assert_eq!(export_pss_public_spki(&invalid).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn oaep_public_spki_preserves_hash_usages_and_exact_der() {
        let encoded = sample();
        let key = import_oaep_public_spki(&encoded, Hash::Sha384, true,
            vec![KeyUsage::Encrypt, KeyUsage::WrapKey]).unwrap();
        assert_eq!(key.key_type(), KeyType::Public);
        assert_eq!(key.algorithm_view().name, "RSA-OAEP");
        assert_eq!(key.algorithm_view().hash.as_deref(), Some("SHA-384"));
        assert_eq!(key.algorithm_view().length, Some(2048));
        assert_eq!(key.usages_view(), vec![KeyUsage::Encrypt, KeyUsage::WrapKey]);
        assert_eq!(export_oaep_public_spki(&key).unwrap(), encoded);
        assert_eq!(export_pss_public_spki(&key).unwrap_err().name(), "InvalidAccessError");
        let mut view = key.algorithm_view();
        view.hash = Some("SHA-512".into());
        assert_eq!(key.algorithm_view().hash.as_deref(), Some("SHA-384"));
        assert_eq!(export_oaep_public_spki(&key).unwrap(), encoded);
    }

    #[test]
    fn oaep_import_checks_usage_before_strict_spki_and_rejects_wrong_material() {
        assert_eq!(import_oaep_public_spki(&[0], Hash::Sha256, true,
            vec![KeyUsage::Decrypt]).err().unwrap().name(), "SyntaxError");
        let mut trailing = sample();
        trailing.push(0);
        assert_eq!(import_oaep_public_spki(&trailing, Hash::Sha256, true,
            vec![KeyUsage::Encrypt]).err().unwrap().name(), "DataError");
        let encoded = sample();
        assert_eq!(import_oaep_public_spki(&encoded[..encoded.len() - 1], Hash::Sha256,
            true, vec![KeyUsage::WrapKey]).err().unwrap().name(), "DataError");
        let pss = import_pss_public_spki(&encoded, Hash::Sha256, true,
            vec![KeyUsage::Verify]).unwrap();
        assert_eq!(export_oaep_public_spki(&pss).unwrap_err().name(), "InvalidAccessError");
    }

    #[test]
    fn oaep_export_refuses_private_nonextractable_and_corrupt_public_material() {
        let encoded = sample();
        let sealed = import_oaep_public_spki(&encoded, Hash::Sha512, false,
            vec![KeyUsage::Encrypt]).unwrap();
        assert_eq!(export_oaep_public_spki(&sealed).unwrap_err().name(), "InvalidAccessError");
        let private = NativeKey::new(true, AlgorithmMetadata {
            name: "RSA-OAEP".into(), hash: Some("SHA-256".into()),
            named_curve: None, length: Some(2048),
        }, vec![KeyUsage::Decrypt], KeyMaterial::Private(vec![1, 2, 3]));
        assert_eq!(export_oaep_public_spki(&private).unwrap_err().name(), "InvalidAccessError");
        let corrupt = NativeKey::new(true, AlgorithmMetadata {
            name: "RSA-OAEP".into(), hash: Some("SHA-256".into()),
            named_curve: None, length: Some(2048),
        }, vec![KeyUsage::Encrypt], KeyMaterial::Public(vec![1, 2, 3]));
        assert_eq!(export_oaep_public_spki(&corrupt).unwrap_err().name(), "OperationError");
    }
}
