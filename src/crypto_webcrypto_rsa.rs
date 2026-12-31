//! Native RSASSA-PKCS1-v1_5 verification with opaque CryptoKey authority.
//! The browser binding owns WebIDL conversion, usage checks, promises and realms.

use super::{KeyType, NativeKey};
use crate::crypto_rsa::{self, Hash};
use crate::x509::crypto_der::keyformat::decode_rsa_spki;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum VerifyError {
    InvalidAccess,
    Operation(String),
}

impl VerifyError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::InvalidAccess => "InvalidAccessError",
            Self::Operation(_) => "OperationError",
        }
    }
}

fn native_hash(name: &str) -> Result<Hash, VerifyError> {
    match name {
        "SHA-256" => Ok(Hash::Sha256),
        "SHA-384" => Ok(Hash::Sha384),
        "SHA-512" => Ok(Hash::Sha512),
        _ => Err(VerifyError::Operation("Unsupported native RSA hash.".into())),
    }
}

pub(crate) fn verify_pkcs1v15(
    key: &NativeKey,
    message: &[u8],
    signature: &[u8],
) -> Result<bool, VerifyError> {
    if key.key_type != KeyType::Public || key.algorithm.name != "RSASSA-PKCS1-v1_5" {
        return Err(VerifyError::InvalidAccess);
    }
    let hash = native_hash(key.algorithm.hash.as_deref().ok_or_else(||
        VerifyError::Operation("Missing native RSA hash.".into()))?)?;
    key.with_material(|material| {
        let public = decode_rsa_spki(material).map_err(VerifyError::Operation)?;
        crypto_rsa::validate_key(public.modulus, public.exponent)
            .map_err(VerifyError::Operation)?;
        match crypto_rsa::verify_pkcs1v15(
            public.modulus, public.exponent, hash, message, signature,
        ) {
            Ok(()) => Ok(true),
            Err(reason) if reason == "RSA signature verification failed." => Ok(false),
            Err(reason) => Err(VerifyError::Operation(reason)),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_x25519::key_authority::{AlgorithmMetadata, KeyMaterial, KeyUsage};
    use crate::x509::crypto_der::keyformat::encode_rsa_spki;

    fn hex(text: &str) -> Vec<u8> {
        text.as_bytes().chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    fn public_key(n: &[u8], e: &[u8], hash: &str) -> NativeKey {
        NativeKey::new(true, AlgorithmMetadata {
            name: "RSASSA-PKCS1-v1_5".into(), hash: Some(hash.into()),
            named_curve: None, length: None,
        }, vec![KeyUsage::Verify], KeyMaterial::Public(encode_rsa_spki(n, e).unwrap()))
    }

    // RFC 7515 A.2 supplies this public key, message and RS256 signature.
    #[test]
    fn published_valid_and_invalid_signature_use_native_key_hash() {
        let n = hex(concat!(
            "a1f8160ae2e3c9b465ce8d2d656263362b927dbe29e1f02477fc1625cc90a136e38bd93497c5b6ea63dd7711e67c7429",
            "f956b0fb8a8f089adc4b69893cc1333f53edd019b87784252fec914fe4857769594bea4280d32c0f55bf62944f130396",
            "bc6e9bdf6ebdd2bda3678eeca0c668f701b38dbffb38c8342ce2fe6d27fade4a5a4874979dd4b9cf9adec4c75b05852c",
            "2c0f5ef8a5c1750392f944e8ed64c110c6b647609aa4783aeb9c6c9ad755313050638b83665c6f6f7a82a396702a1f64",
            "1b82d3ebf2392219491fb686872c5716f50af8358d9a8b9d17c340728f7f87d89a18d8fcab67ad84590c2ecf75933936",
            "3c07034d6f606f9e21e05456cae5e9a1"));
        let signature = hex(concat!(
            "702e218943e88fd11eb5d82dbf7845f34106ae1b81fff7731116add1717d83656d420afd3c96eedd73a2663e5166687b",
            "000b87226e0187ed1073f945e582adfcef16d85a798ee8c66ddb3db8975b17d09402beedd5d9d97007108db28160d5f8",
            "040ca7445762b81fbe7ff9d92e0ae76f24f25b33bbe6f44ae61eb1040acb20044d3ef9128ed40130795bd4bd3b41eeca",
            "d066ab651981fde48df77f372dc38b9fafdd3befb18b5da3cc3c2eb02f9e3a41d612caad15911273a05f23b9e838faaf",
            "849d698429ef5a1e88798236c3d40e604522a544c8f27a7a2db80663d16cf7caea56de405cb2215a45b2c25566b55ac1",
            "a748a070dfc8a32a469543d019eefb47"));
        let message = br#"eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ"#;
        let key = public_key(&n, &[1, 0, 1], "SHA-256");
        assert_eq!(verify_pkcs1v15(&key, message, &signature), Ok(true));
        assert_eq!(verify_pkcs1v15(&key, b"changed", &signature), Ok(false));
        let wrong_hash = public_key(&n, &[1, 0, 1], "SHA-384");
        assert_eq!(verify_pkcs1v15(&wrong_hash, message, &signature), Ok(false));
    }

    #[test]
    fn key_kind_algorithm_and_malformed_material_fail_distinctly() {
        let algorithm = AlgorithmMetadata {
            name: "RSASSA-PKCS1-v1_5".into(), hash: Some("SHA-256".into()),
            named_curve: None, length: None,
        };
        let private = NativeKey::new(false, algorithm.clone(), vec![KeyUsage::Verify],
            KeyMaterial::Private(vec![1, 2, 3]));
        assert_eq!(verify_pkcs1v15(&private, b"", b"").unwrap_err().name(),
                   "InvalidAccessError");
        let malformed = NativeKey::new(true, algorithm, vec![KeyUsage::Verify],
            KeyMaterial::Public(vec![1, 2, 3]));
        assert_eq!(verify_pkcs1v15(&malformed, b"", b"").unwrap_err().name(),
                   "OperationError");
    }
}
