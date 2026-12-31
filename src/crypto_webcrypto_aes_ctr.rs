//! Native AES-CTR operations using authoritative CryptoKey material.
//! Browser binding owns WebIDL conversion, generic usage admission and result realms.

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

fn generate_aes_ctr_key_with(
    length_bits: u16, extractable: bool, usages: &[KeyUsage],
    fill: impl FnOnce(&mut [u8]) -> Result<(), String>,
) -> Result<NativeKey, GenerateError> {
    if usages.is_empty() || usages.iter().any(|usage| !matches!(usage,
        KeyUsage::Encrypt | KeyUsage::Decrypt | KeyUsage::WrapKey | KeyUsage::UnwrapKey)) {
        return Err(GenerateError::Syntax);
    }
    if !matches!(length_bits, 128 | 192 | 256) {
        return Err(GenerateError::Operation("AES-CTR key length must be 128, 192 or 256 bits.".into()));
    }
    let mut bytes = vec![0; usize::from(length_bits / 8)];
    if let Err(error) = fill(&mut bytes) {
        bytes.fill(0);
        return Err(GenerateError::Operation(error));
    }
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "AES-CTR".into(), hash: None, named_curve: None, length: Some(length_bits),
    }, usages.to_vec(), KeyMaterial::Secret(bytes)))
}

/// Generate an actual native AES-CTR key from the operating-system random source.
/// Browser generateKey owns WebIDL conversion and result realm admission.
pub(crate) fn generate_aes_ctr_key(
    length_bits: u16, extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, GenerateError> {
    generate_aes_ctr_key_with(length_bits, extractable, usages, crate::random::fill)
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

/// Import captured raw AES-CTR key bytes into genuine secret CryptoKey authority.
/// Browser format dispatch, JWK parsing and WebIDL conversion remain in the binding.
pub(crate) fn import_aes_ctr_raw_key(
    key_data: &[u8], extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, RawImportError> {
    if usages.iter().any(|usage| !matches!(usage,
        KeyUsage::Encrypt | KeyUsage::Decrypt | KeyUsage::WrapKey | KeyUsage::UnwrapKey)) {
        return Err(RawImportError::Syntax);
    }
    let length = match key_data.len() {
        16 => 128,
        24 => 192,
        32 => 256,
        _ => return Err(RawImportError::Data("AES-CTR raw key must have 128, 192 or 256 bits.".into())),
    };
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "AES-CTR".into(), hash: None, named_curve: None, length: Some(length),
    }, usages.to_vec(), KeyMaterial::Secret(key_data.to_vec())))
}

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

/// Export the exact octets held by a native AES-CTR secret CryptoKey.
/// Common exportKey owns format support, extractability and result realm admission.
pub(crate) fn export_aes_ctr_raw_key(key: &NativeKey) -> Result<Vec<u8>, RawExportError> {
    if key.key_type() != KeyType::Secret || key.algorithm.name != "AES-CTR" {
        return Err(RawExportError::InvalidAccess);
    }
    let expected_bytes = match key.algorithm.length {
        Some(128) => 16,
        Some(192) => 24,
        Some(256) => 32,
        _ => return Err(RawExportError::Operation("AES-CTR native key length is invalid.".into())),
    };
    key.with_material(|bytes| {
        if bytes.len() != expected_bytes {
            return Err(RawExportError::Operation("AES-CTR native key material is inaccessible.".into()));
        }
        Ok(bytes.to_vec())
    })
}

/// Return a normalized AES-CTR derived-key length without inventing a default.
/// WebIDL conversion, normalization and the generic deriveKey join belong to the binding.
pub(crate) fn get_aes_ctr_key_length(length_bits: Option<u16>) -> Result<u16, GenerateError> {
    match length_bits {
        Some(length @ (128 | 192 | 256)) => Ok(length),
        _ => Err(GenerateError::Operation(
            "AES-CTR derived key length must be 128, 192 or 256 bits.".into())),
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum EncryptError {
    InvalidAccess,
    Operation(String),
}

impl EncryptError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::InvalidAccess => "InvalidAccessError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Encrypt captured bytes with the native AES-CTR key and supplied initial counter.
/// The operation-specific parameter order precedes access to native key material.
pub(crate) fn encrypt_aes_ctr(
    key: &NativeKey, counter: &[u8], counter_bits: usize, plaintext: &[u8],
) -> Result<Vec<u8>, EncryptError> {
    let initial: &[u8; 16] = counter.try_into().map_err(|_| EncryptError::Operation(
        "AES-CTR counter must have exactly 16 bytes.".into()))?;
    if !(1..=128).contains(&counter_bits) {
        return Err(EncryptError::Operation(
            "AES-CTR counter length must be between 1 and 128 bits.".into()));
    }
    if key.key_type() != KeyType::Secret || key.algorithm_view().name != "AES-CTR" {
        return Err(EncryptError::InvalidAccess);
    }
    key.with_material(|bytes| crate::crypto_aes_gcm::ctr_xor_selected(
        bytes, initial, counter_bits, plaintext).map_err(EncryptError::Operation))
}

/// Decrypt captured AES-CTR ciphertext with the supplied initial counter.
/// CTR decryption applies the same counter-mode XOR as encryption.
pub(crate) fn decrypt_aes_ctr(
    key: &NativeKey, counter: &[u8], counter_bits: usize, ciphertext: &[u8],
) -> Result<Vec<u8>, EncryptError> {
    encrypt_aes_ctr(key, counter, counter_bits, ciphertext)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{AlgorithmMetadata, KeyMaterial, KeyUsage};

    fn key(name: &str, material: KeyMaterial) -> NativeKey {
        NativeKey::new(false, AlgorithmMetadata {
            name: name.into(), hash: None, named_curve: None, length: None,
        }, vec![KeyUsage::Encrypt], material)
    }

    fn hex(source: &str) -> Vec<u8> {
        assert_eq!(source.len() % 2, 0);
        (0..source.len()).step_by(2).map(|i| u8::from_str_radix(&source[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn native_aes_ctr_encrypt_matches_nist_vector_and_partial_block() {
        let native = key("AES-CTR", KeyMaterial::Secret(hex("2b7e151628aed2a6abf7158809cf4f3c")));
        let counter = hex("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff");
        let plaintext = hex(concat!(
            "6bc1bee22e409f96e93d7e117393172a",
            "ae2d8a571e03ac9c9eb76fac45af8e51"));
        let expected = hex(concat!(
            "874d6191b620e3261bef6864990db6ce",
            "9806f66b7970fdff8617187bb9fffdff"));
        assert_eq!(encrypt_aes_ctr(&native, &counter, 32, &plaintext), Ok(expected.clone()));
        assert_eq!(encrypt_aes_ctr(&native, &counter, 32, &plaintext[..19]), Ok(expected[..19].to_vec()));
        assert_eq!(encrypt_aes_ctr(&native, &counter, 128, &plaintext), Ok(expected));
    }

    #[test]
    fn native_aes_ctr_encrypt_checks_counter_then_length_then_key() {
        let wrong = key("AES-GCM", KeyMaterial::Secret(vec![0; 16]));
        let short = encrypt_aes_ctr(&wrong, &[0; 15], 0, &[]).unwrap_err();
        assert_eq!(short.name(), "OperationError");
        assert!(matches!(short, EncryptError::Operation(message) if message.contains("16 bytes")));
        let zero = encrypt_aes_ctr(&wrong, &[0; 16], 0, &[]).unwrap_err();
        assert!(matches!(zero, EncryptError::Operation(message) if message.contains("between 1 and 128")));
        assert_eq!(encrypt_aes_ctr(&wrong, &[0; 16], 1, &[]).unwrap_err().name(), "InvalidAccessError");
        let public = key("AES-CTR", KeyMaterial::Public(vec![0; 16]));
        assert_eq!(encrypt_aes_ctr(&public, &[0; 16], 1, &[]).unwrap_err().name(), "InvalidAccessError");
        let invalid = key("AES-CTR", KeyMaterial::Secret(vec![0; 15]));
        assert_eq!(encrypt_aes_ctr(&invalid, &[0; 16], 1, &[1]).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_aes_ctr_decrypt_recovers_nist_plaintext_and_partial_block() {
        let native = key("AES-CTR", KeyMaterial::Secret(hex("2b7e151628aed2a6abf7158809cf4f3c")));
        let counter = hex("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff");
        let ciphertext = hex(concat!(
            "874d6191b620e3261bef6864990db6ce",
            "9806f66b7970fdff8617187bb9fffdff"));
        let expected = hex(concat!(
            "6bc1bee22e409f96e93d7e117393172a",
            "ae2d8a571e03ac9c9eb76fac45af8e51"));
        assert_eq!(decrypt_aes_ctr(&native, &counter, 32, &ciphertext), Ok(expected.clone()));
        assert_eq!(decrypt_aes_ctr(&native, &counter, 32, &ciphertext[..19]), Ok(expected[..19].to_vec()));
        assert_eq!(decrypt_aes_ctr(&native, &counter, 128, &ciphertext), Ok(expected));
    }

    #[test]
    fn native_aes_ctr_decrypt_checks_counter_then_length_then_key() {
        let wrong = key("AES-GCM", KeyMaterial::Secret(vec![0; 16]));
        let short = decrypt_aes_ctr(&wrong, &[0; 15], 0, &[]).unwrap_err();
        assert!(matches!(short, EncryptError::Operation(message) if message.contains("16 bytes")));
        let zero = decrypt_aes_ctr(&wrong, &[0; 16], 0, &[]).unwrap_err();
        assert!(matches!(zero, EncryptError::Operation(message) if message.contains("between 1 and 128")));
        assert_eq!(decrypt_aes_ctr(&wrong, &[0; 16], 1, &[]).unwrap_err().name(), "InvalidAccessError");
        let public = key("AES-CTR", KeyMaterial::Public(vec![0; 16]));
        assert_eq!(decrypt_aes_ctr(&public, &[0; 16], 1, &[]).unwrap_err().name(), "InvalidAccessError");
    }

    #[test]
    fn native_aes_ctr_generation_makes_secret_keys_for_each_width() {
        let counter = [0u8; 16];
        let mut previous = None;
        for length in [128, 192, 256] {
            let key = generate_aes_ctr_key(length, false, &[KeyUsage::Encrypt, KeyUsage::Decrypt]).unwrap();
            assert_eq!(key.key_type(), KeyType::Secret);
            assert!(!key.extractable());
            assert_eq!(key.algorithm_view().name, "AES-CTR");
            assert_eq!(key.algorithm_view().length, Some(length));
            assert_eq!(key.usages_view(), vec![KeyUsage::Encrypt, KeyUsage::Decrypt]);
            let material = key.with_material(|bytes| bytes.to_vec());
            assert_eq!(material.len(), usize::from(length / 8));
            assert_ne!(material, vec![0; material.len()]);
            if let Some(last) = previous.replace(material.clone()) {
                assert_ne!(last, material);
            }
            let plaintext = b"AES-CTR generated key";
            let ciphertext = encrypt_aes_ctr(&key, &counter, 32, plaintext).unwrap();
            assert_ne!(ciphertext.as_slice(), plaintext);
            assert_eq!(decrypt_aes_ctr(&key, &counter, 32, &ciphertext), Ok(plaintext.to_vec()));
        }
    }

    #[test]
    fn native_aes_ctr_generation_checks_usages_length_and_random_failure() {
        assert_eq!(generate_aes_ctr_key(7, true, &[KeyUsage::Sign]).err().unwrap().name(), "SyntaxError");
        assert_eq!(generate_aes_ctr_key(128, true, &[]).err().unwrap().name(), "SyntaxError");
        assert_eq!(generate_aes_ctr_key(7, true, &[KeyUsage::Encrypt]).err().unwrap().name(), "OperationError");
        assert_eq!(generate_aes_ctr_key(129, true, &[KeyUsage::Decrypt]).err().unwrap().name(), "OperationError");
        let failed = generate_aes_ctr_key_with(256, true, &[KeyUsage::WrapKey], |bytes| {
            bytes.fill(0xa5);
            Err("injected OS random failure".into())
        });
        assert!(matches!(failed, Err(GenerateError::Operation(message)) if message == "injected OS random failure"));
        let key = generate_aes_ctr_key(192, true, &[KeyUsage::WrapKey, KeyUsage::UnwrapKey]).unwrap();
        assert!(key.extractable());
        assert_eq!(key.usages_view(), vec![KeyUsage::WrapKey, KeyUsage::UnwrapKey]);
    }

    #[test]
    fn native_aes_ctr_raw_import_preserves_generated_key_operation() {
        let generated = generate_aes_ctr_key(256, false, &[KeyUsage::Encrypt]).unwrap();
        let captured = generated.with_material(|bytes| bytes.to_vec());
        let imported = import_aes_ctr_raw_key(&captured, true,
            &[KeyUsage::Encrypt, KeyUsage::Decrypt]).unwrap();
        assert_eq!(imported.key_type(), KeyType::Secret);
        assert!(imported.extractable());
        assert_eq!(imported.algorithm_view().name, "AES-CTR");
        assert_eq!(imported.algorithm_view().length, Some(256));
        assert_eq!(imported.usages_view(), vec![KeyUsage::Encrypt, KeyUsage::Decrypt]);
        assert_eq!(imported.with_material(|bytes| bytes.to_vec()), captured);
        let counter = [0x42; 16];
        let message = b"captured raw secret key";
        let expected = encrypt_aes_ctr(&generated, &counter, 32, message).unwrap();
        assert_eq!(encrypt_aes_ctr(&imported, &counter, 32, message), Ok(expected.clone()));
        assert_eq!(decrypt_aes_ctr(&imported, &counter, 32, &expected), Ok(message.to_vec()));
    }

    #[test]
    fn native_aes_ctr_raw_import_checks_usages_before_key_width() {
        assert_eq!(import_aes_ctr_raw_key(&[], false, &[KeyUsage::Sign])
            .err().unwrap().name(), "SyntaxError");
        assert_eq!(import_aes_ctr_raw_key(&[], false, &[])
            .err().unwrap().name(), "DataError");
        assert!(import_aes_ctr_raw_key(&[0; 16], false, &[])
            .unwrap().usages_view().is_empty());
        for width in [0, 15, 17, 31, 33] {
            assert_eq!(import_aes_ctr_raw_key(&vec![0; width], false, &[KeyUsage::Encrypt])
                .err().unwrap().name(), "DataError");
        }
        for (width, length) in [(16, 128), (24, 192), (32, 256)] {
            let imported = import_aes_ctr_raw_key(&vec![0x35; width], false,
                &[KeyUsage::Decrypt]).unwrap();
            assert_eq!(imported.algorithm_view().length, Some(length));
            assert_eq!(imported.with_material(|bytes| bytes.to_vec()), vec![0x35; width]);
        }
    }

    #[test]
    fn native_aes_ctr_raw_export_preserves_actual_material_at_each_width() {
        for width in [16, 24, 32] {
            let bytes: Vec<u8> = (0..width).map(|i| (i * 7) as u8).collect();
            let key = import_aes_ctr_raw_key(&bytes, true, &[KeyUsage::Encrypt]).unwrap();
            let mut public_view = key.algorithm_view();
            public_view.name = "AES-GCM".into();
            public_view.length = Some(128);
            assert_eq!(export_aes_ctr_raw_key(&key), Ok(bytes.clone()));
            let reimported = import_aes_ctr_raw_key(&export_aes_ctr_raw_key(&key).unwrap(),
                false, &[KeyUsage::Decrypt]).unwrap();
            assert_eq!(reimported.with_material(|material| material.to_vec()), bytes);
        }
    }

    #[test]
    fn native_aes_ctr_raw_export_refuses_foreign_or_invalid_authority() {
        let foreign = key("AES-GCM", KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_ctr_raw_key(&foreign).unwrap_err().name(), "InvalidAccessError");
        let public = key("AES-CTR", KeyMaterial::Public(vec![0; 16]));
        assert_eq!(export_aes_ctr_raw_key(&public).unwrap_err().name(), "InvalidAccessError");
        let invalid_length = key("AES-CTR", KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_ctr_raw_key(&invalid_length).unwrap_err().name(), "OperationError");
        let inconsistent = NativeKey::new(true, AlgorithmMetadata {
            name: "AES-CTR".into(), hash: None, named_curve: None, length: Some(256),
        }, vec![], KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_ctr_raw_key(&inconsistent).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_aes_ctr_get_key_length_returns_exact_selected_width() {
        for length in [128, 192, 256] {
            assert_eq!(get_aes_ctr_key_length(Some(length)), Ok(length));
        }
    }

    #[test]
    fn native_aes_ctr_get_key_length_refuses_missing_and_other_widths() {
        assert_eq!(get_aes_ctr_key_length(None).unwrap_err().name(), "OperationError");
        for length in [0, 1, 127, 129, 191, 193, 255, 257, u16::MAX] {
            assert_eq!(get_aes_ctr_key_length(Some(length)).unwrap_err().name(), "OperationError");
        }
    }
}
