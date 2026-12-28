//! RFC 8018 PBKDF2 with explicit HMAC-SHA-256 and exact byte inputs.
//! Text normalization, password strength and consumer bit-length policy are separate.

use crate::crypto_hash::hmac_sha256;
use std::sync::atomic::{compiler_fence, Ordering};

const HASH_BYTES: usize = 32;
const MAX_OUTPUT: u128 = u32::MAX as u128 * HASH_BYTES as u128;

fn clear(bytes: &mut [u8]) {
    for byte in bytes {
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

struct Secret([u8; HASH_BYTES]);

impl Drop for Secret {
    fn drop(&mut self) {
        clear(&mut self.0);
    }
}

struct Scratch(Vec<u8>);

impl Drop for Scratch {
    fn drop(&mut self) {
        clear(&mut self.0);
    }
}

/// Derive `length` bytes from actual password and salt bytes. The count and
/// length must be positive; allocation failure is reported to the caller.
pub fn pbkdf2_sha256(
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length: usize,
) -> Result<Vec<u8>, String> {
    if iterations == 0 {
        return Err("PBKDF2-HMAC-SHA-256 requires a positive iteration count.".into());
    }
    if length == 0 || length as u128 > MAX_OUTPUT {
        return Err("PBKDF2-HMAC-SHA-256 requires a positive output within the block limit.".into());
    }

    let input_capacity = salt.len().checked_add(4)
        .ok_or("PBKDF2-HMAC-SHA-256 salt length exceeds addressable storage.")?;
    let mut input = Scratch(Vec::new());
    input.0.try_reserve_exact(input_capacity)
        .map_err(|_| "PBKDF2-HMAC-SHA-256 cannot reserve input storage.")?;
    input.0.extend_from_slice(salt);
    input.0.extend_from_slice(&[0; 4]);

    let mut output = Vec::new();
    output.try_reserve_exact(length)
        .map_err(|_| "PBKDF2-HMAC-SHA-256 cannot reserve output storage.")?;

    for block in 1..=length.div_ceil(HASH_BYTES) {
        let index = (block as u32).to_be_bytes();
        input.0[salt.len()..].copy_from_slice(&index);
        let mut previous = Secret(hmac_sha256(password, &input.0));
        let mut sum = Secret(previous.0);
        for _ in 1..iterations {
            let next = hmac_sha256(password, &previous.0);
            clear(&mut previous.0);
            previous.0 = next;
            for (part, value) in sum.0.iter_mut().zip(previous.0) {
                *part ^= value;
            }
        }
        let take = HASH_BYTES.min(length - output.len());
        output.extend_from_slice(&sum.0[..take]);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::pbkdf2_sha256;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn published_rfc7914_two_block_value() {
        assert_eq!(hex(&pbkdf2_sha256(b"passwd", b"salt", 1, 64).unwrap()),
            "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783");
    }

    #[test]
    fn byte_and_length_boundaries() {
        let password = b"p\0word";
        let salt = b"s\0alt";
        let short = pbkdf2_sha256(password, salt, 2, 1).unwrap();
        let exact = pbkdf2_sha256(password, salt, 2, 32).unwrap();
        let next = pbkdf2_sha256(password, salt, 2, 33).unwrap();
        assert_eq!(hex(&next), "46aab2554e81fc9b5b7006a9df067c3f57d6ec0484de4e2c71a1efc2bedb9bebbb");
        assert_eq!(short, exact[..1]);
        assert_eq!(exact, next[..32]);
        assert_ne!(exact, pbkdf2_sha256(password, b"s\0al", 2, 32).unwrap());
        assert_ne!(exact, pbkdf2_sha256(b"pword", salt, 2, 32).unwrap());
        assert_ne!(exact, pbkdf2_sha256(password, salt, 1, 32).unwrap());
        assert_eq!(pbkdf2_sha256(b"", b"", 1, 65).unwrap().len(), 65);
        assert!(pbkdf2_sha256(password, salt, 0, 32).is_err());
        assert!(pbkdf2_sha256(password, salt, 1, 0).is_err());
        assert!(pbkdf2_sha256(password, salt, 1, usize::MAX).is_err());
    }
}
