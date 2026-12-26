use crate::crypto_hash::{hkdf_expand, hkdf_extract};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn independent_extract_and_info_bytes() {
    let ikm = b"distinct input material";
    let salt = b"salt bytes";
    let info = b"caller info\0";
    let prk = hkdf_extract(salt, ikm);
    assert_eq!(hex(&prk), "8abaf0b3bf534e412ae23bb6e18990b57033607346d870c6fcdf792b984bc39e");
    assert_ne!(prk, hkdf_extract(ikm, salt), "salt is the HMAC key");
    let actual = hkdf_expand(&prk, info, 33).unwrap();
    assert_eq!(hex(&actual), "479f2eb26afdaf53fe3c5caeb1e0c90f7ed058bc184cf1befdbf6d00804bd60f90");
    assert_ne!(actual, hkdf_expand(&prk, b"caller info", 33).unwrap());
}

#[test]
fn exact_output_block_and_counter_boundaries() {
    let prk = hkdf_extract(b"salt bytes", b"distinct input material");
    let info = b"caller info\0";
    assert!(hkdf_expand(&prk, info, 0).unwrap().is_empty());
    let one = hkdf_expand(&prk, info, 1).unwrap();
    let thirty_two = hkdf_expand(&prk, info, 32).unwrap();
    let thirty_three = hkdf_expand(&prk, info, 33).unwrap();
    assert_eq!(one, thirty_two[..1]);
    assert_eq!(thirty_two, thirty_three[..32]);
    let maximum = hkdf_expand(&prk, info, 8160).unwrap();
    assert_eq!(maximum.len(), 8160);
    assert_eq!(hex(&maximum[8128..]), "808ca680b4f0de571a0abb8b9256ca58d4bd211620ffbd93e4d49bfbc5f92250");
    assert!(hkdf_expand(&prk, info, 8161).is_err());
    assert!(hkdf_expand(&prk, info, usize::MAX).is_err());
}
