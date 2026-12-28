//! RFC 5869 Extract-then-Expand with HMAC-SHA-512 and caller-supplied info.
//! Consumer bit lengths, key policy and TLS labels belong to their callers.

use crate::random::hmac_sha512::hmac_sha512;
use std::sync::atomic::{compiler_fence, Ordering};

const HASH_BYTES: usize = 64;
const MAX_OUTPUT: usize = 255 * HASH_BYTES;

fn clear(bytes: &mut [u8]) {
    for byte in bytes {
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// RFC 5869 extraction. An absent salt uses 64 zero octets.
pub fn extract(salt: &[u8], ikm: &[u8]) -> [u8; HASH_BYTES] {
    if salt.is_empty() {
        hmac_sha512(&[0; HASH_BYTES], ikm)
    } else {
        hmac_sha512(salt, ikm)
    }
}

/// Expand a 64-byte PRK with exact caller info to at most 255 SHA-512 blocks.
/// Local intermediate block bytes are cleared on normal return. This does not
/// guarantee erasure of copies held by the caller or the platform.
pub fn expand(prk: &[u8; HASH_BYTES], info: &[u8], length: usize) -> Result<Vec<u8>, String> {
    if length > MAX_OUTPUT {
        return Err("HKDF-SHA512 output cannot exceed 16320 bytes.".into());
    }
    if length == 0 {
        return Ok(Vec::new());
    }
    let mut output = Vec::new();
    output.try_reserve_exact(length)
        .map_err(|_| "Not enough memory for HKDF output.")?;
    let message_capacity = info.len().checked_add(HASH_BYTES + 1)
        .ok_or("HKDF info is too long.")?;
    let mut message = Vec::new();
    message.try_reserve_exact(message_capacity)
        .map_err(|_| "Not enough memory for HKDF info.")?;
    let mut previous = [0u8; HASH_BYTES];
    let mut previous_length = 0;
    for counter in 1..=length.div_ceil(HASH_BYTES) {
        message.extend_from_slice(&previous[..previous_length]);
        message.extend_from_slice(info);
        message.push(counter as u8);
        let block = hmac_sha512(prk, &message);
        clear(&mut message);
        message.clear();
        clear(&mut previous);
        previous = block;
        previous_length = HASH_BYTES;
        let take = HASH_BYTES.min(length - output.len());
        output.extend_from_slice(&previous[..take]);
    }
    clear(&mut previous);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{expand, extract};

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn independent_extract_and_exact_info() {
        let salt = b"salt bytes";
        let ikm = b"distinct input material";
        let info = b"caller info\0";
        let prk = extract(salt, ikm);
        assert_eq!(hex(&prk), "357d4aeb4b65957e70d340262c1499ef38ecafc6e54034c79c0d163bce80bb0d72d267f36f8d8e854f1388c27e5690a2b5cf6d5ba350dd925c4d5e1b1966974d");
        assert_ne!(prk, extract(ikm, salt));
        let okm = expand(&prk, info, 65).unwrap();
        assert_eq!(hex(&okm), "e1fc88ddb20b8b27bcb92d75f257a55d6c5a99be33a67a73a3b99707d816f7365d6f2d71088033ffd13eef710ddee9bffd9e8682092e148fa2a75dd6c9127fdb6b");
        assert_ne!(okm, expand(&prk, b"caller info", 65).unwrap());
    }

    #[test]
    fn empty_inputs_and_output_boundaries() {
        let empty = extract(b"", b"");
        assert_eq!(hex(&empty), "b936cee86c9f87aa5d3c6f2e84cb5a4239a5fe50480a6ec66b70ab5b1f4ac6730c6c515421b327ec1d69402e53dfb49ad7381eb067b338fd7b0cb22247225d47");
        assert_eq!(hex(&expand(&empty, b"", 64).unwrap()), "9d73c98e791e80ebe5b4cb45693aa32fdd44b5fa3edab3ec82f9d0f4d66905e2215ad0d4ac20fe570da59a5d189fdde60e55f283703cd19bc95ebb16fc1c868e");
        let prk = extract(b"salt bytes", b"distinct input material");
        let info = b"caller info\0";
        assert!(expand(&prk, info, 0).unwrap().is_empty());
        let one = expand(&prk, info, 1).unwrap();
        let block = expand(&prk, info, 64).unwrap();
        let next = expand(&prk, info, 65).unwrap();
        assert_eq!(one, block[..1]);
        assert_eq!(block, next[..64]);
        let maximum = expand(&prk, info, 16320).unwrap();
        assert_eq!(maximum.len(), 16320);
        assert_eq!(hex(&maximum[16256..]), "b2bb888b8313c57cb02918c6db8d91a33adbfff6f876a4d169e0c832b6bd691307641d94a4d5db8b6efdf51d2919f22e27fb873bbd7bb78cde2de731db5ae506");
        assert!(expand(&prk, info, 16321).is_err());
        assert!(expand(&prk, info, usize::MAX).is_err());
    }
}
