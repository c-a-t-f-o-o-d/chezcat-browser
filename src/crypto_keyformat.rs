// Selected RSA SubjectPublicKeyInfo schema: RFC 5280 4.1 and RFC 8017 A.1.1.

use super::{bit_string_value, decode_exact, decode_prefix, encode, encode_bit_string,
            encode_integer, integer_value, TagClass, Tlv, MAX_VALUE_BYTES};

pub mod private_key {
    include!("crypto_rsa_private_key.rs");
}

pub mod spki {
    include!("crypto_spki.rs");
}

pub mod pkcs8 {
    include!("crypto_pkcs8.rs");
}

pub mod ecprivate {
    include!("crypto_ecprivate.rs");
}

pub mod ec_point {
    include!("crypto_ec_point.rs");
}

pub mod jwk_uint {
    include!("crypto_jwk_uint.rs");
}

pub mod jwk_rsa {
    include!("crypto_jwk_rsa.rs");
}

pub mod jwk_ec {
    include!("crypto_jwk_ec.rs");
}

pub mod jwk_okp {
    include!("crypto_jwk_okp.rs");
}

pub mod jwk_oct {
    include!("crypto_jwk_oct.rs");
}

pub mod pkcs7_padding {
    include!("crypto_pkcs7_padding.rs");
}

const RSA_ALGORITHM: &[u8] = &[
    0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7,
    0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
];

/// Minimal unsigned big-endian RSA public material. Algorithm validity is a
/// separate policy; these values have only passed the selected DER schema.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RsaPublicMaterial<'a> {
    pub modulus: &'a [u8],
    pub exponent: &'a [u8],
}

fn sequence(tlv: Tlv<'_>) -> Result<&[u8], String> {
    if tlv.tag.class != TagClass::Universal || !tlv.tag.constructed || tlv.tag.number != 16 {
        return Err("Expected DER SEQUENCE in RSA key structure.".into());
    }
    Ok(tlv.value)
}

fn take<'a>(input: &mut &'a [u8]) -> Result<Tlv<'a>, String> {
    let bytes = *input;
    let parsed = decode_prefix(bytes)?;
    *input = &bytes[parsed.full.len()..];
    Ok(parsed)
}

fn positive_material(tlv: Tlv<'_>) -> Result<&[u8], String> {
    let signed = integer_value(tlv)?;
    let unsigned = if signed[0] == 0 && signed.len() > 1 {
        &signed[1..]
    } else {
        signed
    };
    if signed[0] & 0x80 != 0 || unsigned == [0] {
        return Err("RSA public material must be positive.".into());
    }
    Ok(unsigned)
}

/// Decode one complete rsaEncryption SPKI with required NULL parameters.
pub fn decode_rsa_spki(input: &[u8]) -> Result<RsaPublicMaterial<'_>, String> {
    let outer = decode_exact(input)?;
    let mut fields = sequence(outer)?;
    let algorithm = take(&mut fields)?;
    sequence(algorithm)?;
    if algorithm.full != RSA_ALGORITHM {
        return Err("Unsupported or noncanonical RSA AlgorithmIdentifier.".into());
    }
    let key = take(&mut fields)?;
    if !fields.is_empty() {
        return Err("Extra field in RSA SubjectPublicKeyInfo.".into());
    }
    let (bytes, unused) = bit_string_value(key)?;
    if unused != 0 {
        return Err("RSA public key BIT STRING is not byte aligned.".into());
    }
    decode_rsa_pkcs1_public(bytes)
}

/// Decode exactly one PKCS#1 RSAPublicKey SEQUENCE. This transfers the
/// positive unsigned material only; modulus size and exponent policy belong
/// to the selected key consumer.
pub fn decode_rsa_pkcs1_public(input: &[u8]) -> Result<RsaPublicMaterial<'_>, String> {
    let outer = decode_exact(input)?;
    let mut components = sequence(outer)?;
    let modulus = positive_material(take(&mut components)?)?;
    let exponent = positive_material(take(&mut components)?)?;
    if !components.is_empty() {
        return Err("Extra field in RSAPublicKey.".into());
    }
    Ok(RsaPublicMaterial { modulus, exponent })
}

fn signed_positive(input: &[u8]) -> Result<Vec<u8>, String> {
    if input.is_empty() || input[0] == 0 || input.len() > MAX_VALUE_BYTES - 1 {
        return Err("RSA public material must be minimal, positive, and bounded.".into());
    }
    let sign = usize::from(input[0] & 0x80 != 0);
    let size = input.len().checked_add(sign).ok_or("RSA material length overflow.")?;
    let mut signed = Vec::new();
    signed.try_reserve_exact(size).map_err(|_| "RSA material allocation failed.")?;
    if sign != 0 {
        signed.push(0);
    }
    signed.extend_from_slice(input);
    Ok(signed)
}

fn append(output: &mut Vec<u8>, field: &[u8]) -> Result<(), String> {
    let size = output.len().checked_add(field.len()).ok_or("RSA key structure overflow.")?;
    if size > MAX_VALUE_BYTES {
        return Err("RSA key structure exceeds finite DER limit.".into());
    }
    output.try_reserve_exact(field.len()).map_err(|_| "RSA key structure allocation failed.")?;
    output.extend_from_slice(field);
    Ok(())
}

/// Encode only the selected rsaEncryption SPKI structure, without changing
/// the caller's key validity or usage policy.
pub fn encode_rsa_spki(modulus: &[u8], exponent: &[u8]) -> Result<Vec<u8>, String> {
    let rsa = encode_rsa_pkcs1_public(modulus, exponent)?;
    let bits = encode_bit_string(&rsa, 0)?;
    let mut outer_fields = Vec::new();
    append(&mut outer_fields, RSA_ALGORITHM)?;
    append(&mut outer_fields, &bits)?;
    encode(super::SEQUENCE_TAG, &outer_fields)
}

/// Encode canonical PKCS#1 RSAPublicKey from minimal unsigned magnitudes.
pub fn encode_rsa_pkcs1_public(modulus: &[u8], exponent: &[u8]) -> Result<Vec<u8>, String> {
    let modulus = encode_integer(&signed_positive(modulus)?)?;
    let exponent = encode_integer(&signed_positive(exponent)?)?;
    let mut rsa_fields = Vec::new();
    append(&mut rsa_fields, &modulus)?;
    append(&mut rsa_fields, &exponent)?;
    encode(super::SEQUENCE_TAG, &rsa_fields)
}

#[cfg(test)]
mod tests {
    use super::{decode_rsa_pkcs1_public, decode_rsa_spki, encode_rsa_pkcs1_public,
                encode_rsa_spki, MAX_VALUE_BYTES};

    const PKCS1_SMALL: &[u8] = &[0x30, 0x07, 0x02, 0x02, 0x00, 0x80, 0x02, 0x01, 0x03];

    const SMALL: &[u8] = &[
        0x30, 0x1b,
        0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7,
        0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
        0x03, 0x0a, 0x00, 0x30, 0x07, 0x02, 0x02, 0x00, 0x80,
        0x02, 0x01, 0x03,
    ];

    #[test]
    fn selected_rsa_spki_has_exact_nested_schema_and_sign_padding() {
        assert_eq!(encode_rsa_spki(&[0x80], &[3]).unwrap(), SMALL);
        let decoded = decode_rsa_spki(SMALL).unwrap();
        assert_eq!(decoded.modulus, [0x80]);
        assert_eq!(decoded.exponent, [3]);
    }

    #[test]
    fn larger_material_round_trips_without_losing_unsigned_identity() {
        let mut modulus = vec![0xa3; 256];
        modulus[255] = 0x11;
        let encoded = encode_rsa_spki(&modulus, &[1, 0, 1]).unwrap();
        let decoded = decode_rsa_spki(&encoded).unwrap();
        assert_eq!(decoded.modulus, modulus);
        assert_eq!(decoded.exponent, [1, 0, 1]);
    }

    #[test]
    fn wrong_algorithm_bits_and_nested_integer_forms_are_refused() {
        for (at, value) in [(14, 2), (15, 4), (19, 1), (24, 0xff), (27, 0)] {
            let mut bad = SMALL.to_vec();
            bad[at] = value;
            assert!(decode_rsa_spki(&bad).is_err(), "modified byte {at}");
        }
        let mut trailing = SMALL.to_vec();
        trailing.push(0);
        assert!(decode_rsa_spki(&trailing).is_err());
        let mut long_form = SMALL.to_vec();
        long_form.splice(1..2, [0x81, 0x1b]);
        assert!(decode_rsa_spki(&long_form).is_err());
    }

    #[test]
    fn unsigned_input_and_finite_bounds_are_enforced() {
        for input in [&[][..], &[0][..], &[0, 0x80][..]] {
            assert!(encode_rsa_spki(input, &[3]).is_err());
        }
        assert!(encode_rsa_spki(&[3], &[0, 3]).is_err());
        assert!(encode_rsa_spki(&vec![1; MAX_VALUE_BYTES], &[3]).is_err());
    }

    #[test]
    fn pkcs1_public_codec_preserves_unsigned_identity_and_spki_nesting() {
        assert_eq!(encode_rsa_pkcs1_public(&[0x80], &[3]).unwrap(), PKCS1_SMALL);
        assert_eq!(decode_rsa_pkcs1_public(PKCS1_SMALL).unwrap().modulus, [0x80]);
        assert_eq!(decode_rsa_pkcs1_public(PKCS1_SMALL).unwrap().exponent, [3]);
        assert_eq!(encode_rsa_spki(&[0x80], &[3]).unwrap(), SMALL);
        let modulus = [0xa5; 257];
        let encoded = encode_rsa_pkcs1_public(&modulus, &[1, 0, 1]).unwrap();
        let decoded = decode_rsa_pkcs1_public(&encoded).unwrap();
        assert_eq!(decoded.modulus, modulus);
        assert_eq!(decoded.exponent, [1, 0, 1]);
    }

    #[test]
    fn pkcs1_public_rejects_wrong_schema_and_noncanonical_material() {
        let mut cases = Vec::new();
        cases.push(Vec::new());
        cases.push(PKCS1_SMALL[..PKCS1_SMALL.len() - 1].to_vec());
        for (at, value) in [(0, 0x31), (2, 0x03), (6, 0x03), (5, 0x7f), (8, 0)] {
            let mut bad = PKCS1_SMALL.to_vec();
            bad[at] = value;
            cases.push(bad);
        }
        let mut trailing = PKCS1_SMALL.to_vec();
        trailing.push(0);
        cases.push(trailing);
        let mut long_form = PKCS1_SMALL.to_vec();
        long_form.splice(1..2, [0x81, 7]);
        cases.push(long_form);
        for bad in cases {
            assert!(decode_rsa_pkcs1_public(&bad).is_err(), "accepted {bad:02x?}");
        }
        for bad in [&[][..], &[0][..], &[0, 0x80][..]] {
            assert!(encode_rsa_pkcs1_public(bad, &[3]).is_err());
        }
        assert!(encode_rsa_pkcs1_public(&[3], &[0, 3]).is_err());
        assert!(encode_rsa_pkcs1_public(&vec![1; MAX_VALUE_BYTES], &[3]).is_err());
    }
}
