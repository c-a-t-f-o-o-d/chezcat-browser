//! RFC 8018 PBKDF2 with explicit HMAC-SHA-1 and exact byte inputs.
//! Text normalization, password strength and consumer bit-length policy are separate.

use super::hmac_sha1::hmac_sha1;
use std::sync::atomic::{compiler_fence, Ordering};

const HASH_BYTES: usize = 20;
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
pub fn pbkdf2_sha1(
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length: usize,
) -> Result<Vec<u8>, String> {
    if iterations == 0 {
        return Err("PBKDF2-HMAC-SHA-1 requires a positive iteration count.".into());
    }
    if length == 0 || length as u128 > MAX_OUTPUT {
        return Err("PBKDF2-HMAC-SHA-1 requires a positive output within the block limit.".into());
    }

    let input_capacity = salt.len().checked_add(4)
        .ok_or("PBKDF2-HMAC-SHA-1 salt length exceeds addressable storage.")?;
    let mut input = Scratch(Vec::new());
    input.0.try_reserve_exact(input_capacity)
        .map_err(|_| "PBKDF2-HMAC-SHA-1 cannot reserve input storage.")?;
    input.0.extend_from_slice(salt);
    input.0.extend_from_slice(&[0; 4]);

    let mut output = Vec::new();
    output.try_reserve_exact(length)
        .map_err(|_| "PBKDF2-HMAC-SHA-1 cannot reserve output storage.")?;

    for block in 1..=length.div_ceil(HASH_BYTES) {
        let index = (block as u32).to_be_bytes();
        input.0[salt.len()..].copy_from_slice(&index);
        let mut previous = Secret(hmac_sha1(password, &input.0)?);
        let mut sum = Secret(previous.0);
        for _ in 1..iterations {
            let next = hmac_sha1(password, &previous.0)?;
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
    use super::pbkdf2_sha1;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn published_rfc6070_sha1_values() {
        let cases: [(&[u8], &[u8], u32, usize, &str); 5] = [
            (b"password", b"salt", 1, 20, "0c60c80f961f0e71f3a9b524af6012062fe037a6"),
            (b"password", b"salt", 2, 20, "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957"),
            (b"password", b"salt", 4096, 20, "4b007901b765489abead49d926f721d065a429c1"),
            (b"passwordPASSWORDpassword", b"saltSALTsaltSALTsaltSALTsaltSALTsalt", 4096, 25,
                "3d2eec4fe41c849b80c8d83662c0e44a8b291a964cf2f07038"),
            (b"pass\0word", b"sa\0lt", 4096, 16, "56fa6aa75548099dcc37d7f03425e0c3"),
        ];
        for (password, salt, count, length, expected) in cases {
            assert_eq!(hex(&pbkdf2_sha1(password, salt, count, length).unwrap()), expected);
        }
    }

    #[test]
    fn byte_and_length_boundaries() {
        let password = b"p\0word";
        let salt = b"s\0alt";
        let short = pbkdf2_sha1(password, salt, 2, 1).unwrap();
        let exact = pbkdf2_sha1(password, salt, 2, 20).unwrap();
        let next = pbkdf2_sha1(password, salt, 2, 21).unwrap();
        assert_eq!(short, exact[..1]);
        assert_eq!(exact, next[..20]);
        assert_ne!(exact, pbkdf2_sha1(password, b"s\0al", 2, 20).unwrap());
        assert_ne!(exact, pbkdf2_sha1(b"pword", salt, 2, 20).unwrap());
        assert_ne!(exact, pbkdf2_sha1(password, salt, 1, 20).unwrap());
        assert_eq!(pbkdf2_sha1(b"", b"", 1, 41).unwrap().len(), 41);
        assert!(pbkdf2_sha1(password, salt, 0, 20).is_err());
        assert!(pbkdf2_sha1(password, salt, 1, 0).is_err());
        assert!(pbkdf2_sha1(password, salt, 1, usize::MAX).is_err());
    }
}
