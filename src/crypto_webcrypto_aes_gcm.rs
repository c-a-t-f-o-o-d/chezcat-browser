//! Native AES-GCM WebCrypto operation over authoritative CryptoKey material.
//! The binding owns BufferSource capture, WebIDL conversion, generic usage and realms.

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

fn generate_aes_gcm_key_with(
    length_bits: u16, extractable: bool, usages: &[KeyUsage],
    fill: impl FnOnce(&mut [u8]) -> Result<(), String>,
) -> Result<NativeKey, GenerateError> {
    if usages.is_empty() || usages.iter().any(|usage| !matches!(usage,
        KeyUsage::Encrypt | KeyUsage::Decrypt | KeyUsage::WrapKey | KeyUsage::UnwrapKey)) {
        return Err(GenerateError::Syntax);
    }
    if !matches!(length_bits, 128 | 192 | 256) {
        return Err(GenerateError::Operation(
            "AES-GCM key length must be 128, 192 or 256 bits.".into()));
    }
    let mut bytes = vec![0; usize::from(length_bits / 8)];
    if let Err(error) = fill(&mut bytes) {
        bytes.fill(0);
        return Err(GenerateError::Operation(error));
    }
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "AES-GCM".into(), hash: None, named_curve: None, length: Some(length_bits),
    }, usages.to_vec(), KeyMaterial::Secret(bytes)))
}

/// Generate native AES-GCM secret key material from the operating-system RNG.
/// Browser generateKey owns WebIDL conversion and result realm admission.
pub(crate) fn generate_aes_gcm_key(
    length_bits: u16, extractable: bool, usages: &[KeyUsage],
) -> Result<NativeKey, GenerateError> {
    generate_aes_gcm_key_with(length_bits, extractable, usages, crate::random::fill)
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

/// Import captured raw AES-GCM key bytes into genuine secret CryptoKey authority.
/// Browser format dispatch, JWK parsing and WebIDL conversion remain in the binding.
pub(crate) fn import_aes_gcm_raw_key(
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
            "AES-GCM raw key must have 128, 192 or 256 bits.".into())),
    };
    Ok(NativeKey::new(extractable, AlgorithmMetadata {
        name: "AES-GCM".into(), hash: None, named_curve: None, length: Some(length),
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

/// Export the exact octets held by a native AES-GCM secret CryptoKey.
/// Common exportKey owns format support, extractability and result realm admission.
pub(crate) fn export_aes_gcm_raw_key(key: &NativeKey) -> Result<Vec<u8>, RawExportError> {
    if key.key_type() != KeyType::Secret || key.algorithm.name != "AES-GCM" {
        return Err(RawExportError::InvalidAccess);
    }
    let expected_bytes = match key.algorithm.length {
        Some(128) => 16,
        Some(192) => 24,
        Some(256) => 32,
        _ => return Err(RawExportError::Operation("AES-GCM native key length is invalid.".into())),
    };
    key.with_material(|bytes| {
        if bytes.len() != expected_bytes {
            return Err(RawExportError::Operation("AES-GCM native key material is inaccessible.".into()));
        }
        Ok(bytes.to_vec())
    })
}

/// Return a normalized AES-GCM derived-key length without inventing a default.
/// WebIDL conversion, normalization and the generic deriveKey join belong to the binding.
pub(crate) fn get_aes_gcm_key_length(length_bits: Option<u16>) -> Result<u16, GenerateError> {
    match length_bits {
        Some(length @ (128 | 192 | 256)) => Ok(length),
        _ => Err(GenerateError::Operation(
            "AES-GCM derived key length must be 128, 192 or 256 bits.".into())),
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

const MAX_PLAINTEXT_BYTES: u128 = (1u128 << 39) - 256;

// Lengths are checked in the selected WebCrypto operation order. u128 also
// permits testing the normative bounds without allocating huge buffers.
fn check_parameters(
    plaintext_bytes: u128, iv_bytes: u128, additional_bytes: Option<u128>,
    tag_length_bits: Option<u8>,
) -> Result<usize, EncryptError> {
    if plaintext_bytes > MAX_PLAINTEXT_BYTES {
        return Err(EncryptError::Operation("AES-GCM plaintext exceeds 2^39 - 256 bytes.".into()));
    }
    if iv_bytes > u128::from(u64::MAX) {
        return Err(EncryptError::Operation("AES-GCM IV exceeds 2^64 - 1 bytes.".into()));
    }
    if additional_bytes.is_some_and(|length| length > u128::from(u64::MAX)) {
        return Err(EncryptError::Operation("AES-GCM additional data exceeds 2^64 - 1 bytes.".into()));
    }
    let tag_bits = tag_length_bits.unwrap_or(128);
    if !matches!(tag_bits, 32 | 64 | 96 | 104 | 112 | 120 | 128) {
        return Err(EncryptError::Operation("AES-GCM tag length is unsupported.".into()));
    }
    Ok(usize::from(tag_bits / 8))
}

/// Encrypt captured plaintext and append the selected authentication tag.
/// The original primitive currently limits IVs to 1..=64 bytes and text/AAD
/// to 1 MiB; these additional native resource limits remain for integration.
pub(crate) fn encrypt_aes_gcm(
    key: &NativeKey, iv: &[u8], additional_data: Option<&[u8]>,
    tag_length_bits: Option<u8>, plaintext: &[u8],
) -> Result<Vec<u8>, EncryptError> {
    let tag_bytes = check_parameters(
        plaintext.len() as u128, iv.len() as u128,
        additional_data.map(|data| data.len() as u128), tag_length_bits,
    )?;
    if key.key_type() != KeyType::Secret || key.algorithm.name != "AES-GCM" {
        return Err(EncryptError::InvalidAccess);
    }
    let aad = additional_data.unwrap_or(&[]);
    key.with_material(|bytes| {
        let expected = match key.algorithm.length {
            Some(128) => 16, Some(192) => 24, Some(256) => 32,
            _ => return Err(EncryptError::Operation("AES-GCM native key length is invalid.".into())),
        };
        if bytes.len() != expected {
            return Err(EncryptError::Operation("AES-GCM native key material is inconsistent.".into()));
        }
        crate::crypto_aes_gcm::seal_with_iv(bytes, iv, aad, plaintext, tag_bytes)
            .map_err(EncryptError::Operation)
    })
}

// Decryption checks the selected tag and truncated ciphertext before IV and
// additional-data lengths. The caller supplies normalized WebIDL values.
fn check_decrypt_parameters(
    ciphertext_bytes: u128, iv_bytes: u128, additional_bytes: Option<u128>,
    tag_length_bits: Option<u8>,
) -> Result<usize, EncryptError> {
    let tag_bits = tag_length_bits.unwrap_or(128);
    if !matches!(tag_bits, 32 | 64 | 96 | 104 | 112 | 120 | 128) {
        return Err(EncryptError::Operation("AES-GCM tag length is unsupported.".into()));
    }
    if ciphertext_bytes < u128::from(tag_bits / 8) {
        return Err(EncryptError::Operation("AES-GCM ciphertext is shorter than its tag.".into()));
    }
    if iv_bytes > u128::from(u64::MAX) {
        return Err(EncryptError::Operation("AES-GCM IV exceeds 2^64 - 1 bytes.".into()));
    }
    if additional_bytes.is_some_and(|length| length > u128::from(u64::MAX)) {
        return Err(EncryptError::Operation("AES-GCM additional data exceeds 2^64 - 1 bytes.".into()));
    }
    Ok(usize::from(tag_bits / 8))
}

/// Authenticate the supplied tag before computing or exposing plaintext.
/// The original primitive retains its narrower native IV and resource limits.
pub(crate) fn decrypt_aes_gcm(
    key: &NativeKey, iv: &[u8], additional_data: Option<&[u8]>,
    tag_length_bits: Option<u8>, ciphertext_with_tag: &[u8],
) -> Result<Vec<u8>, EncryptError> {
    let tag_bytes = check_decrypt_parameters(
        ciphertext_with_tag.len() as u128, iv.len() as u128,
        additional_data.map(|data| data.len() as u128), tag_length_bits,
    )?;
    if key.key_type() != KeyType::Secret || key.algorithm.name != "AES-GCM" {
        return Err(EncryptError::InvalidAccess);
    }
    let aad = additional_data.unwrap_or(&[]);
    key.with_material(|bytes| {
        let expected = match key.algorithm.length {
            Some(128) => 16, Some(192) => 24, Some(256) => 32,
            _ => return Err(EncryptError::Operation("AES-GCM native key length is invalid.".into())),
        };
        if bytes.len() != expected {
            return Err(EncryptError::Operation("AES-GCM native key material is inconsistent.".into()));
        }
        crate::crypto_aes_gcm::open_with_iv(bytes, iv, aad, ciphertext_with_tag, tag_bytes)
            .map_err(EncryptError::Operation)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str, bytes: Vec<u8>) -> NativeKey {
        NativeKey::new(true, AlgorithmMetadata {
            name: name.into(), hash: None, named_curve: None,
            length: Some((bytes.len() * 8) as u16),
        }, vec![KeyUsage::Encrypt], KeyMaterial::Secret(bytes))
    }

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn native_aes_gcm_encrypt_matches_published_empty_nist_case() {
        let native = key("AES-GCM", vec![0; 16]);
        assert_eq!(encrypt_aes_gcm(&native, &[0; 12], None, None, b""),
                   Ok(hex("58e2fccefa7e3061367f1d57a4e7455a")));
        let mut expected = hex("0388dace60b6a392f328c2b971b2fe78");
        expected.extend_from_slice(&hex("ab6e47d42cec13bdf53a67b21257bddf"));
        assert_eq!(encrypt_aes_gcm(&native, &[0; 12], None, Some(128), &[0; 16]), Ok(expected));
    }

    #[test]
    fn native_aes_gcm_encrypt_uses_aad_and_selected_tag_prefixes() {
        let native = key("AES-GCM", vec![0x51; 24]);
        let iv = [0x41; 12];
        let full = encrypt_aes_gcm(&native, &iv, Some(b"header"), None, b"private note").unwrap();
        assert_ne!(full, encrypt_aes_gcm(&native, &iv, None, None, b"private note").unwrap());
        for bits in [32, 64, 96, 104, 112, 120, 128] {
            let value = encrypt_aes_gcm(&native, &iv, Some(b"header"), Some(bits), b"private note").unwrap();
            assert_eq!(value, full[..b"private note".len() + usize::from(bits / 8)]);
        }
    }

    #[test]
    fn native_aes_gcm_encrypt_checks_parameters_before_native_key() {
        let foreign = key("AES-CBC", vec![0; 16]);
        for bits in [0, 1, 8, 31, 33, 95, 97, 127, 129, u8::MAX] {
            assert_eq!(encrypt_aes_gcm(&foreign, &[0; 12], None, Some(bits), b"")
                       .unwrap_err().name(), "OperationError");
        }
        assert_eq!(encrypt_aes_gcm(&foreign, &[0; 12], None, None, b"")
                   .unwrap_err().name(), "InvalidAccessError");
        assert!(matches!(check_parameters(MAX_PLAINTEXT_BYTES + 1, u128::MAX, None, Some(0)),
                         Err(EncryptError::Operation(message)) if message.contains("plaintext")));
        assert!(matches!(check_parameters(0, u128::MAX, Some(u128::MAX), Some(0)),
                         Err(EncryptError::Operation(message)) if message.contains("IV")));
        assert!(matches!(check_parameters(0, 12, Some(u128::MAX), Some(0)),
                         Err(EncryptError::Operation(message)) if message.contains("additional")));
    }

    #[test]
    fn native_aes_gcm_decrypt_authenticates_all_selected_tags() {
        let iv = [0x31; 12];
        for width in [16, 24, 32] {
            let native = key("AES-GCM", vec![0x71; width]);
            for bits in [32, 64, 96, 104, 112, 120, 128] {
                let ciphertext = encrypt_aes_gcm(&native, &iv, Some(b"header"),
                    Some(bits), b"private note").unwrap();
                assert_eq!(decrypt_aes_gcm(&native, &iv, Some(b"header"),
                    Some(bits), &ciphertext), Ok(b"private note".to_vec()));
            }
            let empty = encrypt_aes_gcm(&native, &iv, None, None, b"").unwrap();
            assert_eq!(decrypt_aes_gcm(&native, &iv, None, None, &empty), Ok(vec![]));
        }
    }

    #[test]
    fn native_aes_gcm_decrypt_never_returns_unauthenticated_plaintext() {
        let native = key("AES-GCM", vec![0x41; 16]);
        let iv = [0x57; 12];
        let ciphertext = encrypt_aes_gcm(&native, &iv, Some(b"header"),
            Some(128), b"private note").unwrap();
        for index in [0, ciphertext.len() - 1] {
            let mut changed = ciphertext.clone();
            changed[index] ^= 1;
            assert_eq!(decrypt_aes_gcm(&native, &iv, Some(b"header"),
                Some(128), &changed).unwrap_err().name(), "OperationError");
        }
        assert_eq!(decrypt_aes_gcm(&native, &iv, Some(b"wrong"),
            Some(128), &ciphertext).unwrap_err().name(), "OperationError");
        assert_eq!(decrypt_aes_gcm(&native, &iv, Some(b"header"),
            Some(128), &ciphertext[..15]).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_aes_gcm_decrypt_checks_tag_and_shape_before_key() {
        let foreign = key("AES-CBC", vec![0; 16]);
        assert_eq!(decrypt_aes_gcm(&foreign, &[], None, Some(0), &[])
                   .unwrap_err().name(), "OperationError");
        assert_eq!(decrypt_aes_gcm(&foreign, &[], None, Some(128), &[])
                   .unwrap_err().name(), "OperationError");
        assert_eq!(decrypt_aes_gcm(&foreign, &[0; 12], None, None, &[0; 16])
                   .unwrap_err().name(), "InvalidAccessError");
        assert!(matches!(check_decrypt_parameters(0, u128::MAX, Some(u128::MAX), Some(0)),
                         Err(EncryptError::Operation(message)) if message.contains("tag length")));
        assert!(matches!(check_decrypt_parameters(0, u128::MAX, Some(u128::MAX), None),
                         Err(EncryptError::Operation(message)) if message.contains("shorter")));
        assert!(matches!(check_decrypt_parameters(16, u128::MAX, Some(u128::MAX), None),
                         Err(EncryptError::Operation(message)) if message.contains("IV")));
        assert!(matches!(check_decrypt_parameters(16, 12, Some(u128::MAX), None),
                         Err(EncryptError::Operation(message)) if message.contains("additional")));
    }

    #[test]
    fn native_aes_gcm_generation_makes_secret_keys_for_each_width() {
        let iv = [0x27; 12];
        for length in [128, 192, 256] {
            let generated = generate_aes_gcm_key(length, false,
                &[KeyUsage::Encrypt, KeyUsage::Decrypt]).unwrap();
            assert_eq!(generated.key_type(), KeyType::Secret);
            assert!(!generated.extractable());
            assert_eq!(generated.algorithm_view().name, "AES-GCM");
            assert_eq!(generated.algorithm_view().length, Some(length));
            assert_eq!(generated.usages_view(), vec![KeyUsage::Encrypt, KeyUsage::Decrypt]);
            let material = generated.with_material(|bytes| bytes.to_vec());
            assert_eq!(material.len(), usize::from(length / 8));
            assert_ne!(material, vec![0; material.len()]);
            let plaintext = b"generated AES-GCM key";
            let ciphertext = encrypt_aes_gcm(&generated, &iv, Some(b"header"), None, plaintext).unwrap();
            assert_eq!(decrypt_aes_gcm(&generated, &iv, Some(b"header"), None, &ciphertext),
                Ok(plaintext.to_vec()));
        }
    }

    #[test]
    fn native_aes_gcm_generation_checks_usages_length_and_random_failure() {
        assert_eq!(generate_aes_gcm_key(7, true, &[KeyUsage::Sign]).err().unwrap().name(), "SyntaxError");
        assert_eq!(generate_aes_gcm_key(128, true, &[]).err().unwrap().name(), "SyntaxError");
        assert_eq!(generate_aes_gcm_key(7, true, &[KeyUsage::Encrypt]).err().unwrap().name(), "OperationError");
        assert_eq!(generate_aes_gcm_key(129, true, &[KeyUsage::Decrypt]).err().unwrap().name(), "OperationError");
        let failed = generate_aes_gcm_key_with(256, true, &[KeyUsage::WrapKey], |bytes| {
            bytes.fill(0xa5);
            Err("injected OS random failure".into())
        });
        assert!(matches!(failed, Err(GenerateError::Operation(message)) if message == "injected OS random failure"));
        let generated = generate_aes_gcm_key(192, true,
            &[KeyUsage::WrapKey, KeyUsage::UnwrapKey]).unwrap();
        assert!(generated.extractable());
        assert_eq!(generated.usages_view(), vec![KeyUsage::WrapKey, KeyUsage::UnwrapKey]);
    }

    #[test]
    fn native_aes_gcm_raw_import_preserves_key_and_mode_results() {
        let iv = [0x47; 12];
        for width in [16, 24, 32] {
            let bytes = vec![0x51; width];
            let imported = import_aes_gcm_raw_key(&bytes, false,
                &[KeyUsage::Encrypt, KeyUsage::Decrypt]).unwrap();
            assert_eq!(imported.key_type(), KeyType::Secret);
            assert!(!imported.extractable());
            assert_eq!(imported.algorithm_view().name, "AES-GCM");
            assert_eq!(imported.algorithm_view().length, Some((width * 8) as u16));
            assert_eq!(imported.usages_view(), vec![KeyUsage::Encrypt, KeyUsage::Decrypt]);
            assert_eq!(imported.with_material(|material| material.to_vec()), bytes);
            let ciphertext = encrypt_aes_gcm(&imported, &iv, Some(b"header"), None, b"raw key").unwrap();
            assert_eq!(decrypt_aes_gcm(&imported, &iv, Some(b"header"), None, &ciphertext),
                Ok(b"raw key".to_vec()));
        }
    }

    #[test]
    fn native_aes_gcm_raw_import_checks_usages_before_length() {
        assert_eq!(import_aes_gcm_raw_key(&[], true, &[KeyUsage::Sign]).err().unwrap().name(), "SyntaxError");
        for width in [0, 15, 17, 23, 25, 31, 33] {
            assert_eq!(import_aes_gcm_raw_key(&vec![0; width], true,
                &[KeyUsage::Encrypt]).err().unwrap().name(), "DataError");
        }
        let imported = import_aes_gcm_raw_key(&[0x83; 16], true, &[]).unwrap();
        assert!(imported.extractable());
        assert!(imported.usages_view().is_empty());
    }

    #[test]
    fn native_aes_gcm_raw_export_preserves_actual_material_at_each_width() {
        for width in [16, 24, 32] {
            let bytes: Vec<u8> = (0..width).map(|i| (i * 7) as u8).collect();
            let key = import_aes_gcm_raw_key(&bytes, true, &[KeyUsage::Encrypt]).unwrap();
            let mut public_view = key.algorithm_view();
            public_view.name = "AES-CBC".into();
            public_view.length = Some(128);
            assert_eq!(export_aes_gcm_raw_key(&key), Ok(bytes.clone()));
            let reimported = import_aes_gcm_raw_key(&export_aes_gcm_raw_key(&key).unwrap(),
                false, &[KeyUsage::Decrypt]).unwrap();
            assert_eq!(reimported.with_material(|material| material.to_vec()), bytes);
        }
    }

    #[test]
    fn native_aes_gcm_raw_export_refuses_foreign_or_invalid_authority() {
        let foreign = key("AES-CBC", vec![0; 16]);
        assert_eq!(export_aes_gcm_raw_key(&foreign).unwrap_err().name(), "InvalidAccessError");
        let public = NativeKey::new(true, AlgorithmMetadata {
            name: "AES-GCM".into(), hash: None, named_curve: None, length: Some(128),
        }, vec![], KeyMaterial::Public(vec![0; 16]));
        assert_eq!(export_aes_gcm_raw_key(&public).unwrap_err().name(), "InvalidAccessError");
        let invalid_length = NativeKey::new(true, AlgorithmMetadata {
            name: "AES-GCM".into(), hash: None, named_curve: None, length: Some(129),
        }, vec![], KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_gcm_raw_key(&invalid_length).unwrap_err().name(), "OperationError");
        let inconsistent = NativeKey::new(true, AlgorithmMetadata {
            name: "AES-GCM".into(), hash: None, named_curve: None, length: Some(256),
        }, vec![], KeyMaterial::Secret(vec![0; 16]));
        assert_eq!(export_aes_gcm_raw_key(&inconsistent).unwrap_err().name(), "OperationError");
    }

    #[test]
    fn native_aes_gcm_get_key_length_returns_exact_selected_width() {
        for length in [128, 192, 256] {
            assert_eq!(get_aes_gcm_key_length(Some(length)), Ok(length));
        }
    }

    #[test]
    fn native_aes_gcm_get_key_length_refuses_missing_and_other_widths() {
        assert_eq!(get_aes_gcm_key_length(None).unwrap_err().name(), "OperationError");
        for length in [0, 1, 127, 129, 191, 193, 255, 257, u16::MAX] {
            assert_eq!(get_aes_gcm_key_length(Some(length)).unwrap_err().name(), "OperationError");
        }
    }
}
