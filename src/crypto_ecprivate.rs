// RFC 5915 section 3 ECPrivateKey. This transfers DER fields only; scalar
// range, public-point consistency and usage policy belong to the consumer.

use super::super::{bit_string_value, decode_exact, decode_prefix, octet_string_value,
                   oid_value, Tag, TagClass, Tlv, MAX_VALUE_BYTES, SEQUENCE_TAG};
use std::sync::atomic::{compiler_fence, Ordering};

const PARAMETERS: Tag = Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 };
const PUBLIC: Tag = Tag { class: TagClass::ContextSpecific, constructed: true, number: 1 };

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EcPrivateKey<'a> {
    pub private_key: &'a [u8],
    /// Complete namedCurve OBJECT IDENTIFIER TLV, when present.
    pub named_curve: Option<&'a [u8]>,
    /// Associated public-point bytes, when present. Point validity is separate.
    pub public_key: Option<&'a [u8]>,
}

/// The owned encoding clears its private material before its allocation is freed.
pub struct SecretDer { bytes: Vec<u8> }

impl SecretDer {
    pub fn as_bytes(&self) -> &[u8] { &self.bytes }
    pub fn clear(&mut self) {
        for byte in &mut self.bytes { unsafe { std::ptr::write_volatile(byte, 0) }; }
        compiler_fence(Ordering::SeqCst);
    }
}

impl Drop for SecretDer { fn drop(&mut self) { self.clear(); } }

fn take<'a>(input: &mut &'a [u8]) -> Result<Tlv<'a>, String> {
    let parsed = decode_prefix(input)?;
    *input = &input[parsed.full.len()..];
    Ok(parsed)
}

fn named_curve(input: &[u8]) -> Result<(), String> {
    let oid = decode_exact(input)?;
    if oid.tag.class != TagClass::Universal || oid.tag.constructed || oid.tag.number != 6 {
        return Err("EC parameters require namedCurve OBJECT IDENTIFIER.".into());
    }
    oid_value(oid)?;
    Ok(())
}

fn width(expected: usize, actual: usize) -> Result<(), String> {
    if expected == 0 || expected > 66 || actual != expected {
        return Err("EC private scalar has wrong order width.".into());
    }
    Ok(())
}

/// Decode one exact DER ECPrivateKey. The caller supplies the selected curve's
/// order width. ASN.1 optional inner fields remain visibly optional here.
pub fn decode_ec_private(input: &[u8], order_width: usize) -> Result<EcPrivateKey<'_>, String> {
    let outer = decode_exact(input)?;
    if outer.tag != SEQUENCE_TAG { return Err("Expected ECPrivateKey SEQUENCE.".into()); }
    let mut fields = outer.value;
    let version = take(&mut fields)?;
    if version.full != [0x02, 0x01, 0x01] { return Err("Unsupported ECPrivateKey version.".into()); }
    let private_key = octet_string_value(take(&mut fields)?)?;
    width(order_width, private_key.len())?;
    let named_curve = if !fields.is_empty() && decode_prefix(fields)?.tag == PARAMETERS {
        let frame = take(&mut fields)?;
        named_curve(frame.value)?;
        Some(frame.value)
    } else { None };
    let public_key = if !fields.is_empty() && decode_prefix(fields)?.tag == PUBLIC {
        let frame = take(&mut fields)?;
        let (bytes, unused) = bit_string_value(decode_exact(frame.value)?)?;
        if unused != 0 || bytes.is_empty() { return Err("EC public point is not byte aligned.".into()); }
        Some(bytes)
    } else { None };
    if !fields.is_empty() { return Err("Extra or out-of-order ECPrivateKey field.".into()); }
    Ok(EcPrivateKey { private_key, named_curve, public_key })
}

/// Selected import profile: absent inner parameters are parseable; a present
/// namedCurve must match the outer AlgorithmIdentifier's selected curve.
pub fn decode_for_curve<'a>(input: &'a [u8], order_width: usize,
                            outer_named_curve: &[u8]) -> Result<EcPrivateKey<'a>, String> {
    named_curve(outer_named_curve)?;
    let value = decode_ec_private(input, order_width)?;
    if value.named_curve.is_some_and(|inner| inner != outer_named_curve) {
        return Err("Inner EC namedCurve differs from outer algorithm.".into());
    }
    Ok(value)
}

fn length_octets(size: usize) -> usize {
    if size < 128 { return 1; }
    let mut remaining = size;
    let mut count = 0;
    while remaining != 0 { count += 1; remaining >>= 8; }
    count + 1
}

fn frame_length(size: usize) -> Result<usize, String> {
    if size > MAX_VALUE_BYTES { return Err("ECPrivateKey exceeds finite DER bound.".into()); }
    1usize.checked_add(length_octets(size)).and_then(|head| head.checked_add(size))
        .filter(|size| *size <= MAX_VALUE_BYTES)
        .ok_or_else(|| "ECPrivateKey exceeds finite DER bound.".into())
}

fn sum(a: usize, b: usize) -> Result<usize, String> {
    a.checked_add(b).filter(|size| *size <= MAX_VALUE_BYTES)
        .ok_or_else(|| "ECPrivateKey exceeds finite DER bound.".into())
}

fn header(output: &mut Vec<u8>, tag: u8, size: usize) {
    output.push(tag);
    if size < 128 { output.push(size as u8); }
    else {
        let count = length_octets(size) - 1;
        output.push(0x80 | count as u8);
        let encoded = size.to_be_bytes();
        output.extend_from_slice(&encoded[encoded.len() - count..]);
    }
}

/// Encode one RFC 5915 DER frame with a single clearing output allocation.
/// A conforming export profile supplies named_curve; selected ECDSA/ECDH
/// exports also supply public_key and check it against the private scalar.
pub fn encode_ec_private(value: &EcPrivateKey<'_>, order_width: usize) -> Result<SecretDer, String> {
    width(order_width, value.private_key.len())?;
    if let Some(curve) = value.named_curve { named_curve(curve)?; }
    if value.public_key.is_some_and(|point| point.is_empty()) {
        return Err("Empty EC public point.".into());
    }
    let mut body = 3usize; // version INTEGER 1
    body = sum(body, frame_length(value.private_key.len())?)?;
    if let Some(curve) = value.named_curve { body = sum(body, frame_length(curve.len())?)?; }
    if let Some(point) = value.public_key {
        let bit_frame = frame_length(sum(point.len(), 1)?)?;
        body = sum(body, frame_length(bit_frame)?)?;
    }
    let total = frame_length(body)?;
    let mut output = SecretDer { bytes: Vec::new() };
    output.bytes.try_reserve_exact(total).map_err(|_| "ECPrivateKey allocation failed.")?;
    header(&mut output.bytes, 0x30, body);
    output.bytes.extend_from_slice(&[0x02, 0x01, 0x01]);
    header(&mut output.bytes, 0x04, value.private_key.len());
    output.bytes.extend_from_slice(value.private_key);
    if let Some(curve) = value.named_curve {
        header(&mut output.bytes, 0xa0, curve.len());
        output.bytes.extend_from_slice(curve);
    }
    if let Some(point) = value.public_key {
        header(&mut output.bytes, 0xa1, frame_length(point.len() + 1)?);
        header(&mut output.bytes, 0x03, point.len() + 1);
        output.bytes.push(0);
        output.bytes.extend_from_slice(point);
    }
    debug_assert_eq!(output.bytes.len(), total);
    Ok(output)
}

/// Selected ECDSA/ECDH export profile: include both inner namedCurve and the
/// associated public point. The caller verifies point/scalar consistency.
pub fn encode_for_export(value: &EcPrivateKey<'_>, order_width: usize,
                         outer_named_curve: &[u8]) -> Result<SecretDer, String> {
    named_curve(outer_named_curve)?;
    if value.named_curve != Some(outer_named_curve) || value.public_key.is_none() {
        return Err("EC export requires matching namedCurve and public point.".into());
    }
    encode_ec_private(value, order_width)
}

#[cfg(test)]
mod tests {
    use super::{decode_ec_private, decode_for_curve, encode_ec_private, encode_for_export,
                EcPrivateKey, MAX_VALUE_BYTES};

    const CURVE: &[u8] = &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];

    #[test]
    fn version_one_order_width_and_explicit_fields_round_trip() {
        let scalar = [0x80; 32];
        let point = [0x04; 65];
        let value = EcPrivateKey { private_key: &scalar, named_curve: Some(CURVE), public_key: Some(&point) };
        let encoded = encode_ec_private(&value, 32).unwrap();
        let decoded = decode_ec_private(encoded.as_bytes(), 32).unwrap();
        assert_eq!(decoded, value);
        assert_eq!(encode_ec_private(&decoded, 32).unwrap().as_bytes(), encoded.as_bytes());
        assert!(decode_ec_private(encoded.as_bytes(), 33).is_err());
    }

    #[test]
    fn optional_fields_remain_separate_from_export_profile() {
        let scalar = [1; 32];
        for (curve, point) in [(None, None), (Some(CURVE), None), (None, Some(&[4][..]))] {
            let value = EcPrivateKey { private_key: &scalar, named_curve: curve, public_key: point };
            let encoded = encode_ec_private(&value, 32).unwrap();
            assert_eq!(decode_ec_private(encoded.as_bytes(), 32).unwrap(), value);
            assert_eq!(decode_for_curve(encoded.as_bytes(), 32, CURVE).unwrap(), value);
            assert!(encode_for_export(&value, 32, CURVE).is_err());
        }
        let wrong = &[0x06, 0x01, 0x2a][..];
        let value = EcPrivateKey { private_key: &scalar, named_curve: Some(wrong), public_key: Some(&[4]) };
        let encoded = encode_ec_private(&value, 32).unwrap();
        assert!(decode_for_curve(encoded.as_bytes(), 32, CURVE).is_err());
        assert!(encode_for_export(&value, 32, CURVE).is_err());
        let value = EcPrivateKey { private_key: &scalar, named_curve: Some(CURVE), public_key: Some(&[4]) };
        assert!(encode_for_export(&value, 32, CURVE).is_ok());
    }

    #[test]
    fn wrong_version_wrong_tag_noncanonical_and_extra_fields_fail() {
        let scalar = [1; 32];
        let value = EcPrivateKey { private_key: &scalar, named_curve: Some(CURVE), public_key: None };
        let encoded = encode_ec_private(&value, 32).unwrap();
        let mut bad = encoded.as_bytes().to_vec();
        bad[4] = 0;
        assert!(decode_ec_private(&bad, 32).is_err());
        bad[4] = 1;
        bad[0] = 0x31;
        assert!(decode_ec_private(&bad, 32).is_err());
        let mut trailing = encoded.as_bytes().to_vec();
        trailing.push(0);
        assert!(decode_ec_private(&trailing, 32).is_err());
        let mut redundant = encoded.as_bytes().to_vec();
        redundant.splice(1..2, [0x81, encoded.as_bytes()[1]]);
        assert!(decode_ec_private(&redundant, 32).is_err());
        assert!(encode_ec_private(&value, 0).is_err());
        assert!(encode_ec_private(&value, 66 + 1).is_err());
        let mut malformed = encoded.as_bytes().to_vec();
        let oid_at = malformed.iter().position(|byte| *byte == 0xa0).unwrap();
        malformed[oid_at] = 0xa2;
        assert!(decode_ec_private(&malformed, 32).is_err());
    }

    #[test]
    fn finite_bounds_and_owned_secret_clear() {
        let huge = vec![1; MAX_VALUE_BYTES];
        let value = EcPrivateKey { private_key: &huge, named_curve: None, public_key: None };
        assert!(encode_ec_private(&value, huge.len()).is_err());
        let scalar = [0x5a; 32];
        let mut encoded = encode_ec_private(&EcPrivateKey { private_key: &scalar, named_curve: None, public_key: None }, 32).unwrap();
        encoded.clear();
        assert!(encoded.as_bytes().iter().all(|byte| *byte == 0));
    }
}
