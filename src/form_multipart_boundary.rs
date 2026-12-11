//! The original multipart delimiter shared by form snapshots and HTTP headers.

const PREFIX: &[u8] = b"----ChezCatFormData";
const BOUNDARY_LEN: usize = PREFIX.len() + 32;
pub(crate) const MEDIA_PREFIX: &str = "multipart/form-data; boundary=";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MultipartBoundary([u8; BOUNDARY_LEN]);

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
}
