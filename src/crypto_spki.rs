// SubjectPublicKeyInfo wrapper (RFC 5280 4.1). Algorithm-specific OID,
// parameter, key-material and trust policies remain with selected callers.

use super::super::{bit_string_value, decode_exact, decode_prefix, encode,
                   encode_bit_string, oid_value, TagClass, Tlv, MAX_VALUE_BYTES,
                   SEQUENCE_TAG};

/// Borrowed exact DER fields. `algorithm_oid` and `parameters` include their
/// complete TLV frames; `public_key` is the BIT STRING payload without its
/// unused-bit count octet. Parsing this wrapper never admits an algorithm.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Spki<'a> {
    pub algorithm_oid: &'a [u8],
    pub parameters: Option<&'a [u8]>,
    pub public_key: &'a [u8],
    pub unused_bits: u8,
}

fn sequence(value: Tlv<'_>) -> Result<&[u8], String> {
    if value.tag != SEQUENCE_TAG {
        return Err("Expected SubjectPublicKeyInfo SEQUENCE.".into());
    }
    Ok(value.value)
}

fn take<'a>(input: &mut &'a [u8]) -> Result<Tlv<'a>, String> {
    let value = decode_prefix(input)?;
    *input = &input[value.full.len()..];
    Ok(value)
}

fn checked_oid(input: &[u8]) -> Result<(), String> {
    let value = decode_exact(input)?;
    if value.tag.class != TagClass::Universal || value.tag.constructed || value.tag.number != 6 {
        return Err("Expected algorithm OBJECT IDENTIFIER.".into());
    }
    oid_value(value)?;
    Ok(())
}

/// Decode exactly one wrapper. The optional parameter is retained as one
/// opaque DER TLV; only a selected algorithm may interpret or admit it.
pub fn decode_spki(input: &[u8]) -> Result<Spki<'_>, String> {
    let outer = decode_exact(input)?;
    let mut fields = sequence(outer)?;
    let algorithm = take(&mut fields)?;
    let mut identifier = sequence(algorithm)?;
    let oid = take(&mut identifier)?;
    checked_oid(oid.full)?;
    let parameters = if identifier.is_empty() { None } else {
        let value = take(&mut identifier)?;
        if !identifier.is_empty() {
            return Err("Extra AlgorithmIdentifier field.".into());
        }
        Some(value.full)
    };
    let key = take(&mut fields)?;
    if !fields.is_empty() {
        return Err("Extra SubjectPublicKeyInfo field.".into());
    }
    let (public_key, unused_bits) = bit_string_value(key)?;
    Ok(Spki { algorithm_oid: oid.full, parameters, public_key, unused_bits })
}

/// Encode a wrapper from exact OID and optional parameter frames. This does
/// not establish the algorithm's parameter policy or validate the key bytes.
pub fn encode_spki(value: &Spki<'_>) -> Result<Vec<u8>, String> {
    checked_oid(value.algorithm_oid)?;
    if let Some(parameters) = value.parameters {
        decode_exact(parameters)?;
    }
    let parameter_len = value.parameters.map_or(0, |p| p.len());
    let algorithm_len = value.algorithm_oid.len().checked_add(parameter_len)
        .filter(|size| *size <= MAX_VALUE_BYTES)
        .ok_or("SPKI AlgorithmIdentifier exceeds finite bound.")?;
    let mut algorithm_body = Vec::new();
    algorithm_body.try_reserve_exact(algorithm_len).map_err(|_| "SPKI allocation failed.")?;
    algorithm_body.extend_from_slice(value.algorithm_oid);
    if let Some(parameters) = value.parameters {
        algorithm_body.extend_from_slice(parameters);
    }
    let algorithm = encode(SEQUENCE_TAG, &algorithm_body)?;
    let key = encode_bit_string(value.public_key, value.unused_bits)?;
    let body_len = algorithm.len().checked_add(key.len())
        .filter(|size| *size <= MAX_VALUE_BYTES)
        .ok_or("SPKI exceeds finite bound.")?;
    let mut body = Vec::new();
    body.try_reserve_exact(body_len).map_err(|_| "SPKI allocation failed.")?;
    body.extend_from_slice(&algorithm);
    body.extend_from_slice(&key);
    encode(SEQUENCE_TAG, &body)
}

#[cfg(test)]
mod tests {
    use super::{decode_spki, encode_spki, Spki, MAX_VALUE_BYTES};

    const RSA_OID: &[u8] = &[0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
    const RSA: &[u8] = &[0x30, 0x15, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48,
                        0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
                        0x03, 0x04, 0x00, 0x01, 0x02, 0x03];

    #[test]
    fn exact_wrapper_keeps_oid_parameters_and_payload() {
        let decoded = decode_spki(RSA).unwrap();
        assert_eq!(decoded.algorithm_oid, RSA_OID);
        assert_eq!(decoded.parameters, Some(&[0x05, 0x00][..]));
        assert_eq!(decoded.public_key, [1, 2, 3]);
        assert_eq!(decoded.unused_bits, 0);
        assert_eq!(encode_spki(&decoded).unwrap(), RSA);
        assert_eq!(decoded.public_key.as_ptr(), RSA[20..].as_ptr());
    }

    #[test]
    fn absent_parameters_and_unused_bits_round_trip() {
        let value = Spki { algorithm_oid: RSA_OID, parameters: None,
                           public_key: &[0b1010_1000], unused_bits: 3 };
        let encoded = encode_spki(&value).unwrap();
        assert_eq!(decode_spki(&encoded).unwrap(), value);
        assert_eq!(encode_spki(&decode_spki(&encoded).unwrap()).unwrap(), encoded);
    }

    #[test]
    fn wrong_framing_and_extra_fields_are_refused() {
        for bad in [
            &[0x31, 0x15][..], &[0x30, 0x81, 0x15][..],
            &RSA[..RSA.len() - 1], &[0x30, 0x00],
        ] {
            assert!(decode_spki(bad).is_err());
        }
        let mut trailing = RSA.to_vec();
        trailing.push(0);
        assert!(decode_spki(&trailing).is_err());
        let mut wrong_oid = RSA.to_vec();
        wrong_oid[4] = 0x04;
        assert!(decode_spki(&wrong_oid).is_err());
        let mut wrong_bits = RSA.to_vec();
        wrong_bits[17] = 0x04;
        assert!(decode_spki(&wrong_bits).is_err());
        let mut extra = RSA.to_vec();
        extra[1] += 2;
        extra[3] += 2;
        extra.splice(17..17, [0x05, 0x00]);
        assert!(decode_spki(&extra).is_err());
    }

    #[test]
    fn encoder_enforces_bounds_and_canonical_frames() {
        let mut value = Spki { algorithm_oid: RSA_OID, parameters: None,
                               public_key: &[1], unused_bits: 0 };
        value.algorithm_oid = &[0x06, 0x02, 0x80, 0x00];
        assert!(encode_spki(&value).is_err());
        value.algorithm_oid = RSA_OID;
        value.parameters = Some(&[0x05, 0x81, 0x00]);
        assert!(encode_spki(&value).is_err());
        value.parameters = None;
        value.unused_bits = 8;
        assert!(encode_spki(&value).is_err());
        value.unused_bits = 0;
        value.public_key = &[];
        assert!(encode_spki(&value).is_ok());
        let large = vec![1; MAX_VALUE_BYTES];
        value.public_key = &large;
        assert!(encode_spki(&value).is_err());
    }
}
