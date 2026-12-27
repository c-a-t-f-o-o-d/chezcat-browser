//! RFC 5869 Extract-then-Expand with HMAC-SHA-384 and caller-supplied info.
//! TLS label encoding and WebCrypto policy belong to their callers.

use crate::random::hmac_sha384::{clear, hmac_sha384};

const HASH_BYTES: usize = 48;
const MAX_OUTPUT: usize = 255 * HASH_BYTES;

/// An absent salt uses HashLen zero octets. The 48-byte PRK is returned whole.
pub fn extract(salt: &[u8], ikm: &[u8]) -> [u8; HASH_BYTES] {
    if salt.is_empty() {
        hmac_sha384(&[0; HASH_BYTES], ikm)
    } else {
        hmac_sha384(salt, ikm)
    }
}

/// Expand a 48-byte PRK with exact info to at most 255 SHA-384 blocks.
/// Temporary block material is cleared before normal return; this is not a
/// guarantee that copies outside this function are erased.
pub fn expand(prk: &[u8; HASH_BYTES], info: &[u8], length: usize) -> Result<Vec<u8>, String> {
    if length > MAX_OUTPUT {
        return Err("HKDF-SHA384 output cannot exceed 12240 bytes.".into());
    }
    if length == 0 {
        return Ok(Vec::new());
    }
    let mut output = Vec::new();
    output.try_reserve_exact(length).map_err(|_| "Not enough memory for HKDF output.")?;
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
        let block = hmac_sha384(prk, &message);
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
        let ikm = b"distinct input material";
        let salt = b"salt bytes";
        let info = b"caller info\0";
        let prk = extract(salt, ikm);
        assert_eq!(hex(&prk), "47314a2ed90d4484febb0dfeb3b2a665ce297c934fac7aea08d6731e5bd9dd8b3a82fb976db6a8171e2a997edac195f0");
        assert_ne!(prk, extract(ikm, salt));
        let okm = expand(&prk, info, 49).unwrap();
        assert_eq!(hex(&okm), "99640e314da8c2e90767ad318b5e4ec26b8362cf123fc4acc6c14d7f4b1fe93f2e30bdb91f9151d3338f7e12ecd6459ec2");
        assert_ne!(okm, expand(&prk, b"caller info", 49).unwrap());
    }

    #[test]
    fn empty_inputs_and_output_boundaries() {
        let empty = extract(b"", b"");
        assert_eq!(hex(&empty), "6c1f2ee938fad2e24bd91298474382ca218c75db3d83e114b3d4367776d14d3551289e75e8209cd4b792302840234adc");
        assert_eq!(hex(&expand(&empty, b"", 48).unwrap()), "470cc65387ca4a10c7a68a3b5148c8e513daa63101000739c4c6659b8611888413b4617b1e75cf30370c2865d6d5eb49");
        let prk = extract(b"salt bytes", b"distinct input material");
        let info = b"caller info\0";
        assert!(expand(&prk, info, 0).unwrap().is_empty());
        let short = expand(&prk, info, 1).unwrap();
        let block = expand(&prk, info, 48).unwrap();
        let next = expand(&prk, info, 49).unwrap();
        assert_eq!(short, block[..1]);
        assert_eq!(block, next[..48]);
        let maximum = expand(&prk, info, 12240).unwrap();
        assert_eq!(maximum.len(), 12240);
        assert_eq!(hex(&maximum[12192..]), "f76fcc248af7dd98e420e4edbb222b133832ee93c1fdbcd98857b85dd4f3c0456bca75e3731aec0668ca3dcbef1c534f");
        assert!(expand(&prk, info, 12241).is_err());
        assert!(expand(&prk, info, usize::MAX).is_err());
    }
}
