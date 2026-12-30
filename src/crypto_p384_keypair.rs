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
        let one = to_be([1, 0, 0, 0, 0, 0]);
        let mut values = [[0; 48], to_be(N), [255; 48], one].into_iter();
        let pair = generate_with(|output| {
            output.copy_from_slice(&values.next().expect("candidate budget"));
            Ok(())
        })
        .unwrap();
        assert_eq!(pair.private_key(), &one);
        assert_eq!(&pair.public_key()[1..49], &to_be(GX));
        assert_eq!(&pair.public_key()[49..], &to_be(GY));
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
            Some("P-384 key generation exhausted its finite candidate budget.")
        );
    }

    #[test]
    fn os_random_pair_has_matching_canonical_public_point() {
        let pair = generate_key_pair().unwrap();
        assert!(scalar(pair.private_key()).is_ok());
        assert_eq!(public_key(pair.private_key()).unwrap(), *pair.public_key());
        super::super::validate_key(super::super::Curve::P384, pair.public_key()).unwrap();
        assert_eq!(pair.public_key()[0], 4);
        assert_eq!(pair.public_key().len(), 97);
    }

    #[test]
    fn fixed_scalars_match_independent_public_verification_math() {
        // These public test scalars are safe to pass through the existing
        // variable-time verification arithmetic for an independent oracle.
        let parameters = super::super::parameters(super::super::Curve::P384);
        for value in [2, 17, 65537] {
            let scalar = to_be([value, 0, 0, 0, 0, 0]);
            let ours = public_key(&scalar).unwrap();
            let expected = parameters.combination(
                &super::super::from_be(&scalar),
                &super::super::ZERO,
                &parameters.generator,
            );
            let reciprocal = parameters.field.inverse(&expected.z);
            let z2 = parameters.field.square(&reciprocal);
            let x = parameters
                .field
                .decode(&parameters.field.multiply(&expected.x, &z2));
            let y = parameters.field.decode(
                &parameters
                    .field
                    .multiply(&expected.y, &parameters.field.multiply(&z2, &reciprocal)),
            );
            assert!(x[6..].iter().all(|&word| word == 0));
            assert!(y[6..].iter().all(|&word| word == 0));
            assert_eq!(&ours[1..49], &to_be(x[..6].try_into().unwrap()));
            assert_eq!(&ours[49..], &to_be(y[..6].try_into().unwrap()));
        }
    }

    #[test]
    fn scalar_boundaries_and_generator() {
        let one = to_be([1, 0, 0, 0, 0, 0]);
        let public = public_key(&one).unwrap();
        assert_eq!(&public[1..49], &to_be(GX));
        assert_eq!(&public[49..], &to_be(GY));
        let last = to_be(subtract_words(N, [1, 0, 0, 0, 0, 0]).0);
        let negative = public_key(&last).unwrap();
        assert_eq!(&negative[1..49], &to_be(GX));
        assert_eq!(&negative[49..], &to_be(subtract_words(P, GY).0));
        for invalid in [[0u8; 48], to_be(N), [255u8; 48]] {
            assert!(public_key(&invalid).is_err());
            assert!(shared_secret(&invalid, &public).is_err());
        }
        assert_eq!(shared_secret(&one, &public).unwrap(), to_be(GX));
        assert_eq!(shared_secret(&last, &public).unwrap(), to_be(GX));
    }

    #[test]
    fn rfc5903_p384_ecdh_both_parties() {
        // RFC 5903 section 8.2 gives two independent scalar/public pairs and
        // their common affine x. SEC1 adds the uncompressed point prefix.
        fn bytes<const N: usize>(hex: &str) -> [u8; N] {
            assert_eq!(hex.len(), 2 * N);
            let mut output = [0; N];
            for (index, byte) in output.iter_mut().enumerate() {
                let pair = &hex[2 * index..2 * index + 2];
                *byte = u8::from_str_radix(pair, 16).unwrap();
            }
            output
        }

        let initiator = bytes::<48>(concat!(
            "099F3C7034D4A2C699884D73A375A67F7624EF7C6B3C0F160647B67414DCE655",
            "E35B538041E649EE3FAEF896783AB194"
        ));
        let responder = bytes::<48>(concat!(
            "41CB0779B4BDB85D47846725FBEC3C9430FAB46CC8DC5060855CC9BDA0AA2942",
            "E0308312916B8ED2960E4BD55A7448FC"
        ));
        let initiator_public = bytes::<97>(concat!(
            "04",
            "667842D7D180AC2CDE6F74F37551F55755C7645C20EF73E31634FE72B4C55EE6",
            "DE3AC808ACB4BDB4C88732AEE95F41AA",
            "9482ED1FC0EEB9CAFC4984625CCFC23F65032149E0E144ADA024181535A0F38E",
            "EB9FCFF3C2C947DAE69B4C634573A81C"
        ));
        let responder_public = bytes::<97>(concat!(
            "04",
            "E558DBEF53EECDE3D3FCCFC1AEA08A89A987475D12FD950D83CFA41732BC509D",
            "0D1AC43A0336DEF96FDA41D0774A3571",
            "DCFBEC7AACF3196472169E838430367F66EEBE3C6E70C416DD5F0C68759DD1FF",
            "F83FA40142209DFF5EAAD96DB9E6386C"
        ));
        let shared_x = bytes::<48>(concat!(
            "11187331C279962D93D604243FD592CB9D0A926F422E47187521287E7156C5C4",
            "D603135569B9E9D09CF5D4A270F59746"
        ));

        assert_eq!(public_key(&initiator).unwrap(), initiator_public);
        assert_eq!(public_key(&responder).unwrap(), responder_public);
        assert_eq!(shared_secret(&initiator, &responder_public).unwrap(), shared_x);
        assert_eq!(shared_secret(&responder, &initiator_public).unwrap(), shared_x);
    }

    #[test]
    fn field_carry_borrow_and_inverse_boundaries() {
        let minus_one = Field::encode(subtract_words(P, [1, 0, 0, 0, 0, 0]).0);
        assert_eq!(Field::ONE.decode(), [1, 0, 0, 0, 0, 0]);
        assert_eq!(minus_one.add(Field::ONE).decode(), [0; 6]);
        assert_eq!(minus_one.square().decode(), [1, 0, 0, 0, 0, 0]);
        assert_eq!(Field::ZERO.sub(Field::ONE).decode(), minus_one.decode());
        assert_eq!(minus_one.add(minus_one).decode(), P_MINUS_TWO);
        assert_eq!(minus_one.inverse().decode(), minus_one.decode());
        assert_eq!(Field::ZERO.inverse().decode(), [0; 6]);
        for value in [1, 2, 3, 17, u64::MAX] {
            let element = Field::encode([value, 0, 0, 0, 0, 0]);
            assert_eq!(element.mul(element.inverse()).decode(), [1, 0, 0, 0, 0, 0]);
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
        let secret = to_be([2, 0, 0, 0, 0, 0]);
        let valid = public_key(&secret).unwrap();
        for length in [0, 1, 48, 49, 96] {
            assert!(shared_secret(&secret, &valid[..length]).is_err());
        }
        for prefix in [0, 2, 3, 5, 6, 7, 255] {
            let mut bad = valid;
            bad[0] = prefix;
            assert!(shared_secret(&secret, &bad).is_err());
        }
        for coordinate in [1..49, 49..97] {
            let mut bad = valid;
            bad[coordinate].copy_from_slice(&to_be(P));
            assert!(shared_secret(&secret, &bad).is_err());
        }
        let mut off_curve = valid;
        off_curve[96] ^= 1;
        assert!(shared_secret(&secret, &off_curve).is_err());
        assert!(shared_secret(&secret, &[0; 97]).is_err());
    }
}
