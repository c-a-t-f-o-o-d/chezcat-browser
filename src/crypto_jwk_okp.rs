// RFC 8037 section 2 OKP JWK octet transfer for selected 25519 subtypes.
// Algorithm-specific key admission and public/private consistency stay with
// the caller, along with the JSON kty and metadata policy.

use super::super::base64url;

const OCTETS: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Curve { Ed25519, X25519 }

impl Curve {
    pub const fn crv(self) -> &'static str {
        match self { Self::Ed25519 => "Ed25519", Self::X25519 => "X25519" }
    }

    pub fn parse(crv: &str) -> Result<Self, Error> {
        match crv { "Ed25519" => Ok(Self::Ed25519), "X25519" => Ok(Self::X25519),
                    _ => Err(Error::Curve) }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Curve,
    Width(&'static str),
    Base64url(&'static str, base64url::Error),
}

pub struct Public<'a> {
    pub crv: &'a str,
    pub x: &'a str,
}

pub struct Private<'a> {
    pub public: Public<'a>,
    pub d: &'a str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PublicMaterial {
    pub curve: Curve,
    pub x: [u8; OCTETS],
}

pub struct SecretBytes([u8; OCTETS]);

impl SecretBytes {
    pub fn as_bytes(&self) -> &[u8; OCTETS] { &self.0 }
    pub fn clear(&mut self) { self.0.fill(0); }
}

impl Drop for SecretBytes {
    fn drop(&mut self) { self.clear(); }
}

pub struct PrivateMaterial {
    pub public: PublicMaterial,
    pub d: SecretBytes,
}

fn decode_field(name: &'static str, text: &str) -> Result<[u8; OCTETS], Error> {
    let bytes = base64url::decode(text, OCTETS).map_err(|error| Error::Base64url(name, error))?;
    bytes.try_into().map_err(|_| Error::Width(name))
}

fn encode_field(name: &'static str, bytes: &[u8; OCTETS]) -> Result<String, Error> {
    base64url::encode(bytes, OCTETS).map_err(|error| Error::Base64url(name, error))
}

/// Decode a public OKP JWK's selected subtype and exact public octets. The
/// public-only type has no private d slot and never synthesizes one.
pub fn decode_public(fields: Public<'_>) -> Result<PublicMaterial, Error> {
    Ok(PublicMaterial { curve: Curve::parse(fields.crv)?, x: decode_field("x", fields.x)? })
}

pub fn encode_public(material: &PublicMaterial) -> Result<(&'static str, String), Error> {
    Ok((material.curve.crv(), encode_field("x", &material.x)?))
}

/// Decode selected private seed/scalar octets without treating them as an
/// integer or EC x/y pair. The caller checks d-to-x consistency and usage.
pub fn decode_private(fields: Private<'_>) -> Result<PrivateMaterial, Error> {
    let public = decode_public(fields.public)?;
    let d = SecretBytes(decode_field("d", fields.d)?);
    Ok(PrivateMaterial { public, d })
}

#[cfg(test)]
mod tests {
    use super::{decode_private, decode_public, encode_public, Curve, Error, Private, Public, PublicMaterial};
    use super::super::super::base64url;

    #[test]
    fn selected_public_subtypes_preserve_exact_32_octets() {
        for curve in [Curve::Ed25519, Curve::X25519] {
            let mut x = [0; 32]; x[31] = 7;
            let material = PublicMaterial { curve, x };
            let (crv, text) = encode_public(&material).unwrap();
            assert_eq!(crv, curve.crv());
            assert_eq!(decode_public(Public { crv, x: &text }).unwrap(), material);
        }
    }

    #[test]
    fn unknown_subtypes_and_malformed_octets_are_refused() {
        let valid = base64url::encode(&[0; 32], 32).unwrap();
        for crv in ["ed25519", "Ed448", "X448", "P-256", ""] {
            assert!(matches!(decode_public(Public { crv, x: &valid }), Err(Error::Curve)));
        }
        for x in ["", "AA", "AQ=", "AA+", "AA/", "A"] {
            assert!(decode_public(Public { crv: "Ed25519", x }).is_err(), "accepted {x:?}");
        }
        let short = base64url::encode(&[0; 31], 31).unwrap();
        assert!(matches!(decode_public(Public { crv: "X25519", x: &short }), Err(Error::Width("x"))));
    }

    #[test]
    fn private_d_is_a_distinct_exact_octet_string() {
        let mut x = [0; 32]; x[0] = 1;
        let mut d = [0; 32]; d[31] = 2;
        let x_text = base64url::encode(&x, 32).unwrap();
        let d_text = base64url::encode(&d, 32).unwrap();
        let public = Public { crv: "Ed25519", x: &x_text };
        let material = decode_private(Private { public, d: &d_text }).unwrap();
        assert_eq!(material.public.x, x);
        assert_eq!(material.d.as_bytes(), &d);
        let public = Public { crv: "Ed25519", x: &x_text };
        assert!(decode_private(Private { public, d: "Ag" }).is_err());
    }

    #[test]
    fn private_octets_clear_and_zero_octets_are_not_reinterpreted_as_integers() {
        let zero = base64url::encode(&[0; 32], 32).unwrap();
        let mut nonzero = [0; 32]; nonzero[0] = 9;
        let nonzero_text = base64url::encode(&nonzero, 32).unwrap();
        let public = Public { crv: "X25519", x: &zero };
        let mut material = decode_private(Private { public, d: &nonzero_text }).unwrap();
        assert_eq!(material.d.as_bytes(), &nonzero);
        material.d.clear();
        assert_eq!(material.d.as_bytes(), &[0; 32]);
        let public = Public { crv: "X25519", x: &zero };
        assert_eq!(decode_private(Private { public, d: &zero }).unwrap().d.as_bytes(), &[0; 32]);
    }
}
