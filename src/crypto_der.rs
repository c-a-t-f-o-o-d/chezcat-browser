//! Bounded DER identifier, length, and content framing (X.690, 8.1 and 10.1).
//! Callers apply the ASN.1 schema to the returned tag and value.

pub const MAX_VALUE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TagClass {
    Universal,
    Application,
    ContextSpecific,
    Private,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tag {
    pub class: TagClass,
    pub constructed: bool,
    pub number: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tlv<'a> {
    pub tag: Tag,
    pub value: &'a [u8],
    pub full: &'a [u8],
}

fn valid_tag(tag: Tag) -> Result<(), String> {
    if tag.class == TagClass::Universal && tag.number == 0 {
        return Err("DER end-of-contents tag is forbidden.".into());
    }
    Ok(())
}

pub fn decode_prefix(input: &[u8]) -> Result<Tlv<'_>, String> {
    let first = *input.first().ok_or("Truncated DER identifier.")?;
    let class = match first >> 6 {
        0 => TagClass::Universal,
        1 => TagClass::Application,
        2 => TagClass::ContextSpecific,
        _ => TagClass::Private,
    };
    let constructed = first & 0x20 != 0;
    let mut cursor = 1usize;
    let mut number = u32::from(first & 0x1f);
    if number == 0x1f {
        number = 0;
        let mut groups = 0;
        loop {
            let byte = *input.get(cursor).ok_or("Truncated DER high-tag identifier.")?;
            cursor += 1;
            groups += 1;
            if groups > 5 || (groups == 1 && byte & 0x7f == 0) {
                return Err("Non-minimal or oversized DER high-tag identifier.".into());
            }
            number = number
                .checked_mul(128)
                .and_then(|value| value.checked_add(u32::from(byte & 0x7f)))
                .ok_or("DER tag number overflow.")?;
            if byte & 0x80 == 0 {
                break;
            }
        }
        if number < 31 {
            return Err("Non-minimal DER high-tag identifier.".into());
        }
    }
    let tag = Tag { class, constructed, number };
    valid_tag(tag)?;

    let first_length = *input.get(cursor).ok_or("Truncated DER length.")?;
    cursor += 1;
    let length = if first_length < 0x80 {
        usize::from(first_length)
    } else {
        let count = usize::from(first_length & 0x7f);
        if count == 0 || count > 3 {
            return Err("Indefinite or oversized DER length.".into());
        }
        let encoded = input.get(cursor..cursor + count).ok_or("Truncated DER length.")?;
        if encoded[0] == 0 {
            return Err("DER length has a redundant leading zero.".into());
        }
        cursor += count;
        let length = encoded.iter().fold(0usize, |value, byte| (value << 8) | usize::from(*byte));
        if length < 128 {
            return Err("DER length uses a non-minimal long form.".into());
        }
        length
    };
    if length > MAX_VALUE_BYTES {
        return Err("DER value exceeds the finite size limit.".into());
    }
    let end = cursor.checked_add(length).ok_or("DER length overflow.")?;
    let value = input.get(cursor..end).ok_or("Truncated DER value.")?;
    Ok(Tlv { tag, value, full: &input[..end] })
}

pub fn decode_exact(input: &[u8]) -> Result<Tlv<'_>, String> {
    let parsed = decode_prefix(input)?;
    if parsed.full.len() != input.len() {
        return Err("Trailing data after DER value.".into());
    }
    Ok(parsed)
}

pub fn encode(tag: Tag, value: &[u8]) -> Result<Vec<u8>, String> {
    valid_tag(tag)?;
    if value.len() > MAX_VALUE_BYTES {
        return Err("DER value exceeds the finite size limit.".into());
    }
    let class = match tag.class {
        TagClass::Universal => 0,
        TagClass::Application => 0x40,
        TagClass::ContextSpecific => 0x80,
        TagClass::Private => 0xc0,
    };
    let form = if tag.constructed { 0x20 } else { 0 };
    let mut header = Vec::with_capacity(10);
    if tag.number < 31 {
        header.push(class | form | tag.number as u8);
    } else {
        header.push(class | form | 0x1f);
        let mut groups = [0u8; 5];
        let mut number = tag.number;
        let mut count = 0;
        loop {
            groups[4 - count] = (number & 0x7f) as u8;
            count += 1;
            number >>= 7;
            if number == 0 { break; }
        }
        for (index, byte) in groups[5 - count..].iter().enumerate() {
            header.push(*byte | if index + 1 == count { 0 } else { 0x80 });
        }
    }
    if value.len() < 128 {
        header.push(value.len() as u8);
    } else {
        let bytes = value.len().to_be_bytes();
        let first = bytes.iter().position(|byte| *byte != 0).unwrap();
        let count = bytes.len() - first;
        header.push(0x80 | count as u8);
        header.extend_from_slice(&bytes[first..]);
    }
    let mut output = Vec::new();
    output.try_reserve_exact(header.len() + value.len()).map_err(|_| "DER allocation failed.")?;
    output.extend_from_slice(&header);
    output.extend_from_slice(value);
    Ok(output)
}

const INTEGER_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 2 };

/// Validate canonical signed two's-complement contents without applying a key schema.
pub fn validate_integer_contents(value: &[u8]) -> Result<(), String> {
    if value.is_empty()
        || value.len() > MAX_VALUE_BYTES
        || value.len() > 1
            && (value[0] == 0 && value[1] & 0x80 == 0
                || value[0] == 0xff && value[1] & 0x80 != 0)
    {
        return Err("Empty or non-minimal DER integer.".into());
    }
    Ok(())
}

/// Decode an admitted INTEGER frame; the returned bytes retain the signed form.
pub fn integer_value(tlv: Tlv<'_>) -> Result<&[u8], String> {
    if tlv.tag != INTEGER_TAG {
        return Err("Expected primitive universal DER INTEGER.".into());
    }
    validate_integer_contents(tlv.value)?;
    Ok(tlv.value)
}

pub fn decode_integer(input: &[u8]) -> Result<&[u8], String> {
    integer_value(decode_exact(input)?)
}

/// The caller supplies canonical signed contents, never an unsigned key magnitude.
pub fn encode_integer(value: &[u8]) -> Result<Vec<u8>, String> {
    validate_integer_contents(value)?;
    encode(INTEGER_TAG, value)
}

pub fn encode_integer_i128(value: i128) -> Result<Vec<u8>, String> {
    let bytes = value.to_be_bytes();
    let mut start = 0;
    while start + 1 < bytes.len()
        && (bytes[start] == 0 && bytes[start + 1] & 0x80 == 0
            || bytes[start] == 0xff && bytes[start + 1] & 0x80 != 0)
    {
        start += 1;
    }
    encode_integer(&bytes[start..])
}

const BIT_STRING_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 3 };

fn validate_bit_string_bits(bits: &[u8], unused: u8) -> Result<(), String> {
    if bits.len().checked_add(1).is_none_or(|size| size > MAX_VALUE_BYTES)
        || unused > 7
        || bits.is_empty() && unused != 0
        || bits.last().is_some_and(|byte| byte & ((1 << unused) - 1) != 0)
    {
        return Err("Invalid unused bits in DER bit string.".into());
    }
    Ok(())
}

/// Validate primitive BIT STRING contents without changing the caller's bit length.
pub fn bit_string_contents(value: &[u8]) -> Result<(&[u8], u8), String> {
    let (&unused, bits) = value.split_first().ok_or("Empty DER bit-string encoding.")?;
    validate_bit_string_bits(bits, unused)?;
    Ok((bits, unused))
}

pub fn bit_string_value(tlv: Tlv<'_>) -> Result<(&[u8], u8), String> {
    if tlv.tag != BIT_STRING_TAG {
        return Err("Expected primitive universal DER BIT STRING.".into());
    }
    bit_string_contents(tlv.value)
}

pub fn decode_bit_string(input: &[u8]) -> Result<(&[u8], u8), String> {
    bit_string_value(decode_exact(input)?)
}

/// Encode exactly the bits supplied; zero bits at the end remain part of the value.
pub fn encode_bit_string(bits: &[u8], unused: u8) -> Result<Vec<u8>, String> {
    let size = bits.len().checked_add(1).ok_or("DER BIT STRING length overflow.")?;
    if size > MAX_VALUE_BYTES {
        return Err("DER value exceeds the finite size limit.".into());
    }
    validate_bit_string_bits(bits, unused)?;
    let mut value = Vec::new();
    value.try_reserve_exact(size).map_err(|_| "DER allocation failed.")?;
    value.push(unused);
    value.extend_from_slice(bits);
    encode(BIT_STRING_TAG, &value)
}

/// Named-bit ASN.1 schemas remove trailing zero bits before DER encoding.
pub fn encode_named_bit_string(bits: &[u8], unused: u8) -> Result<Vec<u8>, String> {
    validate_bit_string_bits(bits, unused)?;
    let Some(last) = bits.iter().rposition(|byte| *byte != 0) else {
        return encode_bit_string(&[], 0);
    };
    let trailing = bits[last].trailing_zeros() as u8;
    encode_bit_string(&bits[..=last], trailing)
}

pub fn decode_named_bit_string(input: &[u8]) -> Result<(&[u8], u8), String> {
    let (bits, unused) = decode_bit_string(input)?;
    if bits.last().is_some_and(|byte| byte & (1 << unused) == 0) {
        return Err("Non-minimal named DER bit string.".into());
    }
    Ok((bits, unused))
}

const OCTET_STRING_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 4 };

/// Return the exact enclosed data octets without interpreting their contents.
pub fn octet_string_value(tlv: Tlv<'_>) -> Result<&[u8], String> {
    if tlv.tag != OCTET_STRING_TAG {
        return Err("Expected primitive universal DER OCTET STRING.".into());
    }
    Ok(tlv.value)
}

pub fn decode_octet_string(input: &[u8]) -> Result<&[u8], String> {
    octet_string_value(decode_exact(input)?)
}

pub fn encode_octet_string(value: &[u8]) -> Result<Vec<u8>, String> {
    encode(OCTET_STRING_TAG, value)
}

const NULL_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 5 };

/// A present NULL has exactly zero content octets. Schema policy decides whether it is present.
pub fn null_value(tlv: Tlv<'_>) -> Result<(), String> {
    if tlv.tag != NULL_TAG || !tlv.value.is_empty() {
        return Err("Expected empty primitive universal DER NULL.".into());
    }
    Ok(())
}

pub fn decode_null(input: &[u8]) -> Result<(), String> {
    null_value(decode_exact(input)?)
}

pub fn encode_null() -> Result<Vec<u8>, String> {
    encode(NULL_TAG, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_classes_tags_forms_and_lengths() {
        for class in [TagClass::Universal, TagClass::Application, TagClass::ContextSpecific, TagClass::Private] {
            for constructed in [false, true] {
                for number in [1, 30, 31, 127, 128, 16383, 16384, u32::MAX] {
                    for length in [0, 127, 128, 255, 256, 65535, 65536] {
                        let tag = Tag { class, constructed, number };
                        let value = vec![0xa5; length];
                        let bytes = encode(tag, &value).unwrap();
                        let decoded = decode_exact(&bytes).unwrap();
                        assert_eq!(decoded.tag, tag);
                        assert_eq!(decoded.value, value);
                        assert_eq!(decoded.full, bytes);
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_noncanonical_or_unbounded_frames() {
        for bytes in [
            vec![], vec![0x02], vec![0x1f], vec![0x1f, 0x81],
            vec![0x1f, 0x80, 0x1f, 0], vec![0x1f, 0x1e, 0],
            vec![0x1f, 0x90, 0x80, 0x80, 0x80, 0x00, 0],
            vec![0, 0], vec![0x20, 0], vec![0x02, 0x80],
            vec![0x02, 0x81], vec![0x02, 0x81, 0x7f],
            vec![0x02, 0x82, 0, 0x80], vec![0x02, 0x84, 1, 0, 0, 0],
            vec![0x02, 0x82, 1, 0], vec![0x02, 1],
        ] {
            assert!(decode_prefix(&bytes).is_err(), "accepted {bytes:?}");
        }
        assert!(decode_exact(&[2, 0, 2, 0]).is_err());
        assert!(encode(Tag { class: TagClass::Universal, constructed: false, number: 0 }, &[]).is_err());
        assert!(encode(Tag { class: TagClass::Universal, constructed: false, number: 2 }, &vec![0; MAX_VALUE_BYTES + 1]).is_err());
    }

    #[test]
    fn nested_input_is_bounded_by_outer_value() {
        let outer = [0x30, 3, 0x02, 1, 9, 0x02, 1, 10];
        let parsed = decode_prefix(&outer).unwrap();
        assert_eq!(parsed.full.len(), 5);
        assert_eq!(decode_exact(parsed.value).unwrap().value, &[9]);
        assert!(decode_exact(&outer).is_err());
        let malformed = decode_prefix(&[0x30, 2, 0x02, 1, 9]).unwrap();
        assert!(decode_prefix(malformed.value).is_err());
    }

    #[test]
    fn integer_signed_zero_and_sign_bit_boundaries() {
        for (number, bytes) in [
            (0, &[2, 1, 0][..]), (1, &[2, 1, 1]), (127, &[2, 1, 0x7f]),
            (128, &[2, 2, 0, 0x80]), (255, &[2, 2, 0, 0xff]),
            (256, &[2, 2, 1, 0]), (-1, &[2, 1, 0xff]),
            (-128, &[2, 1, 0x80]), (-129, &[2, 2, 0xff, 0x7f]),
            (-256, &[2, 2, 0xff, 0]),
        ] {
            assert_eq!(encode_integer_i128(number).unwrap(), bytes);
            assert_eq!(decode_integer(bytes).unwrap(), &bytes[2..]);
        }
        for number in [i128::MIN, i128::MIN + 1, -65537, 65536, i128::MAX] {
            let encoded = encode_integer_i128(number).unwrap();
            let value = decode_integer(&encoded).unwrap();
            assert_eq!(encode_integer(value).unwrap(), encoded);
            assert_eq!(value[0] & 0x80 != 0, number < 0);
        }
    }

    #[test]
    fn integer_rejects_nonminimal_constructed_and_wrong_tags() {
        for value in [&[][..], &[0, 0], &[0, 0x7f], &[0xff, 0xff], &[0xff, 0x80]] {
            assert!(validate_integer_contents(value).is_err());
            assert!(encode_integer(value).is_err());
        }
        for bytes in [
            &[2, 0][..], &[2, 2, 0, 1], &[2, 2, 0xff, 0xff],
            &[0x22, 1, 0], &[0x82, 1, 0], &[3, 1, 0],
            &[2, 0x81, 1, 0], &[2, 2, 0], &[2, 1],
        ] {
            assert!(decode_integer(bytes).is_err(), "accepted {bytes:?}");
        }
        assert!(decode_integer(&[2, 1, 0, 2, 1, 1]).is_err());
        assert_eq!(integer_value(decode_prefix(&[2, 1, 0, 2, 1, 1]).unwrap()).unwrap(), &[0]);
        let wide = vec![1; 128];
        let frame = encode_integer(&wide).unwrap();
        assert_eq!(&frame[..3], &[2, 0x81, 0x80]);
        assert_eq!(decode_integer(&frame).unwrap(), wide);
        assert!(validate_integer_contents(&vec![1; MAX_VALUE_BYTES + 1]).is_err());
    }

    #[test]
    fn bit_string_preserves_exact_bits_and_named_form_trims_only_when_requested() {
        let x690_example = [3, 7, 4, 0x0a, 0x3b, 0x5f, 0x29, 0x1c, 0xd0];
        assert_eq!(decode_bit_string(&x690_example).unwrap(), (&x690_example[3..], 4));
        assert_eq!(encode_bit_string(&x690_example[3..], 4).unwrap(), x690_example);
        for (bits, unused) in [(&[][..], 0), (&[0x80][..], 7), (&[0x80, 0][..], 0),
                               (&[0xff, 0xf0][..], 4), (&[0][..], 0)] {
            let frame = encode_bit_string(bits, unused).unwrap();
            assert_eq!(decode_bit_string(&frame).unwrap(), (bits, unused));
        }
        assert_eq!(encode_named_bit_string(&[0x80, 0], 0).unwrap(), [3, 2, 7, 0x80]);
        assert_eq!(encode_named_bit_string(&[0, 0], 0).unwrap(), [3, 1, 0]);
        assert_eq!(decode_named_bit_string(&[3, 2, 7, 0x80]).unwrap(), (&[0x80][..], 7));
        assert!(decode_named_bit_string(&[3, 2, 0, 0x80]).is_err());
        assert!(decode_named_bit_string(&[3, 2, 0, 0]).is_err());
    }

    #[test]
    fn bit_string_rejects_malformed_constructed_and_oversized_values() {
        for frame in [
            &[3, 0][..], &[3, 1, 1], &[3, 2, 8, 0], &[3, 2, 1, 1],
            &[3, 2, 7, 0x81], &[0x23, 1, 0], &[0x83, 1, 0],
            &[3, 0x81, 1, 0], &[3, 2, 0], &[3, 1], &[3, 1, 0, 0],
        ] {
            assert!(decode_bit_string(frame).is_err(), "accepted {frame:?}");
        }
        for (bits, unused) in [(&[][..], 1), (&[0][..], 8), (&[0x81][..], 7)] {
            assert!(encode_bit_string(bits, unused).is_err());
            assert!(encode_named_bit_string(bits, unused).is_err());
        }
        assert!(encode_bit_string(&vec![0; MAX_VALUE_BYTES], 0).is_err());
        let bits = vec![0xff; MAX_VALUE_BYTES - 1];
        let frame = encode_bit_string(&bits, 0).unwrap();
        assert_eq!(decode_bit_string(&frame).unwrap(), (bits.as_slice(), 0));
    }

    #[test]
    fn octet_string_preserves_empty_zero_and_uninterpreted_octets() {
        for (value, frame) in [
            (&[][..], &[4, 0][..]),
            (&[0][..], &[4, 1, 0]),
            (&[0, 0xff, 2, 1][..], &[4, 4, 0, 0xff, 2, 1]),
        ] {
            assert_eq!(encode_octet_string(value).unwrap(), frame);
            assert_eq!(decode_octet_string(frame).unwrap(), value);
        }
        for size in [127, 128, 255, 256, MAX_VALUE_BYTES] {
            let mut value = vec![0xa5; size];
            value[size - 1] = 0;
            let frame = encode_octet_string(&value).unwrap();
            assert_eq!(decode_octet_string(&frame).unwrap(), value);
        }
    }

    #[test]
    fn octet_string_rejects_constructed_and_malformed_frames() {
        for frame in [
            &[][..], &[4], &[4, 1], &[4, 0x81],
            &[4, 0x81, 1, 0], &[0x24, 0], &[0x84, 0],
            &[2, 1, 0], &[4, 0, 4, 0],
        ] {
            assert!(decode_octet_string(frame).is_err(), "accepted {frame:?}");
        }
        assert!(encode_octet_string(&vec![0; MAX_VALUE_BYTES + 1]).is_err());
        let nested = [4, 2, 2, 1];
        assert_eq!(decode_octet_string(&nested).unwrap(), &[2, 1]);
    }

    #[test]
    fn null_is_present_primitive_and_empty() {
        assert_eq!(encode_null().unwrap(), [5, 0]);
        assert_eq!(decode_null(&[5, 0]), Ok(()));
        assert_eq!(null_value(decode_prefix(&[5, 0, 2, 1, 0]).unwrap()), Ok(()));
        assert!(decode_null(&[]).is_err());
    }

    #[test]
    fn null_rejects_nonempty_constructed_and_noncanonical_frames() {
        for frame in [
            &[][..], &[5], &[5, 1], &[5, 1, 0], &[0x25, 0],
            &[0x85, 0], &[4, 0], &[5, 0x81, 0], &[5, 0, 5, 0],
        ] {
            assert!(decode_null(frame).is_err(), "accepted {frame:?}");
        }
        assert!(null_value(decode_prefix(&[5, 1, 0]).unwrap()).is_err());
    }
}
