//! Native AES-CTR operations using authoritative CryptoKey material.
//! Browser binding owns WebIDL conversion, generic usage admission and result realms.

use super::{KeyType, NativeKey};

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
}
