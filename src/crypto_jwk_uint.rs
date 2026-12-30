// RFC 7518 section 2 Base64urlUInt. This is unsigned integer transfer, not
// arbitrary octets or ASN.1 signed INTEGER transfer.

use super::super::{base64url, MAX_VALUE_BYTES};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Empty,
    Nonminimal,
    ResourceLimit,
    Base64url(base64url::Error),
}

fn minimal_unsigned(bytes: &[u8]) -> Result<(), Error> {
    if bytes.is_empty() { return Err(Error::Empty); }
    if bytes.len() > 1 && bytes[0] == 0 { return Err(Error::Nonminimal); }
    Ok(())
}

/// Decode canonical unpadded JWS base64url text into minimum-length unsigned
/// big-endian octets. The caller supplies a finite selected size limit.
pub fn decode(input: &str, max_bytes: usize) -> Result<Vec<u8>, Error> {
    if max_bytes == 0 || max_bytes > MAX_VALUE_BYTES { return Err(Error::ResourceLimit); }
    let bytes = base64url::decode(input, max_bytes).map_err(Error::Base64url)?;
    minimal_unsigned(&bytes)?;
    Ok(bytes)
}

/// Encode already minimum-length unsigned big-endian octets. No ASN.1 sign
/// padding is added. Callers protect and clear private JWK material as needed.
pub fn encode(bytes: &[u8], max_bytes: usize) -> Result<String, Error> {
    if max_bytes == 0 || max_bytes > MAX_VALUE_BYTES || bytes.len() > max_bytes {
        return Err(Error::ResourceLimit);
    }
    minimal_unsigned(bytes)?;
    base64url::encode(bytes, max_bytes).map_err(Error::Base64url)
}

#[cfg(test)]
mod tests {
    use super::{decode, encode, Error, MAX_VALUE_BYTES};

    #[test]
    fn zero_is_one_zero_octet_and_not_empty_text() {
        assert_eq!(encode(&[0], 4).unwrap(), "AA");
        assert_eq!(decode("AA", 4).unwrap(), [0]);
        assert_eq!(decode("", 4), Err(Error::Empty));
        assert_eq!(encode(&[], 4), Err(Error::Empty));
    }

    #[test]
    fn top_bit_is_unsigned_and_leading_sign_pad_is_refused() {
        for bytes in [&[0x80][..], &[0xff][..], &[1, 0, 0][..]] {
            let text = encode(bytes, 8).unwrap();
            assert_eq!(decode(&text, 8).unwrap(), bytes);
        }
        assert_eq!(encode(&[0, 0x80], 8), Err(Error::Nonminimal));
        assert_eq!(decode("AIA", 8), Err(Error::Nonminimal));
        assert_eq!(decode("AAA", 8), Err(Error::Nonminimal));
    }

    #[test]
    fn strict_base64url_alphabet_padding_and_unused_bits() {
        for text in ["A", "AA=", "AA+", "AA/", "AA ", "AA\n", "AB"] {
            assert!(decode(text, 8).is_err(), "accepted {text:?}");
        }
        assert_eq!(decode("-_8", 8).unwrap(), [0xfb, 0xff]);
    }

    #[test]
    fn finite_limits_apply_before_arbitrary_allocations() {
        assert_eq!(encode(&[1, 2], 1), Err(Error::ResourceLimit));
        assert!(decode("AQI", 1).is_err());
        assert_eq!(encode(&[0], 0), Err(Error::ResourceLimit));
        assert_eq!(decode("AA", MAX_VALUE_BYTES + 1), Err(Error::ResourceLimit));
    }
}
