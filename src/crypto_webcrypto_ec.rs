//! Native ECDSA signing from opaque private CryptoKey material.
//! The browser owns WebIDL conversion, usage checks, promises and realms.

use super::{AlgorithmMetadata, KeyMaterial, KeyType, KeyUsage, NativeKey};
use crate::random::{p256_ecdsa, p384_ecdsa, p521_ecdsa};
use crate::crypto_ec;

#[path = "crypto_p256_ecdh.rs"]
mod p256_keypair;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum GenerateError {
    Syntax,
    NotSupported,
    Operation(String),
}

impl GenerateError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Syntax => "SyntaxError",
            Self::NotSupported => "NotSupportedError",
            Self::Operation(_) => "OperationError",
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum RawImportError {
    Syntax,
    NotSupported,
    Data(String),
}

impl RawImportError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Syntax => "SyntaxError",
            Self::NotSupported => "NotSupportedError",
            Self::Data(_) => "DataError",
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum RawExportError {
    InvalidAccess,
    NotSupported,
    Operation(String),
}

impl RawExportError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::InvalidAccess => "InvalidAccessError",
            Self::NotSupported => "NotSupportedError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Emit the native public point in uncompressed SEC1 form. The common
/// exportKey operation owns format support, extractability and result realms.
pub(crate) fn export_ecdsa_raw_public(key: &NativeKey) -> Result<Vec<u8>, RawExportError> {
    if key.key_type != KeyType::Public || key.algorithm.name != "ECDSA" {
        return Err(RawExportError::InvalidAccess);
    }
    let verify = match key.algorithm.named_curve.as_deref() {
        Some("P-256") => crypto_ec::verify_p256_raw,
        Some("P-384") => crypto_ec::verify_p384_raw,
        Some("P-521") => crypto_ec::verify_p521_raw,
        _ => return Err(RawExportError::NotSupported),
    };
    key.with_material(|point| match verify(point, &[0; 32], &[]) {
        // The reviewed verifier validates the point before the deliberately
        // empty signature and returns false for that signature length.
        Ok(false) => Ok(point.to_vec()),
        Ok(true) => Err(RawExportError::Operation("Unexpected empty ECDSA signature.".into())),
        Err(reason) => Err(RawExportError::Operation(reason)),
    })
}

/// Emit the native ECDH public point in uncompressed SEC1 form. Common
/// exportKey owns format support, extractability and result realm admission.
pub(crate) fn export_ecdh_raw_public(key: &NativeKey) -> Result<Vec<u8>, RawExportError> {
    if key.key_type != KeyType::Public || key.algorithm.name != "ECDH" {
        return Err(RawExportError::InvalidAccess);
    }
    let verify = match key.algorithm.named_curve.as_deref() {
        Some("P-256") => crypto_ec::verify_p256_raw,
        Some("P-384") => crypto_ec::verify_p384_raw,
        Some("P-521") => crypto_ec::verify_p521_raw,
        _ => return Err(RawExportError::NotSupported),
    };
    key.with_material(|point| match verify(point, &[0; 32], &[]) {
        Ok(false) => Ok(point.to_vec()),
        Ok(true) => Err(RawExportError::Operation("Unexpected empty verifier signature.".into())),
        Err(reason) => Err(RawExportError::Operation(reason)),
    })
}

/// Import an uncompressed SEC1 public point into native ECDSA key authority.
/// The selected raw procedure checks the normalized curve before usages.
/// Point validation reuses the reviewed public verifier, which parses and
/// validates the point before checking the deliberately empty signature.
pub(crate) fn import_ecdsa_raw_public(
    named_curve: &str, key_data: &[u8], usages: &[KeyUsage],
) -> Result<NativeKey, RawImportError> {
    let verify = match named_curve {
        "P-256" => crypto_ec::verify_p256_raw,
        "P-384" => crypto_ec::verify_p384_raw,
        "P-521" => crypto_ec::verify_p521_raw,
        _ => return Err(RawImportError::NotSupported),
    };
    if usages.iter().any(|usage| *usage != KeyUsage::Verify) {
        return Err(RawImportError::Syntax);
    }
    match verify(key_data, &[0; 32], &[]) {
        Ok(false) => {},
        Ok(true) => return Err(RawImportError::Data("Unexpected empty ECDSA signature.".into())),
        Err(reason) => return Err(RawImportError::Data(reason)),
    }
    Ok(NativeKey::new(true, AlgorithmMetadata {
        name: "ECDSA".into(), hash: None, named_curve: Some(named_curve.into()), length: None,
    }, usages.to_vec(), KeyMaterial::Public(key_data.to_vec())))
}

/// Import an uncompressed SEC1 point as a native ECDH public key. The
/// selected raw branch admits the named curve before its public-key usages.
/// The browser owns format dispatch, WebIDL conversion and result realms.
pub(crate) fn import_ecdh_raw_public(
    named_curve: &str, key_data: &[u8], usages: &[KeyUsage],
) -> Result<NativeKey, RawImportError> {
    let verify = match named_curve {
        "P-256" => crypto_ec::verify_p256_raw,
        "P-384" => crypto_ec::verify_p384_raw,
        "P-521" => crypto_ec::verify_p521_raw,
        _ => return Err(RawImportError::NotSupported),
    };
    if !usages.is_empty() {
        return Err(RawImportError::Syntax);
    }
    match verify(key_data, &[0; 32], &[]) {
        Ok(false) => {},
        Ok(true) => return Err(RawImportError::Data("Unexpected empty verifier signature.".into())),
        Err(reason) => return Err(RawImportError::Data(reason)),
    }
    Ok(NativeKey::new(true, AlgorithmMetadata {
        name: "ECDH".into(), hash: None, named_curve: Some(named_curve.into()), length: None,
    }, Vec::new(), KeyMaterial::Public(key_data.to_vec())))
}

/// Build a native ECDSA key pair from a matching curve producer. WebIDL
/// conversion, secure-context checks and Promise ownership stay in the browser.
pub(crate) fn generate_ecdsa_key_pair(
    named_curve: &str, extractable: bool, usages: &[KeyUsage],
) -> Result<(NativeKey, NativeKey), GenerateError> {
    if usages.iter().any(|usage| !matches!(usage, KeyUsage::Sign | KeyUsage::Verify))
        || !usages.contains(&KeyUsage::Sign) {
        // The common generateKey operation also rejects a pair whose private
        // key has no actual usages.
        return Err(GenerateError::Syntax);
    }
    let (private, public) = match named_curve {
        "P-256" => {
            let pair = p256_keypair::generate_key_pair().map_err(GenerateError::Operation)?;
            (pair.private_key().to_vec(), pair.public_key().to_vec())
        }
        "P-384" => {
            let pair = crypto_ec::p384_keypair::generate_key_pair()
                .map_err(GenerateError::Operation)?;
            (pair.private_key().to_vec(), pair.public_key().to_vec())
        }
        "P-521" => {
            let pair = crypto_ec::p521_keypair::generate_key_pair()
                .map_err(GenerateError::Operation)?;
            (pair.private_key().to_vec(), pair.public_key().to_vec())
        }
        _ => return Err(GenerateError::NotSupported),
    };
    let algorithm = AlgorithmMetadata {
        name: "ECDSA".into(), hash: None, named_curve: Some(named_curve.into()), length: None,
    };
    let public_usages = usages.iter().copied().filter(|usage| *usage == KeyUsage::Verify).collect();
    let private_usages = usages.iter().copied().filter(|usage| *usage == KeyUsage::Sign).collect();
    Ok((NativeKey::new(true, algorithm.clone(), public_usages, KeyMaterial::Public(public)),
        NativeKey::new(extractable, algorithm, private_usages, KeyMaterial::Private(private))))
}

/// Build native ECDH keys from the same original curve pair producers. The
/// browser owns WebIDL normalization, secure context and Promise completion.
pub(crate) fn generate_ecdh_key_pair(
    named_curve: &str, extractable: bool, usages: &[KeyUsage],
) -> Result<(NativeKey, NativeKey), GenerateError> {
    if usages.iter().any(|usage| !matches!(usage, KeyUsage::DeriveKey | KeyUsage::DeriveBits))
        || usages.is_empty() {
        return Err(GenerateError::Syntax);
    }
    let (private, public) = match named_curve {
        "P-256" => {
            let pair = p256_keypair::generate_key_pair().map_err(GenerateError::Operation)?;
            (pair.private_key().to_vec(), pair.public_key().to_vec())
        }
        "P-384" => {
            let pair = crypto_ec::p384_keypair::generate_key_pair()
                .map_err(GenerateError::Operation)?;
            (pair.private_key().to_vec(), pair.public_key().to_vec())
        }
        "P-521" => {
            let pair = crypto_ec::p521_keypair::generate_key_pair()
                .map_err(GenerateError::Operation)?;
            (pair.private_key().to_vec(), pair.public_key().to_vec())
        }
        _ => return Err(GenerateError::NotSupported),
    };
    let algorithm = AlgorithmMetadata {
        name: "ECDH".into(), hash: None, named_curve: Some(named_curve.into()), length: None,
    };
    Ok((NativeKey::new(true, algorithm.clone(), Vec::new(), KeyMaterial::Public(public)),
        NativeKey::new(extractable, algorithm, usages.to_vec(), KeyMaterial::Private(private))))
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

/// Derive a native ECDH secret from actual private and peer-public key slots.
/// The browser owns genuine CryptoKey branding, deriveBits usage admission,
/// asynchronous completion and result realm. A non-byte prefix clears unused
/// low bits of its final octet, preserving the requested leading bits.
pub(crate) fn derive_ecdh_bits(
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
    if peer.algorithm.named_curve != base.algorithm.named_curve {
        return Err(DeriveError::InvalidAccess);
    }
    if base.algorithm.name != "ECDH" {
        return Err(DeriveError::NotSupported);
    }
    base.with_material(|private| peer.with_material(|public| {
        let mut secret = match base.algorithm.named_curve.as_deref() {
            Some("P-256") => {
                let scalar: &[u8; 32] = private.try_into().map_err(|_| DeriveError::Operation(
                    "P-256 ECDH private scalar has the wrong width.".into()))?;
                p256_keypair::shared_secret(scalar, public).map(|mut value| {
                    let result = value.to_vec();
                    value.fill(0);
                    result
                })
            }
            Some("P-384") => {
                let scalar: &[u8; 48] = private.try_into().map_err(|_| DeriveError::Operation(
                    "P-384 ECDH private scalar has the wrong width.".into()))?;
                crypto_ec::p384_keypair::shared_secret(scalar, public).map(|mut value| {
                    let result = value.to_vec();
                    value.fill(0);
                    result
                })
            }
            Some("P-521") => {
                let scalar: &[u8; 66] = private.try_into().map_err(|_| DeriveError::Operation(
                    "P-521 ECDH private scalar has the wrong width.".into()))?;
                crypto_ec::p521_keypair::shared_secret(scalar, public).map(|mut value| {
                    let result = value.to_vec();
                    value.fill(0);
                    result
                })
            }
            _ => return Err(DeriveError::NotSupported),
        }.map_err(DeriveError::Operation)?;
        let bits = length_bits.unwrap_or(secret.len() * 8);
        if bits > secret.len() * 8 {
            secret.fill(0);
            return Err(DeriveError::Operation("Requested ECDH length exceeds the secret.".into()));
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

fn digest(hash: &str, message: &[u8]) -> Result<Vec<u8>, SignError> {
    match hash {
        "SHA-1" => crate::random::sha1::sha1(message)
            .map(|value| value.to_vec()).map_err(SignError::Operation),
        "SHA-256" => Ok(crate::crypto_hash::sha256(message).to_vec()),
        "SHA-384" => Ok(crate::crypto_sha512::sha384(message).to_vec()),
        "SHA-512" => Ok(crate::crypto_sha512::sha512(message).to_vec()),
        _ => Err(SignError::Operation("Unsupported native ECDSA hash.".into())),
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum VerifyError {
    InvalidAccess,
    Operation(String),
}

impl VerifyError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::InvalidAccess => "InvalidAccessError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Verify WebCrypto raw r || s against an opaque public key. Invalid
/// signatures return false; malformed native public points are key errors.
pub(crate) fn verify_ecdsa(
    key: &NativeKey, hash: &str, message: &[u8], signature: &[u8],
) -> Result<bool, VerifyError> {
    if key.key_type != KeyType::Public || key.algorithm.name != "ECDSA" {
        return Err(VerifyError::InvalidAccess);
    }
    let hashed = digest(hash, message).map_err(|error| match error {
        SignError::Operation(reason) => VerifyError::Operation(reason),
        SignError::InvalidAccess => VerifyError::InvalidAccess,
    })?;
    key.with_material(|point| match key.algorithm.named_curve.as_deref() {
        Some("P-256") => crypto_ec::verify_p256_raw(point, &hashed, signature),
        Some("P-384") => crypto_ec::verify_p384_raw(point, &hashed, signature),
        Some("P-521") => crypto_ec::verify_p521_raw(point, &hashed, signature),
        _ => Err("Unsupported native ECDSA curve.".into()),
    }).map_err(VerifyError::Operation)
}

/// Return the WebCrypto fixed-width r || s representation. The operation hash
/// is an argument, independent of the key's immutable named curve metadata.
pub(crate) fn sign_ecdsa(
    key: &NativeKey, hash: &str, message: &[u8],
) -> Result<Vec<u8>, SignError> {
    if key.key_type != KeyType::Private || key.algorithm.name != "ECDSA" {
        return Err(SignError::InvalidAccess);
    }
    let digest = digest(hash, message)?;
    key.with_material(|material| match key.algorithm.named_curve.as_deref() {
        Some("P-256") => {
            let scalar: &[u8; 32] = material.try_into().map_err(|_| SignError::Operation(
                "P-256 ECDSA private scalar has the wrong width.".into()))?;
            let signature = p256_ecdsa::sign_digest(scalar, &digest).map_err(SignError::Operation)?;
            let mut raw = Vec::with_capacity(64);
            raw.extend_from_slice(signature.r());
            raw.extend_from_slice(signature.s());
            Ok(raw)
        }
        Some("P-384") => {
            let scalar: &[u8; 48] = material.try_into().map_err(|_| SignError::Operation(
                "P-384 ECDSA private scalar has the wrong width.".into()))?;
            let signature = p384_ecdsa::sign_digest(scalar, &digest).map_err(SignError::Operation)?;
            let mut raw = Vec::with_capacity(96);
            raw.extend_from_slice(signature.r());
            raw.extend_from_slice(signature.s());
            Ok(raw)
        }
        Some("P-521") => {
            let scalar: &[u8; 66] = material.try_into().map_err(|_| SignError::Operation(
                "P-521 ECDSA private scalar has the wrong width.".into()))?;
            let signature = p521_ecdsa::sign_digest(scalar, &digest).map_err(SignError::Operation)?;
            let mut raw = Vec::with_capacity(132);
            raw.extend_from_slice(signature.r());
            raw.extend_from_slice(signature.s());
            Ok(raw)
        }
        _ => Err(SignError::Operation("Unsupported native ECDSA curve.".into())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(curve: &str, width: usize) -> NativeKey {
        let mut scalar = vec![0; width];
        scalar[width - 1] = 1;
        NativeKey::new(false, AlgorithmMetadata {
            name: "ECDSA".into(), hash: None, named_curve: Some(curve.into()), length: None,
        }, vec![KeyUsage::Sign], KeyMaterial::Private(scalar))
    }

    fn hex(text: &str) -> Vec<u8> {
        text.as_bytes().chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    fn generator(curve: &str) -> Vec<u8> {
        // NIST SP 800-186 generator points; scalar one has public Q = G.
        match curve {
            "P-256" => hex(concat!(
                "04", "6B17D1F2E12C4247F8BCE6E563A440F277037D812DEB33A0F4A13945D898C296",
                "4FE342E2FE1A7F9B8EE7EB4A7C0F9E162BCE33576B315ECECBB6406837BF51F5")),
            "P-384" => hex(concat!(
                "04", "AA87CA22BE8B05378EB1C71EF320AD746E1D3B628BA79B9859F741E082542A385502F25DBF55296C3A545E3872760AB7",
                "3617DE4A96262C6F5D9E98BF9292DC29F8F41DBD289A147CE9DA3113B5F0B8C00A60B1CE1D7E819D7A431D7C90EA0E5F")),
            "P-521" => hex(concat!(
                "04", "00C6858E06B70404E9CD9E3ECB662395B4429C648139053FB521F828AF606B4D3DBAA14B5E77EFE75928FE1DC127A2FFA8DE3348B3C1856A429BF97E7E31C2E5BD66",
                "011839296A789A3BC0045C8A5FB42C7D1BD998F54449579B446817AFBD17273E662C97EE72995EF42640C550B9013FAD0761353C7086A272C24088BE94769FD16650")),
            _ => panic!("unknown test curve"),
        }
    }

    fn public_key(curve: &str) -> NativeKey {
        NativeKey::new(true, AlgorithmMetadata {
            name: "ECDSA".into(), hash: None, named_curve: Some(curve.into()), length: None,
        }, vec![KeyUsage::Verify], KeyMaterial::Public(generator(curve)))
    }

    #[test]
    fn sign_all_supported_curves_in_raw_fixed_width_form() {
        let p256 = generator("P-256");
        let p384 = generator("P-384");
        let p521 = generator("P-521");
        let message = b"WebCrypto ECDSA native signing";
        let cases: [(&str, usize, &str, &[u8], fn(&[u8], &[u8], &[u8]) -> Result<bool, String>); 3] = [
            ("P-256", 32, "SHA-256", &p256, crypto_ec::verify_p256_raw),
            ("P-384", 48, "SHA-384", &p384, crypto_ec::verify_p384_raw),
            ("P-521", 66, "SHA-512", &p521, crypto_ec::verify_p521_raw),
        ];
        for (curve, width, hash, public, verify) in cases {
            let signature = sign_ecdsa(&key(curve, width), hash, message).unwrap();
            assert_eq!(signature.len(), width * 2);
            let hashed = digest(hash, message).unwrap();
            assert_eq!(verify(public, &hashed, &signature), Ok(true));
            assert_eq!(verify(public, &digest(hash, b"changed").unwrap(), &signature), Ok(false));
        }
    }

    #[test]
    fn operation_hash_is_separate_from_curve_and_nonce_is_fresh() {
        let key = key("P-256", 32);
        let first = sign_ecdsa(&key, "SHA-256", b"message").unwrap();
        let second = sign_ecdsa(&key, "SHA-256", b"message").unwrap();
        assert_ne!(first, second);
        let third = sign_ecdsa(&key, "SHA-384", b"message").unwrap();
        assert_eq!(third.len(), 64);
        assert_eq!(sign_ecdsa(&key, "SHA-1", b"message").unwrap().len(), 64);
        let mut view = key.algorithm_view();
        view.named_curve = Some("P-521".into());
        assert_eq!(key.algorithm_view().named_curve.as_deref(), Some("P-256"));
    }

    #[test]
    fn wrong_key_curve_hash_and_scalar_refuse_without_signature() {
        let private = key("P-256", 32);
        let public = NativeKey::new(true, private.algorithm_view(), vec![KeyUsage::Verify],
            KeyMaterial::Public(vec![4; 65]));
        assert_eq!(sign_ecdsa(&public, "SHA-256", b"").unwrap_err().name(), "InvalidAccessError");
        assert_eq!(sign_ecdsa(&private, "SHA-3", b"").unwrap_err().name(), "OperationError");
        let invalid = NativeKey::new(false, private.algorithm_view(), vec![KeyUsage::Sign],
            KeyMaterial::Private(vec![0; 32]));
        assert_eq!(sign_ecdsa(&invalid, "SHA-256", b"").unwrap_err().name(), "OperationError");
        let short = NativeKey::new(false, private.algorithm_view(), vec![KeyUsage::Sign],
            KeyMaterial::Private(vec![1; 31]));
        assert_eq!(sign_ecdsa(&short, "SHA-256", b"").unwrap_err().name(), "OperationError");
        let unknown = NativeKey::new(false, AlgorithmMetadata {
            name: "ECDSA".into(), hash: None, named_curve: Some("P-999".into()), length: None,
        }, vec![KeyUsage::Sign], KeyMaterial::Private(vec![1; 32]));
        assert_eq!(sign_ecdsa(&unknown, "SHA-256", b"").unwrap_err().name(), "OperationError");
    }

    #[test]
    fn verify_all_supported_curves_with_raw_signatures_and_operation_hash() {
        let message = b"WebCrypto ECDSA Verify";
        for (curve, width, hash) in [
            ("P-256", 32, "SHA-256"), ("P-384", 48, "SHA-384"),
            ("P-521", 66, "SHA-512"),
        ] {
            let signature = sign_ecdsa(&key(curve, width), hash, message).unwrap();
            let public = public_key(curve);
            assert_eq!(verify_ecdsa(&public, hash, message, &signature), Ok(true));
            assert_eq!(verify_ecdsa(&public, hash, b"changed", &signature), Ok(false));
            assert_eq!(verify_ecdsa(&public, hash, message, &signature[..width * 2 - 1]),
                       Ok(false));
            let mut changed = signature;
            changed[0] ^= 1;
            assert_eq!(verify_ecdsa(&public, hash, message, &changed), Ok(false));
        }
    }

    #[test]
    fn verify_uses_per_operation_hash_and_native_key_authority() {
        let message = b"ECDSA hash selection";
        let signature = sign_ecdsa(&key("P-256", 32), "SHA-384", message).unwrap();
        let public = public_key("P-256");
        assert_eq!(verify_ecdsa(&public, "SHA-384", message, &signature), Ok(true));
        assert_eq!(verify_ecdsa(&public, "SHA-256", message, &signature), Ok(false));
        let sha1 = sign_ecdsa(&key("P-256", 32), "SHA-1", message).unwrap();
        assert_eq!(verify_ecdsa(&public, "SHA-1", message, &sha1), Ok(true));
        let mut view = public.algorithm_view();
        view.named_curve = Some("P-384".into());
        assert_eq!(verify_ecdsa(&public, "SHA-384", message, &signature), Ok(true));
    }

    #[test]
    fn verify_refuses_wrong_key_curve_hash_and_corrupt_point() {
        let private = key("P-256", 32);
        assert_eq!(verify_ecdsa(&private, "SHA-256", b"", &[]).unwrap_err().name(),
                   "InvalidAccessError");
        let public = public_key("P-256");
        assert_eq!(verify_ecdsa(&public, "SHA-3", b"", &[]).unwrap_err().name(),
                   "OperationError");
        let wrong_algorithm = NativeKey::new(true, AlgorithmMetadata {
            name: "ECDH".into(), hash: None, named_curve: Some("P-256".into()), length: None,
        }, vec![KeyUsage::Verify], KeyMaterial::Public(generator("P-256")));
        assert_eq!(verify_ecdsa(&wrong_algorithm, "SHA-256", b"", &[])
                   .unwrap_err().name(), "InvalidAccessError");
        let corrupt = NativeKey::new(true, public.algorithm_view(), vec![KeyUsage::Verify],
            KeyMaterial::Public(vec![4; 65]));
        assert_eq!(verify_ecdsa(&corrupt, "SHA-256", b"", &[]).unwrap_err().name(),
                   "OperationError");
        let unknown = NativeKey::new(true, AlgorithmMetadata {
            name: "ECDSA".into(), hash: None, named_curve: Some("P-999".into()), length: None,
        }, vec![KeyUsage::Verify], KeyMaterial::Public(generator("P-256")));
        assert_eq!(verify_ecdsa(&unknown, "SHA-256", b"", &[]).unwrap_err().name(),
                   "OperationError");
    }

    #[test]
    fn generate_actual_pairs_for_all_curves_and_sign_verify() {
        for (curve, width, hash) in [
            ("P-256", 32, "SHA-256"), ("P-384", 48, "SHA-384"),
            ("P-521", 66, "SHA-512"),
        ] {
            let (public, private) = generate_ecdsa_key_pair(
                curve, false, &[KeyUsage::Sign, KeyUsage::Verify]).unwrap();
            assert_eq!(public.key_type(), KeyType::Public);
            assert_eq!(private.key_type(), KeyType::Private);
            assert!(public.extractable());
            assert!(!private.extractable());
            assert_eq!(public.usages_view(), vec![KeyUsage::Verify]);
            assert_eq!(private.usages_view(), vec![KeyUsage::Sign]);
            assert_eq!(public.algorithm_view(), private.algorithm_view());
            assert_eq!(public.algorithm_view().named_curve.as_deref(), Some(curve));
            assert_eq!(private.with_material(|bytes| bytes.len()), width);
            assert_eq!(public.with_material(|bytes| bytes.len()), 1 + 2 * width);
            let signature = sign_ecdsa(&private, hash, b"generated pair").unwrap();
            assert_eq!(verify_ecdsa(&public, hash, b"generated pair", &signature), Ok(true));
            assert_eq!(verify_ecdsa(&public, hash, b"other", &signature), Ok(false));
        }
    }

    #[test]
    fn generate_assigns_asymmetric_metadata_and_refuses_invalid_inputs() {
        let (public, private) = generate_ecdsa_key_pair("P-256", true, &[KeyUsage::Verify, KeyUsage::Sign]).unwrap();
        assert_eq!(public.usages_view(), vec![KeyUsage::Verify]);
        assert_eq!(private.usages_view(), vec![KeyUsage::Sign]);
        assert!(private.extractable());
        for usages in [vec![], vec![KeyUsage::Verify], vec![KeyUsage::Sign, KeyUsage::Encrypt]] {
            assert_eq!(generate_ecdsa_key_pair("P-256", false, &usages).err().unwrap().name(),
                       "SyntaxError");
        }
        assert_eq!(generate_ecdsa_key_pair("P-999", false, &[KeyUsage::Sign])
                   .err().unwrap().name(), "NotSupportedError");
    }

    #[test]
    fn raw_public_import_accepts_generated_points_on_all_curves() {
        for (curve, hash) in [("P-256", "SHA-256"), ("P-384", "SHA-384"), ("P-521", "SHA-512")] {
            let (public, private) = generate_ecdsa_key_pair(curve, false,
                &[KeyUsage::Sign, KeyUsage::Verify]).unwrap();
            let point = public.with_material(|bytes| bytes.to_vec());
            let imported = import_ecdsa_raw_public(curve, &point, &[KeyUsage::Verify]).unwrap();
            assert_eq!(imported.key_type(), KeyType::Public);
            assert!(imported.extractable());
            assert_eq!(imported.usages_view(), vec![KeyUsage::Verify]);
            assert_eq!(imported.algorithm_view(), public.algorithm_view());
            let signature = sign_ecdsa(&private, hash, b"raw import").unwrap();
            assert_eq!(verify_ecdsa(&imported, hash, b"raw import", &signature), Ok(true));
        }
    }

    #[test]
    fn raw_public_import_refuses_usage_curve_and_malformed_points() {
        let point = generator("P-256");
        assert_eq!(import_ecdsa_raw_public("P-999", &point, &[KeyUsage::Sign])
                   .err().unwrap().name(), "NotSupportedError");
        assert_eq!(import_ecdsa_raw_public("P-256", &point, &[KeyUsage::Sign])
                   .err().unwrap().name(), "SyntaxError");
        assert!(import_ecdsa_raw_public("P-256", &point, &[]).is_ok());
        for bad in [&point[..64], &[0][..], &[2; 65][..], &[4; 65][..]] {
            assert_eq!(import_ecdsa_raw_public("P-256", bad, &[KeyUsage::Verify])
                       .err().unwrap().name(), "DataError");
        }
        assert_eq!(import_ecdsa_raw_public("P-384", &point, &[KeyUsage::Verify])
                   .err().unwrap().name(), "DataError");
    }

    #[test]
    fn raw_public_export_round_trips_generated_and_imported_keys() {
        for (curve, hash) in [("P-256", "SHA-256"), ("P-384", "SHA-384"), ("P-521", "SHA-512")] {
            let (public, private) = generate_ecdsa_key_pair(curve, false,
                &[KeyUsage::Sign, KeyUsage::Verify]).unwrap();
            let raw = export_ecdsa_raw_public(&public).unwrap();
            assert_eq!(raw, public.with_material(|point| point.to_vec()));
            let imported = import_ecdsa_raw_public(curve, &raw, &[KeyUsage::Verify]).unwrap();
            assert_eq!(export_ecdsa_raw_public(&imported), Ok(raw));
            let signature = sign_ecdsa(&private, hash, b"raw export").unwrap();
            assert_eq!(verify_ecdsa(&imported, hash, b"raw export", &signature), Ok(true));
        }
    }

    #[test]
    fn raw_public_export_refuses_wrong_key_curve_and_material() {
        let (_, private) = generate_ecdsa_key_pair("P-256", true, &[KeyUsage::Sign]).unwrap();
        assert_eq!(export_ecdsa_raw_public(&private).unwrap_err().name(), "InvalidAccessError");
        let wrong_algorithm = NativeKey::new(true, AlgorithmMetadata {
            name: "ECDH".into(), hash: None, named_curve: Some("P-256".into()), length: None,
        }, vec![], KeyMaterial::Public(generator("P-256")));
        assert_eq!(export_ecdsa_raw_public(&wrong_algorithm).unwrap_err().name(), "InvalidAccessError");
        let unknown = NativeKey::new(true, AlgorithmMetadata {
            name: "ECDSA".into(), hash: None, named_curve: Some("P-999".into()), length: None,
        }, vec![], KeyMaterial::Public(generator("P-256")));
        assert_eq!(export_ecdsa_raw_public(&unknown).unwrap_err().name(), "NotSupportedError");
        let malformed = NativeKey::new(true, AlgorithmMetadata {
            name: "ECDSA".into(), hash: None, named_curve: Some("P-256".into()), length: None,
        }, vec![], KeyMaterial::Public(vec![4; 65]));
        assert_eq!(export_ecdsa_raw_public(&malformed).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn generate_ecdh_pairs_have_matching_points_and_asymmetric_metadata() {
        for (curve, width) in [("P-256", 32), ("P-384", 48), ("P-521", 66)] {
            let (public, private) = generate_ecdh_key_pair(curve, false,
                &[KeyUsage::DeriveBits, KeyUsage::DeriveKey]).unwrap();
            assert_eq!(public.key_type(), KeyType::Public);
            assert_eq!(private.key_type(), KeyType::Private);
            assert!(public.extractable());
            assert!(!private.extractable());
            assert!(public.usages_view().is_empty());
            assert_eq!(private.usages_view(), vec![KeyUsage::DeriveBits, KeyUsage::DeriveKey]);
            assert_eq!(public.algorithm_view(), private.algorithm_view());
            assert_eq!(public.algorithm_view().name, "ECDH");
            assert_eq!(public.algorithm_view().named_curve.as_deref(), Some(curve));
            let expected = private.with_material(|bytes| match curve {
                "P-256" => p256_keypair::public_key(bytes.try_into().unwrap()).unwrap().to_vec(),
                "P-384" => crypto_ec::p384_keypair::public_key(bytes.try_into().unwrap()).unwrap().to_vec(),
                _ => crypto_ec::p521_keypair::public_key(bytes.try_into().unwrap()).unwrap().to_vec(),
            });
            assert_eq!(private.with_material(|bytes| bytes.len()), width);
            assert_eq!(public.with_material(|bytes| bytes.to_vec()), expected);
            assert_eq!(sign_ecdsa(&private, "SHA-256", b"").unwrap_err().name(), "InvalidAccessError");
        }
    }

    #[test]
    fn generate_ecdh_rejects_invalid_usages_and_unknown_curve() {
        for usages in [vec![], vec![KeyUsage::Sign], vec![KeyUsage::DeriveBits, KeyUsage::Verify]] {
            assert_eq!(generate_ecdh_key_pair("P-256", false, &usages)
                       .err().unwrap().name(), "SyntaxError");
        }
        assert_eq!(generate_ecdh_key_pair("P-999", false, &[KeyUsage::DeriveBits])
                   .err().unwrap().name(), "NotSupportedError");
        let (public, private) = generate_ecdh_key_pair("P-256", true, &[KeyUsage::DeriveKey]).unwrap();
        assert!(public.usages_view().is_empty());
        assert_eq!(private.usages_view(), vec![KeyUsage::DeriveKey]);
        assert!(private.extractable());
    }

    #[test]
    fn derive_ecdh_peer_symmetry_and_bit_prefixes_on_all_curves() {
        for (curve, width) in [("P-256", 32), ("P-384", 48), ("P-521", 66)] {
            let (alice_public, alice_private) = generate_ecdh_key_pair(
                curve, false, &[KeyUsage::DeriveBits]).unwrap();
            let (bob_public, bob_private) = generate_ecdh_key_pair(
                curve, false, &[KeyUsage::DeriveBits]).unwrap();
            let whole = derive_ecdh_bits(&alice_private, &bob_public, None).unwrap();
            assert_eq!(whole.len(), width);
            assert_eq!(derive_ecdh_bits(&bob_private, &alice_public, None), Ok(whole.clone()));
            assert_eq!(derive_ecdh_bits(&alice_private, &bob_public, Some(0)), Ok(vec![]));
            assert_eq!(derive_ecdh_bits(&alice_private, &bob_public, Some(16)),
                Ok(whole[..2].to_vec()));
            let first_bit = whole[0] & 0x80;
            assert_eq!(derive_ecdh_bits(&alice_private, &bob_public, Some(1)), Ok(vec![first_bit]));
            assert_eq!(derive_ecdh_bits(&alice_private, &bob_public, Some(width * 8)),
                Ok(whole));
            assert_eq!(derive_ecdh_bits(&alice_private, &bob_public, Some(width * 8 + 1))
                .unwrap_err().name(), "OperationError");
        }
    }

    #[test]
    fn derive_ecdh_refuses_wrong_key_slots_algorithm_curve_and_peer_point() {
        let (public, private) = generate_ecdh_key_pair("P-256", false,
            &[KeyUsage::DeriveBits]).unwrap();
        assert_eq!(derive_ecdh_bits(&public, &public, None).unwrap_err().name(),
            "InvalidAccessError");
        assert_eq!(derive_ecdh_bits(&private, &private, None).unwrap_err().name(),
            "InvalidAccessError");
        let point = public.with_material(|bytes| bytes.to_vec());
        let wrong_algorithm = NativeKey::new(true, AlgorithmMetadata {
            name: "ECDSA".into(), hash: None, named_curve: Some("P-256".into()), length: None,
        }, vec![], KeyMaterial::Public(point.clone()));
        assert_eq!(derive_ecdh_bits(&private, &wrong_algorithm, None).unwrap_err().name(),
            "InvalidAccessError");
        let (other_curve, _) = generate_ecdh_key_pair("P-384", false,
            &[KeyUsage::DeriveBits]).unwrap();
        assert_eq!(derive_ecdh_bits(&private, &other_curve, None).unwrap_err().name(),
            "InvalidAccessError");
        let unknown = AlgorithmMetadata {
            name: "ECDH".into(), hash: None, named_curve: Some("P-999".into()), length: None,
        };
        let unknown_private = NativeKey::new(false, unknown.clone(), vec![KeyUsage::DeriveBits],
            KeyMaterial::Private(private.with_material(|bytes| bytes.to_vec())));
        let unknown_public = NativeKey::new(true, unknown, vec![], KeyMaterial::Public(point));
        assert_eq!(derive_ecdh_bits(&unknown_private, &unknown_public, None)
            .unwrap_err().name(), "NotSupportedError");
        let malformed = NativeKey::new(true, public.algorithm_view(), vec![],
            KeyMaterial::Public(vec![0; 65]));
        assert_eq!(derive_ecdh_bits(&private, &malformed, None).unwrap_err().name(),
            "OperationError");
    }

    #[test]
    fn raw_ecdh_import_round_trips_generated_peers_into_agreement() {
        for curve in ["P-256", "P-384", "P-521"] {
            let (alice_public, alice_private) = generate_ecdh_key_pair(curve, false,
                &[KeyUsage::DeriveBits]).unwrap();
            let (bob_public, bob_private) = generate_ecdh_key_pair(curve, false,
                &[KeyUsage::DeriveBits]).unwrap();
            let raw = bob_public.with_material(|point| point.to_vec());
            let imported = import_ecdh_raw_public(curve, &raw, &[]).unwrap();
            assert_eq!(imported.key_type(), KeyType::Public);
            assert!(imported.extractable());
            assert!(imported.usages_view().is_empty());
            assert_eq!(imported.algorithm_view().name, "ECDH");
            assert_eq!(imported.algorithm_view().named_curve.as_deref(), Some(curve));
            assert_eq!(imported.with_material(|point| point.to_vec()), raw);
            assert_eq!(derive_ecdh_bits(&alice_private, &imported, None),
                derive_ecdh_bits(&bob_private, &alice_public, None));
        }
    }

    #[test]
    fn raw_ecdh_import_refuses_unknown_curve_usages_and_bad_points() {
        let point = generator("P-256");
        assert_eq!(import_ecdh_raw_public("P-999", &point, &[KeyUsage::Sign])
            .err().unwrap().name(), "NotSupportedError");
        for usage in [KeyUsage::DeriveBits, KeyUsage::DeriveKey, KeyUsage::Verify] {
            assert_eq!(import_ecdh_raw_public("P-256", &point, &[usage])
                .err().unwrap().name(), "SyntaxError");
        }
        for bad in [&point[..64], &[0][..], &[2; 65][..], &[4; 65][..]] {
            assert_eq!(import_ecdh_raw_public("P-256", bad, &[])
                .err().unwrap().name(), "DataError");
        }
        assert_eq!(import_ecdh_raw_public("P-384", &point, &[])
            .err().unwrap().name(), "DataError");
    }

    #[test]
    fn raw_ecdh_export_round_trips_generated_and_imported_public_keys() {
        for curve in ["P-256", "P-384", "P-521"] {
            let (public, _) = generate_ecdh_key_pair(curve, false,
                &[KeyUsage::DeriveBits]).unwrap();
            let raw = export_ecdh_raw_public(&public).unwrap();
            assert_eq!(raw, public.with_material(|point| point.to_vec()));
            let imported = import_ecdh_raw_public(curve, &raw, &[]).unwrap();
            assert_eq!(export_ecdh_raw_public(&imported), Ok(raw));
        }
    }

    #[test]
    fn raw_ecdh_export_refuses_private_wrong_algorithm_curve_and_point() {
        let (_, private) = generate_ecdh_key_pair("P-256", true,
            &[KeyUsage::DeriveBits]).unwrap();
        assert_eq!(export_ecdh_raw_public(&private).unwrap_err().name(),
            "InvalidAccessError");
        let point = generator("P-256");
        let wrong_algorithm = NativeKey::new(true, AlgorithmMetadata {
            name: "ECDSA".into(), hash: None, named_curve: Some("P-256".into()), length: None,
        }, vec![], KeyMaterial::Public(point.clone()));
        assert_eq!(export_ecdh_raw_public(&wrong_algorithm).unwrap_err().name(),
            "InvalidAccessError");
        let unknown = NativeKey::new(true, AlgorithmMetadata {
            name: "ECDH".into(), hash: None, named_curve: Some("P-999".into()), length: None,
        }, vec![], KeyMaterial::Public(point));
        assert_eq!(export_ecdh_raw_public(&unknown).unwrap_err().name(),
            "NotSupportedError");
        let malformed = NativeKey::new(true, AlgorithmMetadata {
            name: "ECDH".into(), hash: None, named_curve: Some("P-256".into()), length: None,
        }, vec![], KeyMaterial::Public(vec![4; 65]));
        assert_eq!(export_ecdh_raw_public(&malformed).unwrap_err().name(),
            "OperationError");
    }
}
