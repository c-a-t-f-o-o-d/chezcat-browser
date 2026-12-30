// RFC 8017 section 9.2, selected SHA-1/256/384/512 EMSA-PKCS1-v1_5 encoding.
// This prepares a message representative; private RSA arithmetic and the
// fixed-length signature are separate work. It never uses public-only RSA
// arithmetic on a private exponent.

use crate::crypto_rsa::Hash;

pub mod integer {
    include!("crypto_rsa_integer.rs");
}

pub mod mgf1 {
    include!("crypto_rsa_mgf1.rs");
}

pub mod signing {
    include!("crypto_rsa_sign.rs");
}

pub mod verification {
    include!("crypto_rsa_verify_native.rs");
}

pub mod pss_signing {
    include!("crypto_rsa_pss_sign.rs");
}

pub mod pss_verification {
    include!("crypto_rsa_pss_verify.rs");
}

pub mod oaep_encryption {
    include!("crypto_rsa_oaep_encrypt.rs");
}

pub mod oaep_decryption {
    include!("crypto_rsa_oaep_decrypt.rs");
}

const MAX_BYTES: usize = 512;

/// Native signing choice. SHA-1 is a compatibility option here; this enum
/// does not expand the reviewed certificate verifier's admitted algorithms.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SigningHash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl From<Hash> for SigningHash {
    fn from(hash: Hash) -> Self {
        match hash {
            Hash::Sha256 => Self::Sha256,
            Hash::Sha384 => Self::Sha384,
            Hash::Sha512 => Self::Sha512,
        }
    }
}

fn digest(hash: SigningHash, message: &[u8]) -> Result<([u8; 64], usize), String> {
    let mut output = [0; 64];
    let length = match hash {
        SigningHash::Sha1 => {
            output[..20].copy_from_slice(&crate::random::sha1::sha1(message)?);
            20
        }
        SigningHash::Sha256 => {
            let mut state = crate::crypto_hash::Sha256::new();
            state.update(message)?;
            output[..32].copy_from_slice(&state.finalize());
            32
        }
        SigningHash::Sha384 => {
            output[..48].copy_from_slice(&crate::crypto_sha512::sha384(message));
            48
        }
        SigningHash::Sha512 => {
            output = crate::crypto_sha512::sha512(message);
            64
        }
    };
    Ok((output, length))
}

fn digest_info(hash: SigningHash) -> &'static [u8] {
    match hash {
        SigningHash::Sha1 => &[
            0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a,
            0x05, 0x00, 0x04, 0x14,
        ],
        SigningHash::Sha256 => &[
            0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01,
            0x65, 0x03, 0x04, 0x02, 0x01, 0x05, 0x00, 0x04, 0x20,
        ],
        SigningHash::Sha384 => &[
            0x30, 0x41, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01,
            0x65, 0x03, 0x04, 0x02, 0x02, 0x05, 0x00, 0x04, 0x30,
        ],
        SigningHash::Sha512 => &[
            0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01,
            0x65, 0x03, 0x04, 0x02, 0x03, 0x05, 0x00, 0x04, 0x40,
        ],
    }
}

/// The bounded encoded message stays in this owned buffer until released.
pub struct EncodedMessage {
    bytes: [u8; MAX_BYTES],
    length: usize,
}

impl EncodedMessage {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
    pub fn clear(&mut self) {
        self.bytes.fill(0);
    }
}

impl Drop for EncodedMessage {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Build 00 01 FF...FF 00 DigestInfo for the selected digest and modulus
/// width. At least eight FF octets are required. The actual modulus and key
/// validity must be checked by the signing operation that consumes this.
pub fn encode(hash: Hash, message: &[u8], modulus_len: usize) -> Result<EncodedMessage, String> {
    encode_native(hash.into(), message, modulus_len)
}

/// Encode a selected native signing digest without changing certificate
/// algorithm admission or the reviewed public verifier.
pub fn encode_native(
    hash: SigningHash, message: &[u8], modulus_len: usize,
) -> Result<EncodedMessage, String> {
    if modulus_len > MAX_BYTES {
        return Err("RSA modulus exceeds the selected finite encoding bound.".into());
    }
    let (digest, digest_len) = digest(hash, message)?;
    let prefix = digest_info(hash);
    let info_len = prefix
        .len()
        .checked_add(digest_len)
        .ok_or("RSA DigestInfo length overflow.")?;
    let minimum = info_len
        .checked_add(11)
        .ok_or("RSA encoding length overflow.")?;
    if modulus_len < minimum {
        return Err("RSA modulus too short for selected DigestInfo and padding.".into());
    }
    let separator = modulus_len - info_len - 1;
    let mut encoded = EncodedMessage {
        bytes: [0; MAX_BYTES],
        length: modulus_len,
    };
    encoded.bytes[1] = 1;
    encoded.bytes[2..separator].fill(0xff);
    encoded.bytes[separator + 1..separator + 1 + prefix.len()].copy_from_slice(&prefix);
    encoded.bytes[modulus_len - digest_len..modulus_len].copy_from_slice(&digest[..digest_len]);
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::{Hash, MAX_BYTES, SigningHash, encode, encode_native};

    #[test]
    fn sha1_compatibility_has_exact_digest_info_and_padding() {
        let encoded = encode_native(SigningHash::Sha1, b"abc", 128).unwrap();
        let bytes = encoded.as_bytes();
        assert_eq!(&bytes[..2], &[0, 1]);
        assert!(bytes[2..92].iter().all(|&byte| byte == 0xff));
        assert_eq!(bytes[92], 0);
        assert_eq!(&bytes[93..108], &[
            0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a,
            0x05, 0x00, 0x04, 0x14,
        ]);
        assert_eq!(&bytes[108..], &[
            0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e,
            0x25, 0x71, 0x78, 0x50, 0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d,
        ]);
        assert!(encode_native(SigningHash::Sha1, b"", 45).is_err());
        assert_eq!(encode_native(SigningHash::Sha1, b"", 46).unwrap().as_bytes()[2..10], [0xff; 8]);
    }

    const SHA256_ABC: [u8; 32] = [
        0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22,
        0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00,
        0x15, 0xad,
    ];

    #[test]
    fn sha256_abc_exact_digest_info_and_emsa_layout() {
        let encoded = encode(Hash::Sha256, b"abc", 128).unwrap();
        let bytes = encoded.as_bytes();
        assert_eq!(bytes.len(), 128);
        assert_eq!(&bytes[..2], &[0, 1]);
        assert!(bytes[2..76].iter().all(|&byte| byte == 0xff));
        assert_eq!(bytes[76], 0);
        assert_eq!(
            &bytes[77..96],
            &[
                0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
                0x01, 0x05, 0x00, 0x04, 0x20,
            ]
        );
        assert_eq!(&bytes[96..], SHA256_ABC);
    }

    #[test]
    fn selected_sha384_and_sha512_have_exact_digest_info_fields() {
        for (hash, size, oid, length) in [(Hash::Sha384, 48, 2, 0x30), (Hash::Sha512, 64, 3, 0x40)]
        {
            let encoded = encode(hash, b"abc", 128).unwrap();
            let bytes = encoded.as_bytes();
            let separator = 128 - 19 - size - 1;
            assert_eq!(&bytes[..2], &[0, 1]);
            assert!(bytes[2..separator].iter().all(|&byte| byte == 0xff));
            assert_eq!(bytes[separator], 0);
            assert_eq!(
                &bytes[separator + 1..separator + 20],
                &[
                    0x30,
                    if size == 48 { 0x41 } else { 0x51 },
                    0x30,
                    0x0d,
                    0x06,
                    0x09,
                    0x60,
                    0x86,
                    0x48,
                    0x01,
                    0x65,
                    0x03,
                    0x04,
                    0x02,
                    oid,
                    0x05,
                    0x00,
                    0x04,
                    length,
                ]
            );
            assert_eq!(bytes.len() - (separator + 20), size);
        }
    }

    #[test]
    fn minimum_ff_run_and_modulus_bounds_are_enforced() {
        for (hash, digest_len) in [(Hash::Sha256, 32), (Hash::Sha384, 48), (Hash::Sha512, 64)] {
            let minimum = 19 + digest_len + 11;
            assert!(encode(hash, b"", minimum - 1).is_err());
            let encoded = encode(hash, b"", minimum).unwrap();
            assert_eq!(&encoded.as_bytes()[..2], &[0, 1]);
            assert_eq!(&encoded.as_bytes()[2..10], &[0xff; 8]);
            assert_eq!(encoded.as_bytes()[10], 0);
            assert!(encode(hash, b"", MAX_BYTES + 1).is_err());
        }
    }

    #[test]
    fn output_is_owned_and_can_be_cleared() {
        let mut encoded = encode(Hash::Sha256, b"abc", 256).unwrap();
        assert_eq!(encoded.as_bytes()[1], 1);
        encoded.clear();
        assert!(encoded.as_bytes().iter().all(|&byte| byte == 0));
    }
}
