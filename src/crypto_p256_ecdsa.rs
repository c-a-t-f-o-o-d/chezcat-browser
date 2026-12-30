//! Original P-256 KT-I/ECDSA signing with an independent random nonce.
//!
//! RFC 6090 section 5.4.2 supplies the signature relation and Appendix B
//! supplies the uniform nonce requirement. Domain parameters are NIST SP
//! 800-186 section 3.2.1.3. The browser's hash and raw signature encoding
//! remain separate. This module returns the two canonical signature integers.
//! <https://www.rfc-editor.org/rfc/rfc6090.html#section-5.4.2>
//! <https://doi.org/10.6028/NIST.SP.800-186>
//!
//! The private point multiplication below reuses this project's original
//! P-256 arithmetic. Fixed-limb order operations have no secret-indexed
//! lookup or secret-dependent loop bounds. Source structure and volatile
//! clearing do not establish compiler or hardware constant-time execution.

use std::sync::atomic::{compiler_fence, Ordering};

#[path = "crypto_p256_ecdh.rs"]
mod private_point;

type Words = [u64; 4];
const N: Words = [
    0xf3b9cac2fc632551,
    0xbce6faada7179e84,
    0xffffffffffffffff,
    0xffffffff00000000,
];
// Montgomery radix 2^256, represented modulo the P-256 group order.
const R: Words = [
    0x0c46353d039cdaaf,
    0x4319055258e8617b,
    0x0000000000000000,
    0x00000000ffffffff,
];
const R2: Words = [
    0x83244c95be79eea2,
    0x4699799c49bd6fa6,
    0x2845b2392b6bec59,
    0x66e12d94f3d95620,
];
const N_MINUS_TWO: Words = [
    0xf3b9cac2fc63254f,
    0xbce6faada7179e84,
    0xffffffffffffffff,
    0xffffffff00000000,
];
const MONT_FACTOR: u64 = 0xccd1c8aaee00bc4f;
const MAX_NONCES: usize = 128;

struct Nonce([u8; 32]);

impl Drop for Nonce {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

/// Canonical nonzero integers below the P-256 group order. A separate
/// consumer serializes them as fixed-width raw r||s when that is its contract.
pub(crate) struct Signature {
    r: [u8; 32],
    s: [u8; 32],
}

impl Signature {
    pub(crate) fn r(&self) -> &[u8; 32] { &self.r }
    pub(crate) fn s(&self) -> &[u8; 32] { &self.s }
}

/// Sign one already computed SHA-1, SHA-256, SHA-384 or SHA-512 digest. The
/// first 256 digest bits are used when the digest is longer than the order;
/// a shorter digest is interpreted as its unsigned big-endian integer.
/// Every attempt draws fresh OS entropy and rejects invalid candidates.
pub(crate) fn sign_digest(secret: &[u8; 32], digest: &[u8]) -> Result<Signature, String> {
    sign_with(secret, digest, crate::random::fill)
}

fn sign_with(
    secret: &[u8; 32],
    digest: &[u8],
    mut fill: impl FnMut(&mut [u8]) -> Result<(), String>,
) -> Result<Signature, String> {
    let d = scalar(secret).ok_or("P-256 ECDSA requires a private scalar in 1..n-1.")?;
    if !matches!(digest.len(), 20 | 32 | 48 | 64) {
        return Err("P-256 ECDSA requires a selected SHA digest width.".into());
    }
    let mut e_bytes = [0u8; 32];
    let used = digest.len().min(32);
    e_bytes[32 - used..].copy_from_slice(&digest[..used]);
    let e = Order::encode(reduce_once(from_be(&e_bytes), 0));
    let d = Order::encode(d);
    for _ in 0..MAX_NONCES {
        let mut candidate = Nonce([0; 32]);
        fill(&mut candidate.0)?;
        let Some(k) = scalar(&candidate.0) else { continue };
        let public = private_point::public_key(&candidate.0)?;
        let mut x_bytes = [0u8; 32];
        x_bytes.copy_from_slice(&public[1..33]);
        let r_words = reduce_once(from_be(&x_bytes), 0);
        if zero_mask(r_words) != 0 { continue }
        let r = Order::encode(r_words);
        let k_inverse = Order::encode(k).inverse();
        let s_words = k_inverse.mul(e.add(d.mul(r))).decode();
        if zero_mask(s_words) != 0 { continue }
        return Ok(Signature { r: to_be(r_words), s: to_be(s_words) });
    }
    Err("P-256 ECDSA exhausted its finite random nonce budget.".into())
}

fn scalar(bytes: &[u8; 32]) -> Option<Words> {
    let words = from_be(bytes);
    let (_, borrow) = subtract_words(words, N);
    (borrow == 1 && zero_mask(words) == 0).then_some(words)
}

#[derive(Clone, Copy)]
struct Order(Words);

impl Order {
    const ONE: Self = Self(R);
    fn encode(words: Words) -> Self { Self(montgomery(words, R2)) }
    fn decode(self) -> Words { montgomery(self.0, [1, 0, 0, 0]) }
    fn add(self, other: Self) -> Self {
        let mut sum = [0; 4];
        let mut carry = 0u128;
        for (i, slot) in sum.iter_mut().enumerate() {
            let value = (self.0[i] as u128) + (other.0[i] as u128) + carry;
            *slot = value as u64;
            carry = value >> 64;
        }
        Self(reduce_once(sum, carry as u64))
    }
    fn mul(self, other: Self) -> Self { Self(montgomery(self.0, other.0)) }
    fn inverse(self) -> Self {
        // Prime-order Fermat inversion. Zero remains zero and callers never
        // admit zero nonces; both candidates are calculated for every bit.
        let mut value = Self::ONE;
        for bit in (0..256).rev() {
            let square = value.mul(value);
            let product = square.mul(self);
            let mask = 0u64.wrapping_sub((N_MINUS_TWO[bit / 64] >> (bit % 64)) & 1);
            value = Self(select_words(square.0, product.0, mask));
        }
        value
    }
}

fn from_be(bytes: &[u8; 32]) -> Words {
    let mut words = [0; 4];
    for (i, word) in words.iter_mut().enumerate() {
        let mut part = [0u8; 8];
        part.copy_from_slice(&bytes[24 - 8 * i..32 - 8 * i]);
        *word = u64::from_be_bytes(part);
    }
    words
}

fn to_be(words: Words) -> [u8; 32] {
    let mut bytes = [0; 32];
    for (i, word) in words.iter().enumerate() {
        bytes[24 - 8 * i..32 - 8 * i].copy_from_slice(&word.to_be_bytes());
    }
    bytes
}

fn zero_mask(words: Words) -> u64 {
    let combined = words[0] | words[1] | words[2] | words[3];
    let bit = (combined | combined.wrapping_neg()) >> 63;
    0u64.wrapping_sub(bit ^ 1)
}

fn subtract_word(a: u64, b: u64, borrow: u64) -> (u64, u64) {
    let value = (a as u128).wrapping_sub((b as u128) + borrow as u128);
    (value as u64, (value >> 127) as u64)
}

fn subtract_words(a: Words, b: Words) -> (Words, u64) {
    let mut difference = [0; 4];
    let mut borrow = 0;
    for i in 0..4 { (difference[i], borrow) = subtract_word(a[i], b[i], borrow); }
    (difference, borrow)
}

fn select_words(first: Words, second: Words, mask: u64) -> Words {
    let mut result = [0; 4];
    for i in 0..4 { result[i] = (first[i] & !mask) | (second[i] & mask); }
    result
}

fn reduce_once(low: Words, high: u64) -> Words {
    let (difference, borrow) = subtract_words(low, N);
    let (_, underflow) = subtract_word(high, 0, borrow);
    select_words(low, difference, 0u64.wrapping_sub(underflow ^ 1))
}

fn montgomery(a: Words, b: Words) -> Words {
    let mut product = [0u64; 9];
    for i in 0..4 {
        let mut carry = 0u128;
        for (j, word) in b.iter().enumerate() {
            let value = (a[i] as u128)
                .wrapping_mul(*word as u128)
                .wrapping_add(product[i + j] as u128)
                .wrapping_add(carry);
            product[i + j] = value as u64;
            carry = value >> 64;
        }
        for slot in product.iter_mut().skip(i + 4) {
            let value = (*slot as u128).wrapping_add(carry);
            *slot = value as u64;
            carry = value >> 64;
        }
    }
    for i in 0..4 {
        let factor = product[i].wrapping_mul(MONT_FACTOR);
        let mut carry = 0u128;
        for j in 0..4 {
            let value = (factor as u128)
                .wrapping_mul(N[j] as u128)
                .wrapping_add(product[i + j] as u128)
                .wrapping_add(carry);
            product[i + j] = value as u64;
            carry = value >> 64;
        }
        for slot in product.iter_mut().skip(i + 4) {
            let value = (*slot as u128).wrapping_add(carry);
            *slot = value as u64;
            carry = value >> 64;
        }
    }
    reduce_once([product[4], product[5], product[6], product[7]], product[8])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn der_integer(raw: &[u8; 32]) -> Vec<u8> {
        let first = raw.iter().position(|byte| *byte != 0).unwrap_or(31);
        let mut bytes = raw[first..].to_vec();
        if bytes[0] & 0x80 != 0 { bytes.insert(0, 0); }
        let mut encoded = vec![2, bytes.len() as u8];
        encoded.extend(bytes);
        encoded
    }

    fn verify(secret: &[u8; 32], digest: &[u8], signature: &Signature) {
        let mut integers = der_integer(signature.r());
        integers.extend(der_integer(signature.s()));
        let mut der = vec![0x30, integers.len() as u8];
        der.extend(integers);
        let public = private_point::public_key(secret).unwrap();
        crate::crypto_ec::verify(crate::crypto_ec::Curve::P256, &public, digest, &der).unwrap();
    }

    #[test]
    fn order_arithmetic_and_inverse_boundaries() {
        let one = [1, 0, 0, 0];
        let minus_one = subtract_words(N, one).0;
        assert_eq!(Order::ONE.decode(), one);
        assert_eq!(Order::encode(minus_one).add(Order::ONE).decode(), [0; 4]);
        for value in [1, 2, 3, 17, u64::MAX] {
            let element = Order::encode([value, 0, 0, 0]);
            assert_eq!(element.mul(element.inverse()).decode(), one);
        }
    }

    #[test]
    fn fixed_nonce_matches_independent_signature_integers() {
        let secret = to_be([17, 0, 0, 0]);
        let digest = [0x11; 32];
        let signature = sign_with(&secret, &digest, |output| {
            output.copy_from_slice(&to_be([2, 0, 0, 0])); Ok(())
        }).unwrap();
        assert_eq!(*signature.r(), [
            0x7c,0xf2,0x7b,0x18,0x8d,0x03,0x4f,0x7e,0x8a,0x52,0x38,0x03,0x04,0xb5,0x1a,0xc3,
            0xc0,0x89,0x69,0xe2,0x77,0xf2,0x1b,0x35,0xa6,0x0b,0x48,0xfc,0x47,0x66,0x99,0x78,
        ]);
        assert_eq!(*signature.s(), [
            0xae,0x95,0x9e,0xdc,0xb7,0x24,0xac,0x38,0xa0,0x43,0x64,0xa2,0x30,0x8b,0xec,0x09,
            0x57,0xf0,0x1f,0x2d,0xbb,0x3f,0xc4,0xff,0x36,0xde,0x2f,0x3e,0x74,0x15,0x9e,0x69,
        ]);
        verify(&secret, &digest, &signature);
    }

    #[test]
    fn digest_width_and_zero_signature_retry() {
        let secret = to_be([1, 0, 0, 0]);
        let mut zero_s_digest = to_be(subtract_words(N, private_point_gx()).0);
        let mut calls = 0;
        let signature = sign_with(&secret, &zero_s_digest, |output| {
            calls += 1;
            output.copy_from_slice(&to_be([calls, 0, 0, 0]));
            Ok(())
        }).unwrap();
        assert_eq!(calls, 2);
        verify(&secret, &zero_s_digest, &signature);
        zero_s_digest.fill(0);
        for length in [0, 1, 19, 21, 31, 33, 47, 49, 63, 65] {
            assert!(sign_with(&secret, &vec![0; length], |_| panic!("bad digest" )).is_err());
        }
        let short = [0x42; 20];
        assert!(sign_with(&secret, &short, |output| { output.copy_from_slice(&to_be([1,0,0,0])); Ok(()) }).is_ok());
        let long = [0x42; 64];
        let first = sign_with(&secret, &long, |output| { output.copy_from_slice(&to_be([1,0,0,0])); Ok(()) }).unwrap();
        let truncated = sign_with(&secret, &long[..32], |output| { output.copy_from_slice(&to_be([1,0,0,0])); Ok(()) }).unwrap();
        assert_eq!(first.r(), truncated.r());
        assert_eq!(first.s(), truncated.s());
    }

    fn private_point_gx() -> Words {
        from_be(&private_point::public_key(&to_be([1, 0, 0, 0])).unwrap()[1..33].try_into().unwrap())
    }

    #[test]
    fn rejects_invalid_private_nonce_and_failed_entropy_without_signature() {
        let one = to_be([1, 0, 0, 0]);
        for invalid in [[0; 32], to_be(N), [255; 32]] {
            assert!(sign_with(&invalid, &[0; 32], |_| panic!("invalid private")).is_err());
        }
        let mut values = [[0; 32], to_be(N), [255; 32], one].into_iter();
        let result = sign_with(&one, &[0; 32], |output| { output.copy_from_slice(&values.next().unwrap()); Ok(()) }).unwrap();
        assert_eq!(result.r(), &to_be(private_point_gx()));
        assert_eq!(result.s(), result.r());
        assert!(values.next().is_none());
        let mut calls = 0;
        let failure = sign_with(&one, &[0; 32], |output| { calls += 1; output[0]=0xa5; Err("entropy failed".into()) });
        assert_eq!(calls, 1);
        assert_eq!(failure.err().as_deref(), Some("entropy failed"));
        calls = 0;
        let exhausted = sign_with(&one, &[0; 32], |output| { calls += 1; output.fill(0); Ok(()) });
        assert_eq!(calls, MAX_NONCES);
        assert_eq!(exhausted.err().as_deref(), Some("P-256 ECDSA exhausted its finite random nonce budget."));
    }

    #[test]
    fn os_random_signatures_verify_with_actual_public_point() {
        let secret = to_be([17, 0, 0, 0]);
        let digest = [0x5a; 32];
        let first = sign_digest(&secret, &digest).unwrap();
        let second = sign_digest(&secret, &digest).unwrap();
        verify(&secret, &digest, &first);
        verify(&secret, &digest, &second);
        assert!(first.r() != second.r() || first.s() != second.s());
    }

    #[test]
    fn longer_selected_digests_verify_using_leftmost_order_bits() {
        let secret = to_be(subtract_words(N, [1, 0, 0, 0]).0);
        for digest in [&[0x36; 48][..], &[0x79; 64][..]] {
            let signature = sign_with(&secret, digest, |output| {
                output.copy_from_slice(&to_be([17, 0, 0, 0]));
                Ok(())
            }).unwrap();
            verify(&secret, digest, &signature);
        }
    }
}
