//! Same-process native portion of CryptoKey structured serialization.
//!
//! The browser structured-clone owner must serialize this record in its
//! target realm and decide how an opaque handle crosses context boundaries.
//! This record never exports key material, including non-extractable material.

use std::sync::Arc;

use super::{AlgorithmMetadata, KeyType, KeyUsage, NativeKey};

pub(crate) struct NativeKeySnapshot {
    key_type: KeyType,
    extractable: bool,
    algorithm: AlgorithmMetadata,
    usages: Vec<KeyUsage>,
    handle: Arc<NativeKey>,
}

impl NativeKeySnapshot {
    pub(crate) fn capture(key: &Arc<NativeKey>) -> Self {
        Self {
            key_type: key.key_type(),
            extractable: key.extractable(),
            algorithm: key.algorithm_view(),
            usages: key.usages_view(),
            handle: Arc::clone(key),
        }
    }

    // Copy metadata from native authority, never from exposed JS caches.
    pub(crate) fn algorithm_view(&self) -> AlgorithmMetadata { self.algorithm.clone() }
    pub(crate) fn usages_view(&self) -> Vec<KeyUsage> { self.usages.clone() }
    pub(crate) fn key_type(&self) -> KeyType { self.key_type }
    pub(crate) fn extractable(&self) -> bool { self.extractable }

    // A corrupted or mismatched snapshot cannot change the native key kind,
    // permitted usages or extractability of the retained handle.
    pub(crate) fn restore(&self) -> Option<Arc<NativeKey>> {
        if self.key_type != self.handle.key_type()
            || self.extractable != self.handle.extractable()
            || self.algorithm != self.handle.algorithm_view()
            || self.usages != self.handle.usages_view()
        {
            return None;
        }
        Some(Arc::clone(&self.handle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_x25519::key_authority::KeyMaterial;

    fn secret() -> Arc<NativeKey> {
        Arc::new(NativeKey::new(false,
            AlgorithmMetadata { name: "AES-GCM".into(), hash: None,
                named_curve: None, length: Some(256) },
            vec![KeyUsage::Encrypt, KeyUsage::Decrypt],
            KeyMaterial::Secret(vec![0x7d; 32])))
    }

    #[test]
    fn opaque_nonextractable_handle_survives_native_snapshot() {
        let key = secret();
        let snapshot = NativeKeySnapshot::capture(&key);
        let mut public_view = snapshot.algorithm_view();
        public_view.name = "HMAC".into();
        let mut usages = snapshot.usages_view();
        usages.clear();
        assert_eq!(snapshot.key_type(), KeyType::Secret);
        assert!(!snapshot.extractable());
        assert_eq!(snapshot.algorithm_view().name, "AES-GCM");
        assert_eq!(snapshot.usages_view(), vec![KeyUsage::Encrypt, KeyUsage::Decrypt]);
        drop(key);
        let restored = snapshot.restore().expect("native authority preserved");
        assert_eq!(restored.with_material(|bytes| bytes.len()), 32);
        assert_eq!(Arc::strong_count(&restored), 2);
    }

    #[test]
    fn mismatched_serialized_metadata_cannot_retype_handle() {
        let key = secret();
        let mut snapshot = NativeKeySnapshot::capture(&key);
        snapshot.key_type = KeyType::Public;
        assert!(snapshot.restore().is_none());
        snapshot.key_type = KeyType::Secret;
        snapshot.extractable = true;
        assert!(snapshot.restore().is_none());
        snapshot.extractable = false;
        snapshot.usages = vec![KeyUsage::Sign];
        assert!(snapshot.restore().is_none());
        snapshot.usages = vec![KeyUsage::Encrypt, KeyUsage::Decrypt];
        snapshot.algorithm.name = "HMAC".into();
        assert!(snapshot.restore().is_none());
    }
}
