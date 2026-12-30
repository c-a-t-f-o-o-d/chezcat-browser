// Original fixed-capacity Montgomery arithmetic for odd RSA moduli.
// Work is fixed by public modulus width and no exponent bit selects a branch.
// Rust compilation and native tests do not establish a timing guarantee.

use super::{Integer, WORDS};
use std::sync::atomic::{Ordering, compiler_fence};

pub struct Montgomery {
    modulus: Integer,
    words: usize,
    negative_inverse: u32,
    r_squared: Integer,
    one_montgomery: Integer,
}

fn nonzero(value: u64) -> u32 {
    ((value | value.wrapping_neg()) >> 63) as u32
}

fn subtract(left: &Integer, right: &Integer, words: usize) -> (Integer, u32) {
    let mut output = Integer { limbs: [0; WORDS] };
    let mut borrow = 0u64;
    for index in 0..words {
        let minuend = u64::from(left.limbs[index]);
        let subtrahend = u64::from(right.limbs[index]) + borrow;
        output.limbs[index] = minuend.wrapping_sub(subtrahend) as u32;
        borrow = u64::from(minuend < subtrahend);
    }
    (output, borrow as u32)
}

fn select(left: &Integer, right: &Integer, choice: u32, words: usize) -> Integer {
    let mask = 0u32.wrapping_sub(choice);
    let mut output = Integer { limbs: [0; WORDS] };
    for index in 0..words {
        output.limbs[index] = (left.limbs[index] & !mask) | (right.limbs[index] & mask);
    }
    output
}

fn double_reduced(value: &Integer, modulus: &Integer, words: usize) -> Integer {
    let mut doubled = Integer { limbs: [0; WORDS] };
    let mut carry = 0u64;
    for index in 0..words {
        let sum = u64::from(value.limbs[index]) * 2 + carry;
        doubled.limbs[index] = sum as u32;
        carry = sum >> 32;
    }
    let (difference, borrow) = subtract(&doubled, modulus, words);
    select(&doubled, &difference, nonzero(carry) | (borrow ^ 1), words)
}

impl Montgomery {
    /// Accept an odd, minimal modulus greater than one. RSA key policy is a
    /// separate caller check; small widths are useful for exact arithmetic tests.
    pub fn new(modulus: &[u8]) -> Result<Self, String> {
        if modulus.is_empty() || modulus[0] == 0 || modulus.len() > WORDS * 4 {
            return Err("RSA modulus is empty, nonminimal or exceeds finite bound.".into());
        }
        let words = modulus.len().div_ceil(4);
        let number = Integer::from_octets(modulus)?;
        if number.limbs[0] & 1 == 0 || (words == 1 && number.limbs[0] == 1) {
            return Err("RSA Montgomery modulus must be odd and greater than one.".into());
        }
        let first = number.limbs[0];
        let mut inverse = 1u32;
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2u32.wrapping_sub(first.wrapping_mul(inverse)));
        }
        let mut power = Integer { limbs: [0; WORDS] };
        power.limbs[0] = 1;
        for _ in 0..(32 * words) {
            power = double_reduced(&power, &number, words);
        }
        let one_montgomery = power;
        let mut r_squared = Integer {
            limbs: one_montgomery.limbs,
        };
        for _ in 0..(32 * words) {
            r_squared = double_reduced(&r_squared, &number, words);
        }
        Ok(Self {
            modulus: number,
            words,
            negative_inverse: inverse.wrapping_neg(),
            r_squared,
            one_montgomery,
        })
    }

    fn raw_multiply(&self, left: &Integer, right: &Integer) -> Integer {
        let count = self.words;
        let mut temp = [0u32; 2 * WORDS + 1];
        for i in 0..count {
            let mut carry = 0u64;
            for j in 0..count {
                let slot = i + j;
                let sum = u64::from(temp[slot])
                    + u64::from(left.limbs[i]) * u64::from(right.limbs[j])
                    + carry;
                temp[slot] = sum as u32;
                carry = sum >> 32;
            }
            for slot in i + count..=2 * count {
                let sum = u64::from(temp[slot]) + carry;
                temp[slot] = sum as u32;
                carry = sum >> 32;
            }
        }
        for i in 0..count {
            let factor = temp[i].wrapping_mul(self.negative_inverse);
            let mut carry = 0u64;
            for j in 0..count {
                let slot = i + j;
                let sum = u64::from(temp[slot])
                    + u64::from(factor) * u64::from(self.modulus.limbs[j])
                    + carry;
                temp[slot] = sum as u32;
                carry = sum >> 32;
            }
            for slot in i + count..=2 * count {
                let sum = u64::from(temp[slot]) + carry;
                temp[slot] = sum as u32;
                carry = sum >> 32;
            }
        }
        let mut unreduced = Integer { limbs: [0; WORDS] };
        unreduced.limbs[..count].copy_from_slice(&temp[count..2 * count]);
        let (difference, borrow) = subtract(&unreduced, &self.modulus, count);
        let output = select(
            &unreduced,
            &difference,
            nonzero(u64::from(temp[2 * count])) | (borrow ^ 1),
            count,
        );
        for limb in &mut temp {
            unsafe { std::ptr::write_volatile(limb, 0) };
        }
        compiler_fence(Ordering::SeqCst);
        output
    }

    /// Inputs must already be below the validated modulus. This fixed-work
    /// primitive does not perform private-key validation or sign a message.
    pub fn multiply_reduced(&self, left: &Integer, right: &Integer) -> Integer {
        let left_montgomery = self.raw_multiply(left, &self.r_squared);
        let right_montgomery = self.raw_multiply(right, &self.r_squared);
        let product = self.raw_multiply(&left_montgomery, &right_montgomery);
        let mut one = Integer { limbs: [0; WORDS] };
        one.limbs[0] = 1;
        self.raw_multiply(&product, &one)
    }

    /// Every exponent bit performs a square and multiply; selection uses a
    /// limb mask. Inputs must be validated by the eventual signing caller.
    pub fn exponentiate_reduced(&self, base: &Integer, exponent: &Integer) -> Integer {
        let base_montgomery = self.raw_multiply(base, &self.r_squared);
        let mut result = Integer {
            limbs: self.one_montgomery.limbs,
        };
        for bit in (0..32 * self.words).rev() {
            let square = self.raw_multiply(&result, &result);
            let product = self.raw_multiply(&square, &base_montgomery);
            let select_bit = (exponent.limbs[bit / 32] >> (bit % 32)) & 1;
            result = select(&square, &product, select_bit, self.words);
        }
        let mut one = Integer { limbs: [0; WORDS] };
        one.limbs[0] = 1;
        self.raw_multiply(&result, &one)
    }
}

#[cfg(test)]
mod tests {
    use super::{Integer, Montgomery};

    fn value(number: u64) -> Integer {
        Integer::from_octets(&number.to_be_bytes()).unwrap()
    }

    fn decoded(number: &Integer) -> u64 {
        let mut bytes = [0; 8];
        number.write_octets(&mut bytes).unwrap();
        u64::from_be_bytes(bytes)
    }

    #[test]
    fn odd_modulus_and_finite_bounds_are_required() {
        for bad in [&[][..], &[0][..], &[1][..], &[2][..], &[0, 17][..]] {
            assert!(Montgomery::new(bad).is_err());
        }
        assert!(Montgomery::new(&[3; 513]).is_err());
    }

    #[test]
    fn exact_one_word_product_and_exponent() {
        let context = Montgomery::new(&[17]).unwrap();
        assert_eq!(decoded(&context.multiply_reduced(&value(5), &value(7))), 1);
        assert_eq!(
            decoded(&context.exponentiate_reduced(&value(5), &value(13))),
            3
        );
        assert_eq!(
            decoded(&context.exponentiate_reduced(&value(0), &value(0))),
            1
        );
    }

    #[test]
    fn carry_and_reduction_cross_word_boundaries() {
        let modulus = 4_294_967_291u64;
        let context = Montgomery::new(&modulus.to_be_bytes()[4..]).unwrap();
        let left = modulus - 2;
        let right = modulus - 3;
        assert_eq!(
            decoded(&context.multiply_reduced(&value(left), &value(right))),
            (left * right % modulus)
        );
        let modulus = 4_294_967_297u64;
        let context = Montgomery::new(&modulus.to_be_bytes()[3..]).unwrap();
        assert_eq!(
            decoded(&context.multiply_reduced(&value(modulus - 1), &value(modulus - 1))),
            1
        );
    }

    #[test]
    fn large_width_modulus_identity() {
        let mut modulus = [0xff; 256];
        modulus[255] = 0xfd;
        let context = Montgomery::new(&modulus).unwrap();
        let one = value(1);
        let product = context.multiply_reduced(&one, &one);
        assert_eq!(decoded(&product), 1);
        // For n = 2^2048 - 3, 2^65537 = 2 * (2^2048)^32 = 2 * 3^32 (mod n).
        let two = value(2);
        let exponent = value(65_537);
        assert_eq!(
            decoded(&context.exponentiate_reduced(&two, &exponent)),
            3_706_040_377_703_682
        );
    }

    #[test]
    fn products_and_powers_match_small_exact_integer_arithmetic() {
        for modulus in [
            3u64,
            17,
            257,
            65_537,
            4_294_967_291,
            4_294_967_297,
            9_223_372_036_854_775_783,
        ] {
            let encoded = modulus.to_be_bytes();
            let first = encoded.iter().position(|&byte| byte != 0).unwrap();
            let context = Montgomery::new(&encoded[first..]).unwrap();
            let values = [0, 1, 2 % modulus, modulus / 2, modulus - 1];
            for left in values {
                for right in values {
                    let expected =
                        ((u128::from(left) * u128::from(right)) % u128::from(modulus)) as u64;
                    assert_eq!(
                        decoded(&context.multiply_reduced(&value(left), &value(right))),
                        expected,
                        "{left} * {right} modulo {modulus}"
                    );
                }
                for exponent in [0, 1, 2, 3, 7, 17, 65_537] {
                    let mut expected = 1u128;
                    for _ in 0..exponent {
                        expected = expected * u128::from(left) % u128::from(modulus);
                    }
                    assert_eq!(
                        decoded(&context.exponentiate_reduced(&value(left), &value(exponent))),
                        expected as u64,
                        "{left}^{exponent} modulo {modulus}"
                    );
                }
            }
        }
    }
}
