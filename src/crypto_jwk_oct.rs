// RFC 7518 section 6.4: symmetric JWK kty "oct" and k octet material.
// Key length, algorithm, usage, extractability, and JSON admission belong to
// the selected key operation. Encoded text remains under caller ownership.

use super::super::{base64url, MAX_VALUE_BYTES};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    KeyType,
    Base64url(base64url::Error),
}

pub struct Fields<'a> {
    pub kty: &'a str,
    pub k: &'a str,
}

/// Owned decoded key octets. The caller controls the lifetime of the input
/// JWK text and any exported text separately.
pub struct SecretBytes(Vec<u8>);

impl SecretBytes {
    pub fn as_bytes(&self) -> &[u8] { &self.0 }
    pub fn clear(&mut self) { self.0.fill(0); }
}

impl Drop for SecretBytes {
    fn drop(&mut self) { self.clear(); }
}

/// Decode k as bytes, including leading zero and high-bit octets. This layer
/// does not interpret bytes as a number or a password, or select a key length.
pub fn decode(fields: Fields<'_>) -> Result<SecretBytes, Error> {
    if fields.kty != "oct" { return Err(Error::KeyType); }
    base64url::decode(fields.k, MAX_VALUE_BYTES)
        .map(SecretBytes)
        .map_err(Error::Base64url)
}

/// Encode actual key bytes as the unpadded k field. The caller must enforce
/// export authorization and manage the returned secret-bearing text.
pub fn encode(bytes: &[u8]) -> Result<(&'static str, String), Error> {
    base64url::encode(bytes, MAX_VALUE_BYTES)
        .map(|k| ("oct", k))
        .map_err(Error::Base64url)
}

#[cfg(test)]
mod tests {
    use super::{decode, encode, Error, Fields, MAX_VALUE_BYTES};
    use super::super::super::base64url;

    #[test]
    fn symmetric_material_round_trips_all_octets_without_integer_normalization() {
        for key in [&[][..], &[0][..], &[0, 0, 0x80, 0xff, 1][..],
                    &[0xff, 0, 0x80, 0][..]] {
            let (kty, k) = encode(key).unwrap();
            assert_eq!(kty, "oct");
            assert_eq!(decode(Fields { kty, k: &k }).unwrap().as_bytes(), key);
        }
        assert_eq!(encode(&[0, 0, 0x80]).unwrap().1, "AACA");
    }

    #[test]
    fn symmetric_material_is_not_text_or_a_fixed_width_integer() {
        let bytes = [0, 0xff, 0, 0x80, b'\n', 0];
        let (_, k) = encode(&bytes).unwrap();
        assert_eq!(decode(Fields { kty: "oct", k: &k }).unwrap().as_bytes(), bytes);
        assert_ne!(k, String::from_utf8_lossy(&bytes));
    }

    #[test]
    fn wrong_type_malformed_and_noncanonical_text_are_refused() {
        assert!(matches!(decode(Fields { kty: "Oct", k: "AA" }), Err(Error::KeyType)));
        for k in ["A", "AA=", "AA+", "AA/", "AA\n", "Zh", "Zm9"] {
            assert!(matches!(decode(Fields { kty: "oct", k }), Err(Error::Base64url(_))),
                    "accepted {k:?}");
        }
    }

    #[test]
    fn finite_limit_and_explicit_secret_clearing() {
        assert!(matches!(encode(&vec![7; MAX_VALUE_BYTES + 1]),
                         Err(Error::Base64url(base64url::Error::ResourceLimit))));
        let too_long = "AAAA".repeat(MAX_VALUE_BYTES / 3 + 1);
        assert!(matches!(decode(Fields { kty: "oct", k: &too_long }),
                         Err(Error::Base64url(base64url::Error::ResourceLimit))));
        let mut secret = decode(Fields { kty: "oct", k: "AIA" }).unwrap();
        assert_eq!(secret.as_bytes(), &[0, 0x80]);
        secret.clear();
        assert_eq!(secret.as_bytes(), &[0, 0]);
    }
}
