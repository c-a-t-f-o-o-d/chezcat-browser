use crate::crypto_sha512::{sha384, sha384_checked, sha512};

fn decode(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len() % 2, 0);
    hex.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let digit = |byte: u8| match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                _ => panic!("invalid test vector"),
            };
            (digit(pair[0]) << 4) | digit(pair[1])
        })
        .collect()
}

#[test]
fn sha384_answers_across_padding_and_block_boundaries() {
    // Independent byte-message known answers at the 112-byte padding
    // boundary and the 128-byte compression-block boundary.
    let cases = [
        (1, "2deb5d512a82fb61b846799f41367b0172a8a82a4b1539fa9f3fd148bdd1db7eb053b452eb916523186cbbe41e9f2fbb"),
        (111, "d6517d210fc664af0e137a4ca19d7a299465109f40cc0fa9ac7f9d4ac9c77e6687f3cb060890ef7e96f9f5252dc528ab"),
        (112, "76078618f7c580d9ca1f9990c2adb38a899f7feda86153dda507b72f1bbafb046ab835aa8d325a89a67e3deb81ad1ad5"),
        (128, "13274b7eaabb6a3203608240e792e825ddb816853a66fde047b368cc7638d61b9f215323c4160677301ae4d178cd8579"),
        (129, "f07f92376b47fb9d34ff613a44f18b04b55fb1c480b07de4e08a0e9bd484ffa765c21671c341c70b4024e6bdcda709e4"),
    ];
    for (size, digest_hex) in cases {
        let message: Vec<u8> = (0..size).map(|index| (index * 37 + 11) as u8).collect();
        let expected = decode(digest_hex);
        let actual = sha384(&message);
        assert_eq!(actual.as_slice(), expected, "size={size}");
        assert_ne!(actual.as_slice(), &sha512(&message)[..48], "size={size}");
    }
}

#[test]
fn sha384_checked_refuses_an_interrupted_digest() {
    use std::cell::Cell;
    let message = [0x5au8; 129];
    let checks = Cell::new(0);
    let result = sha384_checked(&message, &|| {
        checks.set(checks.get() + 1);
        Err("interrupted".to_string())
    });
    assert_eq!(result.unwrap_err(), "interrupted");
    assert_eq!(checks.get(), 1);
}
