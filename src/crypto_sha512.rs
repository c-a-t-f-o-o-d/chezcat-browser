//! Original byte-oriented SHA-384 and SHA-512 from FIPS 180-4 sections 4–6.
//! Both functions process the input directly with fixed-size stack storage.
//! SHA-384 uses its specified initial state, not a truncated SHA-512 digest.
//! <https://nvlpubs.nist.gov/nistpubs/FIPS/NIST.FIPS.180-4.pdf>

const INITIAL_512: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];
const INITIAL_384: [u64; 8] = [
    0xcbbb9d5dc1059ed8,
    0x629a292a367cd507,
    0x9159015a3070dd17,
    0x152fecd8f70e5939,
    0x67332667ffc00b31,
    0x8eb44a8768581511,
    0xdb0c2e0d64f98fa7,
    0x47b5481dbefa4fa4,
];

// FIPS 180-4 section 4.2.3: fractional cube-root bits of the first 80 primes.
const CONSTANTS: [u64; 80] = [
    0x428a2f98d728ae22,
    0x7137449123ef65cd,
    0xb5c0fbcfec4d3b2f,
    0xe9b5dba58189dbbc,
    0x3956c25bf348b538,
    0x59f111f1b605d019,
    0x923f82a4af194f9b,
    0xab1c5ed5da6d8118,
    0xd807aa98a3030242,
    0x12835b0145706fbe,
    0x243185be4ee4b28c,
    0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f,
    0x80deb1fe3b1696b1,
    0x9bdc06a725c71235,
    0xc19bf174cf692694,
    0xe49b69c19ef14ad2,
    0xefbe4786384f25e3,
    0x0fc19dc68b8cd5b5,
    0x240ca1cc77ac9c65,
    0x2de92c6f592b0275,
    0x4a7484aa6ea6e483,
    0x5cb0a9dcbd41fbd4,
    0x76f988da831153b5,
    0x983e5152ee66dfab,
    0xa831c66d2db43210,
    0xb00327c898fb213f,
    0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2,
    0xd5a79147930aa725,
    0x06ca6351e003826f,
    0x142929670a0e6e70,
    0x27b70a8546d22ffc,
    0x2e1b21385c26c926,
    0x4d2c6dfc5ac42aed,
    0x53380d139d95b3df,
    0x650a73548baf63de,
    0x766a0abb3c77b2a8,
    0x81c2c92e47edaee6,
    0x92722c851482353b,
    0xa2bfe8a14cf10364,
    0xa81a664bbc423001,
    0xc24b8b70d0f89791,
    0xc76c51a30654be30,
    0xd192e819d6ef5218,
    0xd69906245565a910,
    0xf40e35855771202a,
    0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8,
    0x1e376c085141ab53,
    0x2748774cdf8eeb99,
    0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63,
    0x4ed8aa4ae3418acb,
    0x5b9cca4f7763e373,
    0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc,
    0x78a5636f43172f60,
    0x84c87814a1f0ab72,
    0x8cc702081a6439ec,
    0x90befffa23631e28,
    0xa4506cebde82bde9,
    0xbef9a3f7b2c67915,
    0xc67178f2e372532b,
    0xca273eceea26619c,
    0xd186b8c721c0c207,
    0xeada7dd6cde0eb1e,
    0xf57d4f7fee6ed178,
    0x06f067aa72176fba,
    0x0a637dc5a2c898a6,
    0x113f9804bef90dae,
    0x1b710b35131c471b,
    0x28db77f523047d84,
    0x32caab7b40c72493,
    0x3c9ebe0a15c9bebc,
    0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6,
    0x597f299cfc657e2a,
    0x5fcb6fab3ad6faec,
    0x6c44198c4a475817,
];

pub fn sha384(message: &[u8]) -> [u8; 48] {
    sha384_checked(message, &|| Ok(())).expect("uninterrupted SHA-384")
}

pub(crate) fn sha384_checked(
    message: &[u8],
    check: &impl Fn() -> Result<(), String>,
) -> Result<[u8; 48], String> {
    let full = digest(message, INITIAL_384, check)?;
    let mut result = [0; 48];
    result.copy_from_slice(&full[..48]);
    Ok(result)
}

pub fn sha512(message: &[u8]) -> [u8; 64] {
    sha512_checked(message, &|| Ok(())).expect("uninterrupted SHA-512")
}

/// Hash one complete 128-byte HMAC pad followed by a message without
/// allocating a second message-sized buffer.
pub(crate) fn sha384_prefixed(prefix: &[u8; 128], message: &[u8]) -> [u8; 48] {
    let mut state = INITIAL_384;
    compress(&mut state, prefix);
    let full = digest_suffix(message, state, 128, &|| Ok(())).expect("bounded SHA-384 prefix");
    let mut result = [0; 48];
    result.copy_from_slice(&full[..48]);
    result
}

pub(crate) fn sha512_prefixed(prefix: &[u8; 128], message: &[u8]) -> [u8; 64] {
    let mut state = INITIAL_512;
    compress(&mut state, prefix);
    digest_suffix(message, state, 128, &|| Ok(())).expect("bounded SHA-512 prefix")
}

pub(crate) fn sha512_checked(
    message: &[u8],
    check: &impl Fn() -> Result<(), String>,
) -> Result<[u8; 64], String> {
    digest(message, INITIAL_512, check)
}

fn digest(
    message: &[u8],
    state: [u64; 8],
    check: &impl Fn() -> Result<(), String>,
) -> Result<[u8; 64], String> {
    digest_suffix(message, state, 0, check)
}

fn digest_suffix(
    message: &[u8],
    mut state: [u64; 8],
    prefix_bytes: usize,
    check: &impl Fn() -> Result<(), String>,
) -> Result<[u8; 64], String> {
    let (blocks, tail) = message.as_chunks::<128>();
    for batch in blocks.chunks(512) {
        check()?;
        for block in batch {
            compress(&mut state, block);
        }
    }
    check()?;
    let mut final_blocks = [0u8; 256];
    final_blocks[..tail.len()].copy_from_slice(tail);
    final_blocks[tail.len()] = 0x80;
    let end = if tail.len() < 112 { 128 } else { 256 };
    // Every addressable byte slice on the supported 32/64-bit targets fits
    // this 128-bit bit-length field, without truncation or counter wrapping.
    final_blocks[end - 16..end].copy_from_slice(&((prefix_bytes as u128 + message.len() as u128) * 8).to_be_bytes());
    for block in final_blocks[..end].as_chunks::<128>().0 {
        compress(&mut state, block);
    }
    let mut output = [0u8; 64];
    for (destination, word) in output.as_chunks_mut::<8>().0.iter_mut().zip(state) {
        *destination = word.to_be_bytes();
    }
    Ok(output)
}

fn compress(state: &mut [u64; 8], block: &[u8; 128]) {
    let mut schedule = [0u64; 80];
    for (word, bytes) in schedule[..16].iter_mut().zip(block.as_chunks::<8>().0) {
        *word = u64::from_be_bytes(*bytes);
    }
    for index in 16..80 {
        let a = schedule[index - 15];
        let b = schedule[index - 2];
        let sigma0 = a.rotate_right(1) ^ a.rotate_right(8) ^ (a >> 7);
        let sigma1 = b.rotate_right(19) ^ b.rotate_right(61) ^ (b >> 6);
        schedule[index] = schedule[index - 16]
            .wrapping_add(sigma0)
            .wrapping_add(schedule[index - 7])
            .wrapping_add(sigma1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for index in 0..80 {
        let upper = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
        let choice = (e & f) ^ (!e & g);
        let first = h
            .wrapping_add(upper)
            .wrapping_add(choice)
            .wrapping_add(CONSTANTS[index])
            .wrapping_add(schedule[index]);
        let lower = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
        let majority = (a & b) ^ (a & c) ^ (b & c);
        let second = lower.wrapping_add(majority);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(first);
        d = c;
        c = b;
        b = a;
        a = first.wrapping_add(second);
    }
    for (word, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *word = word.wrapping_add(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hex(text: &str) -> Vec<u8> {
        text.as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    #[test]
    fn nist_short_and_two_block_examples() {
        let long = b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu";
        for (input, expected384, expected512) in [
            (b"".as_slice(),
                "38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b",
                "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"),
            (b"abc",
                "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7",
                "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"),
            (long,
                "09330c33f71147e83d192fc782cd1b4753111b173b3b05d22fa08086e3b0f712fcc7c71a557e2db966c3e9fa91746039",
                "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909"),
        ] {
            assert_eq!(sha384(input).as_slice(), hex(expected384));
            assert_eq!(sha512(input).as_slice(), hex(expected512));
        }
    }

    #[test]
    fn million_byte_examples() {
        let data = vec![b'a'; 1_000_000];
        assert_eq!(sha384(&data).as_slice(), hex("9d0e1809716474cb086e834e310a4a1ced149e9c00f248527972cec5704c2a5b07b8b3dc38ecc4ebae97ddd87f3d8985"));
        assert_eq!(sha512(&data).as_slice(), hex("e718483d0ce769644e2e42c7bc15b4638e1f98b13b2044285632a803afa973ebde0ff244877ea60a4cb0432ce577c31beb009c5c2c49aa2e4eadb217ad8cc09b"));
    }
}
