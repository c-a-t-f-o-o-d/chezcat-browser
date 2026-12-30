//! Original P-384 KT-I/ECDSA signing with an independent random nonce.
//!
//! RFC 6090 section 5.4.2 supplies the signature relation and Appendix B
//! supplies the uniform nonce requirement. Domain parameters are NIST SP
//! 800-186. The browser's hash and raw signature encoding
//! remain separate. This module returns the two canonical signature integers.
//! <https://www.rfc-editor.org/rfc/rfc6090.html#section-5.4.2>
//! <https://doi.org/10.6028/NIST.SP.800-186>
//!
//! The private point multiplication below embeds this project's original
//! P-384 arithmetic. Fixed-limb order operations have no secret-indexed
//! lookup or secret-dependent loop bounds. Source structure and volatile
//! clearing do not establish compiler or hardware constant-time execution.

use std::sync::atomic::{compiler_fence, Ordering};

mod private_point {
//! Original P-384 private scalar and point arithmetic, separate from the
//! variable-time ECDSA public-verification code.
//!
//! Domain parameters: NIST SP 800-186, section 3.2.1.4.
//! Group law and ECDH: Standards for Efficient Cryptography 1 (SEC 1),
//! version 2.0, sections 2.2.1, 3.2, and 3.3.1.
//! Peer validation: NIST SP 800-56A revision 3, section 5.6.2.3.4.
//! <https://doi.org/10.6028/NIST.SP.800-186>
//! <https://www.secg.org/sec1-v2.pdf>
//! <https://doi.org/10.6028/NIST.SP.800-56Ar3>
//!
//! Accepted private scalars run the same 384 double-and-add-always rounds.
//! Field operations use fixed limb/carry loops and masked corrections; point
//! exceptions are calculated and selected with masks. There are no secret
//! lookup tables or secret-dependent arithmetic loop bounds. This source-level
//! discipline is not a claim of compiler/hardware constant-time execution or
//! independent side-channel review. Stack/register copies are not guaranteed
//! to be erased. Browser key metadata and lifetime belong to its separate
//! consumer.

use std::sync::atomic::{compiler_fence, Ordering};

// Six little-endian limbs; external scalars/coordinates are big-endian.
type Words = [u64; 6];

const P: Words = [
    0x00000000ffffffff,
    0xffffffff00000000,
    0xfffffffffffffffe,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
];
const N: Words = [
    0xecec196accc52973,
    0x581a0db248b0a77a,
    0xc7634d81f4372ddf,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
];
const B: Words = [
    0x2a85c8edd3ec2aef,
    0xc656398d8a2ed19d,
    0x0314088f5013875a,
    0x181d9c6efe814112,
    0x988e056be3f82d19,
    0xb3312fa7e23ee7e4,
];
const GX: Words = [
    0x3a545e3872760ab7,
    0x5502f25dbf55296c,
    0x59f741e082542a38,
    0x6e1d3b628ba79b98,
    0x8eb1c71ef320ad74,
    0xaa87ca22be8b0537,
];
const GY: Words = [
    0x7a431d7c90ea0e5f,
    0x0a60b1ce1d7e819d,
    0xe9da3113b5f0b8c0,
    0xf8f41dbd289a147c,
    0x5d9e98bf9292dc29,
    0x3617de4a96262c6f,
];

// Montgomery radix R=2^384. These constants are R mod p and R^2 mod p.
const R: Words = [
    0xffffffff00000001,
    0x00000000ffffffff,
    0x0000000000000001,
    0x0000000000000000,
    0x0000000000000000,
    0x0000000000000000,
];
const R2: Words = [
    0xfffffffe00000001,
    0x0000000200000000,
    0xfffffffe00000000,
    0x0000000200000000,
    0x0000000000000001,
    0x0000000000000000,
];
const P_MINUS_TWO: Words = [
    0x00000000fffffffd,
    0xffffffff00000000,
    0xfffffffffffffffe,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
];

const MAX_KEY_CANDIDATES: usize = 128;

struct Candidate([u8; 48]);

impl Drop for Candidate {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

/// One actual P-384 scalar and its matching uncompressed public point.
/// Neither member is returned until both have passed native validation.
pub(crate) struct KeyPair {
    private: [u8; 48],
    public: [u8; 97],
}

impl KeyPair {
    pub(crate) fn private_key(&self) -> &[u8; 48] {
        &self.private
    }
    pub(crate) fn public_key(&self) -> &[u8; 97] {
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

/// Draw an independent uniform 384-bit candidate for each attempt. Rejection
/// of zero and values at or above the P-384 order avoids modulo bias. The
/// finite retry budget turns a persistently invalid source into a refusal.
pub(crate) fn generate_key_pair() -> Result<KeyPair, String> {
    generate_with(crate::random::fill)
}

fn generate_with(mut fill: impl FnMut(&mut [u8]) -> Result<(), String>) -> Result<KeyPair, String> {
    for _ in 0..MAX_KEY_CANDIDATES {
        let mut candidate = Candidate([0; 48]);
        fill(&mut candidate.0)?;
        if scalar(&candidate.0).is_err() {
            continue;
        }
        let public = public_key(&candidate.0)?;
        let mut private = [0; 48];
        private.copy_from_slice(&candidate.0);
        return Ok(KeyPair { private, public });
    }
    Err("P-384 key generation exhausted its finite candidate budget.".into())
}

/// Produce an uncompressed SEC1 P-384 public key. The input is a big-endian
/// scalar, strictly 1 <= d < n. This validates an existing scalar; the pair
/// producer above draws independent OS candidates without modulo bias.
pub(crate) fn public_key(secret: &[u8; 48]) -> Result<[u8; 97], String> {
    let scalar = scalar(secret)?;
    let base = Affine {
        x: Field::encode(GX),
        y: Field::encode(GY),
    };
    let point = multiply(&scalar, base);
    let (x, y) = point.affine()?;
    let mut encoded = [0u8; 97];
    encoded[0] = 4;
    encoded[1..49].copy_from_slice(&to_be(x.decode()));
    encoded[49..].copy_from_slice(&to_be(y.decode()));
    Ok(encoded)
}

/// Validate the finite uncompressed peer point, multiply it by a canonical
/// private scalar, and return the affine x coordinate padded to 48 bytes.
/// P-384 has prime order and cofactor one: every accepted finite curve point
/// belongs to the required subgroup. This is the ECDH field element, not a
/// directly usable encryption key; a future consumer supplies key derivation.
pub(crate) fn shared_secret(secret: &[u8; 48], peer: &[u8]) -> Result<[u8; 48], String> {
    let scalar = scalar(secret)?;
    let public = peer_point(peer)?;
    let point = multiply(&scalar, public);
    // This guard is unreachable for a valid scalar and validated P-384 point,
    // but keeps any invalid arithmetic result from becoming a TLS secret.
    if point.z.zero_mask() != 0 {
        return Err("P-384 ECDH produced the point at infinity.".into());
    }
    let reciprocal = point.z.inverse();
    let x = point.x.mul(reciprocal.square());
    Ok(to_be(x.decode()))
}

fn scalar(bytes: &[u8; 48]) -> Result<Words, String> {
    let value = from_be(bytes);
    let (_, below_n) = subtract_words(value, N);
    let valid = below_n & (!zero_mask(value) & 1);
    // Only the invalid/valid distinction is exposed. All valid scalars take
    // the same arithmetic schedule, including scalars with leading zeroes.
    if valid == 0 {
        return Err("A P-384 private scalar must be in the range 1..n-1.".into());
    }
    Ok(value)
}

fn peer_point(bytes: &[u8]) -> Result<Affine, String> {
    if bytes.len() != 97 || bytes[0] != 4 {
        return Err("P-384 ECDH requires a 97-byte uncompressed SEC1 peer point.".into());
    }
    let mut x_bytes = [0u8; 48];
    let mut y_bytes = [0u8; 48];
    x_bytes.copy_from_slice(&bytes[1..49]);
    y_bytes.copy_from_slice(&bytes[49..]);
    let x = from_be(&x_bytes);
    let y = from_be(&y_bytes);
    let (_, x_below_p) = subtract_words(x, P);
    let (_, y_below_p) = subtract_words(y, P);
    if (x_below_p & y_below_p) == 0 {
        return Err("P-384 peer coordinates must be below the field modulus.".into());
    }
    let x = Field::encode(x);
    let y = Field::encode(y);
    let rhs = x.square().mul(x).sub(x.add(x).add(x)).add(Field::encode(B));
    if y.square().sub(rhs).zero_mask() == 0 {
        return Err("The P-384 peer point is not on the curve.".into());
    }
    Ok(Affine { x, y })
}

#[derive(Clone, Copy)]
struct Field(Words);

impl Field {
    const ZERO: Self = Self([0; 6]);
    const ONE: Self = Self(R);

    fn encode(canonical: Words) -> Self {
        Self(montgomery(canonical, R2))
    }

    fn decode(self) -> Words {
        montgomery(self.0, [1, 0, 0, 0, 0, 0])
    }

    fn add(self, other: Self) -> Self {
        let mut sum = [0; 6];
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
        for i in 0..6 {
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
        for bit in (0..384).rev() {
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
            return Err("P-384 key generation produced the point at infinity.".into());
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
    for bit in (0..384).rev() {
        let doubled = result.double();
        let added = doubled.add_affine(base);
        let mask = 0u64.wrapping_sub((scalar[bit / 64] >> (bit % 64)) & 1);
        result = doubled.select(added, mask);
    }
    result
}

fn from_be(bytes: &[u8; 48]) -> Words {
    let mut words = [0; 6];
    for (i, word) in words.iter_mut().enumerate() {
        let mut part = [0; 8];
        part.copy_from_slice(&bytes[40 - 8 * i..48 - 8 * i]);
        *word = u64::from_be_bytes(part);
    }
    words
}

fn to_be(words: Words) -> [u8; 48] {
    let mut bytes = [0; 48];
    for (i, word) in words.iter().enumerate() {
        bytes[40 - 8 * i..48 - 8 * i].copy_from_slice(&word.to_be_bytes());
    }
    bytes
}

fn zero_mask(words: Words) -> u64 {
    let combined = words[0] | words[1] | words[2] | words[3] | words[4] | words[5];
    let nonzero_bit = (combined | combined.wrapping_neg()) >> 63;
    0u64.wrapping_sub(nonzero_bit ^ 1)
}

fn select_words(first: Words, second: Words, mask: u64) -> Words {
    let mut result = [0; 6];
    for i in 0..6 {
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
    let mut difference = [0; 6];
    let mut borrow = 0;
    for i in 0..6 {
        (difference[i], borrow) = subtract_word(a[i], b[i], borrow);
    }
    (difference, borrow)
}

fn reduce_once(low: Words, high: u64) -> Words {
    // Input is strictly below 2p, including its possible 385th bit. Treating
    // that bit as a seventh limb avoids losing the carry near the modulus.
    let (difference, borrow) = subtract_words(low, P);
    let (_, underflow) = subtract_word(high, 0, borrow);
    let use_difference = 0u64.wrapping_sub(underflow ^ 1);
    select_words(low, difference, use_difference)
}

fn montgomery(a: Words, b: Words) -> Words {
    // A thirteenth limb holds the final carry during reduction. Every carry loop
    // walks to its fixed public endpoint, even after the carry becomes zero.
    let mut product = [0u64; 13];
    for i in 0..6 {
        let mut carry = 0u128;
        for (j, word) in b.iter().enumerate() {
            let value = (a[i] as u128)
                .wrapping_mul(*word as u128)
                .wrapping_add(product[i + j] as u128)
                .wrapping_add(carry);
            product[i + j] = value as u64;
            carry = value >> 64;
        }
        for slot in product.iter_mut().skip(i + 6) {
            let value = (*slot as u128).wrapping_add(carry);
            *slot = value as u64;
            carry = value >> 64;
        }
    }
    // p[0]=2^32-1 (mod 2^64), so -p[0]^-1=2^32+1. Adding that multiple of p cancels
    // the low limb. After six cancellations the result is a*b/R, below 2p.
    for i in 0..6 {
        let factor = product[i].wrapping_mul(0x0000000100000001);
        let mut carry = 0u128;
        for j in 0..6 {
            let value = (factor as u128)
                .wrapping_mul(P[j] as u128)
                .wrapping_add(product[i + j] as u128)
                .wrapping_add(carry);
            product[i + j] = value as u64;
            carry = value >> 64;
        }
        for slot in product.iter_mut().skip(i + 6) {
            let value = (*slot as u128).wrapping_add(carry);
            *slot = value as u64;
            carry = value >> 64;
        }
    }
    reduce_once(
        [
            product[6],
            product[7],
            product[8],
            product[9],
            product[10],
            product[11],
        ],
        product[12],
    )
}

}

type Words = [u64; 6];
const N: Words = [
    0xecec196accc52973,
    0x581a0db248b0a77a,
    0xc7634d81f4372ddf,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
];
// Montgomery radix 2^384, represented modulo the P-384 group order.
const R: Words = [
    0x1313e695333ad68d,
    0xa7e5f24db74f5885,
    0x389cb27e0bc8d220,
    0,
    0,
    0,
];
const R2: Words = [
    0x2d319b2419b409a9,
    0xff3d81e5df1aa419,
    0xbc3e483afcb82947,
    0xd40d49174aab1cc5,
    0x3fb05b7a28266895,
    0x0c84ee012b39bf21,
];
const N_MINUS_TWO: Words = [
    0xecec196accc52971,
    0x581a0db248b0a77a,
    0xc7634d81f4372ddf,
    0xffffffffffffffff,
    0xffffffffffffffff,
    0xffffffffffffffff,
];
const MONT_FACTOR: u64 = 0x6ed46089e88fdc45;
const MAX_NONCES: usize = 128;

struct Nonce([u8; 48]);

impl Drop for Nonce {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

/// Canonical nonzero integers below the P-384 group order. A separate
/// consumer serializes them as fixed-width raw r||s when that is its contract.
pub(crate) struct Signature {
    r: [u8; 48],
    s: [u8; 48],
}

impl Signature {
    pub(crate) fn r(&self) -> &[u8; 48] { &self.r }
    pub(crate) fn s(&self) -> &[u8; 48] { &self.s }
}

/// Sign one already computed SHA-1, SHA-256, SHA-384 or SHA-512 digest. The
/// first 384 digest bits are used when the digest is longer than the order;
/// a shorter digest is interpreted as its unsigned big-endian integer.
/// Every attempt draws fresh OS entropy and rejects invalid candidates.
pub(crate) fn sign_digest(secret: &[u8; 48], digest: &[u8]) -> Result<Signature, String> {
    sign_with(secret, digest, crate::random::fill)
}

fn sign_with(
    secret: &[u8; 48],
    digest: &[u8],
    mut fill: impl FnMut(&mut [u8]) -> Result<(), String>,
) -> Result<Signature, String> {
    let d = scalar(secret).ok_or("P-384 ECDSA requires a private scalar in 1..n-1.")?;
    if !matches!(digest.len(), 20 | 32 | 48 | 64) {
        return Err("P-384 ECDSA requires a selected SHA digest width.".into());
    }
    let mut e_bytes = [0u8; 48];
    let used = digest.len().min(48);
    e_bytes[48 - used..].copy_from_slice(&digest[..used]);
    let e = Order::encode(reduce_once(from_be(&e_bytes), 0));
    let d = Order::encode(d);
    for _ in 0..MAX_NONCES {
        let mut candidate = Nonce([0; 48]);
        fill(&mut candidate.0)?;
        let Some(k) = scalar(&candidate.0) else { continue };
        let public = private_point::public_key(&candidate.0)?;
        let mut x_bytes = [0u8; 48];
        x_bytes.copy_from_slice(&public[1..49]);
        let r_words = reduce_once(from_be(&x_bytes), 0);
        if zero_mask(r_words) != 0 { continue }
        let r = Order::encode(r_words);
        let k_inverse = Order::encode(k).inverse();
        let s_words = k_inverse.mul(e.add(d.mul(r))).decode();
        if zero_mask(s_words) != 0 { continue }
        return Ok(Signature { r: to_be(r_words), s: to_be(s_words) });
    }
    Err("P-384 ECDSA exhausted its finite random nonce budget.".into())
}

fn scalar(bytes: &[u8; 48]) -> Option<Words> {
    let words = from_be(bytes);
    let (_, borrow) = subtract_words(words, N);
    (borrow == 1 && zero_mask(words) == 0).then_some(words)
}

#[derive(Clone, Copy)]
struct Order(Words);

impl Order {
    const ONE: Self = Self(R);
    fn encode(words: Words) -> Self { Self(montgomery(words, R2)) }
    fn decode(self) -> Words { montgomery(self.0, [1, 0, 0, 0, 0, 0]) }
    fn add(self, other: Self) -> Self {
        let mut sum = [0; 6];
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
        for bit in (0..384).rev() {
            let square = value.mul(value);
            let product = square.mul(self);
            let mask = 0u64.wrapping_sub((N_MINUS_TWO[bit / 64] >> (bit % 64)) & 1);
            value = Self(select_words(square.0, product.0, mask));
        }
        value
    }
}

fn from_be(bytes: &[u8; 48]) -> Words {
    let mut words = [0; 6];
    for (i, word) in words.iter_mut().enumerate() {
        let mut part = [0u8; 8];
        part.copy_from_slice(&bytes[40 - 8 * i..48 - 8 * i]);
        *word = u64::from_be_bytes(part);
    }
    words
}

fn to_be(words: Words) -> [u8; 48] {
    let mut bytes = [0; 48];
    for (i, word) in words.iter().enumerate() {
        bytes[40 - 8 * i..48 - 8 * i].copy_from_slice(&word.to_be_bytes());
    }
    bytes
}

fn zero_mask(words: Words) -> u64 {
    let combined = words.iter().fold(0, |combined, word| combined | word);
    let bit = (combined | combined.wrapping_neg()) >> 63;
    0u64.wrapping_sub(bit ^ 1)
}

fn subtract_word(a: u64, b: u64, borrow: u64) -> (u64, u64) {
    let value = (a as u128).wrapping_sub((b as u128) + borrow as u128);
    (value as u64, (value >> 127) as u64)
}

fn subtract_words(a: Words, b: Words) -> (Words, u64) {
    let mut difference = [0; 6];
    let mut borrow = 0;
    for i in 0..6 { (difference[i], borrow) = subtract_word(a[i], b[i], borrow); }
    (difference, borrow)
}

fn select_words(first: Words, second: Words, mask: u64) -> Words {
    let mut result = [0; 6];
    for i in 0..6 { result[i] = (first[i] & !mask) | (second[i] & mask); }
    result
}

fn reduce_once(low: Words, high: u64) -> Words {
    let (difference, borrow) = subtract_words(low, N);
    let (_, underflow) = subtract_word(high, 0, borrow);
    select_words(low, difference, 0u64.wrapping_sub(underflow ^ 1))
}

fn montgomery(a: Words, b: Words) -> Words {
    let mut product = [0u64; 13];
    for i in 0..6 {
        let mut carry = 0u128;
        for (j, word) in b.iter().enumerate() {
            let value = (a[i] as u128)
                .wrapping_mul(*word as u128)
                .wrapping_add(product[i + j] as u128)
                .wrapping_add(carry);
            product[i + j] = value as u64;
            carry = value >> 64;
        }
        for slot in product.iter_mut().skip(i + 6) {
            let value = (*slot as u128).wrapping_add(carry);
            *slot = value as u64;
            carry = value >> 64;
        }
    }
    for i in 0..6 {
        let factor = product[i].wrapping_mul(MONT_FACTOR);
        let mut carry = 0u128;
        for j in 0..6 {
            let value = (factor as u128)
                .wrapping_mul(N[j] as u128)
                .wrapping_add(product[i + j] as u128)
                .wrapping_add(carry);
            product[i + j] = value as u64;
            carry = value >> 64;
        }
        for slot in product.iter_mut().skip(i + 6) {
            let value = (*slot as u128).wrapping_add(carry);
            *slot = value as u64;
            carry = value >> 64;
        }
    }
    reduce_once([product[6], product[7], product[8], product[9], product[10], product[11]], product[12])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn der_integer(raw: &[u8; 48]) -> Vec<u8> {
        let first = raw.iter().position(|byte| *byte != 0).unwrap_or(47);
        let mut bytes = raw[first..].to_vec();
        if bytes[0] & 0x80 != 0 { bytes.insert(0, 0); }
        let mut encoded = vec![2, bytes.len() as u8];
        encoded.extend(bytes);
        encoded
    }

    fn verify(secret: &[u8; 48], digest: &[u8], signature: &Signature) {
        let mut integers = der_integer(signature.r());
        integers.extend(der_integer(signature.s()));
        let mut der = vec![0x30, integers.len() as u8];
        der.extend(integers);
        let public = private_point::public_key(secret).unwrap();
        crate::crypto_ec::verify(crate::crypto_ec::Curve::P384, &public, digest, &der).unwrap();
    }

    #[test]
    fn order_arithmetic_and_inverse_boundaries() {
        let one = [1, 0, 0, 0, 0, 0];
        let minus_one = subtract_words(N, one).0;
        assert_eq!(Order::ONE.decode(), one);
        assert_eq!(Order::encode(minus_one).add(Order::ONE).decode(), [0; 6]);
        for value in [1, 2, 3, 17, u64::MAX] {
            let element = Order::encode([value, 0, 0, 0, 0, 0]);
            assert_eq!(element.mul(element.inverse()).decode(), one);
        }
    }

    #[test]
    fn fixed_nonce_matches_independent_signature_integers() {
        let secret = to_be([17, 0, 0, 0, 0, 0]);
        let digest = [0x11; 48];
        let signature = sign_with(&secret, &digest, |output| {
            output.copy_from_slice(&to_be([2, 0, 0, 0, 0, 0])); Ok(())
        }).unwrap();
        assert_eq!(*signature.r(), [
        0x08,0xd9,0x99,0x05,0x7b,0xa3,0xd2,0xd9,0x69,0x26,0x00,0x45,0xc5,0x5b,0x97,0xf0,0x89,0x02,0x59,0x59,0xa6,0xf4,0x34,0xd6,0x51,0xd2,0x07,0xd1,0x9f,0xb9,0x6e,0x9e,0x4f,0xe0,0xe8,0x6e,0xbe,0x0e,0x64,0xf8,0x5b,0x96,0xa9,0xc7,0x52,0x95,0xdf,0x61,
        ]);
        assert_eq!(*signature.s(), [
        0x53,0xc2,0x1d,0x37,0x23,0x79,0x08,0xc0,0x86,0x4b,0x8a,0xd9,0x96,0x13,0x14,0x05,0x15,0x1c,0x80,0x02,0x93,0xa4,0x49,0xa6,0x40,0x01,0xca,0xfe,0x56,0x30,0xb4,0xca,0x2f,0x80,0x40,0x35,0xd8,0x02,0xe2,0xc7,0x93,0x09,0x2b,0xa6,0xc6,0x82,0x73,0x41,
        ]);
        verify(&secret, &digest, &signature);
    }

    #[test]
    fn digest_width_and_zero_signature_retry() {
        let secret = to_be([1, 0, 0, 0, 0, 0]);
        let mut zero_s_digest = to_be(subtract_words(N, private_point_gx()).0);
        let mut calls = 0;
        let signature = sign_with(&secret, &zero_s_digest, |output| {
            calls += 1;
            output.copy_from_slice(&to_be([calls, 0, 0, 0, 0, 0]));
            Ok(())
        }).unwrap();
        assert_eq!(calls, 2);
        verify(&secret, &zero_s_digest, &signature);
        zero_s_digest.fill(0);
        for length in [0, 1, 19, 21, 31, 33, 47, 49, 63, 65] {
            assert!(sign_with(&secret, &vec![0; length], |_| panic!("bad digest" )).is_err());
        }
        let short = [0x42; 20];
        assert!(sign_with(&secret, &short, |output| { output.copy_from_slice(&to_be([1,0,0,0,0,0])); Ok(()) }).is_ok());
        let long = [0x42; 64];
        let first = sign_with(&secret, &long, |output| { output.copy_from_slice(&to_be([1,0,0,0,0,0])); Ok(()) }).unwrap();
        let truncated = sign_with(&secret, &long[..48], |output| { output.copy_from_slice(&to_be([1,0,0,0,0,0])); Ok(()) }).unwrap();
        assert_eq!(first.r(), truncated.r());
        assert_eq!(first.s(), truncated.s());
    }

    fn private_point_gx() -> Words {
        from_be(&private_point::public_key(&to_be([1, 0, 0, 0, 0, 0])).unwrap()[1..49].try_into().unwrap())
    }

    #[test]
    fn rejects_invalid_private_nonce_and_failed_entropy_without_signature() {
        let one = to_be([1, 0, 0, 0, 0, 0]);
        for invalid in [[0; 48], to_be(N), [255; 48]] {
            assert!(sign_with(&invalid, &[0; 48], |_| panic!("invalid private")).is_err());
        }
        let mut values = [[0; 48], to_be(N), [255; 48], one].into_iter();
        let result = sign_with(&one, &[0; 48], |output| { output.copy_from_slice(&values.next().unwrap()); Ok(()) }).unwrap();
        assert_eq!(result.r(), &to_be(private_point_gx()));
        assert_eq!(result.s(), result.r());
        assert!(values.next().is_none());
        let mut calls = 0;
        let failure = sign_with(&one, &[0; 48], |output| { calls += 1; output[0]=0xa5; Err("entropy failed".into()) });
        assert_eq!(calls, 1);
        assert_eq!(failure.err().as_deref(), Some("entropy failed"));
        calls = 0;
        let exhausted = sign_with(&one, &[0; 48], |output| { calls += 1; output.fill(0); Ok(()) });
        assert_eq!(calls, MAX_NONCES);
        assert_eq!(exhausted.err().as_deref(), Some("P-384 ECDSA exhausted its finite random nonce budget."));
    }

    #[test]
    fn os_random_signatures_verify_with_actual_public_point() {
        let secret = to_be([17, 0, 0, 0, 0, 0]);
        let digest = [0x5a; 48];
        let first = sign_digest(&secret, &digest).unwrap();
        let second = sign_digest(&secret, &digest).unwrap();
        verify(&secret, &digest, &first);
        verify(&secret, &digest, &second);
        assert!(first.r() != second.r() || first.s() != second.s());
    }

    #[test]
    fn longer_selected_digests_verify_using_leftmost_order_bits() {
        let secret = to_be(subtract_words(N, [1, 0, 0, 0, 0, 0]).0);
        for digest in [&[0x36; 48][..], &[0x79; 64][..]] {
            let signature = sign_with(&secret, digest, |output| {
                output.copy_from_slice(&to_be([17, 0, 0, 0, 0, 0]));
                Ok(())
            }).unwrap();
            verify(&secret, digest, &signature);
        }
    }
}
