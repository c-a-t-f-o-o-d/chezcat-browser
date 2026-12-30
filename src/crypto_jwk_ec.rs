// RFC 7518 section 6.2 EC JWK material. Coordinates and private scalar are
// fixed-width octets, not minimum-length RSA Base64urlUInt values.

use super::super::base64url;
use super::ec_point::CoordinateWidth;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Curve { P256, P384, P521 }

impl Curve {
    pub const fn crv(self) -> &'static str {
        match self { Self::P256 => "P-256", Self::P384 => "P-384", Self::P521 => "P-521" }
    }

    pub const fn octets(self) -> usize {
        match self {
            Self::P256 => CoordinateWidth::P256.octets(),
            Self::P384 => CoordinateWidth::P384.octets(),
            Self::P521 => CoordinateWidth::P521.octets(),
        }
    }

    pub fn parse(crv: &str) -> Result<Self, Error> {
        match crv { "P-256" => Ok(Self::P256), "P-384" => Ok(Self::P384),
                    "P-521" => Ok(Self::P521), _ => Err(Error::Curve) }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Curve,
    Width(&'static str),
    HighBits(&'static str),
    ZeroScalar,
    Base64url(&'static str, base64url::Error),
}

pub struct Public<'a> {
    pub crv: &'a str,
    pub x: &'a str,
    pub y: &'a str,
}

pub struct Private<'a> {
    pub public: Public<'a>,
    pub d: &'a str,
}

pub struct PublicMaterial {
    pub curve: Curve,
    pub x: Vec<u8>,
    pub y: Vec<u8>,
}

pub struct SecretBytes(Vec<u8>);

impl SecretBytes {
    pub fn as_bytes(&self) -> &[u8] { &self.0 }
    pub fn clear(&mut self) { self.0.fill(0); }
}

impl Drop for SecretBytes {
    fn drop(&mut self) { self.clear(); }
}

pub struct PrivateMaterial {
    pub public: PublicMaterial,
    pub d: SecretBytes,
}

fn decode_field(name: &'static str, text: &str, curve: Curve) -> Result<Vec<u8>, Error> {
    let bytes = base64url::decode(text, curve.octets()).map_err(|error| Error::Base64url(name, error))?;
    check_field(name, &bytes, curve)?;
    Ok(bytes)
}

fn check_field(name: &'static str, bytes: &[u8], curve: Curve) -> Result<(), Error> {
    if bytes.len() != curve.octets() { return Err(Error::Width(name)); }
    if curve == Curve::P521 && bytes[0] & 0xfe != 0 { return Err(Error::HighBits(name)); }
    Ok(())
}

fn encode_field(name: &'static str, bytes: &[u8], curve: Curve) -> Result<String, Error> {
    check_field(name, bytes, curve)?;
    base64url::encode(bytes, curve.octets()).map_err(|error| Error::Base64url(name, error))
}

pub fn decode_public(fields: Public<'_>) -> Result<PublicMaterial, Error> {
    let curve = Curve::parse(fields.crv)?;
    Ok(PublicMaterial {
        curve,
        x: decode_field("x", fields.x, curve)?,
        y: decode_field("y", fields.y, curve)?,
    })
}

pub fn encode_public(material: &PublicMaterial) -> Result<(&'static str, String, String), Error> {
    Ok((material.curve.crv(),
        encode_field("x", &material.x, material.curve)?,
        encode_field("y", &material.y, material.curve)?))
}

/// The caller still checks scalar range, point membership, that d derives
/// the selected public point, and key-use/admission policy.
pub fn decode_private(fields: Private<'_>) -> Result<PrivateMaterial, Error> {
    let public = decode_public(fields.public)?;
    let d = decode_field("d", fields.d, public.curve)?;
    if d.iter().all(|byte| *byte == 0) { return Err(Error::ZeroScalar); }
    Ok(PrivateMaterial { public, d: SecretBytes(d) })
}

#[cfg(test)]
mod tests {
    use super::{decode_private, decode_public, encode_public, Curve, Error, Private, Public, PublicMaterial};
    use super::super::super::base64url;

    #[test]
    fn fixed_width_public_coordinates_preserve_leading_zeros() {
        for curve in [Curve::P256, Curve::P384, Curve::P521] {
            let mut x = vec![0; curve.octets()];
            let mut y = vec![0; curve.octets()];
            x[curve.octets() - 1] = 1;
            y[curve.octets() - 1] = 2;
            let material = PublicMaterial { curve, x: x.clone(), y: y.clone() };
            let (crv, x_text, y_text) = encode_public(&material).unwrap();
            let decoded = decode_public(Public { crv, x: &x_text, y: &y_text }).unwrap();
            assert_eq!(decoded.x, x);
            assert_eq!(decoded.y, y);
            assert_eq!(decoded.curve.octets(), curve.octets());
        }
    }

    #[test]
    fn curve_identity_width_and_canonical_base64url_are_required() {
        let x = base64url::encode(&[0; 32], 32).unwrap();
        let y = base64url::encode(&[1; 32], 32).unwrap();
        assert!(matches!(decode_public(Public { crv: "p-256", x: &x, y: &y }), Err(Error::Curve)));
        assert!(decode_public(Public { crv: "P-384", x: &x, y: &y }).is_err());
        assert!(decode_public(Public { crv: "P-256", x: &x[..x.len() - 1], y: &y }).is_err());
        assert!(decode_public(Public { crv: "P-256", x: &(x.clone() + "="), y: &y }).is_err());
        assert!(decode_public(Public { crv: "P-256", x: &x, y: "" }).is_err());
    }

    #[test]
    fn p521_uses_66_octets_and_refuses_nonzero_unused_high_bits() {
        let good = vec![0; 66];
        let mut bad = good.clone(); bad[0] = 2;
        let good_text = base64url::encode(&good, 66).unwrap();
        let bad_text = base64url::encode(&bad, 66).unwrap();
        assert!(decode_public(Public { crv: "P-521", x: &good_text, y: &bad_text }).is_err());
        assert!(decode_public(Public { crv: "P-521", x: &good_text, y: &good_text }).is_ok());
        assert!(decode_public(Public { crv: "P-521", x: &good_text[..good_text.len() - 1], y: &good_text }).is_err());
    }

    #[test]
    fn private_scalar_is_exact_width_nonzero_and_can_be_cleared() {
        let mut bytes = vec![0; 32]; bytes[31] = 7;
        let text = base64url::encode(&bytes, 32).unwrap();
        let public = Public { crv: "P-256", x: &text, y: &text };
        let mut material = decode_private(Private { public, d: &text }).unwrap();
        assert_eq!(material.d.as_bytes(), bytes);
        material.d.clear();
        assert_eq!(material.d.as_bytes(), &[0; 32]);
        let zero = base64url::encode(&[0; 32], 32).unwrap();
        let public = Public { crv: "P-256", x: &text, y: &text };
        assert!(matches!(decode_private(Private { public, d: &zero }), Err(Error::ZeroScalar)));
        let public = Public { crv: "P-256", x: &text, y: &text };
        assert!(decode_private(Private { public, d: "Bw" }).is_err());
    }
}
