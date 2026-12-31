//! Native HMAC WebCrypto operations over authoritative secret CryptoKey material.
//! The binding owns key usage, WebIDL, Promise and realm admission.

use super::{AlgorithmMetadata, KeyMaterial, KeyType, KeyUsage, NativeKey};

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

fn generate_hmac_key_with(
    hash: &str, length_bits: Option<u16>, extractable: bool, usages: &[KeyUsage],
    fill: impl FnOnce(&mut [u8]) -> Result<(), String>,
) -> Result<NativeKey, GenerateError> {
    if usages.is_empty() || usages.iter().any(|usage|
        !matches!(usage, KeyUsage::Sign | KeyUsage::Verify)) {
        return Err(GenerateError::Syntax);
    }
    let block_bits = match hash {
        "SHA-1" | "SHA-256" => 512,
        "SHA-384" | "SHA-512" => 1024,
        _ => return Err(GenerateError::Operation("HMAC hash is unsupported.".into())),
    };
    let bits = length_bits.unwrap_or(block_bits);
    if bits == 0 || bits % 8 != 0 {
        return Err(GenerateError::Operation(
            "HMAC native key length must be nonzero and byte aligned.".into()));
    }
    let mut bytes = vec![0; usize::from(bits / 8)];
    if let Err(error) = fill(&mut bytes) {
        bytes.fill(0);
        return Err(GenerateError::Operation(error));
    }
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "HMAC".into(), hash: Some(hash.into()), named_curve: None,
        length: Some(bits),
    }, usages.to_vec(), KeyMaterial::Secret(bytes)))
}

/// Generate a native HMAC key from operating-system entropy.
/// The binding owns WebIDL length conversion, normalization and result admission.
pub(crate) fn generate_hmac_key(
    hash: &str, length_bits: Option<u16>, extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, GenerateError> {
    generate_hmac_key_with(hash, length_bits, extractable, usages, crate::random::fill)
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum LengthError {
    Type,
    Operation(String),
}

impl LengthError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Type => "TypeError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Resolve the HMAC import parameters used by deriveKey to a bit length.
/// The binding owns hash normalization and WebIDL unsigned long conversion.
pub(crate) fn get_hmac_key_length(
    hash: &str, length_bits: Option<u32>,
) -> Result<u32, LengthError> {
    let block_bits = match hash {
        "SHA-1" | "SHA-256" => 512,
        "SHA-384" | "SHA-512" => 1024,
        _ => return Err(LengthError::Operation("HMAC hash is unsupported.".into())),
    };
    match length_bits {
        None => Ok(block_bits),
        Some(0) => Err(LengthError::Type),
        Some(bits) => Ok(bits),
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum ImportError {
    Syntax,
    Data(String),
    Operation(String),
}

impl ImportError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Syntax => "SyntaxError",
            Self::Data(_) => "DataError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Import captured raw HMAC bytes into native secret CryptoKey authority.
/// The binding owns format, JWK, WebIDL and realm admission.
pub(crate) fn import_hmac_raw_key(
    hash: &str, key_data: &[u8], requested_length_bits: Option<u16>,
    extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, ImportError> {
    if usages.is_empty() || usages.iter().any(|usage|
        !matches!(usage, KeyUsage::Sign | KeyUsage::Verify)) {
        return Err(ImportError::Syntax);
    }
    if !matches!(hash, "SHA-1" | "SHA-256" | "SHA-384" | "SHA-512") {
        return Err(ImportError::Operation("HMAC hash is unsupported.".into()));
    }
    let data_bits = key_data.len().checked_mul(8).ok_or_else(||
        ImportError::Operation("HMAC key is too large for native metadata.".into()))?;
    if data_bits == 0 {
        return Err(ImportError::Data("HMAC key cannot be empty.".into()));
    }
    let bits = requested_length_bits.map_or(data_bits, usize::from);
    if bits > data_bits || bits <= data_bits - 8 {
        return Err(ImportError::Data("HMAC key length does not fit raw data.".into()));
    }
    if bits % 8 != 0 {
        return Err(ImportError::Operation(
            "Non-byte-aligned HMAC key material needs native bit-length support.".into()));
    }
    let length = u16::try_from(bits).map_err(|_| ImportError::Operation(
        "HMAC key is too large for native metadata.".into()))?;
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "HMAC".into(), hash: Some(hash.into()), named_curve: None,
        length: Some(length),
    }, usages.to_vec(), KeyMaterial::Secret(key_data.to_vec())))
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum ExportFormat { Raw, Jwk, Other }

pub(crate) struct ExportedJwk {
    pub(crate) kty: &'static str,
    pub(crate) k: String,
    pub(crate) alg: &'static str,
    pub(crate) key_ops: Vec<KeyUsage>,
    pub(crate) ext: bool,
}

pub(crate) enum ExportedKey { Raw(Vec<u8>), Jwk(ExportedJwk) }

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum ExportError {
    InvalidAccess,
    Operation(String),
    NotSupported,
}

impl ExportError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::InvalidAccess => "InvalidAccessError",
            Self::Operation(_) => "OperationError",
            Self::NotSupported => "NotSupportedError",
        }
    }
}

/// Export native HMAC key bytes or JWK fields from authoritative key material.
/// The binding owns extractability, WebIDL, Promise and result realm admission.
pub(crate) fn export_hmac_key(
    key: &NativeKey, format: ExportFormat,
) -> Result<ExportedKey, ExportError> {
    if key.key_type() != KeyType::Secret || key.algorithm.name != "HMAC" {
        return Err(ExportError::InvalidAccess);
    }
    if format == ExportFormat::Other {
        return Err(ExportError::NotSupported);
    }
    key.with_material(|bytes| {
        let bits = bytes.len().checked_mul(8).ok_or_else(||
            ExportError::Operation("HMAC key material length overflowed.".into()))?;
        if key.algorithm.length.map(usize::from) != Some(bits) {
            return Err(ExportError::Operation(
                "HMAC native key length does not match its material.".into()));
        }
        match format {
            ExportFormat::Raw => Ok(ExportedKey::Raw(bytes.to_vec())),
            ExportFormat::Jwk => {
                let alg = match key.algorithm.hash.as_deref() {
                    Some("SHA-1") => "HS1",
                    Some("SHA-256") => "HS256",
                    Some("SHA-384") => "HS384",
                    Some("SHA-512") => "HS512",
                    _ => return Err(ExportError::Operation(
                        "HMAC native key hash has no JWK algorithm mapping.".into())),
                };
                let (kty, k) = crate::x509::crypto_der::keyformat::jwk_oct::encode(bytes)
                    .map_err(|_| ExportError::Operation(
                        "HMAC native key material cannot be encoded as JWK.".into()))?;
                Ok(ExportedKey::Jwk(ExportedJwk {
                    kty, k, alg, key_ops: key.usages.clone(), ext: key.extractable(),
                }))
            },
            ExportFormat::Other => unreachable!(),
        }
    })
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

    #[test]
    fn native_hmac_generate_defaults_to_hash_block_size_and_creates_usable_keys() {
        for (hash, bits) in [("SHA-1", 512), ("SHA-256", 512),
                             ("SHA-384", 1024), ("SHA-512", 1024)] {
            let usages = [KeyUsage::Sign, KeyUsage::Verify];
            let generated = generate_hmac_key_with(hash, None, false, &usages, |bytes| {
                bytes.fill(0x5a);
                Ok(())
            }).unwrap();
            assert_eq!(generated.key_type(), KeyType::Secret);
            assert!(!generated.extractable());
            assert_eq!(generated.usages_view(), usages);
            assert_eq!(generated.algorithm_view().name, "HMAC");
            assert_eq!(generated.algorithm_view().hash.as_deref(), Some(hash));
            assert_eq!(generated.algorithm_view().length, Some(bits));
            assert_eq!(generated.with_material(|bytes| bytes.to_vec()),
                       vec![0x5a; usize::from(bits / 8)]);
            let signature = sign_hmac(&generated, b"generated HMAC key").unwrap();
            assert_eq!(verify_hmac(&generated, &signature, b"generated HMAC key"), Ok(true));
            assert_eq!(verify_hmac(&generated, &signature, b"changed message"), Ok(false));
        }
    }

    #[test]
    fn native_hmac_generate_accepts_explicit_byte_lengths_and_fresh_entropy() {
        for bits in [8, 160, 384, 520] {
            let generated = generate_hmac_key_with("SHA-256", Some(bits), true,
                                                   &[KeyUsage::Verify], |bytes| {
                bytes.fill(0xa5);
                Ok(())
            }).unwrap();
            assert!(generated.extractable());
            assert_eq!(generated.algorithm_view().length, Some(bits));
            assert_eq!(generated.usages_view(), [KeyUsage::Verify]);
            assert_eq!(generated.with_material(|bytes| bytes.to_vec()),
                       vec![0xa5; usize::from(bits / 8)]);
        }
        let first = generate_hmac_key("SHA-256", None, false, &[KeyUsage::Sign]).unwrap();
        let second = generate_hmac_key("SHA-256", None, false, &[KeyUsage::Sign]).unwrap();
        assert_ne!(first.with_material(|bytes| bytes.to_vec()),
                   second.with_material(|bytes| bytes.to_vec()));
    }

    #[test]
    fn native_hmac_generate_refuses_bad_usages_lengths_hashes_and_entropy_failure() {
        for usages in [vec![], vec![KeyUsage::Encrypt],
                       vec![KeyUsage::Sign, KeyUsage::Decrypt]] {
            let result = generate_hmac_key_with("SHA-256", Some(0), false, &usages,
                                                |_| panic!("entropy called"));
            assert_eq!(result.err().unwrap().name(), "SyntaxError");
        }
        for bits in [0, 1, 7, 9, 513] {
            let result = generate_hmac_key_with("SHA-256", Some(bits), false,
                                                &[KeyUsage::Sign],
                                                |_| panic!("entropy called"));
            assert_eq!(result.err().unwrap().name(), "OperationError");
        }
        assert_eq!(generate_hmac_key_with("SHA-3", None, false, &[KeyUsage::Sign],
                                          |_| panic!("entropy called"))
                   .err().unwrap().name(), "OperationError");
        let failure = generate_hmac_key_with("SHA-256", None, false,
                                             &[KeyUsage::Sign], |bytes| {
            bytes.fill(0xa5);
            Err("injected OS random failure".into())
        });
        assert!(matches!(failure, Err(GenerateError::Operation(message))
                         if message == "injected OS random failure"));
    }

    #[test]
    fn native_hmac_get_key_length_uses_normalized_hash_block_size() {
        for (hash, expected) in [("SHA-1", 512), ("SHA-256", 512),
                                 ("SHA-384", 1024), ("SHA-512", 1024)] {
            assert_eq!(get_hmac_key_length(hash, None), Ok(expected));
        }
    }

    #[test]
    fn native_hmac_get_key_length_returns_explicit_nonzero_unsigned_long() {
        for bits in [1, 7, 160, 65536, u32::MAX] {
            assert_eq!(get_hmac_key_length("SHA-256", Some(bits)), Ok(bits));
        }
    }

    #[test]
    fn native_hmac_get_key_length_zero_is_type_error_distinct_from_generation() {
        assert_eq!(get_hmac_key_length("SHA-256", Some(0)).unwrap_err().name(),
                   "TypeError");
        assert_eq!(generate_hmac_key_with("SHA-256", Some(0), false,
                                         &[KeyUsage::Sign], |_| panic!("entropy called"))
                   .err().unwrap().name(), "OperationError");
        assert_eq!(get_hmac_key_length("SHA-3", None).unwrap_err().name(),
                   "OperationError");
    }

    #[test]
    fn native_hmac_raw_import_preserves_metadata_and_published_mac_vectors() {
        let cases = [
            ("SHA-1", "b617318655057264e28bc0b6fb378c8ef146be00"),
            ("SHA-256", "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"),
            ("SHA-384", "afd03944d84895626b0825f4ab46907f15f9dadbe4101ec682aa034c7cebc59cfaea9ea9076ede7f4af152e8b2fa9cb6"),
            ("SHA-512", "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854"),
        ];
        for (hash, expected) in cases {
            let raw = [0x0b; 20];
            let usages = [KeyUsage::Verify, KeyUsage::Sign];
            let key = import_hmac_raw_key(hash, &raw, None, true, &usages).unwrap();
            assert_eq!(key.key_type(), KeyType::Secret);
            assert!(key.extractable());
            assert_eq!(key.algorithm_view().name, "HMAC");
            assert_eq!(key.algorithm_view().hash.as_deref(), Some(hash));
            assert_eq!(key.algorithm_view().length, Some(160));
            assert_eq!(key.usages_view(), usages);
            assert_eq!(key.with_material(|bytes| bytes.to_vec()), raw);
            let signature = decode_hex(expected);
            assert_eq!(sign_hmac(&key, b"Hi There").unwrap(), signature);
            assert_eq!(verify_hmac(&key, &signature, b"Hi There"), Ok(true));
        }
    }

    #[test]
    fn native_hmac_raw_import_accepts_exact_length_and_rejects_outside_boundary() {
        let raw = [0x31; 20];
        let imported = import_hmac_raw_key("SHA-256", &raw, Some(160), false,
                                           &[KeyUsage::Sign]).unwrap();
        assert!(!imported.extractable());
        assert_eq!(imported.algorithm_view().length, Some(160));
        assert_eq!(imported.with_material(|bytes| bytes.to_vec()), raw);
        for bits in [0, 152, 151, 161] {
            let result = import_hmac_raw_key("SHA-256", &raw, Some(bits), false,
                                             &[KeyUsage::Sign]);
            assert_eq!(result.err().unwrap().name(), "DataError");
        }
        assert_eq!(import_hmac_raw_key("SHA-256", &raw, Some(159), false,
                                        &[KeyUsage::Sign]).err().unwrap().name(),
                   "OperationError");
    }

    #[test]
    fn native_hmac_raw_import_refuses_bad_usages_empty_data_and_hash() {
        for usages in [vec![], vec![KeyUsage::Encrypt],
                       vec![KeyUsage::Sign, KeyUsage::Decrypt]] {
            assert_eq!(import_hmac_raw_key("SHA-256", &[], None, false, &usages)
                       .err().unwrap().name(), "SyntaxError");
        }
        assert_eq!(import_hmac_raw_key("SHA-256", &[], None, false,
                                        &[KeyUsage::Sign]).err().unwrap().name(), "DataError");
        assert_eq!(import_hmac_raw_key("SHA-3", &[1], None, false,
                                        &[KeyUsage::Sign]).err().unwrap().name(), "OperationError");
    }

    #[test]
    fn native_hmac_export_raw_round_trips_exact_secret_bytes() {
        let raw = [0, 0, 0x80, 0xff, 0x31];
        let key = import_hmac_raw_key("SHA-256", &raw, None, true,
                                      &[KeyUsage::Sign, KeyUsage::Verify]).unwrap();
        let ExportedKey::Raw(exported) = export_hmac_key(&key, ExportFormat::Raw).unwrap()
            else { panic!("expected raw key") };
        assert_eq!(exported, raw);
        let reimported = import_hmac_raw_key("SHA-256", &exported, None, true,
                                            &[KeyUsage::Sign, KeyUsage::Verify]).unwrap();
        let mac = sign_hmac(&key, b"round trip").unwrap();
        assert_eq!(sign_hmac(&reimported, b"round trip").unwrap(), mac);
    }

    #[test]
    fn native_hmac_export_jwk_uses_authoritative_hash_usages_and_extractability() {
        for (hash, alg) in [("SHA-1", "HS1"), ("SHA-256", "HS256"),
                            ("SHA-384", "HS384"), ("SHA-512", "HS512")] {
            let raw = [0, 0, 0x80];
            let key = import_hmac_raw_key(hash, &raw, None, false,
                                          &[KeyUsage::Verify, KeyUsage::Sign]).unwrap();
            let mut view = key.algorithm_view();
            view.hash = Some("SHA-3".into());
            let ExportedKey::Jwk(jwk) = export_hmac_key(&key, ExportFormat::Jwk).unwrap()
                else { panic!("expected JWK") };
            assert_eq!(jwk.kty, "oct");
            assert_eq!(jwk.k, "AACA");
            assert_eq!(jwk.alg, alg);
            assert_eq!(jwk.key_ops, [KeyUsage::Verify, KeyUsage::Sign]);
            assert!(!jwk.ext);
        }
    }

    #[test]
    fn native_hmac_export_refuses_unsupported_format_and_inconsistent_authority() {
        let imported = import_hmac_raw_key("SHA-256", &[1; 20], None, true,
                                           &[KeyUsage::Sign]).unwrap();
        assert_eq!(export_hmac_key(&imported, ExportFormat::Other).err().unwrap().name(),
                   "NotSupportedError");
        let foreign = key("AES-KW", Some("SHA-256"), KeyMaterial::Secret(vec![1; 20]));
        assert_eq!(export_hmac_key(&foreign, ExportFormat::Raw).err().unwrap().name(),
                   "InvalidAccessError");
        let public = key("HMAC", Some("SHA-256"), KeyMaterial::Public(vec![1; 20]));
        assert_eq!(export_hmac_key(&public, ExportFormat::Raw).err().unwrap().name(),
                   "InvalidAccessError");
        let wrong_length = key("HMAC", Some("SHA-256"), KeyMaterial::Secret(vec![1; 19]));
        assert_eq!(export_hmac_key(&wrong_length, ExportFormat::Raw).err().unwrap().name(),
                   "OperationError");
        let unknown_hash = key("HMAC", Some("SHA-3"), KeyMaterial::Secret(vec![1; 20]));
        assert_eq!(export_hmac_key(&unknown_hash, ExportFormat::Jwk).err().unwrap().name(),
                   "OperationError");
    }
}
