// RFC 5208 section 5 PrivateKeyInfo version zero. This wrapper transfers
// unencrypted private octets; algorithm validity and use belong to callers.

use super::super::{decode_exact, decode_prefix, integer_value, octet_string_value,
                   oid_value, Tag, TagClass, Tlv, MAX_VALUE_BYTES, SEQUENCE_TAG};
use std::sync::atomic::{compiler_fence, Ordering};

const ATTRIBUTES_TAG: Tag = Tag { class: TagClass::ContextSpecific,
                              constructed: true, number: 0 };
const SET_TAG: Tag = Tag { class: TagClass::Universal, constructed: true, number: 17 };

/// All fields borrow the input DER. The caller owns clearing that input after
/// the borrows end. Algorithm and attribute semantics are selected separately.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PrivateKeyInfo<'a> {
    pub algorithm_oid: &'a [u8],
    pub parameters: Option<&'a [u8]>,
    pub private_key: &'a [u8],
    pub attributes: Option<&'a [u8]>,
}

/// Owned unencrypted DER. The allocation is cleared before release and its
/// bytes can be borrowed but not taken out of this wrapper.
pub struct SecretDer {
    bytes: Vec<u8>,
}

impl SecretDer {
    pub fn as_bytes(&self) -> &[u8] { &self.bytes }

    pub fn clear(&mut self) {
        for byte in &mut self.bytes {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

impl Drop for SecretDer {
    fn drop(&mut self) { self.clear(); }
}

fn sequence(tlv: Tlv<'_>) -> Result<&[u8], String> {
    if tlv.tag != SEQUENCE_TAG { return Err("Expected PrivateKeyInfo SEQUENCE.".into()); }
    Ok(tlv.value)
}

fn take<'a>(input: &mut &'a [u8]) -> Result<Tlv<'a>, String> {
    let value = decode_prefix(input)?;
    *input = &input[value.full.len()..];
    Ok(value)
}

fn oid(tlv: Tlv<'_>) -> Result<(), String> {
    if tlv.tag.class != TagClass::Universal || tlv.tag.constructed || tlv.tag.number != 6 {
        return Err("Expected algorithm or attribute OBJECT IDENTIFIER.".into());
    }
    oid_value(tlv)?;
    Ok(())
}

fn algorithm(input: &[u8]) -> Result<(&[u8], Option<&[u8]>), String> {
    let mut fields = sequence(decode_exact(input)?)?;
    let identifier = take(&mut fields)?;
    oid(identifier)?;
    let parameters = if fields.is_empty() { None } else {
        let value = take(&mut fields)?;
        if !fields.is_empty() { return Err("Extra PrivateKeyInfo algorithm field.".into()); }
        Some(value.full)
    };
    Ok((identifier.full, parameters))
}

fn sorted_set(input: &[u8], is_attribute: bool) -> Result<(), String> {
    let mut rest = input;
    let mut previous: Option<&[u8]> = None;
    while !rest.is_empty() {
        let item = take(&mut rest)?;
        if previous.is_some_and(|old| old > item.full) {
            return Err("PrivateKeyInfo SET OF is not in DER order.".into());
        }
        if is_attribute {
            let mut fields = sequence(item)?;
            oid(take(&mut fields)?)?;
            let values = take(&mut fields)?;
            if values.tag != SET_TAG || !fields.is_empty() || values.value.is_empty() {
                return Err("Malformed PrivateKeyInfo Attribute.".into());
            }
            sorted_set(values.value, false)?;
        }
        previous = Some(item.full);
    }
    Ok(())
}

fn attributes(input: &[u8]) -> Result<(), String> {
    let tagged = decode_exact(input)?;
    if tagged.tag != ATTRIBUTES_TAG {
        return Err("Expected implicit PrivateKeyInfo attributes.".into());
    }
    sorted_set(tagged.value, true)
}

/// Decode one complete unencrypted version-zero RFC 5208 wrapper. A version
/// one OneAsymmetricKey or EncryptedPrivateKeyInfo has a different schema.
pub fn decode_pkcs8(input: &[u8]) -> Result<PrivateKeyInfo<'_>, String> {
    let mut fields = sequence(decode_exact(input)?)?;
    if integer_value(take(&mut fields)?)? != [0] {
        return Err("Unsupported PrivateKeyInfo version.".into());
    }
    let algorithm_frame = take(&mut fields)?;
    let (algorithm_oid, parameters) = algorithm(algorithm_frame.full)?;
    let private_key = octet_string_value(take(&mut fields)?)?;
    let attributes = if fields.is_empty() { None } else {
        let frame = take(&mut fields)?;
        attributes(frame.full)?;
        if !fields.is_empty() { return Err("Extra PrivateKeyInfo field.".into()); }
        Some(frame.full)
    };
    Ok(PrivateKeyInfo { algorithm_oid, parameters, private_key, attributes })
}

fn length_octets(size: usize) -> usize {
    if size < 128 { return 1; }
    let mut remaining = size;
    let mut count = 0;
    while remaining != 0 { count += 1; remaining >>= 8; }
    1 + count
}

fn frame_length(size: usize) -> Result<usize, String> {
    if size > MAX_VALUE_BYTES { return Err("PrivateKeyInfo exceeds finite DER bound.".into()); }
    1usize.checked_add(length_octets(size)).and_then(|head| head.checked_add(size))
        .ok_or_else(|| "PrivateKeyInfo length overflow.".into())
}

fn sum(left: usize, right: usize) -> Result<usize, String> {
    left.checked_add(right).filter(|size| *size <= MAX_VALUE_BYTES)
        .ok_or_else(|| "PrivateKeyInfo exceeds finite DER bound.".into())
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

/// Encode into one preallocated clearing buffer, without intermediate private
/// byte vectors. Callers still protect the original private-key input.
pub fn encode_pkcs8(value: &PrivateKeyInfo<'_>) -> Result<SecretDer, String> {
    let mut algorithm_length = value.algorithm_oid.len();
    oid(decode_exact(value.algorithm_oid)?)?;
    if let Some(parameters) = value.parameters {
        decode_exact(parameters)?;
        algorithm_length = sum(algorithm_length, parameters.len())?;
    }
    if let Some(frame) = value.attributes { attributes(frame)?; }
    let mut body_length = 3usize; // canonical version-zero INTEGER
    body_length = sum(body_length, frame_length(algorithm_length)?)?;
    body_length = sum(body_length, frame_length(value.private_key.len())?)?;
    if let Some(frame) = value.attributes { body_length = sum(body_length, frame.len())?; }
    let total = frame_length(body_length)?;
    let mut output = SecretDer { bytes: Vec::new() };
    output.bytes.try_reserve_exact(total).map_err(|_| "PrivateKeyInfo allocation failed.")?;
    header(&mut output.bytes, 0x30, body_length);
    output.bytes.extend_from_slice(&[0x02, 0x01, 0x00]);
    header(&mut output.bytes, 0x30, algorithm_length);
    output.bytes.extend_from_slice(value.algorithm_oid);
    if let Some(parameters) = value.parameters { output.bytes.extend_from_slice(parameters); }
    header(&mut output.bytes, 0x04, value.private_key.len());
    output.bytes.extend_from_slice(value.private_key);
    if let Some(frame) = value.attributes { output.bytes.extend_from_slice(frame); }
    debug_assert_eq!(output.bytes.len(), total);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{decode_pkcs8, encode_pkcs8, PrivateKeyInfo, MAX_VALUE_BYTES};

    const OID: &[u8] = &[0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
    const SIMPLE: &[u8] = &[0x30, 0x17, 0x02, 0x01, 0x00,
                           0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7,
                           0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
                           0x04, 0x03, 0x01, 0x02, 0x03];

    fn simple<'a>() -> PrivateKeyInfo<'a> {
        PrivateKeyInfo { algorithm_oid: OID, parameters: Some(&[0x05, 0x00]),
                         private_key: &[1, 2, 3], attributes: None }
    }

    #[test]
    fn exact_version_zero_secret_boundaries() {
        let encoded = encode_pkcs8(&simple()).unwrap();
        assert_eq!(encoded.as_bytes(), SIMPLE);
        let decoded = decode_pkcs8(SIMPLE).unwrap();
        assert_eq!(decoded.algorithm_oid, OID);
        assert_eq!(decoded.parameters, Some(&[0x05, 0x00][..]));
        assert_eq!(decoded.private_key, [1, 2, 3]);
        assert_eq!(decoded.private_key.as_ptr(), SIMPLE[22..].as_ptr());
        assert_eq!(encode_pkcs8(&decoded).unwrap().as_bytes(), SIMPLE);
    }

    #[test]
    fn optional_implicit_attributes_preserve_order_and_identity() {
        let mut value = simple();
        value.attributes = Some(&[0xa0, 0x0a, 0x30, 0x08, 0x06, 0x02, 0x2a, 0x03,
                                  0x31, 0x02, 0x05, 0x00]);
        let encoded = encode_pkcs8(&value).unwrap();
        let decoded = decode_pkcs8(encoded.as_bytes()).unwrap();
        assert_eq!(decoded.attributes, value.attributes);
        assert_eq!(decoded.private_key, value.private_key);
        assert_eq!(encode_pkcs8(&decoded).unwrap().as_bytes(), encoded.as_bytes());
        value.attributes = None;
        value.parameters = None;
        assert_eq!(decode_pkcs8(encode_pkcs8(&value).unwrap().as_bytes()).unwrap(), value);
    }

    #[test]
    fn wrong_version_encrypted_and_malformed_fields_are_refused() {
        let mut wrong = SIMPLE.to_vec();
        wrong[4] = 1;
        assert!(decode_pkcs8(&wrong).is_err());
        wrong[4] = 0;
        wrong[5] = 0x31;
        assert!(decode_pkcs8(&wrong).is_err());
        let mut trailing = SIMPLE.to_vec();
        trailing.push(0);
        assert!(decode_pkcs8(&trailing).is_err());
        let mut long_form = SIMPLE.to_vec();
        long_form.splice(1..2, [0x81, 0x17]);
        assert!(decode_pkcs8(&long_form).is_err());
        let mut encrypted = SIMPLE[5..].to_vec();
        encrypted[0] = 0x30;
        assert!(decode_pkcs8(&encrypted).is_err());
        let mut extra = SIMPLE.to_vec();
        extra[1] += 3;
        extra.extend_from_slice(&[0x81, 0x01, 0x00]);
        assert!(decode_pkcs8(&extra).is_err());
        let mut bad_attributes = SIMPLE.to_vec();
        bad_attributes[1] += 2;
        bad_attributes.extend_from_slice(&[0xa0, 0x00]);
        assert!(decode_pkcs8(&bad_attributes).is_ok());
        bad_attributes[25] = 0xa1;
        assert!(decode_pkcs8(&bad_attributes).is_err());
    }

    #[test]
    fn finite_bounds_and_owned_secret_clear() {
        let mut value = simple();
        let oversized = vec![1; MAX_VALUE_BYTES];
        value.private_key = &oversized;
        assert!(encode_pkcs8(&value).is_err());
        let mut encoded = encode_pkcs8(&simple()).unwrap();
        assert!(encoded.as_bytes().contains(&3));
        encoded.clear();
        assert!(encoded.as_bytes().iter().all(|byte| *byte == 0));
    }
}
