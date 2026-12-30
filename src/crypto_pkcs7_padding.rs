// RFC 2315 section 10.3 note 2, selected AES CBC 16-byte block padding.
// This is not TLS CBC's count/value convention or a PKCS7 envelope codec.
// The caller must preserve its own CBC authentication and error policy.

use super::MAX_VALUE_BYTES;

const BLOCK: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Length,
    Padding,
    ResourceLimit,
    Allocation,
}

/// Owned padded plaintext. The caller owns the source and encrypted buffers.
pub struct Padded(Vec<u8>);

impl Padded {
    pub fn as_bytes(&self) -> &[u8] { &self.0 }
    pub fn clear(&mut self) { self.0.fill(0); }
}

impl Drop for Padded {
    fn drop(&mut self) { self.clear(); }
}

/// Always add 1..16 copies of the pad count, including a complete block for
/// an already aligned plaintext. No cipher or envelope is selected here.
pub fn pad(input: &[u8]) -> Result<Padded, Error> {
    let count = BLOCK - input.len() % BLOCK;
    let size = input.len().checked_add(count).ok_or(Error::ResourceLimit)?;
    if size > MAX_VALUE_BYTES { return Err(Error::ResourceLimit); }
    let mut output = Vec::new();
    output.try_reserve_exact(size).map_err(|_| Error::Allocation)?;
    output.extend_from_slice(input);
    output.resize(size, count as u8);
    Ok(Padded(output))
}

/// Validate every indicated byte before returning a borrowed prefix. The
/// tail scan always visits the entire final block; this source property is
/// not a compiler or processor timing guarantee. Authentication belongs to
/// the selected CBC operation before it releases this plaintext.
pub fn unpad(input: &[u8]) -> Result<&[u8], Error> {
    if input.is_empty() || input.len() % BLOCK != 0 {
        return Err(Error::Length);
    }
    if input.len() > MAX_VALUE_BYTES { return Err(Error::ResourceLimit); }
    let count = input[input.len() - 1] as usize;
    let mut mismatch = 0u8;
    for offset in 0..BLOCK {
        let mask = 0u8.wrapping_sub(u8::from(offset < count));
        mismatch |= (input[input.len() - 1 - offset] ^ count as u8) & mask;
    }
    if count == 0 || count > BLOCK || mismatch != 0 {
        return Err(Error::Padding);
    }
    Ok(&input[..input.len() - count])
}

#[cfg(test)]
mod tests {
    use super::{pad, unpad, Error, BLOCK, MAX_VALUE_BYTES};

    #[test]
    fn boundary_lengths_encode_exact_pad_bytes() {
        for (size, count) in [(0, 16), (1, 15), (15, 1), (16, 16),
                              (17, 15), (31, 1), (32, 16)] {
            let input = vec![0x80; size];
            let output = pad(&input).unwrap();
            assert_eq!(output.as_bytes().len(), size + count);
            assert_eq!(&output.as_bytes()[..size], input);
            assert!(output.as_bytes()[size..].iter().all(|&b| b == count as u8));
            assert_eq!(unpad(output.as_bytes()), Ok(input.as_slice()));
        }
    }

    #[test]
    fn arbitrary_plaintext_round_trips_without_copy_on_unpad() {
        for size in 0..=4 * BLOCK {
            let input: Vec<u8> = (0..size).map(|n| n as u8 ^ 0xa5).collect();
            let output = pad(&input).unwrap();
            let recovered = unpad(output.as_bytes()).unwrap();
            assert_eq!(recovered, input);
            assert_eq!(recovered.as_ptr(), output.as_bytes().as_ptr());
        }
    }

    #[test]
    fn malformed_lengths_and_padding_refuse_before_plaintext_release() {
        assert_eq!(unpad(&[]), Err(Error::Length));
        assert_eq!(unpad(&[1; 15]), Err(Error::Length));
        for count in [0, 17, 255] {
            let mut block = [0u8; BLOCK];
            block[BLOCK - 1] = count;
            assert_eq!(unpad(&block), Err(Error::Padding));
        }
        let mut block = [4u8; BLOCK];
        block[BLOCK - 2] = 3;
        assert_eq!(unpad(&block), Err(Error::Padding));
        let mut full = [16u8; BLOCK];
        full[0] = 15;
        assert_eq!(unpad(&full), Err(Error::Padding));
    }

    #[test]
    fn finite_bound_and_explicit_output_clear() {
        assert!(matches!(pad(&vec![0; MAX_VALUE_BYTES]), Err(Error::ResourceLimit)));
        assert_eq!(unpad(&vec![0; MAX_VALUE_BYTES + BLOCK]), Err(Error::ResourceLimit));
        let mut output = pad(b"secret").unwrap();
        assert_eq!(unpad(output.as_bytes()), Ok(&b"secret"[..]));
        output.clear();
        assert!(output.as_bytes().iter().all(|&byte| byte == 0));
    }
}
