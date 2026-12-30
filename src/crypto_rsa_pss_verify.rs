// RFC 8017 sections 5.2.2, 8.1.2 and 9.1.2: selected native RSA-PSS
// public verification with the caller's exact salt length and same-hash MGF1.
// Certificate signature admission remains in its separate reviewed module.

use super::{digest, integer::montgomery::Montgomery, integer::Integer, SigningHash, MAX_BYTES};

const INVALID: &str = "Selected RSA-PSS signature verification failed.";

/// Verify a selected native RSA-PSS signature using an actual canonical
/// 1024..4096-bit public key. The salt length is never inferred from the data.
pub fn verify_pss_native(
    modulus: &[u8], exponent: &[u8], hash: SigningHash,
    salt_len: usize, message: &[u8], signature: &[u8],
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
    let modulus_bits = modulus.len() * 8;
    let em_bits = modulus_bits - 1;
    let em_len = em_bits.div_ceil(8);
    let (_, hash_len) = digest(hash, b"")?;
    let db_len = em_len
        .checked_sub(hash_len + 1)
        .ok_or("RSA-PSS modulus is too short for selected hash.")?;
    if salt_len > db_len.saturating_sub(1) {
        return Err("RSA-PSS salt length exceeds encoded message capacity.".into());
    }

    let context = Montgomery::new(modulus)?;
    let input = Integer::from_octets(signature)?;
    let public = Integer::from_octets(exponent)?;
    let recovered = context.exponentiate_reduced(&input, &public);
    let mut encoded = [0u8; MAX_BYTES];
    recovered.write_octets(&mut encoded[..modulus.len()])?;
    let leading = modulus.len() - em_len;
    let mut difference = encoded[..leading].iter().fold(0u8, |v, &b| v | b);
    let em = &encoded[leading..modulus.len()];
    let high_mask = 0xffu8 >> (8 * em_len - em_bits);
    difference |= em[em_len - 1] ^ 0xbc;
    difference |= em[0] & !high_mask;
    let h = &em[db_len..db_len + hash_len];
    let mut db = [0u8; MAX_BYTES];
    db[..db_len].copy_from_slice(&em[..db_len]);
    let mut input = [0u8; 68];
    input[..hash_len].copy_from_slice(h);
    for (counter, chunk) in db[..db_len].chunks_mut(hash_len).enumerate() {
        input[hash_len..hash_len + 4].copy_from_slice(&(counter as u32).to_be_bytes());
        let (mask, length) = digest(hash, &input[..hash_len + 4])?;
        debug_assert_eq!(length, hash_len);
        for (byte, mask_byte) in chunk.iter_mut().zip(&mask[..hash_len]) {
            *byte ^= *mask_byte;
        }
    }
    db[0] &= high_mask;
    let separator = db_len - salt_len - 1;
    difference |= db[..separator].iter().fold(0u8, |v, &b| v | b);
    difference |= db[separator] ^ 1;
    let (message_hash, length) = digest(hash, message)?;
    debug_assert_eq!(length, hash_len);
    let mut preimage = [0u8; 8 + 64 + MAX_BYTES];
    preimage[8..8 + hash_len].copy_from_slice(&message_hash[..hash_len]);
    preimage[8 + hash_len..8 + hash_len + salt_len]
        .copy_from_slice(&db[separator + 1..db_len]);
    let (calculated, length) = digest(hash, &preimage[..8 + hash_len + salt_len])?;
    debug_assert_eq!(length, hash_len);
    for (&actual, &wanted) in calculated[..hash_len].iter().zip(h) {
        difference |= actual ^ wanted;
    }
    preimage.fill(0);
    db.fill(0);
    input.fill(0);
    encoded.fill(0);
    if difference != 0 { return Err(INVALID.into()); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{verify_pss_native, SigningHash};

    fn hex(input: &str) -> Vec<u8> {
        input.as_bytes().chunks_exact(2).map(|pair| {
            let digit = |byte: u8| (byte as char).to_digit(16).unwrap() as u8;
            digit(pair[0]) * 16 + digit(pair[1])
        }).collect()
    }

    #[test]
    fn independent_pss_integer_vectors_and_rejections() {
        let n = hex("d0161db27a30af8c0b9e81cc95436c825b501ce3d0875634fc4eddb62b466631ef29c722e71e5162a452c55b46693c3768cda51f44ea42dd39cafa170f893571ed6eb1e2c58ca19592a6e32266aded1dc10a7427f5d31d746ca58b6a9b671a5a916d0fd170d3c6160748d8a234bbeda98f2b6058926d72ece4b48addd6303377");
        let e = [1, 0, 1];
        let vectors = [
            (SigningHash::Sha1, "b6210bc438ac0416d59108047c982badb998dd714ed53f72d221e41f3521a81817e65a99b77bbd1e828a80fdbcf8d70ec18f4a7b202916acdf820111b4b16714155f100d73df32a16f971059d6f58632c97aff2badba107cc8751e1ee08787c0fc54e120646316b1b301867f0372d0e69e4dd81e9bb7c2ac7b4485be7ba852a9"),
            (SigningHash::Sha256, "516707fabec6fae0e6973f26fc07e7e1ce951781b38e7b1a8bb4bf37e4d1ba8ca8b6ee203bfe72db5c085c65859104a1d556d24a6e0410f0a37f317f723c221600dfbfb76663cbe1fa36a85016296e910ed7456f19afc98bddc25fac81c47914fff639618cab00ef17f1896194fda78554b153daf9a23651e37798e42da72188"),
            (SigningHash::Sha384, "9b3e4ceb81469ed5982644d38949ab79d63dbb0aa0760c1e37266a711ea99f688f2d5854083a012326e8675bf76b8c8b5edd82ef33de82ab18815de93315e35d4f9aa970d22dc429abac8286b8e9ee84a52c481397a5e81ec834e5ebf441de18c89b52c590a656807ac8710c993f41575a609c6a772814d12eea80a7917c7275"),
            (SigningHash::Sha512, "bf70cbf1e4dd0cdf0b9999aa64fa1c45e65af8626220397ac8898750dfeceb02038fe959c7f0a744a9616752b9bc98da204752fa72c3eb92e74da4f881248f88eab418c3c6fb00e3a505b31990682217a1109c7a16f19fd060873125f611ffebe8eaffdb08969d103eae67d37c6cec1951395b1cabea2a0e7272affe5166ae37"),
        ];
        for (hash, signature_hex) in vectors {
            let signature = hex(signature_hex);
            assert!(verify_pss_native(&n, &e, hash, 32, b"abc", &signature).is_ok());
            assert!(verify_pss_native(&n, &e, hash, 31, b"abc", &signature).is_err());
            assert!(verify_pss_native(&n, &e, hash, 32, b"changed", &signature).is_err());
            assert!(verify_pss_native(&n, &e, hash, 32, b"abc", &signature[1..]).is_err());
            assert!(verify_pss_native(&n, &e, hash, 32, b"abc", &n).is_err());
            let mut changed = signature.clone();
            changed[17] ^= 1;
            assert!(verify_pss_native(&n, &e, hash, 32, b"abc", &changed).is_err());
        }
        assert!(verify_pss_native(&n, &[0, 1, 0, 1], SigningHash::Sha256, 32, b"abc", &hex(vectors[1].1)).is_err());
        assert!(verify_pss_native(&n, &e, SigningHash::Sha256, 128, b"abc", &hex(vectors[1].1)).is_err());
    }
}
