//! Native WebCrypto Digest dispatch over captured message bytes.
//! The binding owns algorithm normalization, BufferSource capture and result realm.

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum DigestError {
    NotSupported,
    Operation(String),
}

impl DigestError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::NotSupported => "NotSupportedError",
            Self::Operation(_) => "OperationError",
        }
    }
}

fn digest_with(
    hash: &str, message: &[u8], check: &impl Fn() -> Result<(), String>,
) -> Result<Vec<u8>, DigestError> {
    match hash {
        "SHA-1" => {
            check().map_err(DigestError::Operation)?;
            crate::random::sha1::sha1(message)
                .map(|digest| digest.to_vec()).map_err(DigestError::Operation)
        },
        "SHA-256" => {
            check().map_err(DigestError::Operation)?;
            let mut digest = crate::crypto_hash::Sha256::new();
            digest.update(message).map_err(DigestError::Operation)?;
            Ok(digest.finalize().to_vec())
        },
        "SHA-384" => crate::crypto_sha512::sha384_checked(message, check)
            .map(|digest| digest.to_vec()).map_err(DigestError::Operation),
        "SHA-512" => crate::crypto_sha512::sha512_checked(message, check)
            .map(|digest| digest.to_vec()).map_err(DigestError::Operation),
        _ => Err(DigestError::NotSupported),
    }
}

/// Digest captured bytes using a canonical normalized SHA algorithm name.
pub(crate) fn digest_webcrypto(hash: &str, message: &[u8]) -> Result<Vec<u8>, DigestError> {
    digest_with(hash, message, &|| Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn native_digest_matches_published_sha1_and_sha256_answers() {
        for (hash, message, expected) in [
            ("SHA-1", b"".as_slice(), "da39a3ee5e6b4b0d3255bfef95601890afd80709"),
            ("SHA-1", b"abc", "a9993e364706816aba3e25717850c26c9cd0d89d"),
            ("SHA-1", b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", "84983e441c3bd26ebaae4aa1f95129e5e54670f1"),
            ("SHA-256", b"", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
            ("SHA-256", b"abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
            ("SHA-256", b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"),
        ] {
            assert_eq!(hex(&digest_webcrypto(hash, message).unwrap()), expected);
        }
    }

    #[test]
    fn native_digest_matches_sha384_and_sha512_block_boundaries() {
        let message: Vec<u8> = (0..112).map(|index| (index * 37 + 11) as u8).collect();
        assert_eq!(hex(&digest_webcrypto("SHA-384", &message).unwrap()),
                   "76078618f7c580d9ca1f9990c2adb38a899f7feda86153dda507b72f1bbafb046ab835aa8d325a89a67e3deb81ad1ad5");
        assert_eq!(hex(&digest_webcrypto("SHA-512", &message).unwrap()),
                   "dfb715ca3478a894302ace39c42d1d6646e1044f2247a6274d8b42d155d2fdbe7017195e85cfba96bedc51f84c44638978a540039ff09c64cef6c0c5ccc8f7b6");
        assert_eq!(digest_webcrypto("SHA-384", &[]).unwrap().len(), 48);
        assert_eq!(digest_webcrypto("SHA-512", &[]).unwrap().len(), 64);
    }

    #[test]
    fn native_digest_refuses_unknown_names_and_maps_primitive_failure() {
        for name in ["sha-256", "SHA-3", "SHA256", "MD5", ""] {
            assert_eq!(digest_webcrypto(name, b"abc").unwrap_err().name(),
                       "NotSupportedError");
        }
        for name in ["SHA-1", "SHA-256", "SHA-384", "SHA-512"] {
            let failure = digest_with(name, b"abc", &|| Err("interrupted".into()));
            assert_eq!(failure.unwrap_err(), DigestError::Operation("interrupted".into()));
        }
    }
}
