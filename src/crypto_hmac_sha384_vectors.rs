use crate::tls_crypto::Suite;

fn hmac(key: &[u8], message: &[u8]) -> String {
    Suite::Aes256GcmSha384
        .hmac(key, message)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn published_rfc4231_full_output_cases() {
    // RFC 4231 sections 4.2-4.5 and 4.7-4.8. Section 4.6 gives only a
    // truncated tag, so it is not a full-output producer test.
    let cases: [(Vec<u8>, Vec<u8>, &str); 6] = [
        (vec![0x0b; 20], b"Hi There".to_vec(),
         "afd03944d84895626b0825f4ab46907f15f9dadbe4101ec682aa034c7cebc59cfaea9ea9076ede7f4af152e8b2fa9cb6"),
        (b"Jefe".to_vec(), b"what do ya want for nothing?".to_vec(),
         "af45d2e376484031617f78d2b58a6b1b9c7ef464f5a01b47e42ec3736322445e8e2240ca5e69e2c78b3239ecfab21649"),
        (vec![0xaa; 20], vec![0xdd; 50],
         "88062608d3e6ad8a0aa2ace014c8a86f0aa635d947ac9febe83ef4e55966144b2a5ab39dc13814b94e3ab6e101a34f27"),
        ((1..=25).collect(), vec![0xcd; 50],
         "3e8a69b7783c25851933ab6290af6ca77a9981480850009cc5577c6e1f573b4e6801dd23c4a7d679ccf8a386c674cffb"),
        (vec![0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
         "4ece084485813e9088d2c63a041bc5b44f9ef1012a2b588f3cd11f05033ac4c60c2ef6ab4030fe8296248df163f44952"),
        (vec![0xaa; 131], b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm.".to_vec(),
         "6617178e941f020d351e2f254e8fd32c602420feb0b8fb9adccebb82461e99c5a678cc31e799176d3860e6110c46523e"),
    ];
    for (index, (key, message, expected)) in cases.into_iter().enumerate() {
        assert_eq!(hmac(&key, &message), expected, "RFC 4231 case {}", index + 1);
    }
}

#[test]
fn empty_message_and_key_block_boundaries() {
    // Independent Python stdlib HMAC-SHA-384 answers. Key bytes follow
    // (index * 19 + 7) mod 256.
    let cases = [
        (0, "6c1f2ee938fad2e24bd91298474382ca218c75db3d83e114b3d4367776d14d3551289e75e8209cd4b792302840234adc"),
        (1, "77f785c7ca7dee918a3c30828661d6f980413dc3bbe202a8b13b7e303c8bcfb696d9c2dac6ad09a65633fe098cf918a3"),
        (127, "8e0d10d6aeba41f20a038e6cb4663bcf161f703e960e93392c644b72faa22a5c8f95e9b9acbab87274621ad65ae6a09c"),
        (128, "24f6afbe6558ce7ece0b729009c1567050cd1ac1955c3dad144327e7b4dedf82a58e58ea6712b33308945db06b02ecf0"),
        (129, "ea9e440d3890d119d53169a163a4cd0a498005c571d1b1dd668df9f9c6f38efc091396dea88195430a170874a083588b"),
    ];
    for (size, expected) in cases {
        let key: Vec<u8> = (0..size).map(|index| (index * 19 + 7) as u8).collect();
        assert_eq!(hmac(&key, b""), expected, "key length {size}");
    }
}

#[test]
fn exact_block_key_and_message_padding_boundaries() {
    let key: Vec<u8> = (0..128).map(|index| (index * 19 + 7) as u8).collect();
    // Message bytes follow (index * 37 + 11) mod 256.
    let cases = [
        (0, "24f6afbe6558ce7ece0b729009c1567050cd1ac1955c3dad144327e7b4dedf82a58e58ea6712b33308945db06b02ecf0"),
        (111, "10eacb0a26207d71f67865a44d353882e73c8de1c083b76bfc18f9ae889ee4a6732fa9c468ecca43e420123c17ac9545"),
        (112, "08f22d7f99fe6365830f3b21dc9ef7c30cd56d03cbb5ff082eb287e5c2da0d9bcbc32df8755f24c6e6988c2fcaabc3aa"),
        (128, "1f719169a556c0072255aabc3dfbdca8125b6b00f404f2270719c117e55bc012e8d43dc7c0485b97c3d07b52af1a6ea6"),
        (129, "97ecdb0648ffd5a587bb543834672d8d8c52954d6f604321f203533818eda12e3face9c1d1a36df8159324f3948ac117"),
    ];
    for (size, expected) in cases {
        let message: Vec<u8> = (0..size).map(|index| (index * 37 + 11) as u8).collect();
        assert_eq!(hmac(&key, &message), expected, "message length {size}");
    }
}
