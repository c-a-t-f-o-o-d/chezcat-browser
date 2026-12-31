//! Native recognized WebCrypto key usage intersection and ordering.
//!
//! WebIDL enum conversion and algorithm-specific restrictions belong to the
//! binding and individual operation rows.

use super::KeyUsage;

pub(crate) fn intersection(first: &[&str], second: &[&str]) -> Vec<KeyUsage> {
    KeyUsage::ALL.into_iter().filter(|usage| {
        let name = usage.as_str();
        first.contains(&name) && second.contains(&name)
    }).collect()
}

pub(crate) fn normalize(requested: &[&str]) -> Vec<KeyUsage> {
    let all = KeyUsage::ALL.map(KeyUsage::as_str);
    intersection(requested, &all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intersection_deduplicates_in_recognized_order() {
        let a = ["unwrapKey", "encrypt", "sign", "encrypt", "deriveBits", "verify"];
        let b = ["deriveBits", "sign", "unwrapKey", "encrypt", "encrypt"];
        assert_eq!(intersection(&a, &b), vec![
            KeyUsage::Encrypt, KeyUsage::Sign, KeyUsage::DeriveBits, KeyUsage::UnwrapKey]);
        assert_eq!(intersection(&[], &b), Vec::<KeyUsage>::new());
    }

    #[test]
    fn normalization_ignores_unknown_and_wrong_case_values() {
        let requested = ["wrapKey", "decrypt", "WrapKey", "decrypt", "derivekey",
            "deriveKey", "unsupported", "encrypt"];
        assert_eq!(normalize(&requested), vec![KeyUsage::Encrypt, KeyUsage::Decrypt,
            KeyUsage::DeriveKey, KeyUsage::WrapKey]);
        assert_eq!(normalize(&["ENCRYPT", "unknown"]), Vec::<KeyUsage>::new());
        assert_eq!(normalize(&KeyUsage::ALL.map(KeyUsage::as_str)), KeyUsage::ALL);
    }
}
