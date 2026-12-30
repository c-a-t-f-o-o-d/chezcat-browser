//! Original, bounded ECDSA public verification for NIST P-256 and P-384.
//!
//! Domain constants: NIST SP 800-186, sections 3.2.1.3 and 3.2.1.4.
//! Verification: FIPS 186-5, section 6.4.2. Point encoding: RFC 5480.
//! <https://doi.org/10.6028/NIST.SP.800-186>
//! <https://doi.org/10.6028/NIST.FIPS.186-5>
//! <https://www.rfc-editor.org/rfc/rfc5480.html>
//!
//! The verification arithmetic below processes only public data. Its
//! variable-time operations must not be reused for private scalars, signing,
//! key generation, or ECDH. The separate P-384 key-pair module below provides
//! private arithmetic. There are no arbitrary curve parameters, compressed
//! points, or external crypto services.

use std::cmp::Ordering;
use std::sync::OnceLock;

#[cfg(test)]
#[path = "crypto_sha1.rs"]
mod sha1_for_vectors;

#[path = "crypto_p384_keypair.rs"]
pub(crate) mod p384_keypair;

#[path = "crypto_p521_keypair.rs"]
pub(crate) mod p521_keypair;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    P256,
    P384,
}

// Little-endian limbs. The upper two limbs stay zero for P-256. Every field
// operation returns the unique representative below its modulus.
type Number = [u64; 6];
const ZERO: Number = [0; 6];
const ONE: Number = [1, 0, 0, 0, 0, 0];
const TWO: Number = [2, 0, 0, 0, 0, 0];
const INVALID: &str = "ECDSA signature verification failed.";

struct Modular {
    modulus: Number,
    words: usize,
    negative_inverse: u64,
    r_squared: Number,
    one: Number,
}

#[derive(Clone, Copy)]
struct Affine {
    x: Number,
    y: Number,
}

#[derive(Clone, Copy)]
struct Point {
    // Jacobian coordinates: affine x=X/Z^2, y=Y/Z^3. Z=0 is infinity.
    x: Number,
    y: Number,
    z: Number,
}

impl Point {
    const INFINITY: Self = Self {
        x: ZERO,
        y: ZERO,
        z: ZERO,
    };
}

struct Parameters {
    field: Modular,
    order: Modular,
    b: Number,
    generator: Affine,
}

/// Accept only a canonical, finite, uncompressed SEC1 point on the named curve.
/// Both supported curves have prime group order and cofactor one, so a finite
/// point on the curve is automatically in the required prime-order subgroup.
pub fn validate_key(curve: Curve, uncompressed: &[u8]) -> Result<(), String> {
    parameters(curve).point(uncompressed).map(|_| ())
}

/// Verify a DER SEQUENCE of positive INTEGER r,s against an already computed
/// SHA-256/384/512 digest. The caller chooses the certificate/TLS hash algorithm.
/// Digest truncation keeps the leftmost min(order_bits, digest_bits) bits.
/// High-S signatures are valid ECDSA and are accepted.
pub fn verify(
    curve: Curve,
    uncompressed: &[u8],
    digest: &[u8],
    signature_der: &[u8],
) -> Result<(), String> {
    if !matches!(digest.len(), 32 | 48 | 64) {
        return Err("ECDSA requires a SHA-256, SHA-384, or SHA-512 digest.".into());
    }
    let parameters = parameters(curve);
    let public = parameters.point(uncompressed)?;
    let order = &parameters.order;
    let (r, s) = signature(signature_der, order)?;
    verify_integers(&parameters, &public, digest, &r, &s)
}

/// Verify the fixed-width r || s encoding used by the P-256 ECDSA script
/// operation. A malformed or mathematically invalid signature is `false`;
/// an invalid public point remains a key error. The caller owns algorithm,
/// key-usage and digest selection before passing the computed digest here.
pub fn verify_p256_raw(
    uncompressed: &[u8],
    digest: &[u8],
    signature_raw: &[u8],
) -> Result<bool, String> {
    verify_raw(Curve::P256, uncompressed, digest, signature_raw)
}

/// Verify a fixed-width 48-byte r || 48-byte s P-384 ECDSA signature.
/// Invalid signatures return `false`; an invalid public point is a key error.
pub fn verify_p384_raw(
    uncompressed: &[u8],
    digest: &[u8],
    signature_raw: &[u8],
) -> Result<bool, String> {
    verify_raw(Curve::P384, uncompressed, digest, signature_raw)
}

fn verify_raw(
    curve: Curve,
    uncompressed: &[u8],
    digest: &[u8],
    signature_raw: &[u8],
) -> Result<bool, String> {
    if !matches!(digest.len(), 20 | 32 | 48 | 64) {
        return Err("Raw ECDSA requires a selected SHA-1/256/384/512 digest.".into());
    }
    let parameters = parameters(curve);
    let public = parameters.point(uncompressed)?;
    let width = parameters.order.words * 8;
    if signature_raw.len() != width * 2 {
        return Ok(false);
    }
    let order = &parameters.order;
    let r = from_be(&signature_raw[..width]);
    let s = from_be(&signature_raw[width..]);
    if r == ZERO || s == ZERO
        || compare(&r, &order.modulus, order.words) != Ordering::Less
        || compare(&s, &order.modulus, order.words) != Ordering::Less
    {
        return Ok(false);
    }
    Ok(verify_integers(&parameters, &public, digest, &r, &s).is_ok())
}

fn verify_integers(
    parameters: &Parameters,
    public: &Affine,
    digest: &[u8],
    r: &Number,
    s: &Number,
) -> Result<(), String> {
    let order = &parameters.order;
    // Both orders have exactly 256/384 bits, so truncation ends on a byte.
    let mut e = from_be(&digest[..digest.len().min(order.words * 8)]);
    if compare(&e, &order.modulus, order.words) != Ordering::Less {
        e = difference(&e, &order.modulus, order.words).0;
    }
    let inverse = order.inverse(&order.encode(s));
    let u = order.decode(&order.multiply(&order.encode(&e), &inverse));
    let v = order.decode(&order.multiply(&order.encode(r), &inverse));
    let result = parameters.combination(&u, &v, public);
    if result.z == ZERO {
        return Err(INVALID.into());
    }
    // x mod n == r iff x is r or r+n: n < p < 2n on both fixed curves.
    // Compare in Jacobian form to avoid an unnecessary field inversion.
    let field = &parameters.field;
    let z_squared = field.square(&result.z);
    if result.x == field.multiply(&field.encode(r), &z_squared) {
        return Ok(());
    }
    let (second, carry) = sum(r, &order.modulus, order.words);
    if carry == 0
        && compare(&second, &field.modulus, field.words) == Ordering::Less
        && result.x == field.multiply(&field.encode(&second), &z_squared)
    {
        return Ok(());
    }
    Err(INVALID.into())
}

impl Parameters {
    fn new(curve: Curve) -> Self {
        // These are mathematical domain parameters, not implementation data
        // from another library. a=-3 and cofactor=1 on both curves.
        let (words, p, n, b, gx, gy) = match curve {
            Curve::P256 => (
                4,
                hex_number("FFFFFFFF00000001000000000000000000000000FFFFFFFFFFFFFFFFFFFFFFFF"),
                hex_number("FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551"),
                hex_number("5AC635D8AA3A93E7B3EBBD55769886BC651D06B0CC53B0F63BCE3C3E27D2604B"),
                hex_number("6B17D1F2E12C4247F8BCE6E563A440F277037D812DEB33A0F4A13945D898C296"),
                hex_number("4FE342E2FE1A7F9B8EE7EB4A7C0F9E162BCE33576B315ECECBB6406837BF51F5"),
            ),
            Curve::P384 => (
                6,
                hex_number("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEFFFFFFFF0000000000000000FFFFFFFF"),
                hex_number("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFC7634D81F4372DDF581A0DB248B0A77AECEC196ACCC52973"),
                hex_number("B3312FA7E23EE7E4988E056BE3F82D19181D9C6EFE8141120314088F5013875AC656398D8A2ED19D2A85C8EDD3EC2AEF"),
                hex_number("AA87CA22BE8B05378EB1C71EF320AD746E1D3B628BA79B9859F741E082542A385502F25DBF55296C3A545E3872760AB7"),
                hex_number("3617DE4A96262C6F5D9E98BF9292DC29F8F41DBD289A147CE9DA3113B5F0B8C00A60B1CE1D7E819D7A431D7C90EA0E5F"),
            ),
        };
        let field = Modular::new(p, words);
        let b = field.encode(&b);
        let generator = Affine {
            x: field.encode(&gx),
            y: field.encode(&gy),
        };
        Self {
            field,
            order: Modular::new(n, words),
            b,
            generator,
        }
    }

    fn point(&self, input: &[u8]) -> Result<Affine, String> {
        let width = self.field.words * 8;
        if input.len() != 1 + 2 * width || input[0] != 4 {
            return Err("An EC key must be an uncompressed P-256/P-384 SEC1 point.".into());
        }
        let x = from_be(&input[1..1 + width]);
        let y = from_be(&input[1 + width..]);
        let field = &self.field;
        if compare(&x, &field.modulus, field.words) != Ordering::Less
            || compare(&y, &field.modulus, field.words) != Ordering::Less
        {
            return Err("EC point coordinates must be below the field modulus.".into());
        }
        let x = field.encode(&x);
        let y = field.encode(&y);
        let x_cubed = field.multiply(&field.square(&x), &x);
        let three_x = field.add(&field.add(&x, &x), &x);
        if field.square(&y) != field.add(&field.subtract(&x_cubed, &three_x), &self.b) {
            return Err("The EC public point is not on the selected curve.".into());
        }
        Ok(Affine { x, y })
    }

    fn double(&self, point: &Point) -> Point {
        if point.z == ZERO || point.y == ZERO {
            return Point::INFINITY;
        }
        let f = &self.field;
        let z2 = f.square(&point.z);
        let y2 = f.square(&point.y);
        // With a=-3, the tangent numerator is 3(X-Z^2)(X+Z^2).
        let tangent = f.multiply(&f.subtract(&point.x, &z2), &f.add(&point.x, &z2));
        let tangent = f.add(&f.add(&tangent, &tangent), &tangent);
        let support = f.multiply(&point.x, &y2);
        let support = f.add(&support, &support);
        let support = f.add(&support, &support); // 4 X Y^2
        let x = f.subtract(&f.square(&tangent), &f.add(&support, &support));
        let eight_y4 = f.square(&y2);
        let eight_y4 = f.add(&eight_y4, &eight_y4);
        let eight_y4 = f.add(&eight_y4, &eight_y4);
        let eight_y4 = f.add(&eight_y4, &eight_y4);
        let y = f.subtract(&f.multiply(&tangent, &f.subtract(&support, &x)), &eight_y4);
        let z = f.multiply(&point.y, &point.z);
        Point {
            x,
            y,
            z: f.add(&z, &z),
        }
    }

    fn add_affine(&self, point: &Point, other: &Affine) -> Point {
        let f = &self.field;
        if point.z == ZERO {
            return Point {
                x: other.x,
                y: other.y,
                z: f.one,
            };
        }
        // Put both points over the same Z before applying the chord slope.
        let z2 = f.square(&point.z);
        let aligned_x = f.multiply(&other.x, &z2);
        let aligned_y = f.multiply(&other.y, &f.multiply(&z2, &point.z));
        let dx = f.subtract(&aligned_x, &point.x);
        let dy = f.subtract(&aligned_y, &point.y);
        if dx == ZERO {
            return if dy == ZERO {
                self.double(point)
            } else {
                Point::INFINITY
            };
        }
        let dx2 = f.square(&dx);
        let dx3 = f.multiply(&dx2, &dx);
        let support = f.multiply(&point.x, &dx2);
        let x = f.subtract(
            &f.subtract(&f.square(&dy), &dx3),
            &f.add(&support, &support),
        );
        let y = f.subtract(
            &f.multiply(&dy, &f.subtract(&support, &x)),
            &f.multiply(&point.y, &dx3),
        );
        let z = f.multiply(&point.z, &dx);
        Point { x, y, z }
    }

    fn combination(&self, u: &Number, v: &Number, public: &Affine) -> Point {
        let mut result = Point::INFINITY;
        // A single bounded double-and-add pass computes uG+vQ. Scalar bits and
        // all points here are public; exceptional additions are handled above.
        for bit in (0..self.order.words * 64).rev() {
            result = self.double(&result);
            if (u[bit / 64] >> (bit % 64)) & 1 != 0 {
                result = self.add_affine(&result, &self.generator);
            }
            if (v[bit / 64] >> (bit % 64)) & 1 != 0 {
                result = self.add_affine(&result, public);
            }
        }
        result
    }
}

fn parameters(curve: Curve) -> &'static Parameters {
    static P256: OnceLock<Parameters> = OnceLock::new();
    static P384: OnceLock<Parameters> = OnceLock::new();
    match curve {
        Curve::P256 => P256.get_or_init(|| Parameters::new(curve)),
        Curve::P384 => P384.get_or_init(|| Parameters::new(curve)),
    }
}

impl Modular {
    fn new(modulus: Number, words: usize) -> Self {
        // Newton lifting in Z/(2^64): each step doubles the correct bits.
        let mut inverse = 1u64;
        for _ in 0..6 {
            inverse = inverse.wrapping_mul(2u64.wrapping_sub(modulus[0].wrapping_mul(inverse)));
        }
        let mut result = Self {
            modulus,
            words,
            negative_inverse: inverse.wrapping_neg(),
            r_squared: ZERO,
            one: ZERO,
        };
        let mut value = ONE;
        for _ in 0..words * 64 {
            value = result.add(&value, &value);
        }
        result.one = value; // R mod modulus
        for _ in 0..words * 64 {
            value = result.add(&value, &value);
        }
        result.r_squared = value;
        result
    }

    fn add(&self, left: &Number, right: &Number) -> Number {
        let (value, carry) = sum(left, right, self.words);
        if carry != 0 || compare(&value, &self.modulus, self.words) != Ordering::Less {
            difference(&value, &self.modulus, self.words).0
        } else {
            value
        }
    }

    fn subtract(&self, left: &Number, right: &Number) -> Number {
        let (value, borrow) = difference(left, right, self.words);
        if borrow != 0 {
            sum(&value, &self.modulus, self.words).0
        } else {
            value
        }
    }

    fn multiply(&self, left: &Number, right: &Number) -> Number {
        let mut wide = [0u64; 14];
        let n = self.words;
        // Full fixed-width product. A product plus one limb and carry is at
        // most 2^128-1, so each u128 accumulator fits without wrapping.
        for (i, &left_word) in left[..n].iter().enumerate() {
            let mut carry = 0u128;
            for (j, &right_word) in right[..n].iter().enumerate() {
                let total = u128::from(left_word) * u128::from(right_word)
                    + u128::from(wide[i + j])
                    + carry;
                wide[i + j] = total as u64;
                carry = total >> 64;
            }
            for word in &mut wide[i + n..=2 * n] {
                let total = u128::from(*word) + carry;
                *word = total as u64;
                carry = total >> 64;
            }
            debug_assert_eq!(carry, 0);
        }
        // Cancel each low limb by adding a multiple of the odd modulus.
        // Division by R then consists of taking the upper n limbs.
        for i in 0..n {
            let factor = wide[i].wrapping_mul(self.negative_inverse);
            let mut carry = 0u128;
            for (j, &modulus_word) in self.modulus[..n].iter().enumerate() {
                let total =
                    u128::from(factor) * u128::from(modulus_word) + u128::from(wide[i + j]) + carry;
                wide[i + j] = total as u64;
                carry = total >> 64;
            }
            for word in &mut wide[i + n..=2 * n] {
                let total = u128::from(*word) + carry;
                *word = total as u64;
                carry = total >> 64;
            }
            debug_assert_eq!(carry, 0);
            debug_assert_eq!(wide[i], 0);
        }
        let mut value = ZERO;
        value[..n].copy_from_slice(&wide[n..2 * n]);
        // Reduced inputs imply the REDC result is below 2*modulus.
        if wide[2 * n] != 0 || compare(&value, &self.modulus, n) != Ordering::Less {
            value = difference(&value, &self.modulus, n).0;
        }
        debug_assert_eq!(compare(&value, &self.modulus, n), Ordering::Less);
        value
    }

    fn square(&self, value: &Number) -> Number {
        self.multiply(value, value)
    }

    fn encode(&self, value: &Number) -> Number {
        self.multiply(value, &self.r_squared)
    }

    fn decode(&self, value: &Number) -> Number {
        self.multiply(value, &ONE)
    }

    fn inverse(&self, value: &Number) -> Number {
        // Both fixed moduli are prime; Fermat inversion has a fixed maximum
        // of 384 squarings and 384 multiplies. The caller excludes zero.
        debug_assert_ne!(*value, ZERO);
        let exponent = difference(&self.modulus, &TWO, self.words).0;
        let mut result = self.one;
        for bit in (0..self.words * 64).rev() {
            result = self.square(&result);
            if (exponent[bit / 64] >> (bit % 64)) & 1 != 0 {
                result = self.multiply(&result, value);
            }
        }
        result
    }
}

fn compare(left: &Number, right: &Number, words: usize) -> Ordering {
    for (&left, &right) in left[..words].iter().zip(&right[..words]).rev() {
        let order = left.cmp(&right);
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

fn sum(left: &Number, right: &Number, words: usize) -> (Number, u64) {
    let mut result = ZERO;
    let mut carry = 0u128;
    for index in 0..words {
        let total = u128::from(left[index]) + u128::from(right[index]) + carry;
        result[index] = total as u64;
        carry = total >> 64;
    }
    (result, carry as u64)
}

fn difference(left: &Number, right: &Number, words: usize) -> (Number, u64) {
    let mut result = ZERO;
    let mut borrow = false;
    for index in 0..words {
        let (value, first) = left[index].overflowing_sub(right[index]);
        let (value, second) = value.overflowing_sub(u64::from(borrow));
        result[index] = value;
        borrow = first || second;
    }
    (result, u64::from(borrow))
}

fn from_be(bytes: &[u8]) -> Number {
    debug_assert!(bytes.len() <= 48);
    let mut value = ZERO;
    for (index, &byte) in bytes.iter().rev().enumerate() {
        value[index / 8] |= u64::from(byte) << (8 * (index % 8));
    }
    value
}

const fn hex_number(text: &str) -> Number {
    let bytes = text.as_bytes();
    assert!(bytes.len() <= 96);
    let mut value = ZERO;
    let mut index = 0;
    while index < bytes.len() {
        let digit = match bytes[bytes.len() - index - 1] {
            b'0'..=b'9' => bytes[bytes.len() - index - 1] - b'0',
            b'A'..=b'F' => bytes[bytes.len() - index - 1] - b'A' + 10,
            _ => panic!("Invalid static curve constant"),
        };
        value[index / 16] |= (digit as u64) << (4 * (index % 16));
        index += 1;
    }
    value
}

fn signature(input: &[u8], order: &Modular) -> Result<(Number, Number), String> {
    // Maximum DER length is 72/104 bytes, so canonical DER always uses
    // one-octet short lengths. Indefinite/long lengths cannot be canonical.
    if input.len() < 8
        || input.len() > 2 * order.words * 8 + 8
        || input[0] != 0x30
        || usize::from(input[1]) != input.len() - 2
    {
        return Err("ECDSA signature must be a strict DER SEQUENCE of r and s.".into());
    }
    let mut position = 2;
    let r = signature_integer(input, &mut position, order)?;
    let s = signature_integer(input, &mut position, order)?;
    if position != input.len() {
        return Err("ECDSA signature has trailing DER fields.".into());
    }
    Ok((r, s))
}

fn signature_integer(
    input: &[u8],
    position: &mut usize,
    order: &Modular,
) -> Result<Number, String> {
    let header = input
        .get(*position..*position + 2)
        .ok_or("Truncated ECDSA INTEGER.")?;
    let length = usize::from(header[1]);
    if header[0] != 2 || length == 0 || length > order.words * 8 + 1 {
        return Err("Invalid ECDSA INTEGER tag or length.".into());
    }
    *position += 2;
    let mut bytes = input
        .get(*position..*position + length)
        .ok_or("Truncated ECDSA INTEGER.")?;
    *position += length;
    if bytes[0] & 0x80 != 0 {
        return Err("ECDSA r and s must be positive.".into());
    }
    if bytes[0] == 0 {
        if bytes.len() == 1 || bytes[1] & 0x80 == 0 {
            return Err("ECDSA INTEGER is zero or has unnecessary sign padding.".into());
        }
        bytes = &bytes[1..];
    }
    if bytes.len() > order.words * 8 {
        return Err("ECDSA INTEGER exceeds the curve order size.".into());
    }
    let value = from_be(bytes);
    if value == ZERO || compare(&value, &order.modulus, order.words) != Ordering::Less {
        return Err("ECDSA r and s must be in the interval 1..n-1.".into());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(text: &str) -> Vec<u8> {
        text.as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    fn encoded(point: &Affine, parameters: &Parameters) -> Vec<u8> {
        let mut output = vec![4];
        for coordinate in [point.x, point.y] {
            let value = parameters.field.decode(&coordinate);
            for index in (0..parameters.field.words * 8).rev() {
                output.push((value[index / 8] >> (8 * (index % 8))) as u8);
            }
        }
        output
    }

    fn der_pair(r: &[u8], s: &[u8]) -> Vec<u8> {
        let mut result = vec![0x30, 0];
        for value in [r, s] {
            let pad = usize::from(value[0] & 0x80 != 0);
            result.extend_from_slice(&[2, (value.len() + pad) as u8]);
            if pad != 0 {
                result.push(0);
            }
            result.extend_from_slice(value);
        }
        result[1] = (result.len() - 2) as u8;
        result
    }

    #[test]
    fn published_rfc6979_p256_and_p384_signatures() {
        // Public vector data from RFC 6979 A.2.5 / A.2.6, message "sample".
        let vectors = [
            (Curve::P256,
             "0460FED4BA255A9D31C961EB74C6356D68C049B8923B61FA6CE669622E60F29FB67903FE1008B8BC99A41AE9E95628BC64F2F1B20C2D7E9F5177A3C294D4462299",
             "AF2BDBE1AA9B6EC1E2ADE1D694F41FC71A831D0268E9891562113D8A62ADD1BF",
             "EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716",
             "F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8"),
            (Curve::P384,
             "04EC3A4E415B4E19A4568618029F427FA5DA9A8BC4AE92E02E06AAE5286B300C64DEF8F0EA9055866064A254515480BC138015D9B72D7D57244EA8EF9AC0C621896708A59367F9DFB9F54CA84B3F1C9DB1288B231C3AE0D4FE7344FD2533264720",
             "9A9083505BC92276AEC4BE312696EF7BF3BF603F4BBD381196A029F340585312313BCA4A9B5B890EFEE42C77B1EE25FE",
             "94EDBB92A5ECB8AAD4736E56C691916B3F88140666CE9FA73D64C4EA95AD133C81A648152E44ACF96E36DD1E80FABE46",
             "99EF4AEB15F178CEA1FE40DB2603138F130E740A19624526203B6351D0A3A94FA329C145786E679E7B82C71A38628AC8"),
        ];
        for (curve, key, digest, r, s) in vectors {
            let key = bytes(key);
            let mut digest = bytes(digest);
            let signature = der_pair(&bytes(r), &bytes(s));
            assert!(validate_key(curve, &key).is_ok());
            verify(curve, &key, &digest, &signature).unwrap();
            digest[0] ^= 1;
            assert!(verify(curve, &key, &digest, &signature).is_err());
            for length in 0..signature.len() {
                assert!(verify(curve, &key, &digest, &signature[..length]).is_err());
            }
        }
    }

    #[test]
    fn rfc6979_p256_raw_verification_across_selected_hashes() {
        // RFC 6979 A.2.5 supplies these eight independent r,s pairs. The
        // verifier receives each message digest from the original hash code.
        let key = bytes("0460FED4BA255A9D31C961EB74C6356D68C049B8923B61FA6CE669622E60F29FB67903FE1008B8BC99A41AE9E95628BC64F2F1B20C2D7E9F5177A3C294D4462299");
        let vectors = [
            (b"sample".as_slice(), 0, "61340C88C3AAEBEB4F6D667F672CA9759A6CCAA9FA8811313039EE4A35471D32", "6D7F147DAC089441BB2E2FE8F7A3FA264B9C475098FDCF6E00D7C996E1B8B7EB"),
            (b"sample".as_slice(), 1, "EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716", "F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8"),
            (b"sample".as_slice(), 2, "0EAFEA039B20E9B42309FB1D89E213057CBF973DC0CFC8F129EDDDC800EF7719", "4861F0491E6998B9455193E34E7B0D284DDD7149A74B95B9261F13ABDE940954"),
            (b"sample".as_slice(), 3, "8496A60B5E9B47C825488827E0495B0E3FA109EC4568FD3F8D1097678EB97F00", "2362AB1ADBE2B8ADF9CB9EDAB740EA6049C028114F2460F96554F61FAE3302FE"),
            (b"test".as_slice(), 0, "0CBCC86FD6ABD1D99E703E1EC50069EE5C0B4BA4B9AC60E409E8EC5910D81A89", "01B9D7B73DFAA60D5651EC4591A0136F87653E0FD780C3B1BC872FFDEAE479B1"),
            (b"test".as_slice(), 1, "F1ABB023518351CD71D881567B1EA663ED3EFCF6C5132B354F28D3B0B7D38367", "019F4113742A2B14BD25926B49C649155F267E60D3814B4C0CC84250E46F0083"),
            (b"test".as_slice(), 2, "83910E8B48BB0C74244EBDF7F07A1C5413D61472BD941EF3920E623FBCCEBEB6", "8DDBEC54CF8CD5874883841D712142A56A8D0F218F5003CB0296B6B509619F2C"),
            (b"test".as_slice(), 3, "461D93F31B6540894788FD206C07CFA0CC35F46FA3C91816FFF1040AD1581A04", "39AF9F15DE0DB8D97E72719C74820D304CE5226E32DEDAE67519E840D1194E55"),
        ];
        for (message, hash, r, s) in vectors {
            let digest: Vec<u8> = match hash {
                0 => sha1_for_vectors::sha1(message).unwrap().to_vec(),
                1 => crate::crypto_hash::sha256(message).to_vec(),
                2 => crate::crypto_sha512::sha384(message).to_vec(),
                _ => crate::crypto_sha512::sha512(message).to_vec(),
            };
            let mut raw = bytes(r);
            raw.extend_from_slice(&bytes(s));
            assert_eq!(raw.len(), 64);
            assert_eq!(verify_p256_raw(&key, &digest, &raw), Ok(true));
            let mut changed_digest = digest.clone();
            changed_digest[0] ^= 1;
            assert_eq!(verify_p256_raw(&key, &changed_digest, &raw), Ok(false));
            let mut changed_key = key.clone();
            *changed_key.last_mut().unwrap() ^= 1;
            assert!(verify_p256_raw(&changed_key, &digest, &raw).is_err());
            raw[0] ^= 1;
            assert_eq!(verify_p256_raw(&key, &digest, &raw), Ok(false));
        }
    }

    #[test]
    fn p256_raw_signature_width_range_high_s_and_point_refusals() {
        let parameters = parameters(Curve::P256);
        let key = bytes("0460FED4BA255A9D31C961EB74C6356D68C049B8923B61FA6CE669622E60F29FB67903FE1008B8BC99A41AE9E95628BC64F2F1B20C2D7E9F5177A3C294D4462299");
        let digest = crate::crypto_hash::sha256(b"sample");
        let r = bytes("EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716");
        let s = bytes("F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8");
        let mut raw = r.clone();
        raw.extend_from_slice(&s);
        assert_eq!(verify_p256_raw(&key, &digest, &raw), Ok(true));
        let order = bytes("FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551");
        for half in 0..2 {
            for value in [&[0u8; 32][..], order.as_slice()] {
                let mut bad = raw.clone();
                bad[half * 32..half * 32 + 32].copy_from_slice(value);
                assert_eq!(verify_p256_raw(&key, &digest, &bad), Ok(false));
            }
        }
        for length in [0, 1, 32, 63] {
            assert_eq!(verify_p256_raw(&key, &digest, &raw[..length]), Ok(false));
        }
        let mut too_long = raw.clone();
        too_long.push(0);
        assert_eq!(verify_p256_raw(&key, &digest, &too_long), Ok(false));
        // ECDSA accepts both s and n-s; the RFC vector above has high s.
        let low_s = parameters.order.subtract(&ZERO, &from_be(&s));
        let mut alternate = r;
        for index in (0..32).rev() {
            alternate.push((low_s[index / 8] >> (8 * (index % 8))) as u8);
        }
        assert_eq!(verify_p256_raw(&key, &digest, &alternate), Ok(true));
        let mut identity = [0u8; 65];
        identity[0] = 4;
        assert!(verify_p256_raw(&identity, &digest, &raw).is_err());
        assert!(verify_p256_raw(&key, &[0; 21], &raw).is_err());
    }

    #[test]
    fn rfc6979_p384_raw_verification_across_selected_hashes() {
        // RFC 6979 A.2.6: both messages, each with SHA-1/256/384/512.
        let key = bytes("04EC3A4E415B4E19A4568618029F427FA5DA9A8BC4AE92E02E06AAE5286B300C64DEF8F0EA9055866064A254515480BC138015D9B72D7D57244EA8EF9AC0C621896708A59367F9DFB9F54CA84B3F1C9DB1288B231C3AE0D4FE7344FD2533264720");
        let vectors = [
            (b"sample".as_slice(), 0, "EC748D839243D6FBEF4FC5C4859A7DFFD7F3ABDDF72014540C16D73309834FA37B9BA002899F6FDA3A4A9386790D4EB2", "A3BCFA947BEEF4732BF247AC17F71676CB31A847B9FF0CBC9C9ED4C1A5B3FACF26F49CA031D4857570CCB5CA4424A443"),
            (b"sample".as_slice(), 1, "21B13D1E013C7FA1392D03C5F99AF8B30C570C6F98D4EA8E354B63A21D3DAA33BDE1E888E63355D92FA2B3C36D8FB2CD", "F3AA443FB107745BF4BD77CB3891674632068A10CA67E3D45DB2266FA7D1FEEBEFDC63ECCD1AC42EC0CB8668A4FA0AB0"),
            (b"sample".as_slice(), 2, "94EDBB92A5ECB8AAD4736E56C691916B3F88140666CE9FA73D64C4EA95AD133C81A648152E44ACF96E36DD1E80FABE46", "99EF4AEB15F178CEA1FE40DB2603138F130E740A19624526203B6351D0A3A94FA329C145786E679E7B82C71A38628AC8"),
            (b"sample".as_slice(), 3, "ED0959D5880AB2D869AE7F6C2915C6D60F96507F9CB3E047C0046861DA4A799CFE30F35CC900056D7C99CD7882433709", "512C8CCEEE3890A84058CE1E22DBC2198F42323CE8ACA9135329F03C068E5112DC7CC3EF3446DEFCEB01A45C2667FDD5"),
            (b"test".as_slice(), 0, "4BC35D3A50EF4E30576F58CD96CE6BF638025EE624004A1F7789A8B8E43D0678ACD9D29876DAF46638645F7F404B11C7", "D5A6326C494ED3FF614703878961C0FDE7B2C278F9A65FD8C4B7186201A2991695BA1C84541327E966FA7B50F7382282"),
            (b"test".as_slice(), 1, "6D6DEFAC9AB64DABAFE36C6BF510352A4CC27001263638E5B16D9BB51D451559F918EEDAF2293BE5B475CC8F0188636B", "2D46F3BECBCC523D5F1A1256BF0C9B024D879BA9E838144C8BA6BAEB4B53B47D51AB373F9845C0514EEFB14024787265"),
            (b"test".as_slice(), 2, "8203B63D3C853E8D77227FB377BCF7B7B772E97892A80F36AB775D509D7A5FEB0542A7F0812998DA8F1DD3CA3CF023DB", "DDD0760448D42D8A43AF45AF836FCE4DE8BE06B485E9B61B827C2F13173923E06A739F040649A667BF3B828246BAA5A5"),
            (b"test".as_slice(), 3, "A0D5D090C9980FAF3C2CE57B7AE951D31977DD11C775D314AF55F76C676447D06FB6495CD21B4B6E340FC236584FB277", "976984E59B4C77B0E8E4460DCA3D9F20E07B9BB1F63BEEFAF576F6B2E8B224634A2092CD3792E0159AD9CEE37659C736"),
        ];
        for (message, hash, r, s) in vectors {
            let digest: Vec<u8> = match hash {
                0 => sha1_for_vectors::sha1(message).unwrap().to_vec(),
                1 => crate::crypto_hash::sha256(message).to_vec(),
                2 => crate::crypto_sha512::sha384(message).to_vec(),
                _ => crate::crypto_sha512::sha512(message).to_vec(),
            };
            let mut raw = bytes(r);
            raw.extend_from_slice(&bytes(s));
            assert_eq!(raw.len(), 96);
            assert_eq!(verify_p384_raw(&key, &digest, &raw), Ok(true));
            let mut changed_digest = digest.clone();
            changed_digest[0] ^= 1;
            assert_eq!(verify_p384_raw(&key, &changed_digest, &raw), Ok(false));
            let mut changed_key = key.clone();
            *changed_key.last_mut().unwrap() ^= 1;
            assert!(verify_p384_raw(&changed_key, &digest, &raw).is_err());
            raw[0] ^= 1;
            assert_eq!(verify_p384_raw(&key, &digest, &raw), Ok(false));
        }
    }

    #[test]
    fn p384_raw_signature_width_range_high_s_and_point_refusals() {
        let parameters = parameters(Curve::P384);
        let key = bytes("04EC3A4E415B4E19A4568618029F427FA5DA9A8BC4AE92E02E06AAE5286B300C64DEF8F0EA9055866064A254515480BC138015D9B72D7D57244EA8EF9AC0C621896708A59367F9DFB9F54CA84B3F1C9DB1288B231C3AE0D4FE7344FD2533264720");
        let digest = crate::crypto_sha512::sha384(b"sample");
        let r = bytes("94EDBB92A5ECB8AAD4736E56C691916B3F88140666CE9FA73D64C4EA95AD133C81A648152E44ACF96E36DD1E80FABE46");
        let s = bytes("99EF4AEB15F178CEA1FE40DB2603138F130E740A19624526203B6351D0A3A94FA329C145786E679E7B82C71A38628AC8");
        let mut raw = r.clone();
        raw.extend_from_slice(&s);
        assert_eq!(verify_p384_raw(&key, &digest, &raw), Ok(true));
        let order = bytes("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFC7634D81F4372DDF581A0DB248B0A77AECEC196ACCC52973");
        for half in 0..2 {
            for value in [&[0u8; 48][..], order.as_slice()] {
                let mut bad = raw.clone();
                bad[half * 48..half * 48 + 48].copy_from_slice(value);
                assert_eq!(verify_p384_raw(&key, &digest, &bad), Ok(false));
            }
        }
        for length in [0, 1, 48, 95] {
            assert_eq!(verify_p384_raw(&key, &digest, &raw[..length]), Ok(false));
        }
        let mut too_long = raw.clone();
        too_long.push(0);
        assert_eq!(verify_p384_raw(&key, &digest, &too_long), Ok(false));
        let other_s = parameters.order.subtract(&ZERO, &from_be(&s));
        let mut alternate = r;
        for index in (0..48).rev() {
            alternate.push((other_s[index / 8] >> (8 * (index % 8))) as u8);
        }
        assert_eq!(verify_p384_raw(&key, &digest, &alternate), Ok(true));
        let mut identity = [0u8; 97];
        identity[0] = 4;
        assert!(verify_p384_raw(&identity, &digest, &raw).is_err());
        assert!(verify_p384_raw(&key, &[0; 21], &raw).is_err());
    }

    #[test]
    fn finite_on_curve_keys_and_group_boundaries() {
        for curve in [Curve::P256, Curve::P384] {
            let p = parameters(curve);
            let generator = encoded(&p.generator, p);
            validate_key(curve, &generator).unwrap();
            let mut off_curve = generator.clone();
            *off_curve.last_mut().unwrap() ^= 1;
            assert!(validate_key(curve, &off_curve).is_err());
            let mut zero = vec![0; generator.len()];
            zero[0] = 4;
            assert!(validate_key(curve, &zero).is_err());
            for prefix in [0, 2, 3, 6, 7] {
                let mut invalid = generator.clone();
                invalid[0] = prefix;
                assert!(validate_key(curve, &invalid).is_err());
            }
            let original = p.combination(&ONE, &ZERO, &p.generator);
            assert_eq!(original.x, p.generator.x);
            assert_eq!(original.y, p.generator.y);
            assert_eq!(original.z, p.field.one);
            assert_eq!(p.combination(&p.order.modulus, &ZERO, &p.generator).z, ZERO);
            let negative = Affine {
                x: p.generator.x,
                y: p.field.subtract(&ZERO, &p.generator.y),
            };
            assert_eq!(p.combination(&ONE, &ONE, &negative).z, ZERO);
            let doubled = p.combination(&TWO, &ZERO, &p.generator);
            let added = p.combination(&ONE, &ONE, &p.generator);
            assert_eq!(doubled.x, added.x);
            assert_eq!(doubled.y, added.y);
            assert_eq!(doubled.z, added.z);
        }
    }

    #[test]
    fn strict_der_scalar_ranges_and_digest_lengths() {
        let p = parameters(Curve::P256);
        for invalid in [
            &[0x30, 6, 2, 1, 0, 2, 1, 1][..],
            &[0x30, 6, 2, 1, 1, 2, 1, 0][..],
            &[0x30, 6, 2, 1, 0x80, 2, 1, 1][..],
            &[0x30, 7, 2, 2, 0, 1, 2, 1, 1][..],
            &[0x30, 0x81, 6, 2, 1, 1, 2, 1, 1][..],
            &[0x30, 6, 2, 0x81, 1, 2, 1, 1][..],
            &[0x30, 6, 2, 1, 1, 2, 1, 1, 0][..],
        ] {
            assert!(signature(invalid, &p.order).is_err());
        }
        let order = bytes("FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551");
        assert!(signature(&der_pair(&order, &[1]), &p.order).is_err());
        assert!(signature(&der_pair(&[1], &order), &p.order).is_err());
        let key = encoded(&p.generator, p);
        // The raw WebCrypto entry admits SHA-1; the certificate DER entry
        // continues to refuse its 20-byte digest.
        for length in [0, 1, 20, 31, 33, 47, 49, 63, 65] {
            assert!(verify(Curve::P256, &key, &vec![0; length], &der_pair(&[1], &[1])).is_err());
        }
    }
}
