//! Full-output HMAC-SHA-512 byte producer using the FIPS 198-1 construction.
//! Key admission, tag truncation, comparison and consumer policy are separate.

use crate::crypto_sha512::{sha512, sha512_prefixed};
use std::sync::atomic::{compiler_fence, Ordering};

const BLOCK_BYTES: usize = 128;

struct KeyBlock([u8; BLOCK_BYTES]);

impl Drop for KeyBlock {
    fn drop(&mut self) {
        clear(&mut self.0);
    }
}

fn clear(bytes: &mut [u8]) {
    for byte in bytes {
        // Keep local derived bytes out of ordinary stack reuse.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Produce the complete 64-byte tag for exact key and message bytes.
/// The SHA-512 implementation hashes each 128-byte pad as a prefix without
/// allocating a message-sized buffer.
pub fn hmac_sha512(key: &[u8], message: &[u8]) -> [u8; 64] {
    let mut block = KeyBlock([0; BLOCK_BYTES]);
    if key.len() > BLOCK_BYTES {
        let mut reduced = sha512(key);
        block.0[..reduced.len()].copy_from_slice(&reduced);
        clear(&mut reduced);
    } else {
        block.0[..key.len()].copy_from_slice(key);
    }

    for byte in &mut block.0 {
        *byte ^= 0x36;
    }
    let mut inner = sha512_prefixed(&block.0, message);

    for byte in &mut block.0 {
        *byte ^= 0x36 ^ 0x5c;
    }
    let tag = sha512_prefixed(&block.0, &inner);
    clear(&mut inner);
    tag
}

#[cfg(test)]
mod tests {
    use super::hmac_sha512;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn published_rfc4231_full_output_cases() {
        // RFC 4231 sections 4.2-4.5 and 4.7-4.8. Its section 4.6 supplies
        // only a truncated tag, so it is excluded from full-output cases.
        let cases: [(Vec<u8>, Vec<u8>, &str); 6] = [
            (vec![0x0b; 20], b"Hi There".to_vec(),
             "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854"),
            (b"Jefe".to_vec(), b"what do ya want for nothing?".to_vec(),
             "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737"),
            (vec![0xaa; 20], vec![0xdd; 50],
             "fa73b0089d56a284efb0f0756c890be9b1b5dbdd8ee81a3655f83e33b2279d39bf3e848279a722c806b485a47e67c807b946a337bee8942674278859e13292fb"),
            ((1..=25).collect(), vec![0xcd; 50],
             "b0ba465637458c6990e5a8c5f61d4af7e576d97ff94b872de76f8050361ee3dba91ca5c11aa25eb4d679275cc5788063a5f19741120c4f2de2adebeb10a298dd"),
            (vec![0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
             "80b24263c7c1a3ebb71493c1dd7be8b49b46d1f41b4aeec1121b013783f8f3526b56d037e05f2598bd0fd2215d6a1e5295e64f73f63f0aec8b915a985d786598"),
            (vec![0xaa; 131], b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm.".to_vec(),
             "e37b6a775dc87dbaa4dfa9f96e5e3ffddebd71f8867289865df5a32d20cdc944b6022cac3c4982b10d5eeb55c3e4de15134676fb6de0446065c97440fa8c6a58"),
        ];
        for (index, (key, message, expected)) in cases.into_iter().enumerate() {
            assert_eq!(hex(&hmac_sha512(&key, &message)), expected, "RFC 4231 case {}", index + 1);
        }
    }

    #[test]
    fn empty_message_and_key_block_boundaries() {
        // Independent Python stdlib HMAC-SHA-512 answers. Key bytes follow
        // (index * 19 + 7) mod 256.
        let cases = [
            (0, "b936cee86c9f87aa5d3c6f2e84cb5a4239a5fe50480a6ec66b70ab5b1f4ac6730c6c515421b327ec1d69402e53dfb49ad7381eb067b338fd7b0cb22247225d47"),
            (1, "e386c6eeb37292da9dd8af78a86d2565a57496ccab3682b46964402647bcae221308f415e25b1e0c490aed9cc83379df63f1c3a8708d054f69804d5a1f78ba29"),
            (127, "1d541f338600a2ab94d8aff6834bdb55139bf28e1ec36df9f9086ef5d7f8d448f48a1fda1f424bed7c25da616725f23049d2dbb87f8f05885f4913be5a76ccb7"),
            (128, "4f60252291ae60f2cd93b42d8367a942ee31824397d09e274c5832d68339d0a25c095c5f323956044cc5ddc8b38d71e3e480ea286c52ac60614b823b37a3fd2a"),
            (129, "668d15da1a9a7ac2a4b5daeb9d5eb93f25ab75b6dca0b151971006a64a2d182ca2b20e913e3f1a99cf5c656d0e0066768a328a87c338efa0b1249bae7191842f"),
        ];
        for (size, expected) in cases {
            let key: Vec<u8> = (0..size).map(|index| (index * 19 + 7) as u8).collect();
            assert_eq!(hex(&hmac_sha512(&key, b"")), expected, "key length {size}");
        }
    }

    #[test]
    fn exact_block_key_and_message_padding_boundaries() {
        let key: Vec<u8> = (0..128).map(|index| (index * 19 + 7) as u8).collect();
        // Message bytes follow (index * 37 + 11) mod 256.
        let cases = [
            (0, "4f60252291ae60f2cd93b42d8367a942ee31824397d09e274c5832d68339d0a25c095c5f323956044cc5ddc8b38d71e3e480ea286c52ac60614b823b37a3fd2a"),
            (111, "7f65ec1962075fed4188777455088bda556740b8b26216aaf59cfd88a4aae574caa797de2164d474c5527dc9150617654776b7bc3c7d8b2623594d98f0451bbe"),
            (112, "a1d53d30ab03de9221f7996d1e72fd3d169214c7a373b6f243a48a89d2b0b7ff11883e379025d74093d1520ec731b952cf1d421dd692702d5fab5c6e99ebc534"),
            (128, "1bd9b54c5dcc4111aa4491dc6ee3cf8be9084b37f4b4255078d3b3043b5adf0d435f5f1274b0f526a0f2ae2bd4d626e20c3c59de56b9d9f1034168240f274939"),
            (129, "56f3562e2600470756cad9f19487f3d2dcdd32309c560952fb7fa06f0e1dd71c9c73904bb35251d2d8f9d6d369a6b3997c3943dfa14ed93ebd2ee7d8ace23b8a"),
        ];
        for (size, expected) in cases {
            let message: Vec<u8> = (0..size).map(|index| (index * 37 + 11) as u8).collect();
            assert_eq!(hex(&hmac_sha512(&key, &message)), expected, "message length {size}");
        }
    }
}
