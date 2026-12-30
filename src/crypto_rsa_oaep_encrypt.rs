// RFC 8017 section 7.1.1, selected RSAES-OAEP encryption with same-hash MGF1.
// This native producer accepts the caller's label exactly. Script-facing key
// metadata, promise and error translation remain with the browser consumer.

use super::{digest, integer::montgomery::Montgomery, integer::Integer, SigningHash, MAX_BYTES};
use std::sync::atomic::{compiler_fence, Ordering};

pub struct OaepCiphertext {
    bytes: [u8; MAX_BYTES],
    length: usize,
}

impl OaepCiphertext {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

impl Drop for OaepCiphertext {
    fn drop(&mut self) {
        for byte in &mut self.bytes {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

struct Encoding {
    bytes: [u8; MAX_BYTES],
}

impl Drop for Encoding {
    fn drop(&mut self) {
        for byte in &mut self.bytes {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

fn public_shape(modulus: &[u8], exponent: &[u8]) -> Result<(), String> {
    if !(128..=MAX_BYTES).contains(&modulus.len())
        || modulus[0] & 0x80 == 0
        || modulus[modulus.len() - 1] & 1 == 0
        || exponent.is_empty()
        || exponent[0] == 0
        || exponent[exponent.len() - 1] & 1 == 0
        || exponent == [1]
        || exponent.len() > modulus.len()
        || (exponent.len() == modulus.len() && exponent >= modulus)
    {
        return Err("Selected RSA-OAEP public key is invalid or outside the finite bound.".into());
    }
    Ok(())
}

/// Encrypt with a fresh, independently OS-random, hash-sized OAEP seed.
/// An absent label is the empty slice; a present label is hashed byte for byte.
pub fn encrypt_oaep_native(
    modulus: &[u8],
    exponent: &[u8],
    hash: SigningHash,
    message: &[u8],
    label: &[u8],
) -> Result<OaepCiphertext, String> {
    public_shape(modulus, exponent)?;
    let (_, hash_len) = digest(hash, &[])?;
    let capacity = modulus.len().checked_sub(2 * hash_len + 2)
        .ok_or("RSA-OAEP modulus is too short for selected hash.")?;
    if message.len() > capacity {
        return Err("RSA-OAEP message is too long for selected modulus and hash.".into());
    }
    let mut seed = Encoding { bytes: [0; MAX_BYTES] };
    crate::random::fill(&mut seed.bytes[..hash_len])?;
    encrypt_with_seed(modulus, exponent, hash, message, label, &seed.bytes[..hash_len])
}

fn xor_mgf1(hash: SigningHash, seed: &[u8], output: &mut [u8]) -> Result<(), String> {
    if seed.len() > MAX_BYTES - 4 || output.len() > MAX_BYTES {
        return Err("RSA-OAEP mask exceeds the selected finite bound.".into());
    }
    let (_, hash_len) = digest(hash, &[])?;
    let mut input = Encoding { bytes: [0; MAX_BYTES] };
    input.bytes[..seed.len()].copy_from_slice(seed);
    for (counter, chunk) in output.chunks_mut(hash_len).enumerate() {
        let counter = u32::try_from(counter).map_err(|_| "RSA-OAEP mask is too long.")?;
        let mut block = [0u8; 64];
        input.bytes[seed.len()..seed.len() + 4].copy_from_slice(&counter.to_be_bytes());
        let (digest_bytes, length) = digest(hash, &input.bytes[..seed.len() + 4])?;
        debug_assert_eq!(length, hash_len);
        block[..hash_len].copy_from_slice(&digest_bytes[..hash_len]);
        for (byte, mask_byte) in chunk.iter_mut().zip(&block[..hash_len]) {
            *byte ^= *mask_byte;
        }
        block.fill(0);
    }
    Ok(())
}

fn encrypt_with_seed(
    modulus: &[u8],
    exponent: &[u8],
    hash: SigningHash,
    message: &[u8],
    label: &[u8],
    seed: &[u8],
) -> Result<OaepCiphertext, String> {
    public_shape(modulus, exponent)?;
    let (label_hash, hash_len) = digest(hash, label)?;
    if seed.len() != hash_len {
        return Err("RSA-OAEP seed length must match selected hash.".into());
    }
    let capacity = modulus.len().checked_sub(2 * hash_len + 2)
        .ok_or("RSA-OAEP modulus is too short for selected hash.")?;
    if message.len() > capacity {
        return Err("RSA-OAEP message is too long for selected modulus and hash.".into());
    }
    let width = modulus.len();
    let db_len = width - hash_len - 1;
    let mut encoded = Encoding { bytes: [0; MAX_BYTES] };
    let (masked_seed, masked_db) = encoded.bytes[1..width].split_at_mut(hash_len);
    masked_db[..hash_len].copy_from_slice(&label_hash[..hash_len]);
    let separator = db_len - message.len() - 1;
    masked_db[separator] = 1;
    masked_db[separator + 1..].copy_from_slice(message);
    xor_mgf1(hash, seed, masked_db)?;
    masked_seed.copy_from_slice(seed);
    xor_mgf1(hash, masked_db, masked_seed)?;
    let context = Montgomery::new(modulus)?;
    let input = Integer::from_octets(&encoded.bytes[..width])?;
    let public = Integer::from_octets(exponent)?;
    let result = context.exponentiate_reduced(&input, &public);
    let mut ciphertext = OaepCiphertext { bytes: [0; MAX_BYTES], length: width };
    result.write_octets(&mut ciphertext.bytes[..width])?;
    Ok(ciphertext)
}

#[cfg(test)]
mod tests {
    use super::{encrypt_oaep_native, encrypt_with_seed, SigningHash};
    use crate::crypto_hash::Sha256;

    fn hex(input: &str) -> Vec<u8> {
        input.as_bytes().chunks_exact(2).map(|pair| {
            let digit = |byte: u8| (byte as char).to_digit(16).unwrap() as u8;
            digit(pair[0]) * 16 + digit(pair[1])
        }).collect()
    }

    // A test-only 2048-bit product of independently generated probable primes.
    // Python hashlib and integer pow supplied the independent OAEP oracles.
    const MODULUS: &str = concat!(
        "988258874c45e1c476e4411d50dacdeae9eb727578c3690386ab3af811c34821824a51b65e7595dc9517d2d0ae67687fdc2ec703de8b55248fdde1cccc5cfbe21a3c015f0e969238c70e0e97857a9b3af29a08426259c5678a542ea5aff9db48e8caa50dec3d8ccce7c1f8f3310adde541b0dee325f8a5d8811d202e9272af1ce80f3b640016ed362809d933edd0c61b347356488bf8f9da56cfe0dbd7c00e60c2625f0dde7fbb6a2673a1f781ea0462507e700e0f2a24af6db50677dec3a45536fbbe7b0ec03cd5ad4b479f12c1e7bd1f3c47ba18ea71be9f788c2edb4d2ae68f4c39c291ab7bea877bd991a3ff0cdf209c09faf2bf3f30546ffd29a1baa931"
    );

    #[test]
    fn independent_oaep_ciphertext_vectors_for_selected_hashes() {
        let n = hex(MODULUS);
        let e = [1, 0, 1];
        let choices = [
            (SigningHash::Sha1, 20, "f0956796799dd00e3fd62c5a8cb4ec7f928f867a39dfdec292b3bba56ad2f6b7"),
            (SigningHash::Sha256, 32, "949b9965e4ac9d2590f973697408f9a64dd26d95529c068d2f6654f561b3c802"),
            (SigningHash::Sha384, 48, "caad416e369a13ec0142a548ed9ab34e265c90714bbecebdcab8a3180607ff58"),
            (SigningHash::Sha512, 64, "0d068c6056689447e82b58844a049986e4cac541c3e2a0f6b9e7d18d3b40d744"),
        ];
        for (hash, hash_len, expected_digest) in choices {
            let seed: Vec<u8> = (0..hash_len as u8).collect();
            let cipher = encrypt_with_seed(&n, &e, hash, b"abc", b"caller-label", &seed).unwrap();
            assert_eq!(cipher.as_bytes().len(), n.len());
            let mut checksum = Sha256::new();
            checksum.update(cipher.as_bytes()).unwrap();
            assert_eq!(checksum.finalize().to_vec(), hex(expected_digest));
            let different_label = encrypt_with_seed(&n, &e, hash, b"abc", b"other-label", &seed).unwrap();
            assert_ne!(different_label.as_bytes(), cipher.as_bytes());
            let empty_label = encrypt_with_seed(&n, &e, hash, b"abc", b"", &seed).unwrap();
            assert_ne!(empty_label.as_bytes(), cipher.as_bytes());
            assert!(encrypt_with_seed(&n, &e, hash, b"abc", b"caller-label", &seed[1..]).is_err());
            let capacity = n.len() - 2 * hash_len - 2;
            assert!(encrypt_with_seed(&n, &e, hash, &vec![0; capacity], b"", &seed).is_ok());
            assert!(encrypt_with_seed(&n, &e, hash, &vec![0; capacity + 1], b"", &seed).is_err());
        }
    }

    #[test]
    fn public_key_and_finite_capacity_refuse_before_randomness() {
        let n = hex(MODULUS);
        let e = [1, 0, 1];
        assert!(encrypt_oaep_native(&[], &e, SigningHash::Sha256, b"a", b"").is_err());
        assert!(encrypt_oaep_native(&n[..127], &e, SigningHash::Sha256, b"a", b"").is_err());
        assert!(encrypt_oaep_native(&n, &[1], SigningHash::Sha256, b"a", b"").is_err());
        assert!(encrypt_oaep_native(&n, &[2], SigningHash::Sha256, b"a", b"").is_err());
        assert!(encrypt_oaep_native(&n, &e, SigningHash::Sha512, &vec![0; 127], b"").is_err());
        let cipher = encrypt_oaep_native(&n, &e, SigningHash::Sha512, b"abc", b"caller-label").unwrap();
        assert_eq!(cipher.as_bytes().len(), 256);
    }
}
