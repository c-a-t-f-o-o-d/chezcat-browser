// Selected native RSASSA-PKCS1-v1_5 verification from RFC 8017 sections
// 5.2.2, 8.2.2 and 9.2. Certificate verification retains its reviewed
// admission policy and separate public verifier.

use super::{
    encode_native, integer::montgomery::Montgomery, integer::Integer, SigningHash, MAX_BYTES,
};

const INVALID: &str = "Selected RSA signature verification failed.";

/// Verify a selected native signature with an actual canonical public key.
/// The supported finite key range matches selected 1024..4096-bit signing.
pub fn verify_native(
    modulus: &[u8],
    exponent: &[u8],
    hash: SigningHash,
    message: &[u8],
    signature: &[u8],
) -> Result<(), String> {
    if !(128..=MAX_BYTES).contains(&modulus.len())
        || modulus[0] & 0x80 == 0
        || modulus[modulus.len() - 1] & 1 == 0
        || exponent.is_empty()
        || exponent[0] == 0
        || exponent[exponent.len() - 1] & 1 == 0
        || exponent == [1]
        || exponent.len() > modulus.len()
        || (exponent.len() == modulus.len() && exponent >= modulus)
    {
        return Err("Selected RSA public key is invalid or outside the finite bound.".into());
    }
    if signature.len() != modulus.len() || signature >= modulus {
        return Err(INVALID.into());
    }
    let expected = encode_native(hash, message, modulus.len())?;
    let context = Montgomery::new(modulus)?;
    let input = Integer::from_octets(signature)?;
    let public = Integer::from_octets(exponent)?;
    let recovered = context.exponentiate_reduced(&input, &public);
    let mut bytes = [0u8; MAX_BYTES];
    recovered.write_octets(&mut bytes[..modulus.len()])?;
    let mut difference = 0u8;
    for (&actual, &wanted) in bytes[..modulus.len()].iter().zip(expected.as_bytes()) {
        difference |= actual ^ wanted;
    }
    bytes.fill(0);
    if difference != 0 {
        return Err(INVALID.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{verify_native, SigningHash};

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
    fn selected_signatures_match_independent_integer_vectors() {
        let n = hex("d0161db27a30af8c0b9e81cc95436c825b501ce3d0875634fc4eddb62b466631ef29c722e71e5162a452c55b46693c3768cda51f44ea42dd39cafa170f893571ed6eb1e2c58ca19592a6e32266aded1dc10a7427f5d31d746ca58b6a9b671a5a916d0fd170d3c6160748d8a234bbeda98f2b6058926d72ece4b48addd6303377");
        let e = [1, 0, 1];
        let signatures = [
            (SigningHash::Sha1, "4553026902e7365c7467f075ea9ba5efe518ffb59f8f5da9df6d7b4f19da2867629e51c51f95d6ed6d86d7ca2bd6f739a4973749006b3d2094ef4b2b801341b35e154c801505db59f772faf6297e989e2a79dc49ce542dd76d7a08cbd190fdba628dd110fa4d55d427753ab1d17041486556a05ecacdc62c254ebcd736dccf62"),
            (SigningHash::Sha256, "48b9d54e8e42db3fdfb152565c118de9a9837456c17a5e5d01a711b4790d3f5f7f13dc12d28496d6157718a0688e7d288fd485da687f9ff6fe4d9637441380e6782c9c0ed5a3b6a626b875ab8215862c17a230e88c44f61a76a9e99d5c5a6377ba26325d3e63dd65869d01e42a1d73e207b0f3fe63886b81ffb1582b6cf0e610"),
            (SigningHash::Sha384, "25b48bd1cad4a7754ae70e7b6d368b3c60daf2bd1c51f7efaa0c887f21b5a6a81152a1dd877c319c9e2838610a02317439996b21d0e10e6f2fa457f2b95641450d7878ececa4d4db2580dc7e41146d24631135ebdebade83ea2b5f7e47e728c711bc602e3d2619b023aa1914dac1497e72b776a68803830271472d1824220ac3"),
            (SigningHash::Sha512, "38d06255cbba11015e01d324b5d8b4155220c3703facac6b8579bec904bcfc54121a3c2490dac2481fb8f713b873c2c85a08637d3883496c2e03f56f2d1fa83ad166e6949f731689e67c0e6559f701d35ee5206c7e633d45e421d1ffc0cb41e2fc82d1b1f335d2f26683e3ef82080ef241684b106f4fbf793fd46bdea6f98b38"),
        ];
        for (hash, signature_hex) in signatures {
            let signature = hex(signature_hex);
            assert!(verify_native(&n, &e, hash, b"abc", &signature).is_ok());
            assert!(verify_native(&n, &e, hash, b"changed", &signature).is_err());
            let mut changed = signature.clone();
            changed[17] ^= 1;
            assert!(verify_native(&n, &e, hash, b"abc", &changed).is_err());
            assert!(verify_native(&n, &e, hash, b"abc", &signature[1..]).is_err());
            assert!(verify_native(&n, &e, hash, b"abc", &n).is_err());
        }
        assert!(verify_native(
            &n,
            &[0, 1, 0, 1],
            SigningHash::Sha256,
            b"abc",
            &hex(signatures[1].1)
        )
        .is_err());
    }
}
