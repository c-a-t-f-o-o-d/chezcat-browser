//! Native PBKDF2 Derive Bits over held key material and captured salt bytes.
//! The binding owns parameter conversion, hash normalization, key usage and realm.

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Pbkdf2Error {
    NotSupported,
    Operation(String),
}

impl Pbkdf2Error {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::NotSupported => "NotSupportedError",
            Self::Operation(_) => "OperationError",
        }
    }
}

/// Derive a byte-aligned length from captured PBKDF2 inputs.
/// `hash` is the canonical name selected by common algorithm normalization.
pub(crate) fn derive_pbkdf2_bits(
    hash: &str,
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length_bits: Option<usize>,
) -> Result<Vec<u8>, Pbkdf2Error> {
    let bits = length_bits.ok_or_else(||
        Pbkdf2Error::Operation("PBKDF2 length is null.".into()))?;
    if bits % 8 != 0 {
        return Err(Pbkdf2Error::Operation(
            "PBKDF2 length is not byte aligned.".into()));
    }
    if iterations == 0 {
        return Err(Pbkdf2Error::Operation(
            "PBKDF2 iterations must be positive.".into()));
    }
    if !matches!(hash, "SHA-1" | "SHA-256" | "SHA-384" | "SHA-512") {
        return Err(Pbkdf2Error::NotSupported);
    }
    let length = bits / 8;
    if length == 0 {
        return Ok(Vec::new());
    }
    let derive = match hash {
        "SHA-1" => crate::random::pbkdf2_sha1::pbkdf2_sha1,
        "SHA-256" => crate::random::pbkdf2_sha256::pbkdf2_sha256,
        "SHA-384" => crate::random::pbkdf2_sha384::pbkdf2_sha384,
        "SHA-512" => crate::random::pbkdf2_sha512::pbkdf2_sha512,
        _ => unreachable!(),
    };
    derive(password, salt, iterations, length).map_err(Pbkdf2Error::Operation)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn native_pbkdf2_derive_bits_matches_published_vectors() {
        assert_eq!(hex(&derive_pbkdf2_bits("SHA-1", b"password", b"salt", 1, Some(160)).unwrap()),
            "0c60c80f961f0e71f3a9b524af6012062fe037a6");
        assert_eq!(hex(&derive_pbkdf2_bits("SHA-1", b"password", b"salt", 2, Some(160)).unwrap()),
            "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957");
        assert_eq!(hex(&derive_pbkdf2_bits("SHA-256", b"passwd", b"salt", 1, Some(512)).unwrap()),
            "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783");
        assert_eq!(hex(&derive_pbkdf2_bits("SHA-384", b"passwd", b"salt", 1, Some(392)).unwrap()),
            "cd3443723a41cf1460cca9efeede428a8898a82d2ad4d1fc5cca08ed3f4d3cb47a62a70b3cb9ce65dcbfb9fb9d425027a8");
        assert_eq!(hex(&derive_pbkdf2_bits("SHA-512", b"passwd", b"salt", 1, Some(520)).unwrap()),
            "c74319d99499fc3e9013acff597c23c5baf0a0bec5634c46b8352b793e324723d55caa76b2b25c43402dcfdc06cdcf66f95b7d0429420b39520006749c51a04ef3");
    }

    #[test]
    fn native_pbkdf2_derive_bits_checks_length_then_count_then_empty() {
        for hash in ["SHA-1", "SHA-256", "SHA-384", "SHA-512"] {
            assert_eq!(derive_pbkdf2_bits(hash, b"p", b"s", 0, None)
                .unwrap_err(), Pbkdf2Error::Operation("PBKDF2 length is null.".into()));
            assert_eq!(derive_pbkdf2_bits(hash, b"p", b"s", 0, Some(9))
                .unwrap_err(), Pbkdf2Error::Operation("PBKDF2 length is not byte aligned.".into()));
            assert_eq!(derive_pbkdf2_bits(hash, b"p", b"s", 0, Some(0))
                .unwrap_err(), Pbkdf2Error::Operation("PBKDF2 iterations must be positive.".into()));
            assert!(derive_pbkdf2_bits(hash, b"p", b"s", 1, Some(0)).unwrap().is_empty());
        }
    }

    #[test]
    fn native_pbkdf2_derive_bits_uses_exact_inputs_and_maps_failures() {
        for hash in ["SHA-1", "SHA-256", "SHA-384", "SHA-512"] {
            let original = derive_pbkdf2_bits(hash, b"p\0q", b"s\0", 2, Some(256)).unwrap();
            assert_ne!(original, derive_pbkdf2_bits(hash, b"p", b"s\0", 2, Some(256)).unwrap());
            assert_ne!(original, derive_pbkdf2_bits(hash, b"p\0q", b"s", 2, Some(256)).unwrap());
            assert_ne!(original, derive_pbkdf2_bits(hash, b"p\0q", b"s\0", 3, Some(256)).unwrap());
            assert_eq!(derive_pbkdf2_bits(hash, b"p", b"s", 1, Some(usize::MAX - 7))
                .unwrap_err().name(), "OperationError");
        }
        assert_eq!(derive_pbkdf2_bits("SHA-3", b"p", b"s", 1, Some(0))
            .unwrap_err(), Pbkdf2Error::NotSupported);
    }
}
