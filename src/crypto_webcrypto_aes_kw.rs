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
