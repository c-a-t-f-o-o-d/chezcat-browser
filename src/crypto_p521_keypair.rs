//! Original P-521 private scalar and point arithmetic, separate from the
//! variable-time ECDSA public-verification code.
//!
//! Domain parameters: NIST SP 800-186, section 3.2.1.5.
//! Group law and ECDH: Standards for Efficient Cryptography 1 (SEC 1),
//! version 2.0, sections 2.2.1, 3.2, and 3.3.1.
//! Peer validation: NIST SP 800-56A revision 3, section 5.6.2.3.4.
//! <https://doi.org/10.6028/NIST.SP.800-186>
//! <https://www.secg.org/sec1-v2.pdf>
//! <https://doi.org/10.6028/NIST.SP.800-56Ar3>
//!
//! Accepted private scalars run the same 521 double-and-add-always rounds.
//! Field operations use fixed limb/carry loops and masked corrections; point
//! exceptions are calculated and selected with masks. There are no secret
//! lookup tables or secret-dependent arithmetic loop bounds. This source-level
//! discipline is not a claim of compiler/hardware constant-time execution or
//! independent side-channel review. Stack/register copies are not guaranteed
//! to be erased. Browser key metadata and lifetime belong to its separate
//! consumer.

use std::sync::atomic::{compiler_fence, Ordering};

// Nine little-endian limbs; external scalars/coordinates are big-endian.
type Words = [u64; 9];

const P: Words = [
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0x00000000000001ff,
];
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
const B: Words = [
    0xef451fd46b503f00,
    0x3573df883d2c34f1,
    0x1652c0bd3bb1bf07,
    0x56193951ec7e937b,
    0xb8b489918ef109e1,
    0xa2da725b99b315f3,
    0x929a21a0b68540ee,
    0x953eb9618e1c9a1f,
    0x0000000000000051,
];
const GX: Words = [
    0xf97e7e31c2e5bd66,
    0x3348b3c1856a429b,
    0xfe1dc127a2ffa8de,
    0xa14b5e77efe75928,
    0xf828af606b4d3dba,
    0x9c648139053fb521,
    0x9e3ecb662395b442,
    0x858e06b70404e9cd,
    0x00000000000000c6,
];
const GY: Words = [
    0x88be94769fd16650,
    0x353c7086a272c240,
    0xc550b9013fad0761,
    0x97ee72995ef42640,
    0x17afbd17273e662c,
    0x98f54449579b4468,
    0x5c8a5fb42c7d1bd9,
    0x39296a789a3bc004,
    0x0000000000000118,
];

// Montgomery radix R=2^576. These constants are R mod p and R^2 mod p.
const R: Words = [
    0x0080000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
];
const R2: Words = [
    0x0000000000000000,
    0x0000400000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
];
const P_MINUS_TWO: Words = [
    0xfffffffffffffffd,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0x00000000000001ff,
];

const MAX_KEY_CANDIDATES: usize = 128;

struct Candidate([u8; 66]);

impl Drop for Candidate {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

/// One actual P-521 scalar and its matching uncompressed public point.
/// Neither member is returned until both have passed native validation.
pub(crate) struct KeyPair {
    private: [u8; 66],
    public: [u8; 133],
}

impl KeyPair {
    pub(crate) fn private_key(&self) -> &[u8; 66] {
        &self.private
    }
    pub(crate) fn public_key(&self) -> &[u8; 133] {
        &self.public
    }
}

impl Drop for KeyPair {
    fn drop(&mut self) {
        for byte in &mut self.private {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

/// Draw an independent uniform 521-bit candidate for each attempt. Rejection
/// of zero and values at or above the P-521 order avoids modulo bias. The
/// finite retry budget turns a persistently invalid source into a refusal.
pub(crate) fn generate_key_pair() -> Result<KeyPair, String> {
    generate_with(crate::random::fill)
}

fn generate_with(mut fill: impl FnMut(&mut [u8]) -> Result<(), String>) -> Result<KeyPair, String> {
    for _ in 0..MAX_KEY_CANDIDATES {
        let mut candidate = Candidate([0; 66]);
        fill(&mut candidate.0)?;
        // Keep exactly 521 uniform source bits before rejection.
        candidate.0[0] &= 0x01;
        if scalar(&candidate.0).is_err() {
            continue;
        }
        let public = public_key(&candidate.0)?;
        let mut private = [0; 66];
        private.copy_from_slice(&candidate.0);
        return Ok(KeyPair { private, public });
    }
    Err("P-521 key generation exhausted its finite candidate budget.".into())
}

/// Produce an uncompressed SEC1 P-521 public key. The input is a big-endian
/// scalar, strictly 1 <= d < n. This validates an existing scalar; the pair
/// producer above draws independent OS candidates without modulo bias.
pub(crate) fn public_key(secret: &[u8; 66]) -> Result<[u8; 133], String> {
    let scalar = scalar(secret)?;
    let base = Affine {
        x: Field::encode(GX),
        y: Field::encode(GY),
    };
    let point = multiply(&scalar, base);
    let (x, y) = point.affine()?;
    let mut encoded = [0u8; 133];
    encoded[0] = 4;
    encoded[1..67].copy_from_slice(&to_be(x.decode()));
    encoded[67..].copy_from_slice(&to_be(y.decode()));
    Ok(encoded)
}

/// Validate the finite uncompressed peer point, multiply it by a canonical
/// private scalar, and return the affine x coordinate padded to 66 bytes.
/// P-521 has prime order and cofactor one: every accepted finite curve point
/// belongs to the required subgroup. This is the ECDH field element, not a
/// directly usable encryption key; a future consumer supplies key derivation.
pub(crate) fn shared_secret(secret: &[u8; 66], peer: &[u8]) -> Result<[u8; 66], String> {
    let scalar = scalar(secret)?;
    let public = peer_point(peer)?;
    let point = multiply(&scalar, public);
    // This guard is unreachable for a valid scalar and validated P-521 point,
    // but keeps any invalid arithmetic result from becoming a TLS secret.
    if point.z.zero_mask() != 0 {
        return Err("P-521 ECDH produced the point at infinity.".into());
    }
    let reciprocal = point.z.inverse();
    let x = point.x.mul(reciprocal.square());
    Ok(to_be(x.decode()))
}

fn scalar(bytes: &[u8; 66]) -> Result<Words, String> {
    let value = from_be(bytes);
    let (_, below_n) = subtract_words(value, N);
    let valid = below_n & (!zero_mask(value) & 1);
    // Only the invalid/valid distinction is exposed. All valid scalars take
    // the same arithmetic schedule, including scalars with leading zeroes.
    if valid == 0 {
        return Err("A P-521 private scalar must be in the range 1..n-1.".into());
    }
    Ok(value)
}

fn peer_point(bytes: &[u8]) -> Result<Affine, String> {
    if bytes.len() != 133 || bytes[0] != 4 {
        return Err("P-521 ECDH requires a 133-byte uncompressed SEC1 peer point.".into());
    }
    let mut x_bytes = [0u8; 66];
    let mut y_bytes = [0u8; 66];
    x_bytes.copy_from_slice(&bytes[1..67]);
    y_bytes.copy_from_slice(&bytes[67..]);
    let x = from_be(&x_bytes);
    let y = from_be(&y_bytes);
    let (_, x_below_p) = subtract_words(x, P);
    let (_, y_below_p) = subtract_words(y, P);
    if (x_below_p & y_below_p) == 0 {
        return Err("P-521 peer coordinates must be below the field modulus.".into());
    }
    let x = Field::encode(x);
    let y = Field::encode(y);
    let rhs = x.square().mul(x).sub(x.add(x).add(x)).add(Field::encode(B));
    if y.square().sub(rhs).zero_mask() == 0 {
        return Err("The P-521 peer point is not on the curve.".into());
    }
    Ok(Affine { x, y })
}

#[derive(Clone, Copy)]
struct Field(Words);

impl Field {
    const ZERO: Self = Self([0; 9]);
    const ONE: Self = Self(R);

    fn encode(canonical: Words) -> Self {
        Self(montgomery(canonical, R2))
    }

    fn decode(self) -> Words {
        montgomery(self.0, [1, 0, 0, 0, 0, 0, 0, 0, 0])
    }

    fn add(self, other: Self) -> Self {
        let mut sum = [0; 9];
        let mut carry = 0u128;
        for (i, slot) in sum.iter_mut().enumerate() {
            let value = (self.0[i] as u128)
                .wrapping_add(other.0[i] as u128)
                .wrapping_add(carry);
            *slot = value as u64;
            carry = value >> 64;
        }
        Self(reduce_once(sum, carry as u64))
    }

    fn sub(self, other: Self) -> Self {
        let (mut difference, borrow) = subtract_words(self.0, other.0);
        let mask = 0u64.wrapping_sub(borrow);
        let mut carry = 0u128;
        for i in 0..9 {
            let value = (difference[i] as u128)
                .wrapping_add((P[i] & mask) as u128)
                .wrapping_add(carry);
            difference[i] = value as u64;
            carry = value >> 64;
        }
        Self(difference)
    }

    fn mul(self, other: Self) -> Self {
        Self(montgomery(self.0, other.0))
    }

    fn square(self) -> Self {
        self.mul(self)
    }

    fn inverse(self) -> Self {
        // Fermat inversion with the public exponent p-2. Both candidates are
        // calculated in every iteration; zero maps to zero, never a panic.
        let mut value = Self::ONE;
        for bit in (0..521).rev() {
            let squared = value.square();
            let multiplied = squared.mul(self);
            let mask = 0u64.wrapping_sub((P_MINUS_TWO[bit / 64] >> (bit % 64)) & 1);
            value = squared.select(multiplied, mask);
        }
        value
    }

    fn zero_mask(self) -> u64 {
        zero_mask(self.0)
    }

    fn select(self, other: Self, mask: u64) -> Self {
        Self(select_words(self.0, other.0, mask))
    }
}

#[derive(Clone, Copy)]
struct Affine {
    x: Field,
    y: Field,
}

#[derive(Clone, Copy)]
struct Jacobian {
    // x_affine=X/Z^2, y_affine=Y/Z^3; Z=0 represents infinity.
    x: Field,
    y: Field,
    z: Field,
}

impl Jacobian {
    const INFINITY: Self = Self {
        x: Field::ZERO,
        y: Field::ZERO,
        z: Field::ZERO,
    };

    fn from_affine(point: Affine) -> Self {
        Self {
            x: point.x,
            y: point.y,
            z: Field::ONE,
        }
    }

    fn select(self, other: Self, mask: u64) -> Self {
        Self {
            x: self.x.select(other.x, mask),
            y: self.y.select(other.y, mask),
            z: self.z.select(other.z, mask),
        }
    }

    fn double(self) -> Self {
        // The affine tangent (3*x^2-3)/(2*y), with denominators carried in Z.
        let z2 = self.z.square();
        let y2 = self.y.square();
        let xy2 = self.x.mul(y2);
        let four_xy2 = xy2.add(xy2).add(xy2.add(xy2));
        let slope = self.x.sub(z2).mul(self.x.add(z2));
        let slope = slope.add(slope).add(slope);
        let x = slope.square().sub(four_xy2.add(four_xy2));
        let y4 = y2.square();
        let twice_y4 = y4.add(y4);
        let four_y4 = twice_y4.add(twice_y4);
        let y = slope.mul(four_xy2.sub(x)).sub(four_y4.add(four_y4));
        let yz = self.y.mul(self.z);
        let result = Self {
            x,
            y,
            z: yz.add(yz),
        };
        // Infinity and vertical tangents are selected without branching.
        result.select(Self::INFINITY, self.z.zero_mask() | self.y.zero_mask())
    }

    fn add_affine(self, other: Affine) -> Self {
        // Align the other point to our denominator, then apply the chord law.
        let z2 = self.z.square();
        let h = other.x.mul(z2).sub(self.x);
        let r = other.y.mul(z2.mul(self.z)).sub(self.y);
        let h2 = h.square();
        let h3 = h2.mul(h);
        let xh2 = self.x.mul(h2);
        let x = r.square().sub(h3).sub(xh2.add(xh2));
        let y = r.mul(xh2.sub(x)).sub(self.y.mul(h3));
        let ordinary = Self {
            x,
            y,
            z: self.z.mul(h),
        };
        let same_x = h.zero_mask();
        let same_y = r.zero_mask();
        // All candidates are calculated regardless of the intermediate point:
        // equal points double, opposites give infinity, infinity plus Q is Q.
        let doubled = self.double();
        ordinary
            .select(Self::INFINITY, same_x & !same_y)
            .select(doubled, same_x & same_y)
            .select(Self::from_affine(other), self.z.zero_mask())
    }

    fn affine(self) -> Result<(Field, Field), String> {
        // Accepted scalars and curve points cannot produce infinity. Retain a
        // failure guard rather than serializing an invalid arithmetic result.
        if self.z.zero_mask() != 0 {
            return Err("P-521 key generation produced the point at infinity.".into());
        }
        let reciprocal = self.z.inverse();
        let reciprocal2 = reciprocal.square();
        Ok((
            self.x.mul(reciprocal2),
            self.y.mul(reciprocal2.mul(reciprocal)),
        ))
    }
}

fn multiply(scalar: &Words, base: Affine) -> Jacobian {
    let mut result = Jacobian::INFINITY;
    for bit in (0..521).rev() {
        let doubled = result.double();
        let added = doubled.add_affine(base);
        let mask = 0u64.wrapping_sub((scalar[bit / 64] >> (bit % 64)) & 1);
        result = doubled.select(added, mask);
    }
    result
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
    let nonzero_bit = (combined | combined.wrapping_neg()) >> 63;
    0u64.wrapping_sub(nonzero_bit ^ 1)
}

fn select_words(first: Words, second: Words, mask: u64) -> Words {
    let mut result = [0; 9];
    for i in 0..9 {
        result[i] = (first[i] & !mask) | (second[i] & mask);
    }
    result
}

fn subtract_word(a: u64, b: u64, borrow: u64) -> (u64, u64) {
    // The mathematical difference is in [-2^64, 2^64-1], so bit 127 of its
    // wrapping u128 representation exactly identifies a negative difference.
    let value = (a as u128).wrapping_sub((b as u128).wrapping_add(borrow as u128));
    (value as u64, (value >> 127) as u64)
}

fn subtract_words(a: Words, b: Words) -> (Words, u64) {
    let mut difference = [0; 9];
    let mut borrow = 0;
    for i in 0..9 {
        (difference[i], borrow) = subtract_word(a[i], b[i], borrow);
    }
    (difference, borrow)
}

fn reduce_once(low: Words, high: u64) -> Words {
    // Input is strictly below 2p, including its possible 577th bit. Treating
    // that bit as a tenth limb avoids losing the carry near the modulus.
    let (difference, borrow) = subtract_words(low, P);
    let (_, underflow) = subtract_word(high, 0, borrow);
    let use_difference = 0u64.wrapping_sub(underflow ^ 1);
    select_words(low, difference, use_difference)
}

fn montgomery(a: Words, b: Words) -> Words {
    // A nineteenth limb holds the final carry during reduction. Every carry loop
    // walks to its fixed public endpoint, even after the carry becomes zero.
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
    // p[0]=-1 (mod 2^64), so -p[0]^-1=1. Adding that multiple of p cancels
    // the low limb. After nine cancellations the result is a*b/R, below 2p.
    for i in 0..9 {
        let factor = product[i];
        let mut carry = 0u128;
        for j in 0..9 {
            let value = (factor as u128)
                .wrapping_mul(P[j] as u128)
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
    reduce_once(
        [
            product[9], product[10], product[11], product[12], product[13],
            product[14], product[15], product[16], product[17],
        ],
        product[18],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generator() -> Affine {
        Affine {
            x: Field::encode(GX),
            y: Field::encode(GY),
        }
    }

    #[test]
    fn pair_rejects_candidates_without_modulo_bias() {
        let one = to_be([1, 0, 0, 0, 0, 0, 0, 0, 0]);
        let mut values = [[0; 66], to_be(N), [255; 66], one].into_iter();
        let pair = generate_with(|output| {
            output.copy_from_slice(&values.next().expect("candidate budget"));
            Ok(())
        })
        .unwrap();
        assert_eq!(pair.private_key(), &one);
        assert_eq!(&pair.public_key()[1..67], &to_be(GX));
        assert_eq!(&pair.public_key()[67..], &to_be(GY));
        assert!(values.next().is_none());
    }

    #[test]
    fn pair_provider_failure_and_candidate_exhaustion_return_nothing() {
        let mut calls = 0;
        let failure = generate_with(|output| {
            calls += 1;
            output[..8].fill(0xa5);
            Err("injected entropy failure".into())
        });
        assert_eq!(calls, 1);
        assert_eq!(failure.err().as_deref(), Some("injected entropy failure"));

        calls = 0;
        let exhausted = generate_with(|output| {
            calls += 1;
            output.fill(0);
            Ok(())
        });
        assert_eq!(calls, MAX_KEY_CANDIDATES);
        assert_eq!(
            exhausted.err().as_deref(),
            Some("P-521 key generation exhausted its finite candidate budget.")
        );
    }

    #[test]
    fn os_random_pair_has_matching_canonical_public_point() {
        let pair = generate_key_pair().unwrap();
        assert!(scalar(pair.private_key()).is_ok());
        assert_eq!(public_key(pair.private_key()).unwrap(), *pair.public_key());
        assert!(peer_point(pair.public_key()).is_ok());
        assert_eq!(pair.public_key()[0], 4);
        assert_eq!(pair.public_key().len(), 133);
    }

    const INDEPENDENT_POINTS: [(u64, [u8; 66], [u8; 66]); 3] = [
        (2, [0x00, 0x43, 0x3c, 0x21, 0x90, 0x24, 0x27, 0x7e, 0x7e, 0x68, 0x2f, 0xcb, 0x28, 0x81, 0x48, 0xc2, 0x82, 0x74, 0x74, 0x03, 0x27, 0x9b, 0x1c, 0xcc, 0x06, 0x35, 0x2c, 0x6e, 0x55, 0x05, 0xd7, 0x69, 0xbe, 0x97, 0xb3, 0xb2, 0x04, 0xda, 0x6e, 0xf5, 0x55, 0x07, 0xaa, 0x10, 0x4a, 0x3a, 0x35, 0xc5, 0xaf, 0x41, 0xcf, 0x2f, 0xa3, 0x64, 0xd6, 0x0f, 0xd9, 0x67, 0xf4, 0x3e, 0x39, 0x33, 0xba, 0x6d, 0x78, 0x3d], [0x00, 0xf4, 0xbb, 0x8c, 0xc7, 0xf8, 0x6d, 0xb2, 0x67, 0x00, 0xa7, 0xf3, 0xec, 0xee, 0xee, 0xd3, 0xf0, 0xb5, 0xc6, 0xb5, 0x10, 0x7c, 0x4d, 0xa9, 0x77, 0x40, 0xab, 0x21, 0xa2, 0x99, 0x06, 0xc4, 0x2d, 0xbb, 0xb3, 0xe3, 0x77, 0xde, 0x9f, 0x25, 0x1f, 0x6b, 0x93, 0x93, 0x7f, 0xa9, 0x9a, 0x32, 0x48, 0xf4, 0xea, 0xfc, 0xbe, 0x95, 0xed, 0xc0, 0xf4, 0xf7, 0x1b, 0xe3, 0x56, 0xd6, 0x61, 0xf4, 0x1b, 0x02]),
        (17, [0x01, 0xb0, 0x0d, 0xdb, 0x70, 0x7f, 0x13, 0x0e, 0xda, 0x13, 0xa0, 0xb8, 0x74, 0x64, 0x59, 0x23, 0x90, 0x6a, 0x99, 0xee, 0x9e, 0x26, 0x9f, 0xa2, 0xb3, 0xb4, 0xd6, 0x65, 0x24, 0xf2, 0x69, 0x25, 0x08, 0x58, 0x76, 0x0a, 0x69, 0xe6, 0x74, 0xfe, 0x02, 0x87, 0xdf, 0x4e, 0x79, 0x9b, 0x56, 0x81, 0x38, 0x0f, 0xf8, 0xc3, 0x04, 0x2a, 0xf0, 0xd1, 0xa4, 0x10, 0x76, 0xf8, 0x17, 0xa8, 0x53, 0x11, 0x0a, 0xe0], [0x00, 0x85, 0x68, 0x3f, 0x1d, 0x7d, 0xb1, 0x65, 0x76, 0xdb, 0xc1, 0x11, 0xd4, 0xe4, 0xae, 0xdd, 0xd1, 0x06, 0xb7, 0x99, 0x53, 0x4c, 0xf6, 0x99, 0x10, 0xa9, 0x8d, 0x68, 0xac, 0x2b, 0x22, 0xa1, 0x32, 0x3d, 0xf9, 0xda, 0x56, 0x4e, 0xf6, 0xdd, 0x0b, 0xf0, 0xd2, 0xf6, 0x75, 0x7f, 0x16, 0xad, 0xf4, 0x20, 0xe6, 0x90, 0x55, 0x94, 0xc2, 0xb7, 0x55, 0xf5, 0x35, 0xb9, 0xcb, 0x7c, 0x70, 0xe6, 0x46, 0x47]),
        (65537, [0x00, 0xde, 0xf0, 0x4d, 0x88, 0xba, 0x07, 0xca, 0xce, 0xc8, 0x55, 0x2e, 0xd9, 0x86, 0xff, 0x6e, 0x23, 0xa9, 0x20, 0xf8, 0x71, 0xf4, 0x64, 0xb8, 0x82, 0x10, 0xa6, 0x9f, 0x52, 0xd3, 0xb6, 0x8c, 0x59, 0x00, 0x70, 0x6a, 0xad, 0xe4, 0xce, 0x0d, 0x55, 0x4a, 0xd5, 0xaa, 0x07, 0x04, 0xb7, 0xaa, 0xdd, 0xfe, 0xf2, 0x37, 0xe2, 0x0c, 0x9d, 0xcc, 0xe2, 0x09, 0x0e, 0x2c, 0x08, 0x9f, 0x5b, 0xc2, 0xa8, 0xfe], [0x01, 0x6c, 0x7e, 0xb5, 0x11, 0x4f, 0x9e, 0xe6, 0x04, 0x83, 0x0a, 0xa5, 0x86, 0x8c, 0x46, 0x90, 0x01, 0x43, 0xa8, 0xd0, 0x3a, 0x4a, 0xf4, 0x82, 0x81, 0xa8, 0xd6, 0x04, 0x61, 0x49, 0x42, 0xa2, 0x98, 0x47, 0xaa, 0xe7, 0x09, 0xb3, 0x2b, 0xa2, 0x5b, 0x4a, 0xcc, 0x55, 0xbe, 0xec, 0xf3, 0x9f, 0x7d, 0xfe, 0xbc, 0x14, 0xa5, 0x02, 0xfe, 0xd3, 0xe3, 0xf0, 0xac, 0xfa, 0x75, 0x61, 0xd1, 0x46, 0x4b, 0x2c]),
    ];

    #[test]
    fn small_scalars_match_independent_affine_vectors() {
        // Independently calculated from the published P-521 generator and
        // affine chord/tangent law, with Python big integers, before coding.
        for (value, expected_x, expected_y) in INDEPENDENT_POINTS {
            let scalar = to_be([value, 0, 0, 0, 0, 0, 0, 0, 0]);
            let ours = public_key(&scalar).unwrap();
            assert_eq!(&ours[1..67], &expected_x);
            assert_eq!(&ours[67..], &expected_y);
        }
    }

    #[test]
    fn scalar_boundaries_and_generator() {
        let one = to_be([1, 0, 0, 0, 0, 0, 0, 0, 0]);
        let public = public_key(&one).unwrap();
        assert_eq!(&public[1..67], &to_be(GX));
        assert_eq!(&public[67..], &to_be(GY));
        let last = to_be(subtract_words(N, [1, 0, 0, 0, 0, 0, 0, 0, 0]).0);
        let negative = public_key(&last).unwrap();
        assert_eq!(&negative[1..67], &to_be(GX));
        assert_eq!(&negative[67..], &to_be(subtract_words(P, GY).0));
        for invalid in [[0u8; 66], to_be(N), [255u8; 66]] {
            assert!(public_key(&invalid).is_err());
            assert!(shared_secret(&invalid, &public).is_err());
        }
        assert_eq!(shared_secret(&one, &public).unwrap(), to_be(GX));
        assert_eq!(shared_secret(&last, &public).unwrap(), to_be(GX));
    }

    #[test]
    fn rfc5903_p521_ecdh_both_parties() {
        // RFC 5903 section 8.3 publishes independent scalar/public pairs and
        // their shared affine x. SEC1 adds the uncompressed point prefix.
        fn bytes<const N: usize>(hex: &str) -> [u8; N] {
            assert_eq!(hex.len(), 2 * N);
            let mut output = [0; N];
            for (index, byte) in output.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&hex[2 * index..2 * index + 2], 16).unwrap();
            }
            output
        }

        let initiator = bytes::<66>(concat!(
            "0037ADE9319A89F4DABDB3EF411AACCCA5123C61ACAB57B5393DCE47608172A0",
            "95AA85A30FE1C2952C6771D937BA9777F5957B2639BAB072462F68C27A57382D",
            "4A52"
        ));
        let responder = bytes::<66>(concat!(
            "0145BA99A847AF43793FDD0E872E7CDFA16BE30FDC780F97BCCC3F078380201E",
            "9C677D600B343757A3BDBF2A3163E4C2F869CCA7458AA4A4EFFC311F5CB15168",
            "5EB9"
        ));
        let initiator_public = bytes::<133>(concat!(
            "04",
            "0015417E84DBF28C0AD3C278713349DC7DF153C897A1891BD98BAB4357C9ECBE",
            "E1E3BF42E00B8E380AEAE57C2D107564941885942AF5A7F4601723C4195D176C",
            "ED3E",
            "017CAE20B6641D2EEB695786D8C946146239D099E18E1D5A514C739D7CB4A10A",
            "D8A788015AC405D7799DC75E7B7D5B6CF2261A6A7F1507438BF01BEB6CA3926F",
            "9582"
        ));
        let responder_public = bytes::<133>(concat!(
            "04",
            "00D0B3975AC4B799F5BEA16D5E13E9AF971D5E9B984C9F39728B5E5739735A21",
            "9B97C356436ADC6E95BB0352F6BE64A6C2912D4EF2D0433CED2B6171640012D9",
            "460F",
            "015C68226383956E3BD066E797B623C27CE0EAC2F551A10C2C724D9852077B87",
            "220B6536C5C408A1D2AEBB8E86D678AE49CB57091F4732296579AB44FCD17F0F",
            "C56A"
        ));
        let shared_x = bytes::<66>(concat!(
            "01144C7D79AE6956BC8EDB8E7C787C4521CB086FA64407F97894E5E6B2D79B04",
            "D1427E73CA4BAA240A34786859810C06B3C715A3A8CC3151F2BEE417996D19F3",
            "DDEA"
        ));

        assert_eq!(public_key(&initiator).unwrap(), initiator_public);
        assert_eq!(public_key(&responder).unwrap(), responder_public);
        assert_eq!(shared_secret(&initiator, &responder_public).unwrap(), shared_x);
        assert_eq!(shared_secret(&responder, &initiator_public).unwrap(), shared_x);
    }

    #[test]
    fn field_carry_borrow_and_inverse_boundaries() {
        let minus_one = Field::encode(subtract_words(P, [1, 0, 0, 0, 0, 0, 0, 0, 0]).0);
        assert_eq!(Field::ONE.decode(), [1, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(minus_one.add(Field::ONE).decode(), [0; 9]);
        assert_eq!(minus_one.square().decode(), [1, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(Field::ZERO.sub(Field::ONE).decode(), minus_one.decode());
        assert_eq!(minus_one.add(minus_one).decode(), P_MINUS_TWO);
        assert_eq!(minus_one.inverse().decode(), minus_one.decode());
        assert_eq!(Field::ZERO.inverse().decode(), [0; 9]);
        for value in [1, 2, 3, 17, u64::MAX] {
            let element = Field::encode([value, 0, 0, 0, 0, 0, 0, 0, 0]);
            assert_eq!(element.mul(element.inverse()).decode(), [1, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
    }

    #[test]
    fn point_exception_selection() {
        let g = generator();
        let inf = Jacobian::INFINITY;
        assert_ne!(inf.double().z.zero_mask(), 0);
        let from_inf = inf.add_affine(g).affine().unwrap();
        assert_eq!(from_inf.0.decode(), GX);
        assert_eq!(from_inf.1.decode(), GY);
        let point = Jacobian::from_affine(g);
        let doubled = point.double().affine().unwrap();
        let added = point.add_affine(g).affine().unwrap();
        assert_eq!(doubled.0.decode(), added.0.decode());
        assert_eq!(doubled.1.decode(), added.1.decode());
        let opposite = Affine {
            x: g.x,
            y: Field::ZERO.sub(g.y),
        };
        assert_ne!(point.add_affine(opposite).z.zero_mask(), 0);
    }

    #[test]
    fn rejects_malformed_peer_points() {
        let secret = to_be([2, 0, 0, 0, 0, 0, 0, 0, 0]);
        let valid = public_key(&secret).unwrap();
        for length in [0, 1, 66, 67, 132] {
            assert!(shared_secret(&secret, &valid[..length]).is_err());
        }
        for prefix in [0, 2, 3, 5, 6, 7, 255] {
            let mut bad = valid;
            bad[0] = prefix;
            assert!(shared_secret(&secret, &bad).is_err());
        }
        for coordinate in [1..67, 67..133] {
            let mut bad = valid;
            bad[coordinate].copy_from_slice(&to_be(P));
            assert!(shared_secret(&secret, &bad).is_err());
        }
        let mut off_curve = valid;
        off_curve[132] ^= 1;
        assert!(shared_secret(&secret, &off_curve).is_err());
        assert!(shared_secret(&secret, &[0; 133]).is_err());
    }
}
