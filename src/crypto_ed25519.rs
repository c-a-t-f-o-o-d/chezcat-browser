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
}
