//! RFC 8018 PBKDF2 with explicit HMAC-SHA-384 and exact byte inputs.
//! Text normalization, password strength and consumer bit-length policy are separate.

use super::hmac_sha384::hmac_sha384;
use std::sync::atomic::{compiler_fence, Ordering};

const HASH_BYTES: usize = 48;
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
pub fn pbkdf2_sha384(
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length: usize,
) -> Result<Vec<u8>, String> {
    if iterations == 0 {
        return Err("PBKDF2-HMAC-SHA-384 requires a positive iteration count.".into());
    }
    if length == 0 || length as u128 > MAX_OUTPUT {
        return Err("PBKDF2-HMAC-SHA-384 requires a positive output within the block limit.".into());
    }

    let input_capacity = salt.len().checked_add(4)
        .ok_or("PBKDF2-HMAC-SHA-384 salt length exceeds addressable storage.")?;
    let mut input = Scratch(Vec::new());
    input.0.try_reserve_exact(input_capacity)
        .map_err(|_| "PBKDF2-HMAC-SHA-384 cannot reserve input storage.")?;
    input.0.extend_from_slice(salt);
    input.0.extend_from_slice(&[0; 4]);

    let mut output = Vec::new();
    output.try_reserve_exact(length)
        .map_err(|_| "PBKDF2-HMAC-SHA-384 cannot reserve output storage.")?;

    for block in 1..=length.div_ceil(HASH_BYTES) {
        let index = (block as u32).to_be_bytes();
        input.0[salt.len()..].copy_from_slice(&index);
        let mut previous = Secret(hmac_sha384(password, &input.0));
        let mut sum = Secret(previous.0);
        for _ in 1..iterations {
            let next = hmac_sha384(password, &previous.0);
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
    use super::pbkdf2_sha384;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn independent_two_block_answers() {
        assert_eq!(hex(&pbkdf2_sha384(b"passwd", b"salt", 1, 49).unwrap()),
            "cd3443723a41cf1460cca9efeede428a8898a82d2ad4d1fc5cca08ed3f4d3cb47a62a70b3cb9ce65dcbfb9fb9d425027a8");
        assert_eq!(hex(&pbkdf2_sha384(b"p\0word", b"s\0alt", 2, 49).unwrap()),
            "cdbff9bcbd778a57c975b66a4c5d10df0c182baf736e570fc7d9be80a3988dc5f0ce644326a42ad5cef43e884b54988be8");
    }

    #[test]
    fn byte_and_length_boundaries() {
        let password = b"p\0word";
        let salt = b"s\0alt";
        let short = pbkdf2_sha384(password, salt, 2, 1).unwrap();
        let exact = pbkdf2_sha384(password, salt, 2, 48).unwrap();
        let next = pbkdf2_sha384(password, salt, 2, 49).unwrap();
        assert_eq!(short, exact[..1]);
        assert_eq!(exact, next[..48]);
        assert_ne!(exact, pbkdf2_sha384(password, b"s\0al", 2, 48).unwrap());
        assert_ne!(exact, pbkdf2_sha384(b"pword", salt, 2, 48).unwrap());
        assert_ne!(exact, pbkdf2_sha384(password, salt, 1, 48).unwrap());
        assert_eq!(pbkdf2_sha384(b"", b"", 1, 97).unwrap().len(), 97);
        assert!(pbkdf2_sha384(password, salt, 0, 48).is_err());
        assert!(pbkdf2_sha384(password, salt, 1, 0).is_err());
        assert!(pbkdf2_sha384(password, salt, 1, usize::MAX).is_err());
    }
}
