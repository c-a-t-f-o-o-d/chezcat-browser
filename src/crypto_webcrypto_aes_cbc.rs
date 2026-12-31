//! Native AES-CBC operation over authoritative CryptoKey secret material.
//! The browser binding owns WebIDL conversion, generic usage checks and result realms.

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
}
