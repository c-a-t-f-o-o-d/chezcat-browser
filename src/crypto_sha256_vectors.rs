use crate::crypto_hash::{sha256, Sha256};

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
fn published_byte_vectors_across_sha256_padding_boundary() {
    // NIST CAVP SHA256ShortMsg.rsp: byte-oriented messages of 8, 440,
    // 448, and 512 bits. The latter three straddle the padding boundary.
    let cases = [
        (
            "d3",
            "28969cdfa74a12c82f3bad960b0b000aca2ac329deea5c2328ebc6f2ba9802c1",
        ),
        (
            "3ebfb06db8c38d5ba037f1363e118550aad94606e26835a01af05078533cc25f2f39573c04b632f62f68c294ab31f2a3e2a1a0d8c2be51",
            "6595a2ef537a69ba8583dfbf7f5bec0ab1f93ce4c8ee1916eff44a93af5749c4",
        ),
        (
            "2d52447d1244d2ebc28650e7b05654bad35b3a68eedc7f8515306b496d75f3e73385dd1b002625024b81a02f2fd6dffb6e6d561cb7d0bd7a",
            "cfb88d6faf2de3a69d36195acec2e255e2af2b7d933997f348e09f6ce5758360",
        ),
        (
            "5a86b737eaea8ee976a0a24da63e7ed7eefad18a101c1211e2b3650c5187c2a8a650547208251f6d4237e661c7bf4c77f335390394c37fa1a9f9be836ac28509",
            "42e61e174fbb3897d6dd6cef3dd2802fe67b331953b06114a65c772859dfc1aa",
        ),
    ];
    for (message_hex, digest_hex) in cases {
        let message = decode(message_hex);
        let expected = decode(digest_hex);
        assert_eq!(sha256(&message).as_slice(), expected);
        for split in 0..=message.len() {
            let mut state = Sha256::new();
            state.update(&message[..split]).unwrap();
            state.update(&message[split..]).unwrap();
            assert_eq!(state.finalize().as_slice(), expected, "size={}, split={split}", message.len());
        }
    }
}
