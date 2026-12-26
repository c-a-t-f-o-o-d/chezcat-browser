//! RFC 5869 HKDF-SHA-1 Extract-then-Expand for exact caller byte inputs.
//! Consumer key policy, bit-length admission and script bindings are separate.

use super::hmac_sha1::hmac_sha1;
use std::sync::atomic::{compiler_fence, Ordering};

const HASH_BYTES: usize = 20;
const MAX_OUTPUT: usize = 255 * HASH_BYTES;

fn clear(bytes: &mut [u8]) {
    for byte in bytes {
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

struct Secret([u8; HASH_BYTES]);

impl Drop for Secret {
    fn drop(&mut self) {
        clear(&mut self.0);
    }
}

struct Scratch(Vec<u8>);

impl Drop for Scratch {
    fn drop(&mut self) {
        clear(&mut self.0);
    }
}

/// Derive exactly `length` bytes from IKM, optional salt and caller info.
/// An absent salt uses 20 zero octets. A supplied empty salt remains a
/// supplied empty HMAC key. Zero output length is accepted by this byte API;
/// consumer-specific bit-length and early-return rules are separate.
pub fn hkdf_sha1(
    ikm: &[u8],
    salt: Option<&[u8]>,
    info: &[u8],
    length: usize,
) -> Result<Vec<u8>, String> {
    if length > MAX_OUTPUT {
        return Err("HKDF-SHA-1 output exceeds 255 hash-sized blocks.".into());
    }
    let input_capacity = info.len().checked_add(HASH_BYTES + 1)
        .ok_or("HKDF-SHA-1 info length exceeds addressable storage.")?;
    let mut input = Scratch(Vec::new());
    input.0.try_reserve_exact(input_capacity)
        .map_err(|_| "HKDF-SHA-1 cannot reserve input storage.")?;
    let mut output = Vec::new();
    output.try_reserve_exact(length)
        .map_err(|_| "HKDF-SHA-1 cannot reserve output storage.")?;

    let zero_salt = [0u8; HASH_BYTES];
    let mut prk = Secret(hmac_sha1(salt.unwrap_or(&zero_salt), ikm)?);
    let mut previous = Secret([0; HASH_BYTES]);
    let mut previous_len = 0;
    for counter in 1..=length.div_ceil(HASH_BYTES) {
        input.0.extend_from_slice(&previous.0[..previous_len]);
        input.0.extend_from_slice(info);
        input.0.push(counter as u8);
        let mut next = hmac_sha1(&prk.0, &input.0)?;
        clear(&mut input.0);
        input.0.clear();
        clear(&mut previous.0);
        previous.0.copy_from_slice(&next);
        previous_len = HASH_BYTES;
        let take = HASH_BYTES.min(length - output.len());
        output.extend_from_slice(&next[..take]);
        clear(&mut next);
    }
    clear(&mut prk.0);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::hkdf_sha1;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn published_rfc5869_sha1_cases() {
        // RFC 5869 appendix A.4 through A.7, including absent salt and
        // explicit empty salt as separate caller inputs.
        let salt: Vec<u8> = (0..13).collect();
        let info: Vec<u8> = (0xf0..=0xf9).collect();
        assert_eq!(hex(&hkdf_sha1(&[0x0b; 11], Some(&salt), &info, 42).unwrap()),
            "085a01ea1b10f36933068b56efa5ad81a4f14b822f5b091568a9cdd4f155fda2c22e422478d305f3f896");

        let ikm: Vec<u8> = (0..80).collect();
        let salt: Vec<u8> = (0x60..=0xaf).collect();
        let info: Vec<u8> = (0xb0..=0xff).collect();
        assert_eq!(hex(&hkdf_sha1(&ikm, Some(&salt), &info, 82).unwrap()),
            "0bd770a74d1160f7c9f12cd5912a06ebff6adcae899d92191fe4305673ba2ffe8fa3f1a4e5ad79f3f334b3b202b2173c486ea37ce3d397ed034c7f9dfeb15c5e927336d0441f4c4300e2cff0d0900b52d3b4");

        assert_eq!(hex(&hkdf_sha1(&[0x0b; 22], Some(&[]), &[], 42).unwrap()),
            "0ac1af7002b3d761d1e55298da9d0506b9ae52057220a306e07b6b87e8df21d0ea00033de03984d34918");
        assert_eq!(hex(&hkdf_sha1(&[0x0c; 22], None, &[], 42).unwrap()),
            "2c91117204d745f3500d636a62f64f0ab3bae548aa53d423b0d1f27ebba6f5e5673a081d70cce7acfc48");
    }

    #[test]
    fn output_and_info_boundaries() {
        let ikm = b"distinct input material";
        let salt = b"salt bytes";
        let info = b"caller info\0";
        let empty = hkdf_sha1(ikm, Some(salt), info, 0).unwrap();
        assert!(empty.is_empty());
        let one = hkdf_sha1(ikm, Some(salt), info, 1).unwrap();
        let twenty = hkdf_sha1(ikm, Some(salt), info, 20).unwrap();
        let twenty_one = hkdf_sha1(ikm, Some(salt), info, 21).unwrap();
        assert_eq!(hex(&twenty_one), "fb56766c9d7da8490e06e274c3f9f84bf8a4ebf746");
        assert_eq!(one, twenty[..1]);
        assert_eq!(twenty, twenty_one[..20]);
        assert_ne!(twenty, hkdf_sha1(ikm, Some(salt), b"caller info", 20).unwrap());
        let maximum = hkdf_sha1(ikm, Some(salt), info, 5100).unwrap();
        assert_eq!(maximum.len(), 5100);
        assert_eq!(hex(&maximum[5080..]), "06f3e7b9d3d8d45c2373910f337260516c7f228c");
        assert!(hkdf_sha1(ikm, Some(salt), info, 5101).is_err());
    }
}
