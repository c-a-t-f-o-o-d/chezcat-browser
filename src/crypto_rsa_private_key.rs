// PKCS#1 RSAPrivateKey structure (RFC 8017 A.1.2). This module transfers
// canonical DER material; arithmetic validity and key use remain with callers.

use super::{positive_material, sequence, take};
use super::super::{decode_exact, integer_value, MAX_VALUE_BYTES};
use std::sync::atomic::{compiler_fence, Ordering};

const MAX_OTHER_PRIMES: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RsaPrivateVersion {
    TwoPrime,
    MultiPrime,
}

#[derive(Clone, Copy)]
pub struct OtherPrimeInfo<'a> {
    pub prime: &'a [u8],
    pub exponent: &'a [u8],
    pub coefficient: &'a [u8],
}

/// All magnitudes borrow the input DER. The owner of that input remains
/// responsible for clearing it after these borrows end.
pub struct RsaPrivateMaterial<'a> {
    pub version: RsaPrivateVersion,
    pub modulus: &'a [u8],
    pub public_exponent: &'a [u8],
    pub private_exponent: &'a [u8],
    pub prime1: &'a [u8],
    pub prime2: &'a [u8],
    pub exponent1: &'a [u8],
    pub exponent2: &'a [u8],
    pub coefficient: &'a [u8],
    pub other_primes: Vec<OtherPrimeInfo<'a>>,
}

/// Owned encoded secret. It is cleared before its allocation is released;
/// callers may borrow its bytes but cannot take the allocation out of it.
pub struct SecretDer {
    bytes: Vec<u8>,
}

impl SecretDer {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn clear(&mut self) {
        for byte in &mut self.bytes {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

impl Drop for SecretDer {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Decode one whole private-key structure without copying secret octets.
pub fn decode_rsa_pkcs1_private(input: &[u8]) -> Result<RsaPrivateMaterial<'_>, String> {
    let outer = decode_exact(input)?;
    let mut fields = sequence(outer)?;
    let version = match integer_value(take(&mut fields)?)? {
        [0] => RsaPrivateVersion::TwoPrime,
        [1] => RsaPrivateVersion::MultiPrime,
        _ => return Err("Unsupported RSAPrivateKey version.".into()),
    };
    let modulus = positive_material(take(&mut fields)?)?;
    let public_exponent = positive_material(take(&mut fields)?)?;
    let private_exponent = positive_material(take(&mut fields)?)?;
    let prime1 = positive_material(take(&mut fields)?)?;
    let prime2 = positive_material(take(&mut fields)?)?;
    let exponent1 = positive_material(take(&mut fields)?)?;
    let exponent2 = positive_material(take(&mut fields)?)?;
    let coefficient = positive_material(take(&mut fields)?)?;
    let mut other_primes = Vec::new();
    match version {
        RsaPrivateVersion::TwoPrime if !fields.is_empty() => {
            return Err("Two-prime RSAPrivateKey has extra fields.".into());
        }
        RsaPrivateVersion::MultiPrime => {
            let mut entries = sequence(take(&mut fields)?)?;
            if entries.is_empty() || !fields.is_empty() {
                return Err("Multi-prime RSAPrivateKey needs one complete extra-prime sequence.".into());
            }
            while !entries.is_empty() {
                if other_primes.len() == MAX_OTHER_PRIMES {
                    return Err("Too many RSA extra-prime records.".into());
                }
                let mut parts = sequence(take(&mut entries)?)?;
                let prime = positive_material(take(&mut parts)?)?;
                let exponent = positive_material(take(&mut parts)?)?;
                let coefficient = positive_material(take(&mut parts)?)?;
                if !parts.is_empty() {
                    return Err("Extra field in RSA additional-prime record.".into());
                }
                other_primes.try_reserve(1).map_err(|_| "RSA extra-prime storage failed.")?;
                other_primes.push(OtherPrimeInfo { prime, exponent, coefficient });
            }
        }
        _ => {}
    }
    Ok(RsaPrivateMaterial {
        version, modulus, public_exponent, private_exponent, prime1, prime2,
        exponent1, exponent2, coefficient, other_primes,
    })
}

fn length_octets(length: usize) -> usize {
    if length < 128 { return 1; }
    let mut remaining = length;
    let mut octets = 0;
    while remaining != 0 {
        octets += 1;
        remaining >>= 8;
    }
    1 + octets
}

fn frame_length(content: usize) -> Result<usize, String> {
    if content > MAX_VALUE_BYTES {
        return Err("RSA private DER value exceeds finite bound.".into());
    }
    1usize.checked_add(length_octets(content))
        .and_then(|head| head.checked_add(content))
        .ok_or_else(|| "RSA private DER length overflow.".into())
}

fn sum(left: usize, right: usize) -> Result<usize, String> {
    left.checked_add(right).filter(|size| *size <= MAX_VALUE_BYTES)
        .ok_or_else(|| "RSA private DER value exceeds finite bound.".into())
}

fn integer_length(input: &[u8]) -> Result<usize, String> {
    if input.is_empty() || input[0] == 0 || input.len() >= MAX_VALUE_BYTES {
        return Err("RSA private magnitude must be minimal, positive and bounded.".into());
    }
    frame_length(sum(input.len(), usize::from(input[0] & 0x80 != 0))?)
}

fn header(output: &mut Vec<u8>, tag: u8, content: usize) {
    output.push(tag);
    if content < 128 {
        output.push(content as u8);
    } else {
        let octets = length_octets(content) - 1;
        output.push(0x80 | octets as u8);
        let encoded = content.to_be_bytes();
        output.extend_from_slice(&encoded[encoded.len() - octets..]);
    }
}

fn integer(output: &mut Vec<u8>, input: &[u8]) {
    let sign = input[0] & 0x80 != 0;
    header(output, 0x02, input.len() + usize::from(sign));
    if sign { output.push(0); }
    output.extend_from_slice(input);
}

/// Encode in one preallocated secret output, avoiding temporary private
/// material vectors and their stale allocations.
pub fn encode_rsa_pkcs1_private(key: &RsaPrivateMaterial<'_>) -> Result<SecretDer, String> {
    match key.version {
        RsaPrivateVersion::TwoPrime if !key.other_primes.is_empty() => {
            return Err("Two-prime RSA key cannot carry additional primes.".into());
        }
        RsaPrivateVersion::MultiPrime if key.other_primes.is_empty()
            || key.other_primes.len() > MAX_OTHER_PRIMES => {
            return Err("Multi-prime RSA key needs bounded additional primes.".into());
        }
        _ => {}
    }
    let fields = [key.modulus, key.public_exponent, key.private_exponent,
                  key.prime1, key.prime2, key.exponent1, key.exponent2,
                  key.coefficient];
    let mut outer_content = 3usize; // canonical version INTEGER
    for field in fields {
        outer_content = sum(outer_content, integer_length(field)?)?;
    }
    let mut infos_content = 0usize;
    if key.version == RsaPrivateVersion::MultiPrime {
        for info in &key.other_primes {
            let mut item_content = 0usize;
            for field in [info.prime, info.exponent, info.coefficient] {
                item_content = sum(item_content, integer_length(field)?)?;
            }
            infos_content = sum(infos_content, frame_length(item_content)?)?;
        }
        outer_content = sum(outer_content, frame_length(infos_content)?)?;
    }
    let total = frame_length(outer_content)?;
    let mut output = SecretDer { bytes: Vec::new() };
    output.bytes.try_reserve_exact(total).map_err(|_| "RSA private DER allocation failed.")?;
    header(&mut output.bytes, 0x30, outer_content);
    output.bytes.extend_from_slice(&[0x02, 0x01, if key.version == RsaPrivateVersion::TwoPrime { 0 } else { 1 }]);
    for field in fields { integer(&mut output.bytes, field); }
    if key.version == RsaPrivateVersion::MultiPrime {
        header(&mut output.bytes, 0x30, infos_content);
        for info in &key.other_primes {
            let mut item_content = 0usize;
            for field in [info.prime, info.exponent, info.coefficient] {
                item_content = sum(item_content, integer_length(field)?)?;
            }
            header(&mut output.bytes, 0x30, item_content);
            for field in [info.prime, info.exponent, info.coefficient] {
                integer(&mut output.bytes, field);
            }
        }
    }
    debug_assert_eq!(output.bytes.len(), total);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{decode_rsa_pkcs1_private, encode_rsa_pkcs1_private, OtherPrimeInfo,
                RsaPrivateMaterial, RsaPrivateVersion, MAX_OTHER_PRIMES, MAX_VALUE_BYTES};

    const TWO: &[u8] = &[
        0x30, 0x1c, 0x02, 0x01, 0x00, 0x02, 0x02, 0x00, 0x80,
        0x02, 0x01, 0x03, 0x02, 0x01, 0x07, 0x02, 0x01, 0x05,
        0x02, 0x01, 0x0b, 0x02, 0x01, 0x02, 0x02, 0x01, 0x03,
        0x02, 0x01, 0x04,
    ];

    fn two<'a>() -> RsaPrivateMaterial<'a> {
        RsaPrivateMaterial {
            version: RsaPrivateVersion::TwoPrime,
            modulus: &[0x80], public_exponent: &[3], private_exponent: &[7],
            prime1: &[5], prime2: &[11], exponent1: &[2], exponent2: &[3],
            coefficient: &[4], other_primes: Vec::new(),
        }
    }

    #[test]
    fn two_prime_exact_der_and_borrowed_material() {
        let encoded = encode_rsa_pkcs1_private(&two()).unwrap();
        assert_eq!(encoded.as_bytes(), TWO);
        let decoded = decode_rsa_pkcs1_private(TWO).unwrap();
        assert_eq!(decoded.version, RsaPrivateVersion::TwoPrime);
        assert_eq!(decoded.modulus, [0x80]);
        assert_eq!(decoded.public_exponent, [3]);
        assert_eq!(decoded.private_exponent, [7]);
        assert!(decoded.other_primes.is_empty());
        assert_eq!(decoded.prime1.as_ptr(), TWO[17..].as_ptr());
    }

    #[test]
    fn multi_prime_version_and_order_round_trip_without_discard() {
        let mut key = two();
        key.version = RsaPrivateVersion::MultiPrime;
        key.other_primes = vec![
            OtherPrimeInfo { prime: &[13], exponent: &[5], coefficient: &[6] },
            OtherPrimeInfo { prime: &[17], exponent: &[7], coefficient: &[8] },
        ];
        let encoded = encode_rsa_pkcs1_private(&key).unwrap();
        let decoded = decode_rsa_pkcs1_private(encoded.as_bytes()).unwrap();
        assert_eq!(decoded.version, RsaPrivateVersion::MultiPrime);
        assert_eq!(decoded.other_primes.len(), 2);
        assert_eq!(decoded.other_primes[0].prime, [13]);
        assert_eq!(decoded.other_primes[1].prime, [17]);
        assert_eq!(decoded.other_primes[1].coefficient, [8]);
        assert_eq!(encode_rsa_pkcs1_private(&decoded).unwrap().as_bytes(), encoded.as_bytes());
    }

    #[test]
    fn version_requiredness_and_bad_der_are_refused() {
        let mut multi_without_infos = TWO.to_vec();
        multi_without_infos[4] = 1;
        assert!(decode_rsa_pkcs1_private(&multi_without_infos).is_err());
        let mut two_with_infos = TWO.to_vec();
        two_with_infos[1] = 0x1e;
        two_with_infos.extend_from_slice(&[0x30, 0x00]);
        assert!(decode_rsa_pkcs1_private(&two_with_infos).is_err());
        two_with_infos[4] = 1;
        assert!(decode_rsa_pkcs1_private(&two_with_infos).is_err());
        let mut wrong_version = TWO.to_vec();
        wrong_version[4] = 2;
        assert!(decode_rsa_pkcs1_private(&wrong_version).is_err());
        let mut wrong_field = TWO.to_vec();
        wrong_field[9] = 3;
        assert!(decode_rsa_pkcs1_private(&wrong_field).is_err());
        let mut nonminimal = TWO.to_vec();
        nonminimal[8] = 0x7f;
        assert!(decode_rsa_pkcs1_private(&nonminimal).is_err());
        let mut zero = TWO.to_vec();
        zero[11] = 0;
        assert!(decode_rsa_pkcs1_private(&zero).is_err());
        let mut trailing = TWO.to_vec();
        trailing.push(0);
        assert!(decode_rsa_pkcs1_private(&trailing).is_err());
        let mut long_form = TWO.to_vec();
        long_form.splice(1..2, [0x81, 0x1c]);
        assert!(decode_rsa_pkcs1_private(&long_form).is_err());
        assert!(decode_rsa_pkcs1_private(&TWO[..TWO.len() - 1]).is_err());
        let mut key = two();
        key.version = RsaPrivateVersion::MultiPrime;
        assert!(encode_rsa_pkcs1_private(&key).is_err());
        key.version = RsaPrivateVersion::TwoPrime;
        key.other_primes.push(OtherPrimeInfo { prime: &[13], exponent: &[5], coefficient: &[6] });
        assert!(encode_rsa_pkcs1_private(&key).is_err());
    }

    #[test]
    fn finite_bounds_and_owned_secret_clearing() {
        let mut key = two();
        key.other_primes = vec![OtherPrimeInfo { prime: &[13], exponent: &[5], coefficient: &[6] }; MAX_OTHER_PRIMES + 1];
        key.version = RsaPrivateVersion::MultiPrime;
        assert!(encode_rsa_pkcs1_private(&key).is_err());
        key = two();
        key.private_exponent = &[];
        assert!(encode_rsa_pkcs1_private(&key).is_err());
        key.private_exponent = &[0, 7];
        assert!(encode_rsa_pkcs1_private(&key).is_err());
        let oversized = vec![3; MAX_VALUE_BYTES];
        key.private_exponent = &oversized;
        assert!(encode_rsa_pkcs1_private(&key).is_err());
        let mut encoded = encode_rsa_pkcs1_private(&two()).unwrap();
        assert!(encoded.as_bytes().contains(&7));
        encoded.clear();
        assert!(encoded.as_bytes().iter().all(|byte| *byte == 0));
    }
}
