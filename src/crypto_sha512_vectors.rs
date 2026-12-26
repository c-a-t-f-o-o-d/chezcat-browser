use crate::crypto_sha512::{sha512, sha512_checked};

fn decode(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len(), 128);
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
fn sha512_answers_across_padding_and_block_boundaries() {
    // Independent byte-message answers straddling the 112-byte padding
    // boundary and the 128-byte compression-block boundary.
    let cases = [
        (1, "527cff2b6fdfbc0f54fe092b17d6d8c7e22500242635fa56981e85a64da6ce8a12a3a66cf69fd48f588bcba9bad141b8e351a0cdd4925ae57289933eec1fc153"),
        (111, "4d1db900250c96436052fbca79c13acbf378aad9c35b87d94c3803264df61fd22cbd327c8938d024db372abf4208934ee09367d571d6c670bf74ee07b83e7506"),
        (112, "dfb715ca3478a894302ace39c42d1d6646e1044f2247a6274d8b42d155d2fdbe7017195e85cfba96bedc51f84c44638978a540039ff09c64cef6c0c5ccc8f7b6"),
        (128, "0b4815d35f9d07b1a30de2790e1be2a720234295cd7b4d9e9af51719ff90019f1fe6d4e402a7dcc4177085023dc460ab743dad9b2c1dda42662bda5d3b2e155b"),
        (129, "1809db04d02717483e04bc4333a14308bd2d0213ba7bf2c63f11eb1b8a0af8252e67fd104fd466fb95f945539824d8e4183155fa5ced0bee3dad46d9384a0bd5"),
    ];
    for (size, digest_hex) in cases {
        let message: Vec<u8> = (0..size).map(|index| (index * 37 + 11) as u8).collect();
        assert_eq!(sha512(&message).as_slice(), decode(digest_hex), "size={size}");
    }
}

#[test]
fn sha512_checked_refuses_an_interrupted_digest() {
    use std::cell::Cell;
    let message = [0x5au8; 129];
    let checks = Cell::new(0);
    let result = sha512_checked(&message, &|| {
        checks.set(checks.get() + 1);
        Err("interrupted".to_string())
    });
    assert_eq!(result.unwrap_err(), "interrupted");
    assert_eq!(checks.get(), 1);
}
