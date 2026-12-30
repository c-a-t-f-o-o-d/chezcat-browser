// RFC 3447 sections 4.1 and 4.2, bounded RSA integer conversion.
// Little-endian limbs are owned so later private operations can use a fixed
// capacity. No private arithmetic is implemented or implied here.

use super::MAX_BYTES;
use std::sync::atomic::{Ordering, compiler_fence};

const WORDS: usize = MAX_BYTES / 4;

pub mod montgomery {
    include!("crypto_rsa_montgomery.rs");
}

pub struct Integer {
    limbs: [u32; WORDS],
}

impl Integer {
    /// OS2IP: read the whole big-endian octet string, including leading zeroes.
    pub fn from_octets(input: &[u8]) -> Result<Self, String> {
        if input.len() > MAX_BYTES {
            return Err("RSA integer exceeds selected finite bound.".into());
        }
        let mut integer = Self { limbs: [0; WORDS] };
        for (index, &byte) in input.iter().rev().enumerate() {
            integer.limbs[index / 4] |= u32::from(byte) << ((index % 4) * 8);
        }
        Ok(integer)
    }

    /// I2OSP: write exactly the requested width or leave output unchanged.
    pub fn write_octets(&self, output: &mut [u8]) -> Result<(), String> {
        if output.len() > MAX_BYTES {
            return Err("RSA integer output exceeds selected finite bound.".into());
        }
        let used = self
            .limbs
            .iter()
            .rposition(|&word| word != 0)
            .map_or(0, |index| {
                index * 4 + (4 - self.limbs[index].leading_zeros() as usize / 8)
            });
        if used > output.len() {
            return Err("RSA integer too large for requested output width.".into());
        }
        for (index, byte) in output.iter_mut().rev().enumerate() {
            *byte = (self.limbs[index / 4] >> ((index % 4) * 8)) as u8;
        }
        Ok(())
    }

    pub fn clear(&mut self) {
        for limb in &mut self.limbs {
            unsafe { std::ptr::write_volatile(limb, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

impl Drop for Integer {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{Integer, MAX_BYTES};

    #[test]
    fn os2ip_and_i2osp_preserve_big_endian_value_and_exact_width() {
        let integer = Integer::from_octets(&[0, 0x12, 0x34, 0x56, 0x78, 0x9a]).unwrap();
        assert_eq!(integer.limbs[0], 0x3456_789a);
        assert_eq!(integer.limbs[1], 0x12);
        let mut exact = [0xa5; 5];
        integer.write_octets(&mut exact).unwrap();
        assert_eq!(exact, [0x12, 0x34, 0x56, 0x78, 0x9a]);
        let mut padded = [0xa5; 8];
        integer.write_octets(&mut padded).unwrap();
        assert_eq!(padded, [0, 0, 0, 0x12, 0x34, 0x56, 0x78, 0x9a]);
    }

    #[test]
    fn zero_empty_and_small_output_refusal() {
        let zero = Integer::from_octets(&[]).unwrap();
        let mut empty = [];
        zero.write_octets(&mut empty).unwrap();
        let mut padded = [0xa5; 4];
        zero.write_octets(&mut padded).unwrap();
        assert_eq!(padded, [0; 4]);
        let value = Integer::from_octets(&[1, 0]).unwrap();
        let mut short = [0xa5; 1];
        assert!(value.write_octets(&mut short).is_err());
        assert_eq!(short, [0xa5]);
    }

    #[test]
    fn maximum_capacity_and_overflow_refusal() {
        let input: Vec<u8> = (0..MAX_BYTES).map(|i| (i as u8).wrapping_add(1)).collect();
        let integer = Integer::from_octets(&input).unwrap();
        let mut output = [0; MAX_BYTES];
        integer.write_octets(&mut output).unwrap();
        assert_eq!(output.as_slice(), input.as_slice());
        assert!(Integer::from_octets(&[7; MAX_BYTES + 1]).is_err());
        let mut oversized = [0xa5; MAX_BYTES + 1];
        assert!(integer.write_octets(&mut oversized).is_err());
        assert!(oversized.iter().all(|&byte| byte == 0xa5));
    }

    #[test]
    fn owned_limbs_can_be_cleared() {
        let mut integer = Integer::from_octets(&[0xff; 32]).unwrap();
        assert_ne!(integer.limbs[0], 0);
        integer.clear();
        assert!(integer.limbs.iter().all(|&word| word == 0));
    }
}
