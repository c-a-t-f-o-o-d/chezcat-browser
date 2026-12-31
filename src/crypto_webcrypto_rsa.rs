//! Native RSA public operations with opaque CryptoKey authority.
//! The browser binding owns WebIDL conversion, usage checks, promises and realms.

use super::{KeyType, NativeKey};
use crate::crypto_rsa::{self, Hash};
use crate::x509::crypto_der::keyformat::decode_rsa_spki;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum VerifyError {
    InvalidAccess,
    Operation(String),
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum EncryptError {
    InvalidAccess,
    Operation(String),
}

impl EncryptError {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::InvalidAccess => "InvalidAccessError",
            Self::Operation(_) => "OperationError",
        }
    }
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

pub(crate) fn verify_pss(
    key: &NativeKey,
    message: &[u8],
    signature: &[u8],
    salt_length: u32,
) -> Result<bool, VerifyError> {
    if key.key_type != KeyType::Public || key.algorithm.name != "RSA-PSS" {
        return Err(VerifyError::InvalidAccess);
    }
    let hash = native_hash(key.algorithm.hash.as_deref().ok_or_else(||
        VerifyError::Operation("Missing native RSA-PSS hash.".into()))?)?;
    key.with_material(|material| {
        let public = decode_rsa_spki(material).map_err(VerifyError::Operation)?;
        crypto_rsa::validate_key(public.modulus, public.exponent)
            .map_err(VerifyError::Operation)?;
        match crypto_rsa::verify_pss(public.modulus, public.exponent, hash,
            salt_length as usize, message, signature) {
            Ok(()) => Ok(true),
            Err(reason) if reason == "RSA signature verification failed." => Ok(false),
            Err(reason) => Err(VerifyError::Operation(reason)),
        }
    })
}

pub(crate) fn encrypt_oaep(
    key: &NativeKey, label: &[u8], message: &[u8],
) -> Result<Vec<u8>, EncryptError> {
    if key.key_type != KeyType::Public || key.algorithm.name != "RSA-OAEP" {
        return Err(EncryptError::InvalidAccess);
    }
    let hash = native_hash(key.algorithm.hash.as_deref().ok_or_else(||
        EncryptError::Operation("Missing native RSA-OAEP hash.".into()))?)
        .map_err(|error| match error {
            VerifyError::Operation(reason) => EncryptError::Operation(reason),
            VerifyError::InvalidAccess => EncryptError::InvalidAccess,
        })?;
    key.with_material(|material| {
        let public = decode_rsa_spki(material).map_err(EncryptError::Operation)?;
        crypto_rsa::validate_key(public.modulus, public.exponent)
            .map_err(EncryptError::Operation)?;
        crypto_rsa::encrypt_oaep(public.modulus, public.exponent, hash, label, message)
            .map_err(EncryptError::Operation)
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

    // RFC 9421 B.2.1 provides this public RSA-PSS SHA-512 signature.
    #[test]
    fn published_pss_vector_uses_exact_salt_length_and_native_hash() {
        let n = hex(concat!(
            "af8b669b7af6d1677f3dbaaf3f5b36f9012dbe9b91695f18ab8d208d447ccb6463c5ae9da46d865c76cf7ef32cf1cb7e",
            "2e1d461f8e71dbc470dd1cb9de69bea005e3c90f3a3a70e467937c9586e0803e0edf0e8cea902f2e4864f79027753ae2",
            "7db2053cd53c3cf30eececab1401ea803b339e33c59933ad08470dd99d45a5681c870b982cf2fe5a892a96d775d67aaa",
            "ce2f9b27d72f48a00361d50000de5652dcdda62cba2db4e04b13fba1c894e139f483923a683649ec0f0bce8d0a4b2658",
            "a00e3ce66a9c3b419501d570f65ab868e4fdbfa77e9dbe1b9cd91056494b4377d502f266fb17433a9f4b08d08de3c576",
            "a670ce90557af94f67579a3273a5c8db"));
        let signature = hex(concat!(
            "776a664ef99b9dc0f7c509bc13d655dbcdbc0634161a08b001ac396c092089b528a5e98b25c583cbf9646db1c0bdee1c",
            "440b71df522aefce94ee2b7efb0806c5bb51c5ff14771ef3159b1c9335da24c900ec2846e76792905c7290978daacad6",
            "1f94bea31345943e1dcd5bb07bc0e14d28daf31c5b47f67670e19d09bcd1ef6ae0156873c7656306a273b0f2cc2102a1",
            "3b80c67b35de8615b0139e98084f8ee9cd26299b1fc55ae8814bc0e0710b8d5296980bed97a5270a1f23633b951b9592",
            "6ff40454f9cfe5399c0272c7d60facfbebfa778b3c9b4802c357d5e7f4884cbabd9a1868f0adfeec43d84d4f085356cb",
            "85dc4ee4dcadf02f2cb229d0f7c5f0f5"));
        let message = br#""@signature-params": ();created=1618884473;keyid="test-key-rsa-pss";nonce="b3k2pp5k7z-50gnwp.yemd""#;
        let key = NativeKey::new(true, AlgorithmMetadata {
            name: "RSA-PSS".into(), hash: Some("SHA-512".into()),
            named_curve: None, length: Some(2048),
        }, vec![KeyUsage::Verify], KeyMaterial::Public(
            encode_rsa_spki(&n, &[1, 0, 1]).unwrap()));
        assert_eq!(verify_pss(&key, message, &signature, 64), Ok(true));
        assert_eq!(verify_pss(&key, message, &signature, 63), Ok(false));
        assert_eq!(verify_pss(&key, b"changed", &signature, 64), Ok(false));
        assert_eq!(verify_pss(&key, message, &signature, u32::MAX)
            .unwrap_err().name(), "OperationError");
        let mut view = key.algorithm_view();
        view.hash = Some("SHA-256".into());
        assert_eq!(verify_pss(&key, message, &signature, 64), Ok(true));
        let wrong_hash = NativeKey::new(true, AlgorithmMetadata {
            name: "RSA-PSS".into(), hash: Some("SHA-256".into()),
            named_curve: None, length: Some(2048),
        }, vec![KeyUsage::Verify], KeyMaterial::Public(
            encode_rsa_spki(&n, &[1, 0, 1]).unwrap()));
        assert_eq!(verify_pss(&wrong_hash, message, &signature, 64), Ok(false));
        let private = NativeKey::new(false, AlgorithmMetadata {
            name: "RSA-PSS".into(), hash: Some("SHA-512".into()),
            named_curve: None, length: Some(2048),
        }, vec![KeyUsage::Sign], KeyMaterial::Private(vec![1]));
        assert_eq!(verify_pss(&private, message, &signature, 64)
            .unwrap_err().name(), "InvalidAccessError");
    }

    #[test]
    fn oaep_public_key_uses_os_seed_and_captured_label() {
        let mut n = [0x81u8; 256];
        n[255] = 0x83;
        let key = NativeKey::new(true, AlgorithmMetadata {
            name: "RSA-OAEP".into(), hash: Some("SHA-256".into()),
            named_curve: None, length: Some(2048),
        }, vec![KeyUsage::Encrypt], KeyMaterial::Public(
            encode_rsa_spki(&n, &[1, 0, 1]).unwrap()));
        let first = encrypt_oaep(&key, b"captured label", b"message").unwrap();
        let second = encrypt_oaep(&key, b"captured label", b"message").unwrap();
        assert_eq!(first.len(), 256);
        assert_eq!(second.len(), 256);
        assert_ne!(first, second);
        assert_eq!(encrypt_oaep(&key, b"", &[0; 191]).unwrap_err().name(),
                   "OperationError");
        let private = NativeKey::new(false, key.algorithm_view(), vec![KeyUsage::Decrypt],
            KeyMaterial::Private(vec![1]));
        assert_eq!(encrypt_oaep(&private, b"", b"message").unwrap_err().name(),
                   "InvalidAccessError");
        let malformed = NativeKey::new(true, key.algorithm_view(), vec![KeyUsage::Encrypt],
            KeyMaterial::Public(vec![1, 2, 3]));
        assert_eq!(encrypt_oaep(&malformed, b"", b"message").unwrap_err().name(),
                   "OperationError");
        let wrong_hash = NativeKey::new(true, AlgorithmMetadata {
            name: "RSA-OAEP".into(), hash: Some("SHA-1".into()),
            named_curve: None, length: Some(2048),
        }, vec![KeyUsage::Encrypt], KeyMaterial::Public(
            encode_rsa_spki(&n, &[1, 0, 1]).unwrap()));
        assert_eq!(encrypt_oaep(&wrong_hash, b"", b"message").unwrap_err().name(),
                   "OperationError");
    }
}
