//! Native AES-GCM WebCrypto operation over authoritative CryptoKey material.
//! The binding owns BufferSource capture, WebIDL conversion, generic usage and realms.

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

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{AlgorithmMetadata, KeyMaterial, KeyUsage};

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
}
