//! Original P-521 KT-I/ECDSA signing with an independent random nonce.
//!
//! RFC 6090 section 5.4.2 supplies the signature relation and Appendix B
//! supplies the uniform nonce requirement. Domain parameters are NIST SP
//! 800-186 section 3.2.1.5. The browser's hash and raw signature encoding
//! remain separate. This module returns the two canonical signature integers.
//! <https://www.rfc-editor.org/rfc/rfc6090.html#section-5.4.2>
//! <https://doi.org/10.6028/NIST.SP.800-186>
//!
//! The private point multiplication below reuses this project's original
//! P-521 arithmetic. Fixed-limb order operations have no secret-indexed
//! lookup or secret-dependent loop bounds. Source structure and volatile
//! clearing do not establish compiler or hardware constant-time execution.

use std::sync::atomic::{compiler_fence, Ordering};

#[path = "crypto_p521_keypair.rs"]
mod private_point;

type Words = [u64; 9];
const N: Words = [
    0xbb6fb71e91386409,
    0x3bb5c9b8899c47ae,
    0x7fcc0148f709a5d0,
    0x51868783bf2f966b,
    0xfffffffffffffffa,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0x00000000000001ff,
];
// Montgomery radix 2^576, represented modulo the P-521 group order.
const R: Words = [
    0xfb80000000000000,
    0x28a2482470b763cd,
    0x17e2251b23bb31dc,
    0xca4019ff5b847b2d,
    0x02d73cbc3e206834,
    0,
    0,
    0,
    0,
];
const R2: Words = [
    0x137cd04dcf15dd04,
    0xf707badce5547ea3,
    0x12a78d38794573ff,
    0xd3721ef557f75e06,
    0xdd6e23d82e49c7db,
    0xcff3d142b7756e3e,
    0x5bcc6d61a8e567bc,
    0x2d8e03d1492d0d45,
    0x000000000000003d,
];
const N_MINUS_TWO: Words = [
    0xbb6fb71e91386407,
    0x3bb5c9b8899c47ae,
    0x7fcc0148f709a5d0,
    0x51868783bf2f966b,
    0xfffffffffffffffa,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0x00000000000001ff,
];
const MONT_FACTOR: u64 = 0x1d2f5ccd79a995c7;
const MAX_NONCES: usize = 128;

struct Nonce([u8; 66]);

impl Drop for Nonce {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

/// Canonical nonzero integers below the P-521 group order. A separate
/// consumer serializes them as fixed-width raw r||s when that is its contract.
pub(crate) struct Signature {
    r: [u8; 66],
    s: [u8; 66],
}

impl Signature {
    pub(crate) fn r(&self) -> &[u8; 66] { &self.r }
    pub(crate) fn s(&self) -> &[u8; 66] { &self.s }
}

/// Sign one already computed SHA-1, SHA-256, SHA-384 or SHA-512 digest. The
/// selected SHA digests are at most 512 bits, so every digest bit is used
/// as an unsigned big-endian integer below the 521-bit order.
/// Every attempt draws fresh OS entropy and rejects invalid candidates.
pub(crate) fn sign_digest(secret: &[u8; 66], digest: &[u8]) -> Result<Signature, String> {
    sign_with(secret, digest, crate::random::fill)
}

fn sign_with(
    secret: &[u8; 66],
    digest: &[u8],
    mut fill: impl FnMut(&mut [u8]) -> Result<(), String>,
) -> Result<Signature, String> {
    let d = scalar(secret).ok_or("P-521 ECDSA requires a private scalar in 1..n-1.")?;
    if !matches!(digest.len(), 20 | 32 | 48 | 64) {
        return Err("P-521 ECDSA requires a selected SHA digest width.".into());
    }
    let mut e_bytes = [0u8; 66];
    let used = digest.len().min(66);
    e_bytes[66 - used..].copy_from_slice(&digest[..used]);
    let e = Order::encode(reduce_once(from_be(&e_bytes), 0));
    let d = Order::encode(d);
    for _ in 0..MAX_NONCES {
        let mut candidate = Nonce([0; 66]);
        fill(&mut candidate.0)?;
        // Preserve exactly 521 uniform source bits before rejection.
        candidate.0[0] &= 0x01;
        let Some(k) = scalar(&candidate.0) else { continue };
        let public = private_point::public_key(&candidate.0)?;
        let mut x_bytes = [0u8; 66];
        x_bytes.copy_from_slice(&public[1..67]);
        let r_words = reduce_once(from_be(&x_bytes), 0);
        if zero_mask(r_words) != 0 { continue }
        let r = Order::encode(r_words);
        let k_inverse = Order::encode(k).inverse();
        let s_words = k_inverse.mul(e.add(d.mul(r))).decode();
        if zero_mask(s_words) != 0 { continue }
        return Ok(Signature { r: to_be(r_words), s: to_be(s_words) });
    }
    Err("P-521 ECDSA exhausted its finite random nonce budget.".into())
}

fn scalar(bytes: &[u8; 66]) -> Option<Words> {
    let words = from_be(bytes);
    let (_, borrow) = subtract_words(words, N);
    (borrow == 1 && zero_mask(words) == 0).then_some(words)
}

#[derive(Clone, Copy)]
struct Order(Words);

impl Order {
    const ONE: Self = Self(R);
    fn encode(words: Words) -> Self { Self(montgomery(words, R2)) }
    fn decode(self) -> Words { montgomery(self.0, [1, 0, 0, 0, 0, 0, 0, 0, 0]) }
    fn add(self, other: Self) -> Self {
        let mut sum = [0; 9];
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
        for bit in (0..521).rev() {
            let square = value.mul(value);
            let product = square.mul(self);
            let mask = 0u64.wrapping_sub((N_MINUS_TWO[bit / 64] >> (bit % 64)) & 1);
            value = Self(select_words(square.0, product.0, mask));
        }
        value
    }
}

fn from_be(bytes: &[u8; 66]) -> Words {
    let mut words = [0; 9];
    for (i, byte) in bytes.iter().rev().enumerate() {
        words[i / 8] |= (*byte as u64) << (8 * (i % 8));
    }
    words
}

fn to_be(words: Words) -> [u8; 66] {
    let mut bytes = [0; 66];
    for (i, byte) in bytes.iter_mut().rev().enumerate() {
        *byte = (words[i / 8] >> (8 * (i % 8))) as u8;
    }
    bytes
}

fn zero_mask(words: Words) -> u64 {
    let combined = words.iter().copied().fold(0, |combined, word| combined | word);
    let bit = (combined | combined.wrapping_neg()) >> 63;
    0u64.wrapping_sub(bit ^ 1)
}

fn subtract_word(a: u64, b: u64, borrow: u64) -> (u64, u64) {
    let value = (a as u128).wrapping_sub((b as u128) + borrow as u128);
    (value as u64, (value >> 127) as u64)
}

fn subtract_words(a: Words, b: Words) -> (Words, u64) {
    let mut difference = [0; 9];
    let mut borrow = 0;
    for i in 0..9 { (difference[i], borrow) = subtract_word(a[i], b[i], borrow); }
    (difference, borrow)
}

fn select_words(first: Words, second: Words, mask: u64) -> Words {
    let mut result = [0; 9];
    for i in 0..9 { result[i] = (first[i] & !mask) | (second[i] & mask); }
    result
}

fn reduce_once(low: Words, high: u64) -> Words {
    let (difference, borrow) = subtract_words(low, N);
    let (_, underflow) = subtract_word(high, 0, borrow);
    select_words(low, difference, 0u64.wrapping_sub(underflow ^ 1))
}

fn montgomery(a: Words, b: Words) -> Words {
    let mut product = [0u64; 19];
    for i in 0..9 {
        let mut carry = 0u128;
        for (j, word) in b.iter().enumerate() {
            let value = (a[i] as u128)
                .wrapping_mul(*word as u128)
                .wrapping_add(product[i + j] as u128)
                .wrapping_add(carry);
            product[i + j] = value as u64;
            carry = value >> 64;
        }
        for slot in product.iter_mut().skip(i + 9) {
            let value = (*slot as u128).wrapping_add(carry);
            *slot = value as u64;
            carry = value >> 64;
        }
    }
    for i in 0..9 {
        let factor = product[i].wrapping_mul(MONT_FACTOR);
        let mut carry = 0u128;
        for j in 0..9 {
            let value = (factor as u128)
                .wrapping_mul(N[j] as u128)
                .wrapping_add(product[i + j] as u128)
                .wrapping_add(carry);
            product[i + j] = value as u64;
            carry = value >> 64;
        }
        for slot in product.iter_mut().skip(i + 9) {
            let value = (*slot as u128).wrapping_add(carry);
            *slot = value as u64;
            carry = value >> 64;
        }
    }
    reduce_once([product[9], product[10], product[11], product[12], product[13], product[14], product[15], product[16], product[17]], product[18])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(value: u64) -> Words {
        [value, 0, 0, 0, 0, 0, 0, 0, 0]
    }

    fn digest_integer(digest: &[u8]) -> Words {
        let mut bytes = [0u8; 66];
        bytes[66 - digest.len()..].copy_from_slice(digest);
        from_be(&bytes)
    }

    fn check_equation(secret: &[u8; 66], digest: &[u8], nonce: &[u8; 66], signature: &Signature) {
        let d = Order::encode(scalar(secret).unwrap());
        let k = Order::encode(scalar(nonce).unwrap());
        let e = Order::encode(digest_integer(digest));
        let r_words = scalar(signature.r()).unwrap();
        let s_words = scalar(signature.s()).unwrap();
        let r = Order::encode(r_words);
        let s = Order::encode(s_words);
        let point = private_point::public_key(nonce).unwrap();
        let x: [u8; 66] = point[1..67].try_into().unwrap();
        assert_eq!(r_words, reduce_once(from_be(&x), 0));
        assert_eq!(k.mul(s).decode(), e.add(d.mul(r)).decode());
        assert_eq!(private_point::public_key(secret).unwrap()[0], 4);
    }

    #[test]
    fn order_arithmetic_and_inverse_boundaries() {
        let one = words(1);
        let minus_one = subtract_words(N, one).0;
        assert_eq!(Order::ONE.decode(), one);
        assert_eq!(Order::encode(minus_one).add(Order::ONE).decode(), [0; 9]);
        for value in [1, 2, 3, 17, u64::MAX] {
            let element = Order::encode(words(value));
            assert_eq!(element.mul(element.inverse()).decode(), one);
        }
    }

    #[test]
    fn fixed_nonce_matches_independent_signature_integers() {
        let secret = to_be(words(17));
        let nonce = to_be(words(2));
        let digest = [0x11; 64];
        let signature = sign_with(&secret, &digest, |output| {
            output.copy_from_slice(&nonce); Ok(())
        }).unwrap();
        assert_eq!(*signature.r(), [0x00,0x43,0x3c,0x21,0x90,0x24,0x27,0x7e,0x7e,0x68,0x2f,0xcb,0x28,0x81,0x48,0xc2,0x82,0x74,0x74,0x03,0x27,0x9b,0x1c,0xcc,0x06,0x35,0x2c,0x6e,0x55,0x05,0xd7,0x69,0xbe,0x97,0xb3,0xb2,0x04,0xda,0x6e,0xf5,0x55,0x07,0xaa,0x10,0x4a,0x3a,0x35,0xc5,0xaf,0x41,0xcf,0x2f,0xa3,0x64,0xd6,0x0f,0xd9,0x67,0xf4,0x3e,0x39,0x33,0xba,0x6d,0x78,0x3d]);
        assert_eq!(*signature.s(), [0x00,0x3b,0x87,0xa5,0xd1,0xbb,0xd8,0x3b,0xba,0xfe,0x1e,0xc7,0x60,0xd3,0x72,0xfd,0xdd,0x66,0x62,0xa3,0x59,0x2e,0xfd,0x4e,0xbd,0x4c,0x82,0x32,0x5b,0x3a,0x2f,0x8b,0x5c,0x97,0xae,0x6b,0x2a,0x45,0x78,0x7e,0x44,0xde,0x2e,0x46,0xfe,0x2e,0x5a,0x8f,0x34,0x67,0xad,0xe7,0xab,0xa9,0x1a,0x72,0xf8,0xcd,0x69,0x29,0xb7,0xa1,0xa7,0xf2,0xa2,0x86]);
        check_equation(&secret, &digest, &nonce, &signature);
    }

    #[test]
    fn digest_width_and_zero_signature_retry() {
        let digest = [1u8; 64];
        let e = Order::encode(digest_integer(&digest));
        let generator = private_point::public_key(&to_be(words(1))).unwrap();
        let x: [u8; 66] = generator[1..67].try_into().unwrap();
        let r = Order::encode(reduce_once(from_be(&x), 0));
        let negative_e = Order::encode(subtract_words(N, e.decode()).0);
        let secret = to_be(negative_e.mul(r.inverse()).decode());
        let mut calls = 0;
        let signature = sign_with(&secret, &digest, |output| {
            calls += 1;
            output.copy_from_slice(&to_be(words(calls)));
            Ok(())
        }).unwrap();
        assert_eq!(calls, 2);
        check_equation(&secret, &digest, &to_be(words(2)), &signature);
        for length in [0, 1, 19, 21, 31, 33, 47, 49, 63, 65] {
            assert!(sign_with(&secret, &vec![0; length], |_| panic!("bad digest")).is_err());
        }
        let short = [0x42; 20];
        let mut padded = [0u8; 32];
        padded[12..].copy_from_slice(&short);
        let first = sign_with(&secret, &short, |output| { output.copy_from_slice(&to_be(words(1))); Ok(()) }).unwrap();
        let second = sign_with(&secret, &padded, |output| { output.copy_from_slice(&to_be(words(1))); Ok(()) }).unwrap();
        assert_eq!(first.r(), second.r());
        assert_eq!(first.s(), second.s());
        let mut changed = [0u8; 64];
        changed[0] = 1;
        let altered = sign_with(&secret, &changed, |output| { output.copy_from_slice(&to_be(words(1))); Ok(()) }).unwrap();
        assert_ne!(altered.s(), second.s());
    }

    #[test]
    fn rejects_invalid_private_nonce_and_failed_entropy_without_signature() {
        let one = to_be(words(1));
        for invalid in [[0; 66], to_be(N), [255; 66]] {
            assert!(sign_with(&invalid, &[0; 64], |_| panic!("invalid private")).is_err());
        }
        let mut values = [[0; 66], to_be(N), [255; 66], one].into_iter();
        let signature = sign_with(&one, &[0; 64], |output| {
            output.copy_from_slice(&values.next().unwrap()); Ok(())
        }).unwrap();
        check_equation(&one, &[0; 64], &one, &signature);
        assert!(values.next().is_none());
        let mut calls = 0;
        let failure = sign_with(&one, &[0; 64], |output| {
            calls += 1; output[0] = 0xa5; Err("entropy failed".into())
        });
        assert_eq!(calls, 1);
        assert_eq!(failure.err().as_deref(), Some("entropy failed"));
        calls = 0;
        let exhausted = sign_with(&one, &[0; 64], |output| {
            calls += 1; output.fill(0); Ok(())
        });
        assert_eq!(calls, MAX_NONCES);
        assert_eq!(exhausted.err().as_deref(), Some("P-521 ECDSA exhausted its finite random nonce budget."));
    }

    #[test]
    fn os_random_signatures_are_canonical_and_distinct() {
        let secret = to_be(words(17));
        let digest = [0x5a; 64];
        let first = sign_digest(&secret, &digest).unwrap();
        let second = sign_digest(&secret, &digest).unwrap();
        for signature in [&first, &second] {
            assert!(scalar(signature.r()).is_some());
            assert!(scalar(signature.s()).is_some());
        }
        assert!(first.r() != second.r() || first.s() != second.s());
        assert_eq!(private_point::public_key(&secret).unwrap()[0], 4);
    }

    #[test]
    fn selected_longer_digests_match_the_nonce_equation() {
        let secret = to_be(subtract_words(N, words(1)).0);
        let nonce = to_be(words(17));
        for digest in [&[0x36; 48][..], &[0x79; 64][..]] {
            let signature = sign_with(&secret, digest, |output| {
                output.copy_from_slice(&nonce); Ok(())
            }).unwrap();
            check_equation(&secret, digest, &nonce, &signature);
        }
    }
}
