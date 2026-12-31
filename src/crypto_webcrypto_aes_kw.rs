//! Native AES-KW WebCrypto operations over authoritative CryptoKey material.
//! The binding owns key usage, exportability, format, WebIDL and realm checks.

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

fn generate_aes_kw_key_with(
    length_bits: u16, extractable: bool, usages: &[KeyUsage],
    fill: impl FnOnce(&mut [u8]) -> Result<(), String>,
) -> Result<NativeKey, GenerateError> {
    if usages.is_empty() || usages.iter().any(|usage| !matches!(usage,
        KeyUsage::WrapKey | KeyUsage::UnwrapKey)) {
        return Err(GenerateError::Syntax);
    }
    if !matches!(length_bits, 128 | 192 | 256) {
        return Err(GenerateError::Operation(
            "AES-KW key length must be 128, 192 or 256 bits.".into()));
    }
    let mut bytes = vec![0; usize::from(length_bits / 8)];
    if let Err(error) = fill(&mut bytes) {
        bytes.fill(0);
        return Err(GenerateError::Operation(error));
    }
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "AES-KW".into(), hash: None, named_curve: None, length: Some(length_bits),
    }, usages.to_vec(), KeyMaterial::Secret(bytes)))
}

/// Generate native AES-KW key material from the operating-system RNG.
/// Generic generateKey owns WebIDL conversion and result realm admission.
pub(crate) fn generate_aes_kw_key(
    length_bits: u16, extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, GenerateError> {
    generate_aes_kw_key_with(length_bits, extractable, usages, crate::random::fill)
}

/// Return the normalized AES-KW derived-key length when explicitly supplied.
/// The binding owns WebIDL conversion, normalization and the deriveKey join.
pub(crate) fn get_aes_kw_key_length(length_bits: Option<u16>) -> Result<u16, GenerateError> {
    match length_bits {
        Some(length @ (128 | 192 | 256)) => Ok(length),
        _ => Err(GenerateError::Operation(
            "AES-KW derived key length must be 128, 192 or 256 bits.".into())),
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum ImportError {
    Syntax,
    Data(String),
}

impl ImportError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Syntax => "SyntaxError",
            Self::Data(_) => "DataError",
        }
    }
}

fn import_usages(usages: &[KeyUsage]) -> Result<(), ImportError> {
    if usages.iter().any(|usage| !matches!(usage, KeyUsage::WrapKey | KeyUsage::UnwrapKey)) {
        return Err(ImportError::Syntax);
    }
    Ok(())
}

fn import_material(
    key_data: Vec<u8>, extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, ImportError> {
    let length = match key_data.len() {
        16 => 128,
        24 => 192,
        32 => 256,
        _ => return Err(ImportError::Data(
            "AES-KW key must have 128, 192 or 256 bits.".into())),
    };
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "AES-KW".into(), hash: None, named_curve: None, length: Some(length),
    }, usages.to_vec(), KeyMaterial::Secret(key_data)))
}

/// Import captured raw AES-KW bytes into authoritative secret CryptoKey material.
/// Generic importKey owns format dispatch, WebIDL conversion and realm admission.
pub(crate) fn import_aes_kw_raw_key(
    key_data: &[u8], extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, ImportError> {
    import_usages(usages)?;
    import_material(key_data.to_vec(), extractable, usages)
}

/// Validate decoded JWK metadata after the binding has accepted a JsonWebKey.
/// `decode` performs JWA 6.4 validation and decodes `k` only after `kty` is checked.
/// The binding owns JWK vocabulary validity, format dispatch and generic import gates.
pub(crate) fn import_aes_kw_jwk_key_with(
    kty: &str, decode: impl FnOnce() -> Result<Vec<u8>, String>, alg: Option<&str>,
    use_field: Option<&str>, key_ops: Option<&[KeyUsage]>, ext: Option<bool>,
    extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, ImportError> {
    import_usages(usages)?;
    if kty != "oct" {
        return Err(ImportError::Data("AES-KW JWK kty must be oct.".into()));
    }
    let key_data = decode().map_err(ImportError::Data)?;
    let expected_alg = match key_data.len() {
        16 => "A128KW",
        24 => "A192KW",
        32 => "A256KW",
        _ => return Err(ImportError::Data(
            "AES-KW JWK key must have 128, 192 or 256 bits.".into())),
    };
    if alg.is_some_and(|value| value != expected_alg) {
        return Err(ImportError::Data("AES-KW JWK alg disagrees with key length.".into()));
    }
    if !usages.is_empty() && use_field.is_some_and(|value| value != "enc") {
        return Err(ImportError::Data("AES-KW JWK use must be enc.".into()));
    }
    if let Some(key_ops) = key_ops {
        if key_ops.iter().enumerate().any(|(index, usage)| key_ops[..index].contains(usage))
            || usages.iter().any(|usage| !key_ops.contains(usage))
        {
            return Err(ImportError::Data("AES-KW JWK key_ops is invalid for requested usages.".into()));
        }
    }
    if ext == Some(false) && extractable {
        return Err(ImportError::Data("AES-KW JWK forbids extraction.".into()));
    }
    import_material(key_data, extractable, usages)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExportFormat { Raw, Jwk, Other }

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct ExportedJwk {
    pub(crate) kty: &'static str,
    pub(crate) k: String,
    pub(crate) alg: &'static str,
    pub(crate) key_ops: Vec<KeyUsage>,
    pub(crate) ext: bool,
}

#[derive(Debug, Eq, PartialEq)]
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

/// Export the genuine AES-KW key bytes or decoded JWK fields.
/// The binding owns extractability, WebIDL, Promise and result realm gates.
pub(crate) fn export_aes_kw_key(
    key: &NativeKey, format: ExportFormat,
) -> Result<ExportedKey, ExportError> {
    if key.key_type() != KeyType::Secret || key.algorithm.name != "AES-KW" {
        return Err(ExportError::InvalidAccess);
    }
    let (expected_bytes, alg) = match key.algorithm.length {
        Some(128) => (16, "A128KW"),
        Some(192) => (24, "A192KW"),
        Some(256) => (32, "A256KW"),
        _ => return Err(ExportError::Operation("AES-KW native key length is invalid.".into())),
    };
    key.with_material(|bytes| {
        if bytes.len() != expected_bytes {
            return Err(ExportError::Operation("AES-KW native key material is inaccessible.".into()));
        }
        match format {
            ExportFormat::Raw => Ok(ExportedKey::Raw(bytes.to_vec())),
            ExportFormat::Jwk => {
                let (kty, k) = crate::x509::crypto_der::keyformat::jwk_oct::encode(bytes)
                    .map_err(|error| ExportError::Operation(format!("AES-KW JWK encoding failed: {error:?}")))?;
                Ok(ExportedKey::Jwk(ExportedJwk {
                    kty, k, alg, key_ops: key.usages_view(), ext: key.extractable(),
                }))
            }
            ExportFormat::Other => Err(ExportError::NotSupported),
        }
    })
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum WrapError {
    InvalidAccess,
    Operation(String),
}

impl WrapError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::InvalidAccess => "InvalidAccessError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Wrap captured plaintext with the default RFC 3394 integrity value.
/// The primitive retains its two-block minimum and 1 MiB resource limit.
pub(crate) fn wrap_aes_kw_key(key: &NativeKey, plaintext: &[u8]) -> Result<Vec<u8>, WrapError> {
    if !plaintext.len().is_multiple_of(8) {
        return Err(WrapError::Operation("AES-KW plaintext must have whole 64-bit blocks.".into()));
    }
    if key.key_type() != KeyType::Secret || key.algorithm.name != "AES-KW" {
        return Err(WrapError::InvalidAccess);
    }
    let expected_bytes = match key.algorithm.length {
        Some(128) => 16,
        Some(192) => 24,
        Some(256) => 32,
        _ => return Err(WrapError::Operation("AES-KW native key length is invalid.".into())),
    };
    key.with_material(|bytes| {
        if bytes.len() != expected_bytes {
            return Err(WrapError::Operation("AES-KW native key material is inconsistent.".into()));
        }
        crate::crypto_aes_gcm::kw_wrap(bytes, plaintext).map_err(WrapError::Operation)
    })
}

/// Unwrap captured ciphertext using the RFC 3394 default integrity value.
/// Plaintext is returned only after the primitive verifies that value.
pub(crate) fn unwrap_aes_kw_key(key: &NativeKey, ciphertext: &[u8]) -> Result<Vec<u8>, WrapError> {
    if ciphertext.len() < 24 || !ciphertext.len().is_multiple_of(8)
        || ciphertext.len() > crate::crypto_aes_gcm::MAX_INPUT_BYTES + 8
    {
        return Err(WrapError::Operation("AES-KW ciphertext length is invalid.".into()));
    }
    if key.key_type() != KeyType::Secret || key.algorithm.name != "AES-KW" {
        return Err(WrapError::InvalidAccess);
    }
    let expected_bytes = match key.algorithm.length {
        Some(128) => 16,
        Some(192) => 24,
        Some(256) => 32,
        _ => return Err(WrapError::Operation("AES-KW native key length is invalid.".into())),
    };
    key.with_material(|bytes| {
        if bytes.len() != expected_bytes {
            return Err(WrapError::Operation("AES-KW native key material is inconsistent.".into()));
        }
        crate::crypto_aes_gcm::kw_unwrap(bytes, ciphertext).map_err(WrapError::Operation)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_x25519::key_authority::{AlgorithmMetadata, KeyMaterial, KeyUsage};

    fn decode_hex(text: &str) -> Vec<u8> {
        text.as_bytes().chunks_exact(2).map(|pair| {
            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
        }).collect()
    }

    fn test_key(name: &str, length: u16, material: KeyMaterial) -> NativeKey {
        NativeKey::new(false, AlgorithmMetadata {
            name: name.into(), hash: None, named_curve: None, length: Some(length),
        }, vec![KeyUsage::WrapKey], material)
    }

    #[test]
    fn native_aes_kw_generate_preserves_authoritative_metadata_and_material() {
        for length in [128, 192, 256] {
            let usages = [KeyUsage::UnwrapKey, KeyUsage::WrapKey];
            let generated = generate_aes_kw_key_with(length, false, &usages, |bytes| {
                bytes.fill(0x5a);
                Ok(())
            }).unwrap();
            assert_eq!(generated.key_type(), KeyType::Secret);
            assert!(!generated.extractable());
            assert_eq!(generated.algorithm_view().name, "AES-KW");
            assert_eq!(generated.algorithm_view().length, Some(length));
            assert_eq!(generated.usages_view(), usages);
            assert_eq!(generated.with_material(|bytes| bytes.to_vec()),
                       vec![0x5a; usize::from(length / 8)]);
            let wrapped = wrap_aes_kw_key(&generated, &[0x31; 16]).unwrap();
            assert_eq!(unwrap_aes_kw_key(&generated, &wrapped), Ok(vec![0x31; 16]));
        }
    }

    #[test]
    fn native_aes_kw_generate_checks_usages_before_length_and_maps_entropy_failure() {
        for usages in [vec![], vec![KeyUsage::Encrypt], vec![KeyUsage::WrapKey, KeyUsage::Decrypt]] {
            let result = generate_aes_kw_key_with(7, true, &usages, |_| panic!("entropy called"));
            assert_eq!(result.err().unwrap().name(), "SyntaxError");
        }
        for length in [0, 7, 129, 193, 255] {
            let result = generate_aes_kw_key_with(length, true, &[KeyUsage::WrapKey],
                                                  |_| panic!("entropy called"));
            assert_eq!(result.err().unwrap().name(), "OperationError");
        }
        let result = generate_aes_kw_key_with(256, true, &[KeyUsage::UnwrapKey], |bytes| {
            bytes.fill(0xa5);
            Err("injected OS random failure".into())
        });
        assert!(matches!(result, Err(GenerateError::Operation(message))
                         if message == "injected OS random failure"));
    }

    #[test]
    fn native_aes_kw_generate_uses_operating_system_entropy() {
        let first = generate_aes_kw_key(192, true, &[KeyUsage::WrapKey]).unwrap();
        let second = generate_aes_kw_key(192, true, &[KeyUsage::WrapKey]).unwrap();
        assert!(first.extractable());
        assert_eq!(first.usages_view(), vec![KeyUsage::WrapKey]);
        let a = first.with_material(|bytes| bytes.to_vec());
        let b = second.with_material(|bytes| bytes.to_vec());
        assert_eq!(a.len(), 24);
        assert_ne!(a, b);
    }

    #[test]
    fn native_aes_kw_get_key_length_returns_explicit_selected_width() {
        for length in [128, 192, 256] {
            assert_eq!(get_aes_kw_key_length(Some(length)), Ok(length));
        }
    }

    #[test]
    fn native_aes_kw_get_key_length_refuses_missing_and_other_widths() {
        assert_eq!(get_aes_kw_key_length(None).unwrap_err().name(), "OperationError");
        for length in [0, 1, 127, 129, 191, 193, 255, 257, u16::MAX] {
            assert_eq!(get_aes_kw_key_length(Some(length)).unwrap_err().name(), "OperationError");
        }
    }

    #[test]
    fn native_aes_kw_raw_import_retains_secret_authority_and_refuses_bad_input() {
        for width in [16, 24, 32] {
            let bytes = vec![0x51; width];
            let key = import_aes_kw_raw_key(&bytes, false,
                                            &[KeyUsage::WrapKey, KeyUsage::UnwrapKey]).unwrap();
            assert_eq!(key.key_type(), KeyType::Secret);
            assert!(!key.extractable());
            assert_eq!(key.algorithm_view().name, "AES-KW");
            assert_eq!(key.algorithm_view().length, Some((width * 8) as u16));
            assert_eq!(key.usages_view(), vec![KeyUsage::WrapKey, KeyUsage::UnwrapKey]);
            assert_eq!(key.with_material(|material| material.to_vec()), bytes);
            let wrapped = wrap_aes_kw_key(&key, &[0x31; 16]).unwrap();
            assert_eq!(unwrap_aes_kw_key(&key, &wrapped), Ok(vec![0x31; 16]));
        }
        assert_eq!(import_aes_kw_raw_key(&[0; 1], false, &[KeyUsage::Encrypt])
                   .err().unwrap().name(), "SyntaxError");
        for width in [0, 8, 15, 17, 23, 25, 31, 33] {
            assert_eq!(import_aes_kw_raw_key(&vec![0; width], false, &[KeyUsage::WrapKey])
                       .err().unwrap().name(), "DataError");
        }
    }

    #[test]
    fn native_aes_kw_decoded_jwk_import_validates_order_and_optional_fields() {
        let usages = [KeyUsage::WrapKey, KeyUsage::UnwrapKey];
        let decode = || Ok(vec![0x27; 16]);
        let key = import_aes_kw_jwk_key_with("oct", decode, Some("A128KW"), Some("enc"),
                                             Some(&usages), Some(true), true, &usages).unwrap();
        assert_eq!(key.algorithm_view().length, Some(128));
        assert!(key.extractable());
        assert_eq!(key.usages_view(), usages);
        assert_eq!(import_aes_kw_jwk_key_with("RSA", || panic!("decoded before kty"), None,
                   None, None, None, false, &usages).err().unwrap().name(), "DataError");
        assert_eq!(import_aes_kw_jwk_key_with("oct", || panic!("decoded before usage"), None,
                   None, None, None, false, &[KeyUsage::Sign]).err().unwrap().name(), "SyntaxError");
        assert_eq!(import_aes_kw_jwk_key_with("oct", || Err("bad base64url k".into()), None,
                   None, None, None, false, &usages).err().unwrap().name(), "DataError");
        for (width, expected_alg) in [(16, "A128KW"), (24, "A192KW"), (32, "A256KW")] {
            let key = import_aes_kw_jwk_key_with("oct", || Ok(vec![0x29; width]),
                         Some(expected_alg), None, None, None, false, &usages).unwrap();
            assert_eq!(key.algorithm_view().length, Some((width * 8) as u16));
        }
    }

    #[test]
    fn native_aes_kw_decoded_jwk_import_refuses_mismatched_metadata() {
        let usages = [KeyUsage::WrapKey];
        let check = |width, alg, use_field, key_ops: Option<&[KeyUsage]>, ext| {
            import_aes_kw_jwk_key_with("oct", || Ok(vec![0x27; width]), alg,
                                       use_field, key_ops, ext, true, &usages).err().unwrap().name()
        };
        assert_eq!(check(15, None, None, None, None), "DataError");
        assert_eq!(check(16, Some("A256KW"), None, None, None), "DataError");
        assert_eq!(check(16, None, Some("sig"), None, None), "DataError");
        assert_eq!(check(16, None, None, Some(&[KeyUsage::UnwrapKey]), None), "DataError");
        assert_eq!(check(16, None, None,
                         Some(&[KeyUsage::WrapKey, KeyUsage::WrapKey]), None), "DataError");
        assert_eq!(check(16, None, None, None, Some(false)), "DataError");
        let key = import_aes_kw_jwk_key_with("oct", || Ok(vec![0x31; 16]), None,
                     Some("sig"), None, Some(false), false, &[]).unwrap();
        assert_eq!(key.usages_view(), Vec::<KeyUsage>::new());
    }

    #[test]
    fn native_aes_kw_export_raw_preserves_exact_material_at_each_width() {
        for width in [16, 24, 32] {
            let bytes: Vec<u8> = (0..width).map(|index| (index * 7) as u8).collect();
            let key = import_aes_kw_raw_key(&bytes, false, &[KeyUsage::WrapKey]).unwrap();
            assert_eq!(export_aes_kw_key(&key, ExportFormat::Raw), Ok(ExportedKey::Raw(bytes)));
        }
    }

    #[test]
    fn native_aes_kw_export_jwk_uses_genuine_length_usages_and_extractability() {
        for (width, alg) in [(16, "A128KW"), (24, "A192KW"), (32, "A256KW")] {
            let bytes: Vec<u8> = (0..width).map(|index| index as u8).collect();
            let usages = [KeyUsage::UnwrapKey, KeyUsage::WrapKey];
            let key = import_aes_kw_raw_key(&bytes, width == 24, &usages).unwrap();
            let mut public_view = key.algorithm_view();
            public_view.name = "AES-GCM".into();
            public_view.length = Some(if width == 16 { 256 } else { 128 });
            let mut public_usages = key.usages_view();
            public_usages.clear();
            let ExportedKey::Jwk(jwk) = export_aes_kw_key(&key, ExportFormat::Jwk).unwrap()
                else { panic!("expected JWK") };
            assert_eq!(jwk.kty, "oct");
            assert_eq!(jwk.alg, alg);
            assert_eq!(jwk.key_ops, usages);
            assert_eq!(jwk.ext, width == 24);
            assert_eq!(crate::x509::crypto_der::keyformat::jwk_oct::decode(
                crate::x509::crypto_der::keyformat::jwk_oct::Fields { kty: jwk.kty, k: &jwk.k }
            ).unwrap().as_bytes(), bytes);
            if width == 16 { assert_eq!(jwk.k, "AAECAwQFBgcICQoLDA0ODw"); }
        }
    }

    #[test]
    fn native_aes_kw_export_refuses_bad_authority_and_checks_access_before_format() {
        let foreign = test_key("AES-GCM", 128, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_kw_key(&foreign, ExportFormat::Raw).unwrap_err().name(),
                   "InvalidAccessError");
        let public = test_key("AES-KW", 128, KeyMaterial::Public(vec![0; 16]));
        assert_eq!(export_aes_kw_key(&public, ExportFormat::Jwk).unwrap_err().name(),
                   "InvalidAccessError");
        let invalid_length = test_key("AES-KW", 129, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_kw_key(&invalid_length, ExportFormat::Raw).unwrap_err().name(),
                   "OperationError");
        let inaccessible = test_key("AES-KW", 256, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_kw_key(&inaccessible, ExportFormat::Other).unwrap_err().name(),
                   "OperationError");
        let key = test_key("AES-KW", 128, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_kw_key(&key, ExportFormat::Other).unwrap_err().name(),
                   "NotSupportedError");
    }

    #[test]
    fn native_aes_kw_wrap_matches_rfc3394_width_vectors() {
        // RFC 3394 section 4, the 128-bit payload with each published KEK width.
        let plaintext = decode_hex("00112233445566778899AABBCCDDEEFF");
        let cases = [
            ("000102030405060708090A0B0C0D0E0F",
             "1FA68B0A8112B447AEF34BD8FB5A7B829D3E862371D2CFE5"),
            ("000102030405060708090A0B0C0D0E0F1011121314151617",
             "96778B25AE6CA435F92B5B97C050AED2468AB8A17AD84E5D"),
            ("000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
             "64E8C3F9CE0F5BA263E9777905818A2A93C8191E7D6E8AE7"),
        ];
        for (material, expected) in cases {
            let material = decode_hex(material);
            let length = (material.len() * 8) as u16;
            let key = test_key("AES-KW", length, KeyMaterial::Secret(material));
            let mut view = key.algorithm_view();
            view.name = "AES-GCM".into();
            assert_eq!(wrap_aes_kw_key(&key, &plaintext), Ok(decode_hex(expected)));
        }
    }

    #[test]
    fn native_aes_kw_wrap_checks_plaintext_before_key_and_primitive_limits() {
        let key = test_key("AES-KW", 128, KeyMaterial::Secret(vec![0x27; 16]));
        for length in [1, 7, 9, 15, 17, 23] {
            assert_eq!(wrap_aes_kw_key(&key, &vec![0; length]).unwrap_err().name(), "OperationError");
        }
        for length in [0, 8, crate::crypto_aes_gcm::MAX_INPUT_BYTES + 8] {
            assert_eq!(wrap_aes_kw_key(&key, &vec![0; length]).unwrap_err().name(), "OperationError");
        }
        assert_eq!(wrap_aes_kw_key(&key, &[0; 16]).unwrap().len(), 24);
        let foreign = test_key("AES-GCM", 128, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(wrap_aes_kw_key(&foreign, &[0; 1]).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_aes_kw_wrap_refuses_foreign_or_inconsistent_key_authority() {
        let foreign = test_key("AES-GCM", 128, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(wrap_aes_kw_key(&foreign, &[0; 16]).unwrap_err().name(), "InvalidAccessError");
        let public = test_key("AES-KW", 128, KeyMaterial::Public(vec![0; 16]));
        assert_eq!(wrap_aes_kw_key(&public, &[0; 16]).unwrap_err().name(), "InvalidAccessError");
        let invalid_length = test_key("AES-KW", 129, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(wrap_aes_kw_key(&invalid_length, &[0; 16]).unwrap_err().name(), "OperationError");
        let inconsistent = test_key("AES-KW", 256, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(wrap_aes_kw_key(&inconsistent, &[0; 16]).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_aes_kw_unwrap_matches_rfc3394_width_vectors() {
        let plaintext = decode_hex("00112233445566778899AABBCCDDEEFF");
        let cases = [
            ("000102030405060708090A0B0C0D0E0F",
             "1FA68B0A8112B447AEF34BD8FB5A7B829D3E862371D2CFE5"),
            ("000102030405060708090A0B0C0D0E0F1011121314151617",
             "96778B25AE6CA435F92B5B97C050AED2468AB8A17AD84E5D"),
            ("000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
             "64E8C3F9CE0F5BA263E9777905818A2A93C8191E7D6E8AE7"),
        ];
        for (material, wrapped) in cases {
            let material = decode_hex(material);
            let key = test_key("AES-KW", (material.len() * 8) as u16, KeyMaterial::Secret(material));
            assert_eq!(unwrap_aes_kw_key(&key, &decode_hex(wrapped)), Ok(plaintext.clone()));
        }
    }

    #[test]
    fn native_aes_kw_unwrap_refuses_length_and_integrity_failures() {
        let key = test_key("AES-KW", 128,
                           KeyMaterial::Secret(decode_hex("000102030405060708090A0B0C0D0E0F")));
        for length in [0, 8, 16, 23, 25, crate::crypto_aes_gcm::MAX_INPUT_BYTES + 16] {
            assert_eq!(unwrap_aes_kw_key(&key, &vec![0; length]).unwrap_err().name(), "OperationError");
        }
        let mut wrapped = decode_hex("1FA68B0A8112B447AEF34BD8FB5A7B829D3E862371D2CFE5");
        wrapped[0] ^= 1;
        assert_eq!(unwrap_aes_kw_key(&key, &wrapped).unwrap_err().name(), "OperationError");
        wrapped[0] ^= 1;
        wrapped[23] ^= 1;
        assert_eq!(unwrap_aes_kw_key(&key, &wrapped).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_aes_kw_unwrap_refuses_foreign_or_inconsistent_key_authority() {
        let ciphertext = decode_hex("1FA68B0A8112B447AEF34BD8FB5A7B829D3E862371D2CFE5");
        let foreign = test_key("AES-GCM", 128, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(unwrap_aes_kw_key(&foreign, &ciphertext).unwrap_err().name(), "InvalidAccessError");
        let public = test_key("AES-KW", 128, KeyMaterial::Public(vec![0; 16]));
        assert_eq!(unwrap_aes_kw_key(&public, &ciphertext).unwrap_err().name(), "InvalidAccessError");
        let invalid_length = test_key("AES-KW", 129, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(unwrap_aes_kw_key(&invalid_length, &ciphertext).unwrap_err().name(), "OperationError");
        let inconsistent = test_key("AES-KW", 256, KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(unwrap_aes_kw_key(&inconsistent, &ciphertext).unwrap_err().name(), "OperationError");
    }
}
