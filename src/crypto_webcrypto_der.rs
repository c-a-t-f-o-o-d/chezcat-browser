//! Native ASN.1 parsing portion of WebCrypto key import.
//!
//! Algorithm OID, parameters, key material policy and browser DOM exception
//! installation remain with their selected import and script owners.

use crate::x509::crypto_der::{decode_prefix, keyformat};

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Asn1Error {
    Parser(String),
    DataError(&'static str),
}

// The optional boolean is evaluated after the selected schema parser. Omission
// is strict, while explicit false removes only the extra trailing-data guard.
pub(crate) fn parse_asn1<'a, T>(
    data: &'a [u8],
    exact_data: Option<bool>,
    schema: impl FnOnce(&'a [u8]) -> Result<T, String>,
) -> Result<T, Asn1Error> {
    let frame = decode_prefix(data).map_err(Asn1Error::Parser)?;
    let parsed = schema(frame.full).map_err(Asn1Error::Parser)?;
    if exact_data.unwrap_or(true) && frame.full.len() != data.len() {
        return Err(Asn1Error::DataError("Trailing data after ASN.1 structure."));
    }
    Ok(parsed)
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct ImportError {
    pub(crate) cause: Asn1Error,
}

impl ImportError {
    pub(crate) fn name(&self) -> &'static str { "DataError" }
}

pub(crate) fn parse_spki(data: &[u8])
    -> Result<keyformat::spki::Spki<'_>, ImportError>
{
    parse_asn1(data, Some(true), keyformat::spki::decode_spki)
        .map_err(|cause| ImportError { cause })
}

pub(crate) fn parse_pkcs8(data: &[u8])
    -> Result<keyformat::pkcs8::PrivateKeyInfo<'_>, ImportError>
{
    parse_asn1(data, Some(true), keyformat::pkcs8::decode_pkcs8)
        .map_err(|cause| ImportError { cause })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::x509::crypto_der::{Tag, TagClass, Tlv};
    use std::cell::Cell;

    const OID: &[u8] = &[0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7,
                         0x0d, 0x01, 0x01, 0x01];
    const SEQUENCE: Tag = Tag { class: TagClass::Universal, constructed: true, number: 16 };

    #[test]
    fn spki_and_pkcs8_import_wrappers_are_explicitly_strict() {
        let spki = keyformat::spki::encode_spki(&keyformat::spki::Spki {
            algorithm_oid: OID, parameters: Some(&[0x05, 0x00]),
            public_key: &[1, 2, 3], unused_bits: 0,
        }).unwrap();
        let private = keyformat::pkcs8::encode_pkcs8(&keyformat::pkcs8::PrivateKeyInfo {
            algorithm_oid: OID, parameters: Some(&[0x05, 0x00]),
            private_key: &[1, 2, 3], attributes: None,
        }).unwrap();
        assert_eq!(parse_spki(&spki).unwrap().public_key, [1, 2, 3]);
        assert_eq!(parse_pkcs8(private.as_bytes()).unwrap().private_key, [1, 2, 3]);
        for complete in [spki.as_slice(), private.as_bytes()] {
            let mut trailing = complete.to_vec();
            trailing.push(0);
            let failed = if complete == spki { parse_spki(&trailing).unwrap_err() }
                         else { parse_pkcs8(&trailing).unwrap_err() };
            assert_eq!(failed.name(), "DataError");
            assert_eq!(failed.cause, Asn1Error::DataError("Trailing data after ASN.1 structure."));
        }
        assert!(matches!(parse_spki(&spki[..spki.len()-1]),
            Err(ImportError { cause: Asn1Error::Parser(_) })));
        assert!(matches!(parse_pkcs8(&private.as_bytes()[..private.as_bytes().len()-1]),
            Err(ImportError { cause: Asn1Error::Parser(_) })));
    }

    #[test]
    fn generic_exact_data_defaults_true_and_false_only_omits_trailing_guard() {
        let data = [0x30, 0x00, 0x02, 0x01, 0x01];
        let calls = Cell::new(0);
        let schema = |frame: &[u8]| {
            calls.set(calls.get() + 1);
            let value: Tlv<'_> = crate::x509::crypto_der::decode_prefix(frame)?;
            if value.tag != SEQUENCE { return Err("Wrong ASN.1 structure.".into()); }
            Ok(value.full.len())
        };
        assert_eq!(parse_asn1(&data, None, schema),
            Err(Asn1Error::DataError("Trailing data after ASN.1 structure.")));
        assert_eq!(calls.get(), 1);
        assert_eq!(parse_asn1(&data, Some(true), schema),
            Err(Asn1Error::DataError("Trailing data after ASN.1 structure.")));
        assert_eq!(parse_asn1(&data, Some(false), schema), Ok(2));
        assert_eq!(calls.get(), 3);
        assert!(matches!(parse_asn1(&[0x30, 0x02, 0x01], Some(false), schema),
            Err(Asn1Error::Parser(_))));
        assert_eq!(parse_asn1(&[0x02, 0x01, 0x01], Some(false), schema),
            Err(Asn1Error::Parser("Wrong ASN.1 structure.".into())));
    }
}
