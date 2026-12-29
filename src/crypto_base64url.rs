// RFC 7515 section 2 and RFC 4648 sections 3.5 and 5: unpadded URL-safe octets.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidLength,
    InvalidCharacter,
    NoncanonicalPadBits,
    ResourceLimit,
    Allocation,
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn digit(byte: u8) -> Result<u8, Error> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'-' => Ok(62),
        b'_' => Ok(63),
        _ => Err(Error::InvalidCharacter),
    }
}

/// Encodes at most `max_input` octets without padding or whitespace.
pub fn encode(input: &[u8], max_input: usize) -> Result<String, Error> {
    if input.len() > max_input {
        return Err(Error::ResourceLimit);
    }
    let remaining = match input.len() % 3 {
        0 => 0,
        1 => 2,
        _ => 3,
    };
    let size = (input.len() / 3)
        .checked_mul(4)
        .and_then(|full| full.checked_add(remaining))
        .ok_or(Error::ResourceLimit)?;
    let mut out = String::new();
    out.try_reserve_exact(size).map_err(|_| Error::Allocation)?;
    for chunk in input.chunks(3) {
        let first = chunk[0] >> 2;
        let second = ((chunk[0] & 3) << 4) | (chunk.get(1).copied().unwrap_or(0) >> 4);
        out.push(ALPHABET[first as usize] as char);
        out.push(ALPHABET[second as usize] as char);
        if let Some(&middle) = chunk.get(1) {
            let third = ((middle & 15) << 2) | (chunk.get(2).copied().unwrap_or(0) >> 6);
            out.push(ALPHABET[third as usize] as char);
        }
        if let Some(&last) = chunk.get(2) {
            out.push(ALPHABET[(last & 63) as usize] as char);
        }
    }
    Ok(out)
}

/// Decodes canonical unpadded URL-safe text into at most `max_output` octets.
/// Rejecting nonzero unused pad bits is this codec's explicit JWK policy.
pub fn decode(input: &str, max_output: usize) -> Result<Vec<u8>, Error> {
    let bytes = input.as_bytes();
    let tail = match bytes.len() % 4 {
        0 => 0,
        1 => return Err(Error::InvalidLength),
        2 => 1,
        _ => 2,
    };
    let size = (bytes.len() / 4)
        .checked_mul(3)
        .and_then(|full| full.checked_add(tail))
        .ok_or(Error::ResourceLimit)?;
    if size > max_output {
        return Err(Error::ResourceLimit);
    }
    let mut out = Vec::new();
    out.try_reserve_exact(size).map_err(|_| Error::Allocation)?;
    let mut groups = bytes.chunks_exact(4);
    for group in &mut groups {
        let a = digit(group[0])?;
        let b = digit(group[1])?;
        let c = digit(group[2])?;
        let d = digit(group[3])?;
        out.push((a << 2) | (b >> 4));
        out.push((b << 4) | (c >> 2));
        out.push((c << 6) | d);
    }
    match groups.remainder() {
        [] => {},
        [a, b] => {
            let a = digit(*a)?;
            let b = digit(*b)?;
            if b & 15 != 0 {
                return Err(Error::NoncanonicalPadBits);
            }
            out.push((a << 2) | (b >> 4));
        },
        [a, b, c] => {
            let a = digit(*a)?;
            let b = digit(*b)?;
            let c = digit(*c)?;
            if c & 3 != 0 {
                return Err(Error::NoncanonicalPadBits);
            }
            out.push((a << 2) | (b >> 4));
            out.push((b << 4) | (c >> 2));
        },
        _ => unreachable!(),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{decode, encode, Error};

    #[test]
    fn known_octets_and_all_tail_lengths() {
        for (bytes, text) in [
            (&b""[..], ""), (&b"f"[..], "Zg"), (&b"fo"[..], "Zm8"),
            (&b"foo"[..], "Zm9v"), (&b"foob"[..], "Zm9vYg"),
            (&b"fooba"[..], "Zm9vYmE"), (&b"foobar"[..], "Zm9vYmFy"),
            (&[0xfb, 0xff][..], "-_8"),
        ] {
            assert_eq!(encode(bytes, 32).unwrap(), text);
            assert_eq!(decode(text, 32).unwrap(), bytes);
        }
    }

    #[test]
    fn arbitrary_octets_round_trip() {
        for length in 0..=257 {
            let bytes: Vec<u8> = (0..length).map(|n| (n as u8).wrapping_mul(73)).collect();
            let text = encode(&bytes, 257).unwrap();
            assert_eq!(decode(&text, 257).unwrap(), bytes);
            assert!(!text.contains('='));
        }
    }

    #[test]
    fn malformed_text_and_noncanonical_unused_bits_are_refused() {
        for text in ["A", "AAAAA"] {
            assert_eq!(decode(text, 32), Err(Error::InvalidLength));
        }
        for text in ["Zg=", "Zm8=", "Zg\n", "Zg ", "Zg+", "Zg/", "é"] {
            assert_eq!(decode(text, 32), Err(Error::InvalidCharacter));
        }
        for text in ["Zh", "Zm9"] {
            assert_eq!(decode(text, 32), Err(Error::NoncanonicalPadBits));
        }
    }

    #[test]
    fn caller_limits_apply_before_allocation() {
        assert_eq!(encode(b"abc", 2), Err(Error::ResourceLimit));
        assert_eq!(decode("YWJj", 2), Err(Error::ResourceLimit));
        assert_eq!(decode("", 0), Ok(Vec::new()));
        assert_eq!(encode(b"", 0), Ok(String::new()));
    }
}
