// RFC 8017 sections 8.1.1 and 5.2.1, selected two-prime RSA-PSS signing.
// Private arithmetic uses the owned bounded Montgomery implementation. Native
// tests and source inspection do not establish a physical timing guarantee.

use super::{integer::montgomery::Montgomery, integer::Integer, SigningHash, MAX_BYTES};
use crate::x509::crypto_der::keyformat::private_key::{RsaPrivateMaterial, RsaPrivateVersion};
use std::sync::atomic::{compiler_fence, Ordering};

pub mod emsa {
    include!("crypto_rsa_emsa_pss.rs");
}

pub struct PssSignature {
    bytes: [u8; MAX_BYTES],
    length: usize,
}

impl PssSignature {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

impl Drop for PssSignature {
    fn drop(&mut self) {
        for byte in &mut self.bytes {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

struct Salt([u8; MAX_BYTES]);

impl Drop for Salt {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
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

/// Produce a fixed-width RSA-PSS signature with an OS-random salt of exactly
/// the requested length. Zero length is an explicit deterministic selection.
pub fn sign_pss_native(
    hash: SigningHash,
    message: &[u8],
    salt_len: usize,
    key: &RsaPrivateMaterial<'_>,
) -> Result<PssSignature, String> {
    validate_key(key)?;
    let modulus_len = key.modulus.len();
    let (_, hash_len) = super::digest(hash, &[])?;
    if salt_len > modulus_len - hash_len - 2 {
        return Err("RSA-PSS salt length exceeds encoded message capacity.".into());
    }
    let mut salt = Salt([0; MAX_BYTES]);
    crate::random::fill(&mut salt.0[..salt_len])?;
    sign_validated_with_salt(hash, message, &salt.0[..salt_len], key)
}

fn sign_with_salt(
    hash: SigningHash,
    message: &[u8],
    salt: &[u8],
    key: &RsaPrivateMaterial<'_>,
) -> Result<PssSignature, String> {
    validate_key(key)?;
    sign_validated_with_salt(hash, message, salt, key)
}

fn validate_key(key: &RsaPrivateMaterial<'_>) -> Result<(), String> {
    if key.version != RsaPrivateVersion::TwoPrime || !key.other_primes.is_empty() {
        return Err("Selected RSA-PSS signer requires a two-prime key.".into());
    }
    let n = key.modulus;
    if !(128..=MAX_BYTES).contains(&n.len()) || n[0] & 0x80 == 0 || n[n.len() - 1] & 1 == 0 {
        return Err("Selected RSA-PSS signer requires an odd 1024..4096-bit modulus.".into());
    }
    if !super::signing::key_shape::two_prime_product_matches(n, key.prime1, key.prime2) {
        return Err("RSA-PSS two-prime material does not multiply to its modulus.".into());
    }
    let e = key.public_exponent;
    let d = key.private_exponent;
    if e.is_empty()
        || e[0] == 0
        || e[e.len() - 1] & 1 == 0
        || e == [1]
        || !less_than(e, n)
        || d.is_empty()
        || d[0] == 0
        || !less_than(d, n)
    {
        return Err("RSA-PSS signing exponent is invalid or outside modulus range.".into());
    }
    if !super::signing::key_shape::crt_relations_match(
        key.prime1,
        key.prime2,
        e,
        d,
        key.exponent1,
        key.exponent2,
        key.coefficient,
    ) {
        return Err("RSA-PSS two-prime CRT fields are inconsistent.".into());
    }
    Ok(())
}

fn sign_validated_with_salt(
    hash: SigningHash,
    message: &[u8],
    salt: &[u8],
    key: &RsaPrivateMaterial<'_>,
) -> Result<PssSignature, String> {
    let n = key.modulus;
    let e = key.public_exponent;
    let d = key.private_exponent;
    let encoded = emsa::encode_pss(hash, message, n.len() * 8, salt)?;
    let context = Montgomery::new(n)?;
    let input = Integer::from_octets(encoded.as_bytes())?;
    let private = Integer::from_octets(d)?;
    let public = Integer::from_octets(e)?;
    let result = context.exponentiate_reduced(&input, &private);
    let checked = context.exponentiate_reduced(&result, &public);
    let mut check_bytes = [0u8; MAX_BYTES];
    checked.write_octets(&mut check_bytes[..n.len()])?;
    let mut difference = 0u8;
    for (&actual, &expected) in check_bytes[..n.len()].iter().zip(encoded.as_bytes()) {
        difference |= actual ^ expected;
    }
    check_bytes.fill(0);
    if difference != 0 {
        return Err("RSA-PSS key did not reproduce the selected encoded message.".into());
    }
    let mut signature = PssSignature {
        bytes: [0; MAX_BYTES],
        length: n.len(),
    };
    result.write_octets(&mut signature.bytes[..n.len()])?;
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
    fn deterministic_salt_matches_independent_pss_and_rsa_arithmetic() {
        let n = hex("d0161db27a30af8c0b9e81cc95436c825b501ce3d0875634fc4eddb62b466631ef29c722e71e5162a452c55b46693c3768cda51f44ea42dd39cafa170f893571ed6eb1e2c58ca19592a6e32266aded1dc10a7427f5d31d746ca58b6a9b671a5a916d0fd170d3c6160748d8a234bbeda98f2b6058926d72ece4b48addd6303377");
        let d = hex("0873bd85105d85e3e45ceddcc77b539effe28329e5c07989f16daaa7c99e346c76d0759c3f5305ef41c972e6c0376a10be1b0c47f6dea514a35251523a795248599f1efd1c7b6f79438aeaf0a7dbe6549ab2ca2dacee8cce2654959cafcc4c8ff2423305f6c682391ba77f38b4a4ff39f5ad8defb0199fc0e43213790b18df61");
        let p = hex("efbf49e0738a399abecda0a0b55a166ee21801cb1cb5c78163fa0fa6f3c14f9b64381df07e1d8689614703dabffccbe64291adde939311b0a39ae9bf9e16c86f");
        let q = hex("de315dfc376a14703f58ecc3f8d2c33568556a6ea0ee3d12154b20dbf22dee7f6f2a0cfb8288c2c283b68b1840133204fdca02c0f6d751078f1881da13c17979");
        let dp = hex("3ea9477cd395f8125af6519a4f6bf95b07daf0750ecef01300777629d3a1ddd5a66f085c380a2d84b0992807bf902a16c7a55dc543daf78fac632bdefa49c81f");
        let dq = hex("5e903c23bfa1d219039ce10776ba9c81fa697fe69d6f47668ed16ea6ad27873d8d1e24705659c629eacca1de2c46ff1ec8b454ffb30e685a0338b6eb0d456661");
        let qi = hex("366d9bb38411b59156c78888d30f28e979f1d50d3b9970221a88c3d8773f7e547168d382ea38f7d5e22757b0d69e77f901e7badc47bc4eaad6c6b34dd4ec3519");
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
        let salt: Vec<u8> = (0..32).collect();
        let expected_encoded = hex("5461d181ca04b8245926d45f0d349a5190e90cb955e6df200175f91abb966d9d6b4de159d029dad206b022b150b8d077472dadf99581d5c8f084ec7bb467798e0fcec86a289081ac20bcc607c23157913de3e71dd0077df758c88aa7c586d0f3fafa6580f36ad92f340631f3a4d18cc67aa34ad64f706021d6f1634d5b020ebc");
        assert_eq!(
            emsa::encode_pss(SigningHash::Sha256, b"abc", 1024, &salt)
                .unwrap()
                .as_bytes(),
            expected_encoded
        );
        let expected_signature = hex("516707fabec6fae0e6973f26fc07e7e1ce951781b38e7b1a8bb4bf37e4d1ba8ca8b6ee203bfe72db5c085c65859104a1d556d24a6e0410f0a37f317f723c221600dfbfb76663cbe1fa36a85016296e910ed7456f19afc98bddc25fac81c47914fff639618cab00ef17f1896194fda78554b153daf9a23651e37798e42da72188");
        assert_eq!(
            sign_with_salt(SigningHash::Sha256, b"abc", &salt, &key)
                .unwrap()
                .as_bytes(),
            expected_signature
        );
        for (hash, expected) in [
            (SigningHash::Sha1, "b6210bc438ac0416d59108047c982badb998dd714ed53f72d221e41f3521a81817e65a99b77bbd1e828a80fdbcf8d70ec18f4a7b202916acdf820111b4b16714155f100d73df32a16f971059d6f58632c97aff2badba107cc8751e1ee08787c0fc54e120646316b1b301867f0372d0e69e4dd81e9bb7c2ac7b4485be7ba852a9"),
            (SigningHash::Sha384, "9b3e4ceb81469ed5982644d38949ab79d63dbb0aa0760c1e37266a711ea99f688f2d5854083a012326e8675bf76b8c8b5edd82ef33de82ab18815de93315e35d4f9aa970d22dc429abac8286b8e9ee84a52c481397a5e81ec834e5ebf441de18c89b52c590a656807ac8710c993f41575a609c6a772814d12eea80a7917c7275"),
            (SigningHash::Sha512, "bf70cbf1e4dd0cdf0b9999aa64fa1c45e65af8626220397ac8898750dfeceb02038fe959c7f0a744a9616752b9bc98da204752fa72c3eb92e74da4f881248f88eab418c3c6fb00e3a505b31990682217a1109c7a16f19fd060873125f611ffebe8eaffdb08969d103eae67d37c6cec1951395b1cabea2a0e7272affe5166ae37"),
        ] {
            assert_eq!(sign_with_salt(hash, b"abc", &salt, &key).unwrap().as_bytes(), hex(expected));
        }
        assert_eq!(
            sign_pss_native(SigningHash::Sha256, b"abc", 32, &key)
                .unwrap()
                .as_bytes()
                .len(),
            128
        );
        assert!(sign_pss_native(SigningHash::Sha256, b"abc", 95, &key).is_err());
    }

    #[test]
    fn malformed_key_and_excess_salt_refuse_without_random_fallback() {
        let key = RsaPrivateMaterial {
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
        assert!(sign_pss_native(SigningHash::Sha256, b"abc", 95, &key).is_err());
        assert_eq!(
            sign_pss_native(SigningHash::Sha256, b"abc", 32, &key)
                .err()
                .unwrap(),
            "RSA-PSS two-prime material does not multiply to its modulus."
        );
    }
}
