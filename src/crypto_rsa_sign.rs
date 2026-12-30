// Selected two-prime RSASSA-PKCS1-v1_5 signing (RFC 8017 sections 8.2.1,
// 5.2.1). This is an original native producer, separate from the reviewed
// public verifier. Native tests do not establish a physical timing guarantee.

use super::{Hash, MAX_BYTES, SigningHash, encode_native, integer::Integer, integer::montgomery::Montgomery};
use crate::x509::crypto_der::keyformat::private_key::{RsaPrivateMaterial, RsaPrivateVersion};
use std::sync::atomic::{Ordering, compiler_fence};

pub mod key_shape {
    include!("crypto_rsa_key_shape.rs");
}

/// The signature owns its exact modulus-width octets and clears them on drop.
pub struct Signature {
    bytes: [u8; MAX_BYTES],
    length: usize,
}

impl Signature {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn clear(&mut self) {
        for byte in &mut self.bytes {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

impl Drop for Signature {
    fn drop(&mut self) {
        self.clear();
    }
}

fn less_than(left: &[u8], right: &[u8]) -> bool {
    let left = left
        .iter()
        .position(|&byte| byte != 0)
        .map_or(&[][..], |at| &left[at..]);
    let right = right
        .iter()
        .position(|&byte| byte != 0)
        .map_or(&[][..], |at| &right[at..]);
    left.len() < right.len() || (left.len() == right.len() && left < right)
}

/// Sign with a canonical decoded PKCS#1 two-prime key. This checks finite
/// public shape, declared CRT relations and the actual message's RSA round
/// trip, but does not certify primality or physical timing behavior.
pub fn sign(hash: Hash, message: &[u8], key: &RsaPrivateMaterial<'_>) -> Result<Signature, String> {
    sign_native(hash.into(), message, key)
}

/// The native signing choice also supports SHA-1 compatibility. Certificate
/// verification retains its separate, reviewed hash admission policy.
pub fn sign_native(
    hash: SigningHash, message: &[u8], key: &RsaPrivateMaterial<'_>,
) -> Result<Signature, String> {
    if key.version != RsaPrivateVersion::TwoPrime || !key.other_primes.is_empty() {
        return Err("Selected RSA signer requires a two-prime key.".into());
    }
    let modulus = key.modulus;
    if !(128..=MAX_BYTES).contains(&modulus.len())
        || modulus[0] & 0x80 == 0
        || modulus[modulus.len() - 1] & 1 == 0
    {
        return Err("Selected RSA signer requires an odd 1024..4096-bit modulus.".into());
    }
    if !key_shape::two_prime_product_matches(modulus, key.prime1, key.prime2) {
        return Err("RSA two-prime material does not multiply to its modulus.".into());
    }
    let e = key.public_exponent;
    let d = key.private_exponent;
    if e.is_empty()
        || e[0] == 0
        || e[e.len() - 1] & 1 == 0
        || e == [1]
        || !less_than(e, modulus)
        || d.is_empty()
        || d[0] == 0
        || !less_than(d, modulus)
    {
        return Err("RSA signing exponent is invalid or outside modulus range.".into());
    }
    if !key_shape::crt_relations_match(
        key.prime1, key.prime2, e, d, key.exponent1, key.exponent2, key.coefficient,
    ) {
        return Err("RSA two-prime CRT fields are inconsistent.".into());
    }
    let representative = encode_native(hash, message, modulus.len())?;
    let context = Montgomery::new(modulus)?;
    let input = Integer::from_octets(representative.as_bytes())?;
    let private = Integer::from_octets(d)?;
    let public = Integer::from_octets(e)?;
    let result = context.exponentiate_reduced(&input, &private);
    // Reject inconsistent key material before releasing the signature.
    let checked = context.exponentiate_reduced(&result, &public);
    let mut check_bytes = [0u8; MAX_BYTES];
    checked.write_octets(&mut check_bytes[..modulus.len()])?;
    let mut difference = 0u8;
    for (&actual, &expected) in check_bytes[..modulus.len()]
        .iter()
        .zip(representative.as_bytes())
    {
        difference |= actual ^ expected;
    }
    check_bytes.fill(0);
    if difference != 0 {
        return Err("RSA key did not reproduce the selected message representative.".into());
    }
    let mut signature = Signature {
        bytes: [0; MAX_BYTES],
        length: modulus.len(),
    };
    result.write_octets(&mut signature.bytes[..modulus.len()])?;
    Ok(signature)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(input: &str) -> Vec<u8> {
        input
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| {
                let digit = |byte: u8| (byte as char).to_digit(16).unwrap() as u8;
                digit(pair[0]) * 16 + digit(pair[1])
            })
            .collect()
    }

    #[test]
    fn generated_two_prime_key_matches_independent_selected_signatures() {
        // Deterministic 1024-bit test key and signature were generated with
        // integer arithmetic in a separate stdlib test script, not borrowed
        // from a crypto implementation. It is test material, never a secret.
        let n = hex(
            "d0161db27a30af8c0b9e81cc95436c825b501ce3d0875634fc4eddb62b466631ef29c722e71e5162a452c55b46693c3768cda51f44ea42dd39cafa170f893571ed6eb1e2c58ca19592a6e32266aded1dc10a7427f5d31d746ca58b6a9b671a5a916d0fd170d3c6160748d8a234bbeda98f2b6058926d72ece4b48addd6303377",
        );
        let d = hex(
            "0873bd85105d85e3e45ceddcc77b539effe28329e5c07989f16daaa7c99e346c76d0759c3f5305ef41c972e6c0376a10be1b0c47f6dea514a35251523a795248599f1efd1c7b6f79438aeaf0a7dbe6549ab2ca2dacee8cce2654959cafcc4c8ff2423305f6c682391ba77f38b4a4ff39f5ad8defb0199fc0e43213790b18df61",
        );
        let p = hex(
            "efbf49e0738a399abecda0a0b55a166ee21801cb1cb5c78163fa0fa6f3c14f9b64381df07e1d8689614703dabffccbe64291adde939311b0a39ae9bf9e16c86f",
        );
        let q = hex(
            "de315dfc376a14703f58ecc3f8d2c33568556a6ea0ee3d12154b20dbf22dee7f6f2a0cfb8288c2c283b68b1840133204fdca02c0f6d751078f1881da13c17979",
        );
        let dp = hex(
            "3ea9477cd395f8125af6519a4f6bf95b07daf0750ecef01300777629d3a1ddd5a66f085c380a2d84b0992807bf902a16c7a55dc543daf78fac632bdefa49c81f",
        );
        let dq = hex(
            "5e903c23bfa1d219039ce10776ba9c81fa697fe69d6f47668ed16ea6ad27873d8d1e24705659c629eacca1de2c46ff1ec8b454ffb30e685a0338b6eb0d456661",
        );
        let qi = hex(
            "366d9bb38411b59156c78888d30f28e979f1d50d3b9970221a88c3d8773f7e547168d382ea38f7d5e22757b0d69e77f901e7badc47bc4eaad6c6b34dd4ec3519",
        );
        let key = RsaPrivateMaterial {
            version: RsaPrivateVersion::TwoPrime,
            modulus: &n,
            public_exponent: &[1, 0, 1],
            private_exponent: &d,
            prime1: &p,
            prime2: &q,
            exponent1: &dp,
            exponent2: &dq,
            coefficient: &qi,
            other_primes: Vec::new(),
        };
        assert!(key_shape::two_prime_product_matches(&n, &p, &q));
        let mut wrong_p = p.clone();
        wrong_p[63] ^= 2;
        let wrong_key = RsaPrivateMaterial {
            prime1: &wrong_p,
            ..key
        };
        assert!(sign(Hash::Sha256, b"abc", &wrong_key).is_err());
        let mut key = RsaPrivateMaterial {
            prime1: &p,
            ..wrong_key
        };
        assert!(key_shape::crt_relations_match(&p, &q, &[1, 0, 1], &d, &dp, &dq, &qi));
        let mut wrong_dp = dp.clone();
        wrong_dp[0] ^= 1;
        key.exponent1 = &wrong_dp;
        assert!(sign(Hash::Sha256, b"abc", &key).is_err());
        key.exponent1 = &dp;
        let mut wrong_dq = dq.clone();
        wrong_dq[0] ^= 1;
        key.exponent2 = &wrong_dq;
        assert!(sign(Hash::Sha256, b"abc", &key).is_err());
        key.exponent2 = &dq;
        let mut wrong_qi = qi.clone();
        wrong_qi[0] ^= 1;
        key.coefficient = &wrong_qi;
        assert!(sign(Hash::Sha256, b"abc", &key).is_err());
        key.coefficient = &qi;
        let expected = hex(
            "48b9d54e8e42db3fdfb152565c118de9a9837456c17a5e5d01a711b4790d3f5f7f13dc12d28496d6157718a0688e7d288fd485da687f9ff6fe4d9637441380e6782c9c0ed5a3b6a626b875ab8215862c17a230e88c44f61a76a9e99d5c5a6377ba26325d3e63dd65869d01e42a1d73e207b0f3fe63886b81ffb1582b6cf0e610",
        );
        let mut signature = sign(Hash::Sha256, b"abc", &key).unwrap();
        assert_eq!(signature.as_bytes(), expected);
        signature.clear();
        assert!(signature.as_bytes().iter().all(|&byte| byte == 0));
        let sha384 = hex(
            "25b48bd1cad4a7754ae70e7b6d368b3c60daf2bd1c51f7efaa0c887f21b5a6a81152a1dd877c319c9e2838610a02317439996b21d0e10e6f2fa457f2b95641450d7878ececa4d4db2580dc7e41146d24631135ebdebade83ea2b5f7e47e728c711bc602e3d2619b023aa1914dac1497e72b776a68803830271472d1824220ac3",
        );
        assert_eq!(sign(Hash::Sha384, b"abc", &key).unwrap().as_bytes(), sha384);
        let sha512 = hex(
            "38d06255cbba11015e01d324b5d8b4155220c3703facac6b8579bec904bcfc54121a3c2490dac2481fb8f713b873c2c85a08637d3883496c2e03f56f2d1fa83ad166e6949f731689e67c0e6559f701d35ee5206c7e633d45e421d1ffc0cb41e2fc82d1b1f335d2f26683e3ef82080ef241684b106f4fbf793fd46bdea6f98b38",
        );
        assert_eq!(sign(Hash::Sha512, b"abc", &key).unwrap().as_bytes(), sha512);
        // Independent stdlib SHA-1 and integer exponentiation using this test
        // key, with the RFC 8017 compatibility DigestInfo prefix.
        let sha1 = hex(
            "4553026902e7365c7467f075ea9ba5efe518ffb59f8f5da9df6d7b4f19da2867629e51c51f95d6ed6d86d7ca2bd6f739a4973749006b3d2094ef4b2b801341b35e154c801505db59f772faf6297e989e2a79dc49ce542dd76d7a08cbd190fdba628dd110fa4d55d427753ab1d17041486556a05ecacdc62c254ebcd736dccf62",
        );
        assert_eq!(sign_native(SigningHash::Sha1, b"abc", &key).unwrap().as_bytes(), sha1);
        assert_eq!(sign_native(SigningHash::Sha256, b"abc", &key).unwrap().as_bytes(), expected);
    }

    #[test]
    fn selected_signer_refuses_unvalidated_shapes() {
        let mut key = RsaPrivateMaterial {
            version: RsaPrivateVersion::TwoPrime,
            modulus: &[0xff; 128],
            public_exponent: &[1, 0, 1],
            private_exponent: &[3],
            prime1: &[3],
            prime2: &[5],
            exponent1: &[1],
            exponent2: &[1],
            coefficient: &[2],
            other_primes: Vec::new(),
        };
        assert!(sign(Hash::Sha256, b"abc", &key).is_err());
        key.modulus = &[3];
        assert!(sign(Hash::Sha256, b"abc", &key).is_err());
        key.modulus = &[0xff; 128];
        key.public_exponent = &[2];
        assert!(sign(Hash::Sha256, b"abc", &key).is_err());
        key.public_exponent = &[1, 0, 1];
        key.private_exponent = key.modulus;
        assert!(sign(Hash::Sha256, b"abc", &key).is_err());
        key.version = RsaPrivateVersion::MultiPrime;
        assert!(sign(Hash::Sha256, b"abc", &key).is_err());
    }
}
