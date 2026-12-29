//! The original multipart delimiter shared by form snapshots and HTTP headers.

const PREFIX: &[u8] = b"----ChezCatFormData";
const BOUNDARY_LEN: usize = PREFIX.len() + 32;
pub(crate) const MEDIA_PREFIX: &str = "multipart/form-data; boundary=";
pub(crate) const FIELD_HEADER: &[u8] = b"\r\nContent-Disposition: form-data; name=\"";

pub(crate) fn escaped_parameter_byte(byte: u8) -> Option<&'static [u8]> {
    match byte {
        b'\r' => Some(b"%0D"),
        b'\n' => Some(b"%0A"),
        b'"' => Some(b"%22"),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MultipartBoundary([u8; BOUNDARY_LEN]);

/// Only the digits cross. A boundary of another form cannot be read.
impl crate::wire::Wire for MultipartBoundary {
    fn write(&self, out: &mut crate::wire::Output) { out.extend_from_slice(&self.0[PREFIX.len()..]); }
    fn read(input: &mut crate::wire::Input<'_>) -> Result<Self, crate::wire::Broken> {
        let digits = input.take(BOUNDARY_LEN - PREFIX.len())?;
        if !digits.iter().all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f')) { return Err(crate::wire::Broken::Value); }
        let mut boundary = [0; BOUNDARY_LEN];
        boundary[..PREFIX.len()].copy_from_slice(PREFIX);
        boundary[PREFIX.len()..].copy_from_slice(digits);
        Ok(Self(boundary))
    }
    #[cfg(test)]
    fn any(pick: &mut crate::wire::Pick) -> Self { Self::from_entropy(std::array::from_fn(|_| pick.number() as u8)) }
}

impl MultipartBoundary {
    pub(crate) const LEN: usize = BOUNDARY_LEN;

    pub(crate) fn from_entropy(entropy: [u8; 16]) -> Self {
        let mut boundary = [0; Self::LEN];
        boundary[..PREFIX.len()].copy_from_slice(PREFIX);
        let digits = b"0123456789abcdef";
        for (byte, pair) in entropy.into_iter().zip(boundary[PREFIX.len()..].chunks_exact_mut(2)) {
            pair[0] = digits[(byte >> 4) as usize];
            pair[1] = digits[(byte & 15) as usize];
        }
        Self(boundary)
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub(crate) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("multipart boundary is ASCII")
    }

    pub(crate) fn starts_delimiter_at(&self, input: &[u8], at: usize) -> bool {
        if input[at] != b'-' || (at != 0 && (at < 2 || &input[at - 2..at] != b"\r\n")) {
            return false;
        }
        input[at..].strip_prefix(b"--").is_some_and(|suffix| suffix.starts_with(self.as_bytes()))
    }
}
