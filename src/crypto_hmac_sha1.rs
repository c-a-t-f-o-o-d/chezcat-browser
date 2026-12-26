//! Full-output HMAC-SHA-1 byte producer using the FIPS 198-1 construction.
//! Key admission, tag truncation, comparison and consumer policy are separate.

use super::sha1::{sha1, Sha1};
use std::sync::atomic::{compiler_fence, Ordering};

const BLOCK_BYTES: usize = 64;

struct KeyBlock([u8; BLOCK_BYTES]);

impl Drop for KeyBlock {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // Keep the local derived key block out of ordinary stack reuse.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

fn clear(bytes: &mut [u8]) {
    for byte in bytes {
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Produce the complete 20-byte tag for exact key and message bytes.
pub fn hmac_sha1(key: &[u8], message: &[u8]) -> Result<[u8; 20], String> {
    let mut block = KeyBlock([0; BLOCK_BYTES]);
    if key.len() > BLOCK_BYTES {
        let mut reduced = sha1(key)?;
        block.0[..reduced.len()].copy_from_slice(&reduced);
        clear(&mut reduced);
    } else {
        block.0[..key.len()].copy_from_slice(key);
    }

    for byte in &mut block.0 {
        *byte ^= 0x36;
    }
    let mut inner = Sha1::new();
    inner.update(&block.0)?;
    inner.update(message)?;
    let mut inner_digest = inner.finalize();

    for byte in &mut block.0 {
        *byte ^= 0x36 ^ 0x5c;
    }
    let mut outer = Sha1::new();
    outer.update(&block.0)?;
    let result = outer.update(&inner_digest).map(|()| outer.finalize());
    clear(&mut inner_digest);
    result
}

#[cfg(test)]
mod tests {
    use super::hmac_sha1;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn published_rfc2202_full_output_cases() {
        let cases: [(Vec<u8>, &[u8], &str); 4] = [
            (vec![0x0b; 20], b"Hi There", "b617318655057264e28bc0b6fb378c8ef146be00"),
            (b"Jefe".to_vec(), b"what do ya want for nothing?", "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79"),
            (vec![0xaa; 80], b"Test Using Larger Than Block-Size Key - Hash Key First", "aa4ae5e15272d00e95705637ce8a3b55ed402112"),
            (vec![0xaa; 80], b"Test Using Larger Than Block-Size Key and Larger Than One Block-Size Data", "e8e99d0f45237d786d6bbaa7965c7808bbff1a91"),
        ];
        for (key, message, expected) in cases {
            assert_eq!(hex(&hmac_sha1(&key, message).unwrap()), expected);
        }
    }

    #[test]
    fn empty_and_key_block_boundaries() {
        // Independent byte answers distinguish zero, short, exact-block and
        // first-hashed key lengths, plus an empty message.
        let cases = [
            (0, "fbdb1d1b18aa6c08324b7d64b71fb76370690e1d"),
            (1, "8245045fe222217630f22b58b3910e57f8f260a4"),
            (63, "a2fe59bf83f595af4b1640b9957220755545d65b"),
            (64, "9d99443abf72ce67fc4a28e2aeaba8a985344cdd"),
            (65, "f951e451d4c26392671bd6d575b451c84901284b"),
        ];
        for (size, expected) in cases {
            let key: Vec<u8> = (0..size).map(|index| (index * 19 + 7) as u8).collect();
            assert_eq!(hex(&hmac_sha1(&key, b"").unwrap()), expected, "key length {size}");
        }
    }
}
