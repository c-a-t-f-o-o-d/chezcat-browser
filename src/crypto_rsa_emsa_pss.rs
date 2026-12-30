// RFC 8017 section 9.1.1, selected EMSA-PSS encoding with same-hash MGF1.
// The salt comes from the caller; the production signer obtains it from the
// operating-system random source. No alternate hash or trailer is accepted.

use super::super::{digest, SigningHash, MAX_BYTES};
use std::sync::atomic::{compiler_fence, Ordering};

pub struct EncodedPss {
    bytes: [u8; MAX_BYTES],
    length: usize,
}

impl EncodedPss {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

impl Drop for EncodedPss {
    fn drop(&mut self) {
        for byte in &mut self.bytes {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

pub fn encode_pss(
    hash: SigningHash,
    message: &[u8],
    modulus_bits: usize,
    salt: &[u8],
) -> Result<EncodedPss, String> {
    let em_bits = modulus_bits
        .checked_sub(1)
        .ok_or("RSA-PSS modulus has no encoded bit width.")?;
    let em_len = em_bits.div_ceil(8);
    if em_len > MAX_BYTES || !(1024..=4096).contains(&modulus_bits) {
        return Err("RSA-PSS modulus is outside the selected finite bound.".into());
    }
    let (message_hash, hash_len) = digest(hash, message)?;
    let db_len = em_len
        .checked_sub(hash_len + 1)
        .ok_or("RSA-PSS modulus is too short for selected hash.")?;
    if salt.len() > db_len.saturating_sub(1) {
        return Err("RSA-PSS salt length exceeds encoded message capacity.".into());
    }
    let mut preimage = [0u8; 8 + 64 + MAX_BYTES];
    preimage[8..8 + hash_len].copy_from_slice(&message_hash[..hash_len]);
    preimage[8 + hash_len..8 + hash_len + salt.len()].copy_from_slice(salt);
    let (h, length) = digest(hash, &preimage[..8 + hash_len + salt.len()])?;
    debug_assert_eq!(length, hash_len);
    let mut encoded = EncodedPss {
        bytes: [0; MAX_BYTES],
        length: em_len,
    };
    let separator = db_len - salt.len() - 1;
    encoded.bytes[separator] = 1;
    encoded.bytes[separator + 1..db_len].copy_from_slice(salt);
    let mut mgf_input = [0u8; 68];
    mgf_input[..hash_len].copy_from_slice(&h[..hash_len]);
    for (counter, chunk) in encoded.bytes[..db_len].chunks_mut(hash_len).enumerate() {
        mgf_input[hash_len..hash_len + 4].copy_from_slice(&(counter as u32).to_be_bytes());
        let (mask, mask_len) = digest(hash, &mgf_input[..hash_len + 4])?;
        debug_assert_eq!(mask_len, hash_len);
        for (byte, mask_byte) in chunk.iter_mut().zip(&mask[..hash_len]) {
            *byte ^= *mask_byte;
        }
    }
    encoded.bytes[0] &= 0xff >> (8 * em_len - em_bits);
    encoded.bytes[db_len..db_len + hash_len].copy_from_slice(&h[..hash_len]);
    encoded.bytes[em_len - 1] = 0xbc;
    preimage.fill(0);
    mgf_input.fill(0);
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::{encode_pss, SigningHash};

    #[test]
    fn exact_salt_capacity_and_trailer_bounds() {
        let salt = [7u8; 32];
        let encoded = encode_pss(SigningHash::Sha256, b"abc", 1024, &salt).unwrap();
        assert_eq!(encoded.as_bytes().len(), 128);
        assert_eq!(encoded.as_bytes()[127], 0xbc);
        assert_eq!(encoded.as_bytes()[0] & 0x80, 0);
        assert!(encode_pss(SigningHash::Sha256, b"abc", 1024, &[0; 95]).is_err());
        assert!(encode_pss(SigningHash::Sha512, b"abc", 1024, &[0; 63]).is_err());
        assert!(encode_pss(SigningHash::Sha256, b"abc", 1023, &salt).is_err());
        assert!(encode_pss(SigningHash::Sha256, b"abc", 4097, &salt).is_err());
    }
}
