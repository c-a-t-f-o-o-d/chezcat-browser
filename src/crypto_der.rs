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
}
