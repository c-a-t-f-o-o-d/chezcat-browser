//! RFC 8018 PBKDF2 with explicit HMAC-SHA-512 and exact byte inputs.
//! Text normalization, password strength and consumer bit-length policy are separate.

use super::hmac_sha512::hmac_sha512;
use std::sync::atomic::{compiler_fence, Ordering};

const HASH_BYTES: usize = 64;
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
pub fn pbkdf2_sha512(
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length: usize,
) -> Result<Vec<u8>, String> {
    if iterations == 0 {
        return Err("PBKDF2-HMAC-SHA-512 requires a positive iteration count.".into());
    }
    if length == 0 || length as u128 > MAX_OUTPUT {
        return Err("PBKDF2-HMAC-SHA-512 requires a positive output within the block limit.".into());
    }

    let input_capacity = salt.len().checked_add(4)
        .ok_or("PBKDF2-HMAC-SHA-512 salt length exceeds addressable storage.")?;
    let mut input = Scratch(Vec::new());
    input.0.try_reserve_exact(input_capacity)
        .map_err(|_| "PBKDF2-HMAC-SHA-512 cannot reserve input storage.")?;
    input.0.extend_from_slice(salt);
    input.0.extend_from_slice(&[0; 4]);

    let mut output = Vec::new();
    output.try_reserve_exact(length)
        .map_err(|_| "PBKDF2-HMAC-SHA-512 cannot reserve output storage.")?;

    for block in 1..=length.div_ceil(HASH_BYTES) {
        let index = (block as u32).to_be_bytes();
        input.0[salt.len()..].copy_from_slice(&index);
        let mut previous = Secret(hmac_sha512(password, &input.0));
        let mut sum = Secret(previous.0);
        for _ in 1..iterations {
            let next = hmac_sha512(password, &previous.0);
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
    use super::pbkdf2_sha512;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn independent_two_block_answers() {
        assert_eq!(hex(&pbkdf2_sha512(b"passwd", b"salt", 1, 65).unwrap()),
            "c74319d99499fc3e9013acff597c23c5baf0a0bec5634c46b8352b793e324723d55caa76b2b25c43402dcfdc06cdcf66f95b7d0429420b39520006749c51a04ef3");
        assert_eq!(hex(&pbkdf2_sha512(b"p\0word", b"s\0alt", 2, 65).unwrap()),
            "a9aeeb4c74da14b100a920c62f28ab3d2645f2e6ccf366bf80c96b31cc5a1a2edf05e7891e7d648771a269e13db01a4d8f18b645c7a1f944c5dcbda2f49a33b297");
    }

    #[test]
    fn byte_and_length_boundaries() {
        let password = b"p\0word";
        let salt = b"s\0alt";
        let short = pbkdf2_sha512(password, salt, 2, 1).unwrap();
        let exact = pbkdf2_sha512(password, salt, 2, 64).unwrap();
        let next = pbkdf2_sha512(password, salt, 2, 65).unwrap();
        assert_eq!(short, exact[..1]);
        assert_eq!(exact, next[..64]);
        assert_ne!(exact, pbkdf2_sha512(password, b"s\0al", 2, 64).unwrap());
        assert_ne!(exact, pbkdf2_sha512(b"pword", salt, 2, 64).unwrap());
        assert_ne!(exact, pbkdf2_sha512(password, salt, 1, 64).unwrap());
        assert_eq!(pbkdf2_sha512(b"", b"", 1, 129).unwrap().len(), 129);
        assert!(pbkdf2_sha512(password, salt, 0, 64).is_err());
        assert!(pbkdf2_sha512(password, salt, 1, 0).is_err());
        assert!(pbkdf2_sha512(password, salt, 1, usize::MAX).is_err());
    }
}
