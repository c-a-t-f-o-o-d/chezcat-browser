// RFC 7518 section 6.3 RSA JWK material. This is field transfer, not JSON
// parsing, key authorization, or mathematical RSA key validation.

use super::jwk_uint;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    Missing(&'static str),
    IncompleteCrt,
    UnexpectedOtherPrimes,
    TooManyOtherPrimes,
    Invalid(&'static str, jwk_uint::Error),
    Zero(&'static str),
}

pub struct Public<'a> {
    pub n: &'a str,
    pub e: &'a str,
}

pub struct Other<'a> {
    pub r: Option<&'a str>,
    pub d: Option<&'a str>,
    pub t: Option<&'a str>,
}

pub struct Private<'a> {
    pub public: Public<'a>,
    pub d: &'a str,
    pub p: Option<&'a str>,
    pub q: Option<&'a str>,
    pub dp: Option<&'a str>,
    pub dq: Option<&'a str>,
    pub qi: Option<&'a str>,
    pub oth: &'a [Other<'a>],
}

pub struct PublicMaterial {
    pub n: Vec<u8>,
    pub e: Vec<u8>,
}

/// Secret material is cleared on release; the caller still controls copies,
/// export policy and the lifetime of the original encoded input.
pub struct SecretBytes(Vec<u8>);

impl SecretBytes {
    pub fn as_bytes(&self) -> &[u8] { &self.0 }
}

impl Drop for SecretBytes {
    fn drop(&mut self) { self.0.fill(0); }
}

pub struct OtherMaterial {
    pub r: SecretBytes,
    pub d: SecretBytes,
    pub t: SecretBytes,
}

pub struct PrivateMaterial {
    pub public: PublicMaterial,
    pub d: SecretBytes,
    pub p: Option<SecretBytes>,
    pub q: Option<SecretBytes>,
    pub dp: Option<SecretBytes>,
    pub dq: Option<SecretBytes>,
    pub qi: Option<SecretBytes>,
    pub oth: Vec<OtherMaterial>,
}

fn positive(name: &'static str, text: &str, max_bytes: usize) -> Result<Vec<u8>, Error> {
    let bytes = jwk_uint::decode(text, max_bytes).map_err(|error| Error::Invalid(name, error))?;
    if bytes == [0] { return Err(Error::Zero(name)); }
    Ok(bytes)
}

fn secret(name: &'static str, text: &str, max_bytes: usize) -> Result<SecretBytes, Error> {
    positive(name, text, max_bytes).map(SecretBytes)
}

pub fn decode_public(fields: Public<'_>, max_bytes: usize) -> Result<PublicMaterial, Error> {
    Ok(PublicMaterial {
        n: positive("n", fields.n, max_bytes)?,
        e: positive("e", fields.e, max_bytes)?,
    })
}

pub fn encode_public(material: &PublicMaterial, max_bytes: usize) -> Result<(String, String), Error> {
    if material.n == [0] { return Err(Error::Zero("n")); }
    if material.e == [0] { return Err(Error::Zero("e")); }
    Ok((
        jwk_uint::encode(&material.n, max_bytes).map_err(|error| Error::Invalid("n", error))?,
        jwk_uint::encode(&material.e, max_bytes).map_err(|error| Error::Invalid("e", error))?,
    ))
}

/// A private JWK requires d. If one CRT field is present, all five must be
/// present. Every additional-prime record has r/d/t. No absent field is
/// inferred from public material or synthesized from the other fields.
pub fn decode_private(fields: Private<'_>, max_bytes: usize) -> Result<PrivateMaterial, Error> {
    let crt = [fields.p, fields.q, fields.dp, fields.dq, fields.qi];
    let present = crt.iter().filter(|value| value.is_some()).count();
    if present != 0 && present != crt.len() { return Err(Error::IncompleteCrt); }
    if !fields.oth.is_empty() && present == 0 { return Err(Error::UnexpectedOtherPrimes); }
    if fields.oth.len() > 16 { return Err(Error::TooManyOtherPrimes); }
    for other in fields.oth {
        if other.r.is_none() || other.d.is_none() || other.t.is_none() {
            return Err(Error::IncompleteCrt);
        }
    }
    let public = decode_public(fields.public, max_bytes)?;
    let d = secret("d", fields.d, max_bytes)?;
    let [p, q, dp, dq, qi] = crt.map(|value| value.map(|text| secret("crt", text, max_bytes)).transpose());
    let mut oth = Vec::new();
    oth.try_reserve(fields.oth.len()).map_err(|_| Error::TooManyOtherPrimes)?;
    for other in fields.oth {
        oth.push(OtherMaterial {
            r: secret("r", other.r.ok_or(Error::Missing("r"))?, max_bytes)?,
            d: secret("d", other.d.ok_or(Error::Missing("d"))?, max_bytes)?,
            t: secret("t", other.t.ok_or(Error::Missing("t"))?, max_bytes)?,
        });
    }
    Ok(PrivateMaterial { public, d, p: p?, q: q?, dp: dp?, dq: dq?, qi: qi?, oth })
}

#[cfg(test)]
mod tests {
    use super::{decode_private, decode_public, encode_public, Error, Other, Private, Public};

    fn public<'a>() -> Public<'a> { Public { n: "gA", e: "AQAB" } }

    fn private<'a>() -> Private<'a> {
        Private { public: public(), d: "Bw", p: None, q: None,
                  dp: None, dq: None, qi: None, oth: &[] }
    }

    #[test]
    fn public_material_uses_exact_unsigned_jwa_octets() {
        let material = decode_public(public(), 8).unwrap();
        assert_eq!(material.n, [0x80]);
        assert_eq!(material.e, [1, 0, 1]);
        assert_eq!(encode_public(&material, 8).unwrap(), ("gA".into(), "AQAB".into()));
    }

    #[test]
    fn public_material_refuses_noncanonical_or_zero_fields() {
        for n in ["", "AIA", "AA", "gA=", "gB"] {
            assert!(decode_public(Public { n, e: "AQAB" }, 8).is_err(), "accepted {n:?}");
        }
        assert!(decode_public(Public { n: "gA", e: "AA" }, 8).is_err());
        assert!(decode_public(public(), 2).is_err());
    }

    #[test]
    fn private_material_requires_complete_crt_set_or_no_crt() {
        let material = decode_private(private(), 8).unwrap();
        assert_eq!(material.d.as_bytes(), [7]);
        assert!(material.p.is_none());
        let mut partial = private();
        partial.p = Some("BQ");
        assert!(matches!(decode_private(partial, 8), Err(Error::IncompleteCrt)));
        let mut full = private();
        full.p = Some("BQ"); full.q = Some("Cw"); full.dp = Some("Ag");
        full.dq = Some("Aw"); full.qi = Some("BA");
        let material = decode_private(full, 8).unwrap();
        assert_eq!(material.q.unwrap().as_bytes(), [11]);
    }

    #[test]
    fn other_primes_require_crt_and_complete_r_d_t() {
        let others = [Other { r: Some("DQ"), d: Some("BQ"), t: Some("Bg") }];
        let mut input = private();
        input.oth = &others;
        assert!(matches!(decode_private(input, 8), Err(Error::UnexpectedOtherPrimes)));
        let mut input = private();
        input.p = Some("BQ"); input.q = Some("Cw"); input.dp = Some("Ag");
        input.dq = Some("Aw"); input.qi = Some("BA");
        input.oth = &others;
        let material = decode_private(input, 8).unwrap();
        assert_eq!(material.oth[0].r.as_bytes(), [13]);
        let incomplete = [Other { r: Some("DQ"), d: None, t: Some("Bg") }];
        let mut input = private();
        input.p = Some("BQ"); input.q = Some("Cw"); input.dp = Some("Ag");
        input.dq = Some("Aw"); input.qi = Some("BA");
        input.oth = &incomplete;
        assert!(matches!(decode_private(input, 8), Err(Error::IncompleteCrt)));
    }
}
