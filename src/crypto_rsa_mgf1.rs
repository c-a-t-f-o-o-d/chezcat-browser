// RFC 8017 section B.2.1. The selected schemes use the same hash for MGF1
// and their message encoding. Callers own the output and its lifetime.

use super::{digest, SigningHash};
use std::sync::atomic::{compiler_fence, Ordering};

const TOO_LONG: &str = "RSA MGF1 mask is too long.";

struct Input(Vec<u8>);

impl Drop for Input {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

struct Block([u8; 64]);

impl Drop for Block {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

/// RFC 8017 permits at most 2^32 hash outputs. This check is separate so the
/// boundary can be tested without allocating hundreds of gigabytes.
pub fn check_mask_length(hash: SigningHash, requested: u64) -> Result<(), String> {
    let (_, hash_len) = digest(hash, &[])?;
    if requested > (u64::from(u32::MAX) + 1) * hash_len as u64 {
        return Err(TOO_LONG.into());
    }
    Ok(())
}

fn apply(hash: SigningHash, seed: &[u8], output: &mut [u8], xor: bool) -> Result<(), String> {
    let requested = u64::try_from(output.len()).map_err(|_| TOO_LONG)?;
    check_mask_length(hash, requested)?;
    if output.is_empty() {
        return Ok(());
    }
    let (_, hash_len) = digest(hash, &[])?;
    let size = seed.len().checked_add(4).ok_or(TOO_LONG)?;
    let mut input = Input(Vec::new());
    input.0.try_reserve_exact(size).map_err(|_| "RSA MGF1 input allocation failed.")?;
    input.0.extend_from_slice(seed);
    input.0.extend_from_slice(&[0; 4]);
    for (index, chunk) in output.chunks_mut(hash_len).enumerate() {
        let counter = u32::try_from(index).map_err(|_| TOO_LONG)?;
        input.0[seed.len()..].copy_from_slice(&counter.to_be_bytes());
        let (bytes, length) = digest(hash, &input.0)?;
        debug_assert_eq!(length, hash_len);
        let block = Block(bytes);
        for (target, &mask) in chunk.iter_mut().zip(&block.0[..hash_len]) {
            if xor { *target ^= mask; } else { *target = mask; }
        }
    }
    Ok(())
}

/// Write exactly `output.len()` MGF1 octets from the caller's seed.
pub fn generate_into(hash: SigningHash, seed: &[u8], output: &mut [u8]) -> Result<(), String> {
    apply(hash, seed, output, false)
}

/// Apply the same canonical mask in place for selected PSS and OAEP encodings.
pub fn xor_into(hash: SigningHash, seed: &[u8], output: &mut [u8]) -> Result<(), String> {
    apply(hash, seed, output, true)
}

#[cfg(test)]
mod tests {
    use super::{check_mask_length, generate_into, xor_into, SigningHash};
    use crate::crypto_hash::Sha256;

    fn hex(input: &str) -> Vec<u8> {
        input.as_bytes().chunks_exact(2).map(|pair| {
            let digit = |byte: u8| (byte as char).to_digit(16).unwrap() as u8;
            digit(pair[0]) * 16 + digit(pair[1])
        }).collect()
    }

    #[test]
    fn independent_selected_hash_masks_and_xor() {
        // Python hashlib independently computed SHA-256 of each 130-byte mask.
        let cases = [
            (SigningHash::Sha1, "0247074eb054ed2c3645897a1ef7bd4eb48b17e2d342f3ae006be989fb64053b"),
            (SigningHash::Sha256, "b9915133f6d1cfca8fade42386823bd12e5ec9fdcb8cbedd78aa5c24dd42cc92"),
            (SigningHash::Sha384, "135cfa080a0191365558cc6d2e0ed96fd987a5261c3660e23852e100d7009fde"),
            (SigningHash::Sha512, "b11d51f8264c0968c6180e3fa552e95a7571e2b7eafc79a561156b99b4c36b68"),
        ];
        for (hash, expected) in cases {
            let mut mask = [0u8; 130];
            generate_into(hash, b"abc", &mut mask).unwrap();
            let mut checksum = Sha256::new();
            checksum.update(&mask).unwrap();
            assert_eq!(checksum.finalize().to_vec(), hex(expected));
            let mut again = [0x5au8; 130];
            xor_into(hash, b"abc", &mut again).unwrap();
            for (actual, wanted) in again.iter().zip(mask) {
                assert_eq!(*actual, wanted ^ 0x5a);
            }
            xor_into(hash, b"abc", &mut again).unwrap();
            assert_eq!(again, [0x5a; 130]);
        }
    }

    #[test]
    fn empty_and_mask_length_boundary() {
        let mut empty = [];
        generate_into(SigningHash::Sha256, b"", &mut empty).unwrap();
        let mut first = [0; 1];
        generate_into(SigningHash::Sha256, b"abc", &mut first).unwrap();
        let mut longer = [0; 130];
        generate_into(SigningHash::Sha256, b"abc", &mut longer).unwrap();
        assert_eq!(first[0], longer[0]);
        for (hash, width) in [(SigningHash::Sha1, 20), (SigningHash::Sha256, 32),
                              (SigningHash::Sha384, 48), (SigningHash::Sha512, 64)] {
            let max = (u64::from(u32::MAX) + 1) * width;
            assert!(check_mask_length(hash, max).is_ok());
            assert!(check_mask_length(hash, max + 1).is_err());
        }
    }
}
