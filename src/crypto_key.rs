//! Native CryptoKey authority for future WebCrypto operations.
//!
//! The script layer owns the branded object, realm checks and WebIDL cached
//! algorithm/usages objects. This native owner keeps authoritative metadata
//! and material separate from copies used to construct those public views.

#[path = "crypto_key_serialize.rs"]
pub(crate) mod serialization;

#[path = "crypto_algorithm_registry.rs"]
pub(crate) mod algorithm_registry;

#[path = "crypto_key_usages.rs"]
pub(crate) mod usage_order;

#[path = "crypto_webcrypto_der.rs"]
pub(crate) mod webcrypto_der;

#[path = "crypto_webcrypto_rsa.rs"]
pub(crate) mod webcrypto_rsa;

#[path = "crypto_webcrypto_rsa_format.rs"]
pub(crate) mod webcrypto_rsa_format;

#[path = "crypto_webcrypto_ec.rs"]
pub(crate) mod webcrypto_ec;

#[path = "crypto_webcrypto_ed25519.rs"]
pub(crate) mod webcrypto_ed25519;

#[path = "crypto_webcrypto_x25519.rs"]
pub(crate) mod webcrypto_x25519;

#[path = "crypto_webcrypto_aes_ctr.rs"]
pub(crate) mod webcrypto_aes_ctr;

#[path = "crypto_webcrypto_aes_cbc.rs"]
pub(crate) mod webcrypto_aes_cbc;

#[path = "crypto_webcrypto_aes_gcm.rs"]
pub(crate) mod webcrypto_aes_gcm;

#[path = "crypto_webcrypto_aes_kw.rs"]
pub(crate) mod webcrypto_aes_kw;

#[path = "crypto_webcrypto_hmac.rs"]
pub(crate) mod webcrypto_hmac;

#[path = "crypto_webcrypto_digest.rs"]
pub(crate) mod webcrypto_digest;

#[path = "crypto_webcrypto_hkdf.rs"]
pub(crate) mod webcrypto_hkdf;

#[path = "crypto_webcrypto_pbkdf2.rs"]
pub(crate) mod webcrypto_pbkdf2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum KeyType { Public, Private, Secret }

impl KeyType {
    pub(crate) fn as_str(self) -> &'static str {
        match self { Self::Public => "public", Self::Private => "private", Self::Secret => "secret" }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum KeyUsage {
    Encrypt, Decrypt, Sign, Verify, DeriveKey, DeriveBits, WrapKey, UnwrapKey,
}

impl KeyUsage {
    pub(crate) const ALL: [Self; 8] = [
        Self::Encrypt, Self::Decrypt, Self::Sign, Self::Verify,
        Self::DeriveKey, Self::DeriveBits, Self::WrapKey, Self::UnwrapKey,
    ];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Encrypt => "encrypt", Self::Decrypt => "decrypt",
            Self::Sign => "sign", Self::Verify => "verify",
            Self::DeriveKey => "deriveKey", Self::DeriveBits => "deriveBits",
            Self::WrapKey => "wrapKey", Self::UnwrapKey => "unwrapKey",
        }
    }
}

// Native algorithm metadata is intentionally distinct from a mutable JS view.
// Exact per-algorithm parameter admission belongs to the operation rows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AlgorithmMetadata {
    pub(crate) name: String,
    pub(crate) hash: Option<String>,
    pub(crate) named_curve: Option<String>,
    pub(crate) length: Option<u16>,
}

pub(crate) enum KeyMaterial {
    Public(Vec<u8>),
    Private(Vec<u8>),
    Secret(Vec<u8>),
}

impl KeyMaterial {
    fn key_type(&self) -> KeyType {
        match self {
            Self::Public(_) => KeyType::Public,
            Self::Private(_) => KeyType::Private,
            Self::Secret(_) => KeyType::Secret,
        }
    }

    fn bytes(&self) -> &[u8] {
        match self { Self::Public(data) | Self::Private(data) | Self::Secret(data) => data }
    }
}

impl Drop for KeyMaterial {
    fn drop(&mut self) {
        match self {
            Self::Private(bytes) | Self::Secret(bytes) => bytes.fill(0),
            Self::Public(_) => {},
        }
    }
}

pub(crate) struct NativeKey {
    key_type: KeyType,
    extractable: bool,
    algorithm: AlgorithmMetadata,
    usages: Vec<KeyUsage>,
    material: KeyMaterial,
}

impl NativeKey {
    pub(crate) fn new(
        extractable: bool,
        algorithm: AlgorithmMetadata,
        usages: Vec<KeyUsage>,
        material: KeyMaterial,
    ) -> Self {
        let key_type = material.key_type();
        Self { key_type, extractable, algorithm, usages, material }
    }

    pub(crate) fn key_type(&self) -> KeyType { self.key_type }
    pub(crate) fn extractable(&self) -> bool { self.extractable }
    pub(crate) fn algorithm_view(&self) -> AlgorithmMetadata { self.algorithm.clone() }
    pub(crate) fn usages_view(&self) -> Vec<KeyUsage> { self.usages.clone() }

    // Native operation code may inspect material; no script-facing getter or
    // public view contains this buffer. Caller policy stays in the binding.
    pub(crate) fn with_material<T>(&self, read: impl FnOnce(&[u8]) -> T) -> T {
        read(self.material.bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn algorithm() -> AlgorithmMetadata {
        AlgorithmMetadata { name: "Ed25519".into(), hash: None,
            named_curve: Some("Ed25519".into()), length: None }
    }

    #[test]
    fn metadata_views_cannot_mutate_native_authority() {
        let key = NativeKey::new(false, algorithm(), vec![KeyUsage::Sign],
            KeyMaterial::Private(vec![0x49; 32]));
        assert_eq!(key.key_type(), KeyType::Private);
        assert_eq!(key.key_type().as_str(), "private");
        assert!(!key.extractable());
        let mut view = key.algorithm_view();
        view.name.clear();
        view.named_curve = Some("X25519".into());
        let mut usages = key.usages_view();
        usages.clear();
        usages.push(KeyUsage::Decrypt);
        assert_eq!(key.algorithm_view(), algorithm());
        assert_eq!(key.usages_view(), vec![KeyUsage::Sign]);
        assert_eq!(key.with_material(|bytes| bytes.to_vec()), vec![0x49; 32]);
    }

    #[test]
    fn key_kinds_and_exact_usage_names() {
        let public = NativeKey::new(true, algorithm(), vec![KeyUsage::Verify],
            KeyMaterial::Public(vec![0x58; 32]));
        let secret = NativeKey::new(false, AlgorithmMetadata { name: "AES-GCM".into(),
            hash: None, named_curve: None, length: Some(256) },
            vec![KeyUsage::Encrypt, KeyUsage::Decrypt], KeyMaterial::Secret(vec![0x31; 32]));
        assert_eq!(public.key_type().as_str(), "public");
        assert!(public.extractable());
        assert_eq!(secret.key_type().as_str(), "secret");
        assert!(!secret.extractable());
        assert_eq!(KeyUsage::ALL.map(KeyUsage::as_str), [
            "encrypt", "decrypt", "sign", "verify", "deriveKey", "deriveBits", "wrapKey", "unwrapKey"
        ]);
    }
}
