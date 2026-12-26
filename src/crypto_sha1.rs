//! Byte-oriented SHA-1 digest from FIPS 180-4, sections 4 through 6.
//! This primitive does not change certificate or TLS algorithm admission.

const BLOCK_BYTES: usize = 64;
const MAX_BYTES: u64 = u64::MAX / 8;

#[derive(Clone)]
pub struct Sha1 {
    words: [u32; 5],
    pending: [u8; BLOCK_BYTES],
    pending_len: usize,
    message_len: u64,
}

impl Default for Sha1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1 {
    pub fn new() -> Self {
        Self {
            words: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0],
            pending: [0; BLOCK_BYTES],
            pending_len: 0,
            message_len: 0,
        }
    }

    /// Append complete bytes. A rejected length leaves the state unchanged.
    pub fn update(&mut self, mut input: &[u8]) -> Result<(), String> {
        let incoming = u64::try_from(input.len()).map_err(|_| "SHA-1 input length is not representable")?;
        let total = self.message_len.checked_add(incoming)
            .filter(|&n| n <= MAX_BYTES)
            .ok_or("SHA-1 message must be shorter than 2^64 bits")?;
        self.message_len = total;

        if self.pending_len != 0 {
            let count = (BLOCK_BYTES - self.pending_len).min(input.len());
            self.pending[self.pending_len..self.pending_len + count].copy_from_slice(&input[..count]);
            self.pending_len += count;
            input = &input[count..];
            if self.pending_len < BLOCK_BYTES {
                return Ok(());
            }
            compress(&mut self.words, &self.pending);
            self.pending_len = 0;
        }
        let (blocks, tail) = input.as_chunks::<BLOCK_BYTES>();
        for block in blocks {
            compress(&mut self.words, block);
        }
        self.pending[..tail.len()].copy_from_slice(tail);
        self.pending_len = tail.len();
        Ok(())
    }

    pub fn finalize(mut self) -> [u8; 20] {
        self.pending[self.pending_len] = 0x80;
        self.pending_len += 1;
        self.pending[self.pending_len..].fill(0);
        if self.pending_len > 56 {
            compress(&mut self.words, &self.pending);
            self.pending.fill(0);
        }
        self.pending[56..64].copy_from_slice(&(self.message_len * 8).to_be_bytes());
        compress(&mut self.words, &self.pending);
        let mut result = [0u8; 20];
        for (dest, word) in result.as_chunks_mut::<4>().0.iter_mut().zip(self.words) {
            *dest = word.to_be_bytes();
        }
        result
    }
}

pub fn sha1(input: &[u8]) -> Result<[u8; 20], String> {
    let mut state = Sha1::new();
    state.update(input)?;
    Ok(state.finalize())
}

fn compress(state: &mut [u32; 5], block: &[u8; BLOCK_BYTES]) {
    let mut schedule = [0u32; 80];
    for (word, bytes) in schedule[..16].iter_mut().zip(block.as_chunks::<4>().0) {
        *word = u32::from_be_bytes(*bytes);
    }
    for i in 16..80 {
        schedule[i] = (schedule[i-3] ^ schedule[i-8] ^ schedule[i-14] ^ schedule[i-16]).rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (i, &word) in schedule.iter().enumerate() {
        let (f, k) = match i {
            0..=19 => ((b & c) | ((!b) & d), 0x5a827999u32),
            20..=39 => (b ^ c ^ d, 0x6ed9eba1),
            40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
            _ => (b ^ c ^ d, 0xca62c1d6),
        };
        let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e)
            .wrapping_add(k).wrapping_add(word);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = next;
    }
    for (dest, value) in state.iter_mut().zip([a, b, c, d, e]) {
        *dest = dest.wrapping_add(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn published_sha1_examples() {
        // NIST SHA-1 examples: one block, two blocks and a million 'a' bytes.
        assert_eq!(hex(&sha1(b"abc").unwrap()), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(&sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq").unwrap()),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
        let mut million = Sha1::new();
        for _ in 0..1000 {
            million.update(&[b'a'; 1000]).unwrap();
        }
        assert_eq!(hex(&million.finalize()), "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
    }

    #[test]
    fn empty_padding_boundaries_and_streaming() {
        assert_eq!(hex(&sha1(b"").unwrap()), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        let data: Vec<u8> = (0..130).map(|n| (n * 37) as u8).collect();
        for len in [0, 1, 55, 56, 63, 64, 65, 119, 120, 127, 128, 129, 130] {
            let whole = sha1(&data[..len]).unwrap();
            for cut in 0..=len {
                let mut split = Sha1::new();
                split.update(&data[..cut]).unwrap();
                split.update(&[]).unwrap();
                split.update(&data[cut..len]).unwrap();
                assert_eq!(split.finalize(), whole, "length={len}, split={cut}");
            }
        }
    }

    #[test]
    fn length_refusal_keeps_state() {
        let mut state = Sha1::new();
        state.message_len = MAX_BYTES;
        state.pending_len = 63;
        let before = state.clone();
        assert!(state.update(b"x").is_err());
        assert_eq!(state.message_len, before.message_len);
        assert_eq!(state.pending_len, before.pending_len);
        assert_eq!(state.pending, before.pending);
        assert_eq!(state.words, before.words);
    }
}
