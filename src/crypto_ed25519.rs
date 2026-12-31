//! Pure Ed25519 seed-to-public-key producer from RFC 8032 sections 5.1 and 7.1.
//!
//! This module shares only prime-field arithmetic with the X25519 module.
//! Edwards point rules, SHA-512 seed expansion and public encoding are distinct.
//! Fixed-round source arithmetic is not a compiler or hardware timing guarantee.

use super::Field;

const BASE_X: [u8; 32] = [
    0x1a, 0xd5, 0x25, 0x8f, 0x60, 0x2d, 0x56, 0xc9, 0xb2, 0xa7, 0x25, 0x95, 0x60, 0xc7, 0x2c, 0x69,
    0x5c, 0xdc, 0xd6, 0xfd, 0x31, 0xe2, 0xa4, 0xc0, 0xfe, 0x53, 0x6e, 0xcd, 0xd3, 0x36, 0x69, 0x21,
];
const BASE_Y: [u8; 32] = [
    0x58, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
];
const CURVE_D: [u8; 32] = [
    0xa3, 0x78, 0x59, 0x13, 0xca, 0x4d, 0xeb, 0x75, 0xab, 0xd8, 0x41, 0x41, 0x4d, 0x0a, 0x70, 0x00,
    0x98, 0xe8, 0x79, 0x77, 0x79, 0x40, 0xc7, 0x8c, 0x73, 0xfe, 0x6f, 0x2b, 0xee, 0x6c, 0x03, 0x52,
];
const SQRT_MINUS_ONE: [u8; 32] = [
    0xb0, 0xa0, 0x0e, 0x4a, 0x27, 0x1b, 0xee, 0xc4, 0x78, 0xe4, 0x2f, 0xad, 0x06, 0x18, 0x43, 0x2f,
    0xa7, 0xd7, 0xfb, 0x3d, 0x99, 0x00, 0x4d, 0x2b, 0x0b, 0xdf, 0xc1, 0x4f, 0x80, 0x24, 0x83, 0x2b,
];

#[derive(Clone, Copy)]
struct Point { x: Field, y: Field, z: Field, t: Field }

impl Point {
    fn identity() -> Self {
        Self { x: Field::ZERO, y: Field::ONE, z: Field::ONE, t: Field::ZERO }
    }

    fn base() -> Self {
        let x = Field::decode(&BASE_X);
        let y = Field::decode(&BASE_Y);
        Self { x, y, z: Field::ONE, t: x.mul(y) }
    }

    fn add(self, other: Self, twice_d: Field) -> Self {
        let a = self.y.sub(self.x).mul(other.y.sub(other.x));
        let b = self.y.add(self.x).mul(other.y.add(other.x));
        let c = self.t.mul(other.t).mul(twice_d);
        let d = self.z.mul(other.z).add(self.z.mul(other.z));
        let e = b.sub(a);
        let f = d.sub(c);
        let g = d.add(c);
        let h = b.add(a);
        Self { x: e.mul(f), y: g.mul(h), z: f.mul(g), t: e.mul(h) }
    }

    fn double(self) -> Self {
        let a = self.x.square();
        let b = self.y.square();
        let z2 = self.z.square();
        let c = z2.add(z2);
        let h = a.add(b);
        let e = h.sub(self.x.add(self.y).square());
        let g = a.sub(b);
        let f = c.add(g);
        Self { x: e.mul(f), y: g.mul(h), z: f.mul(g), t: e.mul(h) }
    }

    fn select(mut zero: Self, mut one: Self, bit: u64) -> Self {
        Field::swap(&mut zero.x, &mut one.x, bit);
        Field::swap(&mut zero.y, &mut one.y, bit);
        Field::swap(&mut zero.z, &mut one.z, bit);
        Field::swap(&mut zero.t, &mut one.t, bit);
        zero
    }

    fn encode(self) -> [u8; 32] {
        let inverse = self.z.inverse();
        let x = self.x.mul(inverse).encode();
        let mut y = self.y.mul(inverse).encode();
        y[31] |= (x[0] & 1) << 7;
        y
    }

    fn decode(encoded: &[u8; 32]) -> Option<Self> {
        let sign = encoded[31] >> 7;
        let mut y_bytes = *encoded;
        y_bytes[31] &= 0x7f;
        let y = Field::decode(&y_bytes);
        if y.encode() != y_bytes { return None; }
        let y2 = y.square();
        let u = y2.sub(Field::ONE);
        let v = Field::decode(&CURVE_D).mul(y2).add(Field::ONE);
        let ratio = u.mul(v.inverse());
        let mut x = sqrt_candidate(ratio);
        if x.square().encode() != ratio.encode() {
            x = x.mul(Field::decode(&SQRT_MINUS_ONE));
            if x.square().encode() != ratio.encode() { return None; }
        }
        let mut x_bytes = x.encode();
        if x_bytes[0] & 1 != sign {
            x = Field::ZERO.sub(x);
            x_bytes = x.encode();
        }
        if x_bytes[0] & 1 != sign { return None; }
        Some(Self { x, y, z: Field::ONE, t: x.mul(y) })
    }

    fn multiply(self, scalar: &[u8; 32], twice_d: Field) -> Self {
        let mut point = Self::identity();
        for bit in (0..256).rev() {
            point = point.double();
            let sum = point.add(self, twice_d);
            let chosen = u64::from((scalar[bit / 8] >> (bit % 8)) & 1);
            point = Self::select(point, sum, chosen);
        }
        point
    }

    fn is_identity(self) -> bool {
        self.x.encode() == Field::ZERO.encode() && self.y.encode() == self.z.encode()
    }

    fn has_small_order(self) -> bool {
        self.double().double().double().is_identity()
    }

    fn equals(self, other: Self) -> bool {
        self.x.mul(other.z).encode() == other.x.mul(self.z).encode()
            && self.y.mul(other.z).encode() == other.y.mul(self.z).encode()
    }
}

// (p+3)/8 = 2^252-2. The exponent schedule is public and fixed.
fn sqrt_candidate(value: Field) -> Field {
    let mut result = Field::ONE;
    for bit in (0..252).rev() {
        result = result.square();
        if bit != 0 { result = result.mul(value); }
    }
    result
}

fn fixed_base(scalar: &[u8; 32]) -> [u8; 32] {
    let d = Field::decode(&CURVE_D);
    let twice_d = d.add(d);
    let base = Point::base();
    let mut point = Point::identity();
    for bit in (0..256).rev() {
        point = point.double();
        let sum = point.add(base, twice_d);
        let chosen = u64::from((scalar[bit / 8] >> (bit % 8)) & 1);
        point = Point::select(point, sum, chosen);
    }
    point.encode()
}

/// Derive the RFC 8032 Ed25519 public encoding from a 32-byte seed.
pub(crate) fn public_key(seed: &[u8; 32]) -> [u8; 32] {
    let mut expansion = crate::crypto_sha512::sha512(seed);
    let mut scalar = [0u8; 32];
    scalar.copy_from_slice(&expansion[..32]);
    scalar[0] &= 248;
    scalar[31] &= 127;
    scalar[31] |= 64;
    let public = fixed_base(&scalar);
    scalar.fill(0);
    expansion.fill(0);
    public
}

pub(crate) struct KeyPair { seed: [u8; 32], public: [u8; 32] }

impl KeyPair {
    pub(crate) fn seed(&self) -> &[u8; 32] { &self.seed }
    pub(crate) fn public_key(&self) -> &[u8; 32] { &self.public }
}

impl Drop for KeyPair {
    fn drop(&mut self) { self.seed.fill(0); }
}

fn generate_with(provider: impl FnOnce(&mut [u8]) -> Result<(), String>) -> Result<KeyPair, String> {
    let mut seed = [0u8; 32];
    if let Err(error) = provider(&mut seed) {
        seed.fill(0);
        return Err(error);
    }
    let public = public_key(&seed);
    Ok(KeyPair { seed, public })
}

pub(crate) fn generate_key_pair() -> Result<KeyPair, String> {
    generate_with(crate::random::fill)
}

// RFC 8032's prime subgroup order, in little-endian u64 limbs.
const ORDER: [u64; 5] = [
    0x5812_631a_5cf5_d3ed,
    0x14de_f9de_a2f7_9cd6,
    0,
    0x1000_0000_0000_0000,
    0,
];

#[derive(Clone, Copy)]
struct Scalar([u64; 4]);

impl Scalar {
    // Fixed 512-bit restoring reduction. Every input bit performs the same
    // subtraction and mask selection; neither nonce nor challenge branches.
    fn reduce(bytes: &[u8; 64]) -> Self {
        let mut remainder = [0u64; 5];
        for bit in (0..512).rev() {
            let next = u64::from((bytes[bit / 8] >> (bit % 8)) & 1);
            let mut carry = next;
            for limb in &mut remainder {
                let high = *limb >> 63;
                *limb = (*limb << 1) | carry;
                carry = high;
            }
            let mut difference = [0u64; 5];
            let mut borrow = 0u64;
            for index in 0..5 {
                let subtrahend = u128::from(ORDER[index]) + u128::from(borrow);
                difference[index] = (u128::from(remainder[index]).wrapping_sub(subtrahend)) as u64;
                borrow = u64::from(u128::from(remainder[index]) < subtrahend);
            }
            let select = 0u64.wrapping_sub(1 - borrow);
            for index in 0..5 {
                remainder[index] = (difference[index] & select) | (remainder[index] & !select);
            }
        }
        debug_assert_eq!(remainder[4], 0);
        Self([remainder[0], remainder[1], remainder[2], remainder[3]])
    }

    fn bytes(self) -> [u8; 32] {
        let mut out = [0u8; 32];
        for (index, limb) in self.0.iter().enumerate() {
            out[index * 8..index * 8 + 8].copy_from_slice(&limb.to_le_bytes());
        }
        out
    }

    fn multiply_add(nonce: Self, challenge: Self, secret: &[u8; 32]) -> Self {
        let mut product = [0u64; 8];
        let mut secret_limbs = [0u64; 4];
        for (index, chunk) in secret.chunks_exact(8).enumerate() {
            secret_limbs[index] = u64::from_le_bytes(chunk.try_into().unwrap());
        }
        for i in 0..4 {
            let mut carry = 0u128;
            for j in 0..4 {
                let sum = u128::from(product[i + j])
                    + u128::from(challenge.0[i]) * u128::from(secret_limbs[j]) + carry;
                product[i + j] = sum as u64;
                carry = sum >> 64;
            }
            for limb in &mut product[i + 4..] {
                let sum = u128::from(*limb) + carry;
                *limb = sum as u64;
                carry = sum >> 64;
            }
            debug_assert_eq!(carry, 0);
        }
        let mut carry = 0u128;
        for (index, limb) in product.iter_mut().enumerate() {
            let addend = if index < 4 { nonce.0[index] } else { 0 };
            let sum = u128::from(*limb) + u128::from(addend) + carry;
            *limb = sum as u64;
            carry = sum >> 64;
        }
        debug_assert_eq!(carry, 0);
        secret_limbs.fill(0);
        let mut bytes = [0u8; 64];
        for (index, limb) in product.iter().enumerate() {
            bytes[index * 8..index * 8 + 8].copy_from_slice(&limb.to_le_bytes());
        }
        product.fill(0);
        let result = Self::reduce(&bytes);
        bytes.fill(0);
        result
    }
}

// The first SHA-512 block consists of a small fixed prefix and the first
// message bytes. The remaining message is borrowed, never copied wholesale.
fn hash_prefixed(prefix: &[u8], message: &[u8]) -> [u8; 64] {
    assert!(prefix.len() <= 64);
    let first_message = (128 - prefix.len()).min(message.len());
    let mut block = [0u8; 128];
    block[..prefix.len()].copy_from_slice(prefix);
    block[prefix.len()..prefix.len() + first_message].copy_from_slice(&message[..first_message]);
    if prefix.len() + first_message < 128 {
        crate::crypto_sha512::sha512(&block[..prefix.len() + first_message])
    } else {
        crate::crypto_sha512::sha512_prefixed(&block, &message[first_message..])
    }
}

/// Deterministic pure Ed25519 over the actual message bytes (no ctx or ph).
pub(crate) fn sign(seed: &[u8; 32], message: &[u8]) -> [u8; 64] {
    let mut expansion = crate::crypto_sha512::sha512(seed);
    let mut secret = [0u8; 32];
    secret.copy_from_slice(&expansion[..32]);
    secret[0] &= 248;
    secret[31] &= 127;
    secret[31] |= 64;
    let public = fixed_base(&secret);
    let mut nonce_digest = hash_prefixed(&expansion[32..], message);
    let nonce = Scalar::reduce(&nonce_digest);
    let r_point = fixed_base(&nonce.bytes());
    let mut challenge_prefix = [0u8; 64];
    challenge_prefix[..32].copy_from_slice(&r_point);
    challenge_prefix[32..].copy_from_slice(&public);
    let mut challenge_digest = hash_prefixed(&challenge_prefix, message);
    let challenge = Scalar::reduce(&challenge_digest);
    let response = Scalar::multiply_add(nonce, challenge, &secret);
    let mut signature = [0u8; 64];
    signature[..32].copy_from_slice(&r_point);
    signature[32..].copy_from_slice(&response.bytes());
    secret.fill(0);
    expansion.fill(0);
    nonce_digest.fill(0);
    challenge_digest.fill(0);
    challenge_prefix.fill(0);
    signature
}

/// Verify a pure Ed25519 signature with canonical encodings and the selected
/// unbatched, cofactorless group equation. Malformed public inputs return false.
pub(crate) fn verify(public: &[u8; 32], message: &[u8], signature: &[u8]) -> bool {
    if signature.len() != 64 { return false; }
    let mut r_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&signature[..32]);
    let Some(r_point) = Point::decode(&r_bytes) else { return false; };
    let Some(a_point) = Point::decode(public) else { return false; };
    if r_point.has_small_order() || a_point.has_small_order() { return false; }
    let mut s_bytes = [0u8; 32];
    s_bytes.copy_from_slice(&signature[32..]);
    // S must be an unreduced canonical integer in [0,L).
    let mut order_bytes = [0u8; 32];
    for (index, limb) in ORDER[..4].iter().enumerate() {
        order_bytes[index * 8..index * 8 + 8].copy_from_slice(&limb.to_le_bytes());
    }
    if s_bytes.iter().rev().cmp(order_bytes.iter().rev()) != std::cmp::Ordering::Less {
        return false;
    }
    let mut prefix = [0u8; 64];
    prefix[..32].copy_from_slice(&r_bytes);
    prefix[32..].copy_from_slice(public);
    let digest = hash_prefixed(&prefix, message);
    let challenge = Scalar::reduce(&digest);
    let d = Field::decode(&CURVE_D);
    let twice_d = d.add(d);
    let left = Point::base().multiply(&s_bytes, twice_d);
    let right = r_point.add(a_point.multiply(&challenge.bytes(), twice_d), twice_d);
    left.equals(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(input: &str) -> [u8; 32] {
        let mut bytes = [0; 32];
        for (index, chunk) in input.as_bytes().chunks_exact(2).enumerate() {
            bytes[index] = u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 16).unwrap();
        }
        bytes
    }

    #[test]
    fn rfc8032_section_7_1_public_keys() {
        for (seed, expected) in [
            ("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
             "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"),
            ("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb",
             "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c"),
        ] {
            let seed = hex(seed);
            let pair = generate_with(|output| { output.copy_from_slice(&seed); Ok(()) }).unwrap();
            assert_eq!(pair.seed(), &seed);
            assert_eq!(pair.public_key(), &hex(expected));
            assert_eq!(public_key(pair.seed()), *pair.public_key());
        }
    }

    #[test]
    fn entropy_failure_publishes_no_pair() {
        assert!(generate_with(|output| {
            output[..16].fill(0xa5);
            Err("entropy unavailable".into())
        }).is_err());
    }

    #[test]
    fn os_key_pair_matches_its_retained_seed() {
        let pair = generate_key_pair().unwrap();
        assert_eq!(pair.public_key(), &public_key(pair.seed()));
    }

    fn hex64(input: &str) -> [u8; 64] {
        let mut bytes = [0; 64];
        for (index, chunk) in input.as_bytes().chunks_exact(2).enumerate() {
            bytes[index] = u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 16).unwrap();
        }
        bytes
    }

    #[test]
    fn rfc8032_section_7_1_pure_signatures() {
        let first = hex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
        let first_expected = hex64(concat!(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155",
            "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        ));
        assert_eq!(sign(&first, b""), first_expected);
        assert_eq!(sign(&first, b""), first_expected);
        assert_ne!(sign(&first, b"\0"), first_expected);

        let second = hex("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb");
        let second_expected = hex64(concat!(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da",
            "085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"
        ));
        assert_eq!(sign(&second, b"\x72"), second_expected);
    }

    #[test]
    fn prefixed_hash_matches_whole_message_at_block_boundaries() {
        for size in [0, 1, 63, 64, 65, 95, 96, 97, 127, 128, 129, 255] {
            let message = vec![0x4d; size];
            for prefix_size in [32, 64] {
                let prefix = vec![0xa7; prefix_size];
                let mut whole = prefix.clone();
                whole.extend_from_slice(&message);
                assert_eq!(hash_prefixed(&prefix, &message), crate::crypto_sha512::sha512(&whole));
            }
        }
    }

    #[test]
    fn rfc8032_pure_verification_and_mutation_refusal() {
        let first_public = hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let first_signature = hex64(concat!(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155",
            "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        ));
        assert!(verify(&first_public, b"", &first_signature));
        assert!(!verify(&first_public, b"\0", &first_signature));
        let mut changed = first_signature;
        changed[33] ^= 1;
        assert!(!verify(&first_public, b"", &changed));
        assert!(!verify(&first_public, b"", &first_signature[..63]));

        let second_public = hex("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c");
        let second_signature = hex64(concat!(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da",
            "085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"
        ));
        assert!(verify(&second_public, b"\x72", &second_signature));
        assert!(!verify(&second_public, b"", &second_signature));
    }

    #[test]
    fn noncanonical_and_small_order_inputs_return_false() {
        let seed = hex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
        let public = public_key(&seed);
        let signature = sign(&seed, b"");
        assert!(verify(&public, b"", &signature));
        let mut scalar_order = signature;
        for (index, limb) in ORDER[..4].iter().enumerate() {
            scalar_order[32 + index * 8..40 + index * 8].copy_from_slice(&limb.to_le_bytes());
        }
        assert!(!verify(&public, b"", &scalar_order));
        let mut identity = [0u8; 32];
        identity[0] = 1;
        assert!(!verify(&identity, b"", &signature));
        let mut small_r = signature;
        small_r[..32].copy_from_slice(&identity);
        assert!(!verify(&public, b"", &small_r));
        let mut bad_y = [0xff; 32];
        bad_y[0] = 0xed; // y = p, outside canonical field encoding.
        bad_y[31] = 0x7f;
        assert!(!verify(&bad_y, b"", &signature));
        let mut bad_sign = identity;
        bad_sign[31] = 0x80; // x=0 has no odd-sign encoding.
        assert!(!verify(&bad_sign, b"", &signature));
    }
}
