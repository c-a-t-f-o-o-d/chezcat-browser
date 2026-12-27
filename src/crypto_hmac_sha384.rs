//! Full-output HMAC-SHA-384 over exact key and message bytes.
//! Key admission, tag comparison, truncation and caller policy are separate.

use crate::crypto_sha512::{sha384, sha384_prefixed};
use std::sync::atomic::{compiler_fence, Ordering};

const BLOCK_BYTES: usize = 128;

struct KeyBlock([u8; BLOCK_BYTES]);

impl Drop for KeyBlock {
    fn drop(&mut self) {
        clear(&mut self.0);
    }
}

pub(crate) fn clear(bytes: &mut [u8]) {
    for byte in bytes {
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// FIPS 198-1 construction with SHA-384's 128-byte compression block.
pub fn hmac_sha384(key: &[u8], message: &[u8]) -> [u8; 48] {
    let mut block = KeyBlock([0; BLOCK_BYTES]);
    if key.len() > BLOCK_BYTES {
        let mut reduced = sha384(key);
        block.0[..reduced.len()].copy_from_slice(&reduced);
        clear(&mut reduced);
    } else {
        block.0[..key.len()].copy_from_slice(key);
    }
    for byte in &mut block.0 {
        *byte ^= 0x36;
    }
    let mut inner = sha384_prefixed(&block.0, message);
    for byte in &mut block.0 {
        *byte ^= 0x36 ^ 0x5c;
    }
    let tag = sha384_prefixed(&block.0, &inner);
    clear(&mut inner);
    tag
}

#[cfg(test)]
mod tests {
    use super::hmac_sha384;

    #[test]
    fn rfc4231_first_full_tag() {
        let actual = hmac_sha384(&[0x0b; 20], b"Hi There");
        let hex: String = actual.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, "afd03944d84895626b0825f4ab46907f15f9dadbe4101ec682aa034c7cebc59cfaea9ea9076ede7f4af152e8b2fa9cb6");
    }

    #[test]
    fn rfc4231_long_key_hashes_before_padding() {
        let key = [0xaa; 131];
        let actual = hmac_sha384(&key, b"Test Using Larger Than Block-Size Key - Hash Key First");
        let hex: String = actual.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, "4ece084485813e9088d2c63a041bc5b44f9ef1012a2b588f3cd11f05033ac4c60c2ef6ab4030fe8296248df163f44952");
    }
}
