//! Native AES-CBC operation over authoritative CryptoKey secret material.
//! The browser binding owns WebIDL conversion, generic usage checks and result realms.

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

fn generate_aes_cbc_key_with(
    length_bits: u16, extractable: bool, usages: &[KeyUsage],
    fill: impl FnOnce(&mut [u8]) -> Result<(), String>,
) -> Result<NativeKey, GenerateError> {
    if usages.is_empty() || usages.iter().any(|usage| !matches!(usage,
        KeyUsage::Encrypt | KeyUsage::Decrypt | KeyUsage::WrapKey | KeyUsage::UnwrapKey)) {
        return Err(GenerateError::Syntax);
    }
    if !matches!(length_bits, 128 | 192 | 256) {
        return Err(GenerateError::Operation(
            "AES-CBC key length must be 128, 192 or 256 bits.".into()));
    }
    let mut bytes = vec![0; usize::from(length_bits / 8)];
    if let Err(error) = fill(&mut bytes) {
        bytes.fill(0);
        return Err(GenerateError::Operation(error));
    }
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "AES-CBC".into(), hash: None, named_curve: None, length: Some(length_bits),
    }, usages.to_vec(), KeyMaterial::Secret(bytes)))
}

/// Generate native AES-CBC secret key material from the operating-system RNG.
/// Browser generateKey owns WebIDL conversion and result realm admission.
pub(crate) fn generate_aes_cbc_key(
    length_bits: u16, extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, GenerateError> {
    generate_aes_cbc_key_with(length_bits, extractable, usages, crate::random::fill)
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

/// Import captured raw AES-CBC key bytes into genuine secret CryptoKey authority.
/// Browser format dispatch, JWK parsing and WebIDL conversion remain in the binding.
pub(crate) fn import_aes_cbc_raw_key(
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
        _ => return Err(RawImportError::Data(
            "AES-CBC raw key must have 128, 192 or 256 bits.".into())),
    };
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "AES-CBC".into(), hash: None, named_curve: None, length: Some(length),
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

/// Export the exact octets held by a native AES-CBC secret CryptoKey.
/// Common exportKey owns format support, extractability and result realm admission.
pub(crate) fn export_aes_cbc_raw_key(key: &NativeKey) -> Result<Vec<u8>, RawExportError> {
    if key.key_type() != KeyType::Secret || key.algorithm.name != "AES-CBC" {
        return Err(RawExportError::InvalidAccess);
    }
    let expected_bytes = match key.algorithm.length {
        Some(128) => 16,
        Some(192) => 24,
        Some(256) => 32,
        _ => return Err(RawExportError::Operation("AES-CBC native key length is invalid.".into())),
    };
    key.with_material(|bytes| {
        if bytes.len() != expected_bytes {
            return Err(RawExportError::Operation("AES-CBC native key material is inaccessible.".into()));
        }
        Ok(bytes.to_vec())
    })
}

/// Return a normalized AES-CBC derived-key length without inventing a default.
/// WebIDL conversion, normalization and the generic deriveKey join belong to the binding.
pub(crate) fn get_aes_cbc_key_length(length_bits: Option<u16>) -> Result<u16, GenerateError> {
    match length_bits {
        Some(length @ (128 | 192 | 256)) => Ok(length),
        _ => Err(GenerateError::Operation(
            "AES-CBC derived key length must be 128, 192 or 256 bits.".into())),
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

/// Pad captured plaintext per RFC 2315 10.3 and encrypt with NIST CBC 6.2.
/// A malformed IV is rejected before the native key is read.
pub(crate) fn encrypt_aes_cbc(
    key: &NativeKey, iv: &[u8], plaintext: &[u8],
) -> Result<Vec<u8>, EncryptError> {
    let iv: &[u8; 16] = iv.try_into().map_err(|_| EncryptError::Operation(
        "AES-CBC IV must have exactly 16 bytes.".into()))?;
    if key.key_type() != KeyType::Secret || key.algorithm.name != "AES-CBC" {
        return Err(EncryptError::InvalidAccess);
    }
    let padded = crate::x509::crypto_der::keyformat::pkcs7_padding::pad(plaintext)
        .map_err(|error| EncryptError::Operation(format!("AES-CBC padding: {error:?}")))?;
    key.with_material(|bytes| crate::crypto_aes_gcm::cbc_encrypt_aligned(
        bytes, iv, padded.as_bytes()).map_err(EncryptError::Operation))
}

/// Decrypt complete AES-CBC blocks and release plaintext only after padding is valid.
/// The captured IV and ciphertext shape are checked before native key material is read.
pub(crate) fn decrypt_aes_cbc(
    key: &NativeKey, iv: &[u8], ciphertext: &[u8],
) -> Result<Vec<u8>, EncryptError> {
    let iv: &[u8; 16] = iv.try_into().map_err(|_| EncryptError::Operation(
        "AES-CBC IV must have exactly 16 bytes.".into()))?;
    if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
        return Err(EncryptError::Operation(
            "AES-CBC ciphertext must have complete nonempty blocks.".into()));
    }
    if key.key_type() != KeyType::Secret || key.algorithm.name != "AES-CBC" {
        return Err(EncryptError::InvalidAccess);
    }
    let mut padded = key.with_material(|bytes| crate::crypto_aes_gcm::cbc_decrypt_aligned(
        bytes, iv, ciphertext).map_err(EncryptError::Operation))?;
    let plaintext = crate::x509::crypto_der::keyformat::pkcs7_padding::unpad(&padded)
        .map(|value| value.to_vec())
        .map_err(|_| EncryptError::Operation("AES-CBC padding is invalid.".into()));
    padded.fill(0);
    plaintext
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{AlgorithmMetadata, KeyMaterial, KeyUsage};

    fn key(name: &str, material: KeyMaterial) -> NativeKey {
        NativeKey::new(false, AlgorithmMetadata {
            name: name.into(), hash: None, named_curve: None, length: Some(128),
        }, vec![KeyUsage::Encrypt], material)
    }

    fn hex(source: &str) -> Vec<u8> {
        assert_eq!(source.len() % 2, 0);
        (0..source.len()).step_by(2)
            .map(|i| u8::from_str_radix(&source[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn native_aes_cbc_encrypt_matches_nist_first_block_then_full_padding() {
        let key_bytes = hex("2b7e151628aed2a6abf7158809cf4f3c");
        let iv = hex("000102030405060708090a0b0c0d0e0f");
        let plaintext = hex("6bc1bee22e409f96e93d7e117393172a");
        let native = key("AES-CBC", KeyMaterial::Secret(key_bytes.clone()));
        let ciphertext = encrypt_aes_cbc(&native, &iv, &plaintext).unwrap();
        assert_eq!(ciphertext.len(), 32);
        assert_eq!(&ciphertext[..16], hex("7649abac8119b246cee98e9b12e9197d"));
        let iv: [u8; 16] = iv.try_into().unwrap();
        let padded = crate::crypto_aes_gcm::cbc_decrypt_aligned(
            &key_bytes, &iv, &ciphertext).unwrap();
        assert_eq!(crate::x509::crypto_der::keyformat::pkcs7_padding::unpad(&padded), Ok(plaintext.as_slice()));
        assert_eq!(&padded[16..], &[16; 16]);
    }

    #[test]
    fn native_aes_cbc_encrypt_pads_empty_and_unaligned_plaintext() {
        let key_bytes = vec![0x35; 24];
        let iv = [0x71; 16];
        let native = key("AES-CBC", KeyMaterial::Secret(key_bytes.clone()));
        for plaintext in [&[][..], &b"a"[..], &b"fifteen bytes!!"[..], &b"seventeen bytes!"[..]] {
            let ciphertext = encrypt_aes_cbc(&native, &iv, plaintext).unwrap();
            assert_eq!(ciphertext.len(), (plaintext.len() / 16 + 1) * 16);
            let padded = crate::crypto_aes_gcm::cbc_decrypt_aligned(&key_bytes, &iv, &ciphertext).unwrap();
            assert_eq!(crate::x509::crypto_der::keyformat::pkcs7_padding::unpad(&padded), Ok(plaintext));
        }
    }

    #[test]
    fn native_aes_cbc_encrypt_checks_iv_before_native_key() {
        let foreign = key("AES-CTR", KeyMaterial::Secret(vec![0; 16]));
        for iv in [&[][..], &[0; 15], &[0; 17]] {
            assert_eq!(encrypt_aes_cbc(&foreign, iv, b"data").unwrap_err().name(), "OperationError");
        }
        assert_eq!(encrypt_aes_cbc(&foreign, &[0; 16], b"data").unwrap_err().name(), "InvalidAccessError");
        let public = key("AES-CBC", KeyMaterial::Public(vec![0; 16]));
        assert_eq!(encrypt_aes_cbc(&public, &[0; 16], b"data").unwrap_err().name(), "InvalidAccessError");
        let invalid = key("AES-CBC", KeyMaterial::Secret(vec![0; 15]));
        assert_eq!(encrypt_aes_cbc(&invalid, &[0; 16], b"data").unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_aes_cbc_decrypt_recovers_empty_aligned_and_unaligned_plaintext() {
        let native = key("AES-CBC", KeyMaterial::Secret(vec![0x29; 16]));
        let iv = [0x57; 16];
        for plaintext in [&[][..], &b"one"[..], &b"exactly16octets!"[..], &b"one more than sixteen"[..]] {
            let ciphertext = encrypt_aes_cbc(&native, &iv, plaintext).unwrap();
            assert_eq!(decrypt_aes_cbc(&native, &iv, &ciphertext), Ok(plaintext.to_vec()));
        }
    }

    #[test]
    fn native_aes_cbc_decrypt_checks_iv_and_ciphertext_before_key() {
        let foreign = key("AES-CTR", KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(decrypt_aes_cbc(&foreign, &[0; 15], &[]).unwrap_err().name(), "OperationError");
        for ciphertext in [&[][..], &[0; 1], &[0; 17]] {
            assert_eq!(decrypt_aes_cbc(&foreign, &[0; 16], ciphertext).unwrap_err().name(), "OperationError");
        }
        assert_eq!(decrypt_aes_cbc(&foreign, &[0; 16], &[0; 16]).unwrap_err().name(), "InvalidAccessError");
        let public = key("AES-CBC", KeyMaterial::Public(vec![0; 16]));
        assert_eq!(decrypt_aes_cbc(&public, &[0; 16], &[0; 16]).unwrap_err().name(), "InvalidAccessError");
    }

    #[test]
    fn native_aes_cbc_decrypt_refuses_bad_padding_without_plaintext() {
        let key_bytes = vec![0x83; 16];
        let native = key("AES-CBC", KeyMaterial::Secret(key_bytes.clone()));
        let iv = [0x17; 16];
        for mut padded in [[0u8; 16], [17u8; 16], [4u8; 16]] {
            if padded[15] == 4 { padded[14] = 3; }
            let ciphertext = crate::crypto_aes_gcm::cbc_encrypt_aligned(&key_bytes, &iv, &padded).unwrap();
            assert_eq!(decrypt_aes_cbc(&native, &iv, &ciphertext).unwrap_err().name(), "OperationError");
        }
    }

    #[test]
    fn native_aes_cbc_generation_makes_secret_keys_for_each_width() {
        let iv = [0x27; 16];
        for length in [128, 192, 256] {
            let generated = generate_aes_cbc_key(length, false,
                &[KeyUsage::Encrypt, KeyUsage::Decrypt]).unwrap();
            assert_eq!(generated.key_type(), KeyType::Secret);
            assert!(!generated.extractable());
            assert_eq!(generated.algorithm_view().name, "AES-CBC");
            assert_eq!(generated.algorithm_view().length, Some(length));
            assert_eq!(generated.usages_view(), vec![KeyUsage::Encrypt, KeyUsage::Decrypt]);
            let material = generated.with_material(|bytes| bytes.to_vec());
            assert_eq!(material.len(), usize::from(length / 8));
            assert_ne!(material, vec![0; material.len()]);
            let plaintext = b"generated AES-CBC key";
            let ciphertext = encrypt_aes_cbc(&generated, &iv, plaintext).unwrap();
            assert_eq!(decrypt_aes_cbc(&generated, &iv, &ciphertext), Ok(plaintext.to_vec()));
        }
    }

    #[test]
    fn native_aes_cbc_generation_checks_usages_length_and_random_failure() {
        assert_eq!(generate_aes_cbc_key(7, true, &[KeyUsage::Sign]).err().unwrap().name(), "SyntaxError");
        assert_eq!(generate_aes_cbc_key(128, true, &[]).err().unwrap().name(), "SyntaxError");
        assert_eq!(generate_aes_cbc_key(7, true, &[KeyUsage::Encrypt]).err().unwrap().name(), "OperationError");
        assert_eq!(generate_aes_cbc_key(129, true, &[KeyUsage::Decrypt]).err().unwrap().name(), "OperationError");
        let failed = generate_aes_cbc_key_with(256, true, &[KeyUsage::WrapKey], |bytes| {
            bytes.fill(0xa5);
            Err("injected OS random failure".into())
        });
        assert!(matches!(failed, Err(GenerateError::Operation(message)) if message == "injected OS random failure"));
        let generated = generate_aes_cbc_key(192, true,
            &[KeyUsage::WrapKey, KeyUsage::UnwrapKey]).unwrap();
        assert!(generated.extractable());
        assert_eq!(generated.usages_view(), vec![KeyUsage::WrapKey, KeyUsage::UnwrapKey]);
    }

    #[test]
    fn native_aes_cbc_raw_import_preserves_mode_results() {
        let generated = generate_aes_cbc_key(256, false, &[KeyUsage::Encrypt]).unwrap();
        let captured = generated.with_material(|bytes| bytes.to_vec());
        let imported = import_aes_cbc_raw_key(&captured, true,
            &[KeyUsage::Encrypt, KeyUsage::Decrypt]).unwrap();
        assert_eq!(imported.key_type(), KeyType::Secret);
        assert!(imported.extractable());
        assert_eq!(imported.algorithm_view().name, "AES-CBC");
        assert_eq!(imported.algorithm_view().length, Some(256));
        assert_eq!(imported.usages_view(), vec![KeyUsage::Encrypt, KeyUsage::Decrypt]);
        assert_eq!(imported.with_material(|bytes| bytes.to_vec()), captured);
        let iv = [0x57; 16];
        let plaintext = b"captured AES-CBC secret";
        let expected = encrypt_aes_cbc(&generated, &iv, plaintext).unwrap();
        assert_eq!(encrypt_aes_cbc(&imported, &iv, plaintext), Ok(expected.clone()));
        assert_eq!(decrypt_aes_cbc(&imported, &iv, &expected), Ok(plaintext.to_vec()));
    }

    #[test]
    fn native_aes_cbc_raw_import_checks_usages_before_width() {
        assert_eq!(import_aes_cbc_raw_key(&[], false, &[KeyUsage::Sign])
            .err().unwrap().name(), "SyntaxError");
        assert_eq!(import_aes_cbc_raw_key(&[], false, &[])
            .err().unwrap().name(), "DataError");
        assert!(import_aes_cbc_raw_key(&[0; 16], false, &[])
            .unwrap().usages_view().is_empty());
        for width in [0, 15, 17, 31, 33] {
            assert_eq!(import_aes_cbc_raw_key(&vec![0; width], false, &[KeyUsage::Encrypt])
                .err().unwrap().name(), "DataError");
        }
        for (width, length) in [(16, 128), (24, 192), (32, 256)] {
            let imported = import_aes_cbc_raw_key(&vec![0x35; width], false,
                &[KeyUsage::Decrypt]).unwrap();
            assert_eq!(imported.algorithm_view().length, Some(length));
            assert_eq!(imported.with_material(|bytes| bytes.to_vec()), vec![0x35; width]);
        }
    }

    #[test]
    fn native_aes_cbc_raw_export_preserves_actual_material_at_each_width() {
        for width in [16, 24, 32] {
            let bytes: Vec<u8> = (0..width).map(|i| (i * 7) as u8).collect();
            let key = import_aes_cbc_raw_key(&bytes, true, &[KeyUsage::Encrypt]).unwrap();
            let mut public_view = key.algorithm_view();
            public_view.name = "AES-GCM".into();
            public_view.length = Some(128);
            assert_eq!(export_aes_cbc_raw_key(&key), Ok(bytes.clone()));
            let reimported = import_aes_cbc_raw_key(&export_aes_cbc_raw_key(&key).unwrap(),
                false, &[KeyUsage::Decrypt]).unwrap();
            assert_eq!(reimported.with_material(|material| material.to_vec()), bytes);
        }
    }

    #[test]
    fn native_aes_cbc_raw_export_refuses_foreign_or_invalid_authority() {
        let foreign = key("AES-GCM", KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_cbc_raw_key(&foreign).unwrap_err().name(), "InvalidAccessError");
        let public = key("AES-CBC", KeyMaterial::Public(vec![0; 16]));
        assert_eq!(export_aes_cbc_raw_key(&public).unwrap_err().name(), "InvalidAccessError");
        let invalid_length = NativeKey::new(true, AlgorithmMetadata {
            name: "AES-CBC".into(), hash: None, named_curve: None, length: Some(129),
        }, vec![], KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_cbc_raw_key(&invalid_length).unwrap_err().name(), "OperationError");
        let inconsistent = NativeKey::new(true, AlgorithmMetadata {
            name: "AES-CBC".into(), hash: None, named_curve: None, length: Some(256),
        }, vec![], KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_cbc_raw_key(&inconsistent).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_aes_cbc_get_key_length_returns_exact_selected_width() {
        for length in [128, 192, 256] {
            assert_eq!(get_aes_cbc_key_length(Some(length)), Ok(length));
        }
    }

    #[test]
    fn native_aes_cbc_get_key_length_refuses_missing_and_other_widths() {
        assert_eq!(get_aes_cbc_key_length(None).unwrap_err().name(), "OperationError");
        for length in [0, 1, 127, 129, 191, 193, 255, 257, u16::MAX] {
            assert_eq!(get_aes_cbc_key_length(Some(length)).unwrap_err().name(), "OperationError");
        }
    }
}
