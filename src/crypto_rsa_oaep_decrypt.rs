// RFC 8017 section 7.1.2, selected RSAES-OAEP decryption. All public
// decryption refusals use one error. Native tests do not prove physical timing.

use super::{digest, integer::montgomery::Montgomery, integer::Integer, SigningHash, MAX_BYTES};
use crate::x509::crypto_der::keyformat::private_key::{RsaPrivateMaterial, RsaPrivateVersion};
use std::sync::atomic::{compiler_fence, Ordering};

const INVALID: &str = "Selected RSA-OAEP decryption failed.";

struct Sensitive([u8; MAX_BYTES]);

impl Drop for Sensitive {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

pub struct OaepPlaintext {
    bytes: [u8; MAX_BYTES],
    length: usize,
}

impl OaepPlaintext {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

impl Drop for OaepPlaintext {
    fn drop(&mut self) {
        for byte in &mut self.bytes {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

fn less_than(left: &[u8], right: &[u8]) -> bool {
    let left = left.iter().position(|&byte| byte != 0).map_or(&[][..], |at| &left[at..]);
    let right = right.iter().position(|&byte| byte != 0).map_or(&[][..], |at| &right[at..]);
    left.len() < right.len() || (left.len() == right.len() && left < right)
}

fn valid_key(key: &RsaPrivateMaterial<'_>) -> bool {
    if key.version != RsaPrivateVersion::TwoPrime || !key.other_primes.is_empty() {
        return false;
    }
    let n = key.modulus;
    if !(128..=MAX_BYTES).contains(&n.len()) || n[0] & 0x80 == 0 || n[n.len() - 1] & 1 == 0 {
        return false;
    }
    if !super::signing::key_shape::two_prime_product_matches(n, key.prime1, key.prime2) {
        return false;
    }
    let e = key.public_exponent;
    let d = key.private_exponent;
    if e.is_empty() || e[0] == 0 || e[e.len() - 1] & 1 == 0 || e == [1]
        || !less_than(e, n) || d.is_empty() || d[0] == 0 || !less_than(d, n)
    {
        return false;
    }
    super::signing::key_shape::crt_relations_match(
        key.prime1, key.prime2, e, d, key.exponent1, key.exponent2, key.coefficient,
    )
}

fn xor_mgf1(hash: SigningHash, seed: &[u8], output: &mut [u8]) -> Result<(), String> {
    if seed.len() > MAX_BYTES - 4 || output.len() > MAX_BYTES {
        return Err(INVALID.into());
    }
    let (_, hash_len) = digest(hash, &[]).map_err(|_| INVALID)?;
    let mut input = Sensitive([0; MAX_BYTES]);
    input.0[..seed.len()].copy_from_slice(seed);
    for (counter, chunk) in output.chunks_mut(hash_len).enumerate() {
        let counter = u32::try_from(counter).map_err(|_| INVALID)?;
        input.0[seed.len()..seed.len() + 4].copy_from_slice(&counter.to_be_bytes());
        let (mut block, length) = digest(hash, &input.0[..seed.len() + 4]).map_err(|_| INVALID)?;
        debug_assert_eq!(length, hash_len);
        for (byte, mask) in chunk.iter_mut().zip(&block[..hash_len]) {
            *byte ^= *mask;
        }
        block.fill(0);
    }
    Ok(())
}

/// Decrypt a modulus-width OAEP ciphertext with an actual selected two-prime
/// private key. The caller label is hashed exactly as supplied; an absent
/// label is an empty slice. Plaintext is returned only after every check.
pub fn decrypt_oaep_native(
    hash: SigningHash,
    ciphertext: &[u8],
    label: &[u8],
    key: &RsaPrivateMaterial<'_>,
) -> Result<OaepPlaintext, String> {
    if !valid_key(key) {
        return Err(INVALID.into());
    }
    let n = key.modulus;
    let e = key.public_exponent;
    let d = key.private_exponent;
    let (label_hash, hash_len) = digest(hash, label).map_err(|_| INVALID)?;
    let db_len = n.len().checked_sub(hash_len + 1).ok_or(INVALID)?;
    if n.len() < 2 * hash_len + 2 || ciphertext.len() != n.len() || ciphertext >= n {
        return Err(INVALID.into());
    }
    let context = Montgomery::new(n).map_err(|_| INVALID)?;
    let input = Integer::from_octets(ciphertext).map_err(|_| INVALID)?;
    let private = Integer::from_octets(d).map_err(|_| INVALID)?;
    let public = Integer::from_octets(e).map_err(|_| INVALID)?;
    let recovered = context.exponentiate_reduced(&input, &private);
    let checked = context.exponentiate_reduced(&recovered, &public);
    let mut check = Sensitive([0; MAX_BYTES]);
    checked.write_octets(&mut check.0[..n.len()]).map_err(|_| INVALID)?;
    let mut bad = 0u8;
    for (&actual, &expected) in check.0[..n.len()].iter().zip(ciphertext) {
        bad |= actual ^ expected;
    }
    let mut encoded = Sensitive([0; MAX_BYTES]);
    recovered.write_octets(&mut encoded.0[..n.len()]).map_err(|_| INVALID)?;
    bad |= encoded.0[0];
    let mut seed = Sensitive([0; MAX_BYTES]);
    seed.0[..hash_len].copy_from_slice(&encoded.0[1..1 + hash_len]);
    xor_mgf1(hash, &encoded.0[1 + hash_len..n.len()], &mut seed.0[..hash_len])?;
    let mut db = Sensitive([0; MAX_BYTES]);
    db.0[..db_len].copy_from_slice(&encoded.0[1 + hash_len..n.len()]);
    xor_mgf1(hash, &seed.0[..hash_len], &mut db.0[..db_len])?;
    for (&actual, &expected) in db.0[..hash_len].iter().zip(&label_hash[..hash_len]) {
        bad |= actual ^ expected;
    }
    let mut separator = db_len;
    let mut seen = 0u8;
    for (index, &byte) in db.0[hash_len..db_len].iter().enumerate() {
        let zero = u8::from(byte == 0);
        let one = u8::from(byte == 1);
        bad |= (1 - seen) & (1 - zero) & (1 - one);
        let choose = usize::from((1 - seen) & one);
        let mask = 0usize.wrapping_sub(choose);
        separator = (separator & !mask) | ((hash_len + index + 1) & mask);
        seen |= one;
    }
    bad |= 1 - seen;
    if bad != 0 {
        return Err(INVALID.into());
    }
    let length = db_len - separator;
    let mut plaintext = OaepPlaintext { bytes: [0; MAX_BYTES], length };
    plaintext.bytes[..length].copy_from_slice(&db.0[separator..db_len]);
    Ok(plaintext)
}

#[cfg(test)]
mod tests {
    use super::{decrypt_oaep_native, RsaPrivateMaterial, RsaPrivateVersion, SigningHash, INVALID};
    use super::super::oaep_encryption::encrypt_oaep_native;

    fn hex(input: &str) -> Vec<u8> {
        input.as_bytes().chunks_exact(2).map(|pair| {
            let digit = |byte: u8| (byte as char).to_digit(16).unwrap() as u8;
            digit(pair[0]) * 16 + digit(pair[1])
        }).collect()
    }

    // Independent test-only 2048-bit probable-prime product and OAEP values.
    // The Python stdlib's hashlib and integer pow produced the ciphertexts.
    #[test]
    fn independent_ciphertexts_and_refusals() {
        let n = hex("988258874c45e1c476e4411d50dacdeae9eb727578c3690386ab3af811c34821824a51b65e7595dc9517d2d0ae67687fdc2ec703de8b55248fdde1cccc5cfbe21a3c015f0e969238c70e0e97857a9b3af29a08426259c5678a542ea5aff9db48e8caa50dec3d8ccce7c1f8f3310adde541b0dee325f8a5d8811d202e9272af1ce80f3b640016ed362809d933edd0c61b347356488bf8f9da56cfe0dbd7c00e60c2625f0dde7fbb6a2673a1f781ea0462507e700e0f2a24af6db50677dec3a45536fbbe7b0ec03cd5ad4b479f12c1e7bd1f3c47ba18ea71be9f788c2edb4d2ae68f4c39c291ab7bea877bd991a3ff0cdf209c09faf2bf3f30546ffd29a1baa931");
        let d = hex("5cffbf3462128b25deca39dac29f6aca4172ce0d4c62fcfaa5786d3130c3c08c8e82fb691618e615e8e4ea2d4eecc8109018064c19bd256272487f94ff5a044f50681efdf44b6547323b2432c9b6864a5ffe05e3554e20ce8ecfded232894e6b1b69d754b226a6619d41efa97cd27f9579857da54e565debb4702a5bbbfa2b45a18882aa2d6d2dce4c2e28730709ddeac3e5f68545cacd4f17f34bb2ed2df455dff49e69d6887f3f961778c6ff51004eb8c07518c9731cd5d767581453ae29590b9076750babe379800b165674c0e8255503bfa075b74509f7c7e291411b781713fbf858ded3b485e12effac912ee4574bf9a7f951b609660380d2a9eb7ec001");
        let p = hex("9bf0705154ed2bd861c8f27819e32cfd4708a6822ea4fd1e83594643dd9ab8911df3c87ed361c7ff0fde25446831174427ffefe63543798839a2658b380ae052f3e455c668ca28100109eff7d5c616251306752f60ba75733e613fcdd8761cdc8024905c5b3af0ad5d21ef08f309bbe4e1df6edb4df2d1db25b44eadef49b631");
        let q = hex("fa5e771d53c4581c313a14df8cb74566fe24d92937613d789542c54b0684217d6a8205564ed2e3b5f9d0b5912639f764f939900f4329461d8430408ee5e46bb7838616722b1e4a089a7815686402fcc7b2fbdbe498b95bd5bd10e0a6fd60b1ba8ce4b4df7dec9d6bd0689e4852145c98aba0eef175cf5a938b160a4c75bc6301");
        let dp = hex("82de0de4b3b9370aa945d2f72802974717ce12af3e2608a70ae4692b9b56b57e53fcbb4e7467a3485330c365dd6b1573857e2cfeadc4aac1c05ca18b6cc4f3eda9f0fe6b3c962b7902e62c1579ba7beb3144422438b142d02c91c0d227cf37f975313a55c7da7711870f6b63bf5373f469faf135eafcd5516d1b1cccabfcd881");
        let dq = hex("e37a5aed698396ae9ec76fd9a1478f2641b9071a1cb81c1ae83acf7918458b0c216e5b1d0ce72d7fd4a79da070c3f0146d20b0d43d284e0d596261f5b3c8b359fc8522f5be5979d8914893e2d223a8ba64d3d2f9c30d7ef41721338c65e0a9fa9e32da67c948e7cae2837b74a826d9eed8d992e00e3344cf936a8616ec4e2b01");
        let qi = hex("635ff79e9ffd043b480da982a1e22c974685f6afbe668a27a6d979e26c8be149274b291d1f2c0cbb5859a014285a292e0ffa8e64e501019f58ff1fcac28f3a7e78be8f285d1d676e5a2de2adf6c4e44adf542b899243782e7ca22a5c4ae2ddece5930be05d57e2278a1d1d5891d12eec1c66d7684aec4c8dac0a079895ba9dc4");
        let key = RsaPrivateMaterial {
            version: RsaPrivateVersion::TwoPrime,
            modulus: &n, public_exponent: &[1, 0, 1], private_exponent: &d,
            prime1: &p, prime2: &q, exponent1: &dp, exponent2: &dq,
            coefficient: &qi, other_primes: Vec::new(),
        };
        assert!(super::valid_key(&key));
        let independent = [
            (SigningHash::Sha256, "10cb2d786a41e74b60d3280c9d7f12bba4709b2f63d1f733fc6efce1ba0b1cd3d43747450db2da6c87630678dadea5710acffbec20b3cdb461c1240febdd22259df61fb02b32cb3c99ec2c73f5c4be29b9ab4f7ce9c31a540b8a64fdc73035353923df8c635d62c1a045a7112ccade148b47c811e4c45fd16f80da266fe1546355acd2a34d8dc0037d5ca0261145e2edb954d3427041518071844d38bdc4b2b2ac6564117a348dd2e91f8d5baa26d134a9ba973937c50e1df776913c74b833ce57c650a9942fa176b152bd29f993c5311aac7ea1b527497a31bd3228f0224159618c4be337ef6d09b00943477fa8265c491abceb3d63dd515752724c250617fc"),
            (SigningHash::Sha512, "7e68b83b13a7268eae1c82c96e199c11933a48bd8c10c2d6916029a3ea59db759a28a735ef19360531ca7cef4e84155c75b8684123addb113a6175f7e2a949c0bb4e0985abe17f0b3081ea44223fe2b155d891eac67b825cfd0b95f6f333ff1a122ac50dc0e670ceb350c2127bc65d9d9de469abbaf3b024d7d9317800b2a1f2ef7b5f8f59ff8819836dc4a89b157f1790b5500a636a480ccba975d3eaab6bdbb49ae7a4b5c0cf577391df629aa853785c16f100caf69ebc2ee49efa15fc7490a1678047771427caee2b118d8ff5a3cbff821417c37236ed4099fc78b2b923076bd9c95127508f2decf55df260f403d9e9218d2c19a9436fb78e943fa3f5415b"),
        ];
        for (hash, cipher_hex) in independent {
            let cipher = hex(cipher_hex);
            assert_eq!(decrypt_oaep_native(hash, &cipher, b"caller-label", &key).unwrap().as_bytes(), b"abc");
            assert_eq!(decrypt_oaep_native(hash, &cipher, b"wrong-label", &key).err().unwrap(), INVALID);
            assert_eq!(decrypt_oaep_native(hash, &cipher[1..], b"caller-label", &key).err().unwrap(), INVALID);
            let mut changed = cipher.clone();
            changed[17] ^= 1;
            assert_eq!(decrypt_oaep_native(hash, &changed, b"caller-label", &key).err().unwrap(), INVALID);
        }
        for malformed in [
            "43415633d2ba64b32db79c6d61f6348d900b92824812f560cc6f284b48bc187fc82d4f6f3ec99226c779dff19a91c76ab75aab77af0ad71638780e90e7b855070a93dd68ea7f2513049cf35dbe2a4a96327938302d1e88bede55b88813f3571425a7d38eaf40efda6f237fede88bce082b0ba312be4c6ac8d76b31eca58afa9849e07f19dce0034b016887ff6c206aa0814b91349c3b9943090158efd1a3240646c5252065d4d9a64b798b91bc7a0402848e6ffc1005a1d4a38fabf2ddd7e193c60dfb7e7a69526956b78ca9d5901664ec188ac577f2f504d149e5cdbdf5c0a1016c4812159ca7a32ee61efdc8b75e1eea86ad8e48d49d5bbbc5c73c7aa1e8b4",
            "4fc54c25a6ce50c29a42ffff45c3d2515141c2710af5f8f5f494a0af217b927c779b80bf2666645e9080d328f3d8cbd0056173e32201951175ed7db171ce61f4567df844c845b8bbb61e71ce524ca25e285c355939b200dc8a2caf180232ab75bc337c9d24e55182329bd29d1b03a68a5976ad9d2172a3acfa125b3d68c1935b4750690e32a7eb3f25288fa1b80cec06c7d368fe3c9856e4e7d2ffd54f2b67f5538a855c4ba5699fe5f2f6b76bb8f6bf3d1527559e00da0ebc5c38a6e4a582ca23d177e05b2e15d866ea574f88829b0e70c9ce115809558a5be7d46610d9e602debd7f718ea807dae8d08dd9ee7fc6af4da4dd1e4368edc4ee74872c77bfca5a",
            "2e3cd56a790091e940ae1e13933c44908be9bbeacaf6ce23ad01259592fb727c87f9f94b74d52035aef4e9023f510e928959c5d81fb24215f466dbee4e51fd19000a542f5414aaaa9c662ae1d519a7f98c890c69c57ff0bb72187b786670b789eb757135d255d25537f4cc69a3145722ecad262c7f703e06096d9ec1d35f60ae1421aad7ea9345866516c440debb3fe7306bfcb925aee4242e5c59005f984f2dcc34651574807e950c642ff3a5bd457e9179f7c18f9ba181e2169e684a75f347f02796f58c8f109c1740895dd64199eef7230d6e4b05a7574242c92171d1d7e4705edc0b092e462e23462fde43e97da2f8a03cd7ee7c18ba2cb8c9110ef7bcb9",
        ] {
            assert_eq!(decrypt_oaep_native(SigningHash::Sha256, &hex(malformed), b"caller-label", &key).err().unwrap(), INVALID);
        }
        assert_eq!(decrypt_oaep_native(SigningHash::Sha256, &n, b"caller-label", &key).err().unwrap(), INVALID);
        let mut wrong_p = p.clone();
        wrong_p[0] ^= 1;
        let wrong_key = RsaPrivateMaterial {
            version: RsaPrivateVersion::TwoPrime,
            modulus: &n, public_exponent: &[1, 0, 1], private_exponent: &d,
            prime1: &wrong_p, prime2: &q, exponent1: &dp, exponent2: &dq,
            coefficient: &qi, other_primes: Vec::new(),
        };
        assert_eq!(decrypt_oaep_native(SigningHash::Sha256, &hex(independent[0].1), b"caller-label", &wrong_key).err().unwrap(), INVALID);
        for hash in [SigningHash::Sha1, SigningHash::Sha256, SigningHash::Sha384, SigningHash::Sha512] {
            let cipher = encrypt_oaep_native(&n, &[1, 0, 1], hash, b"roundtrip", b"actual-label").unwrap();
            assert_eq!(decrypt_oaep_native(hash, cipher.as_bytes(), b"actual-label", &key).unwrap().as_bytes(), b"roundtrip");
        }
    }
}
