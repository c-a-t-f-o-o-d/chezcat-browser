use crate::crypto_hash::hmac_sha256;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn empty_message_and_key_block_boundaries() {
    let cases = [
        (0, "b613679a0814d9ec772f95d778c35fc5ff1697c493715653c6c712144292c5ad"),
        (1, "8769c0197cd02259f561eb1bf6156fd3ffe5a51483481c090cb477b9312e3f79"),
        (63, "e82904937e7bc621dc8ac7ba0c85715cc0e9372319dad84b39537d343f9e60d4"),
        (64, "105b759cc0a143bb3e80cc298308eff35dace81b348be7e478c6deaf3cd83713"),
        (65, "a48ad125b509166c3f26eb6b4ffb07dd39f855340f0c17beea0b0d685d6e5d62"),
    ];
    for (size, expected) in cases {
        let key: Vec<u8> = (0..size).map(|index| (index * 19 + 7) as u8).collect();
        assert_eq!(hex(&hmac_sha256(&key, b"")), expected, "key length {size}");
    }
}

#[test]
fn exact_block_key_and_message_padding_boundaries() {
    let key: Vec<u8> = (0..64).map(|index| (index * 19 + 7) as u8).collect();
    let cases = [
        (0, "105b759cc0a143bb3e80cc298308eff35dace81b348be7e478c6deaf3cd83713"),
        (55, "f0da6de1c3cc3da72233bb9f1ed44a0dc3c04235a863dd7e77c5edc06de28143"),
        (56, "b0ec31bc9fa39dedba08c0653b9b7944fea8f1cd3147f116fc429fe75f250127"),
        (64, "a484ce916179220eb5787e5d4c23424d5eaa4a4e56c89cee27146c97e6212bf9"),
        (65, "78b023e5444399d46a9dcf3af3ee84e54d224a289eedc0be64b2d156edef3fdc"),
    ];
    for (size, expected) in cases {
        let message: Vec<u8> = (0..size).map(|index| (index * 37 + 11) as u8).collect();
        assert_eq!(hex(&hmac_sha256(&key, &message)), expected, "message length {size}");
    }
}
