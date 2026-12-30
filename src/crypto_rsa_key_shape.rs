// Exact bounded product check for the two declared RSA primes. This verifies
// n = p*q, declared CRT relations, and small-factor exclusions; this is not
// a complete primality proof or a timing guarantee.

use super::{less_than, MAX_BYTES};
use std::sync::atomic::{compiler_fence, Ordering};

struct SecretBytes<const N: usize> {
    bytes: [u8; N],
}

impl<const N: usize> SecretBytes<N> {
    fn new() -> Self {
        Self { bytes: [0; N] }
    }
}

impl<const N: usize> Drop for SecretBytes<N> {
    fn drop(&mut self) {
        for byte in &mut self.bytes {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

// Bounded unsigned schoolbook product, with the result in big-endian order.
fn product(left: &[u8], right: &[u8]) -> Option<(SecretBytes<{ MAX_BYTES * 2 }>, usize)> {
    let count = left.len().checked_add(right.len())?;
    if left.is_empty() || right.is_empty() || count > MAX_BYTES * 2 {
        return None;
    }
    let mut result = SecretBytes::<{ MAX_BYTES * 2 }>::new();
    for (i, &a) in left.iter().rev().enumerate() {
        let mut carry = 0u32;
        for (j, &b) in right.iter().rev().enumerate() {
            let index = i + j;
            let value = u32::from(result.bytes[index]) + u32::from(a) * u32::from(b) + carry;
            result.bytes[index] = value as u8;
            carry = value >> 8;
        }
        result.bytes[i + right.len()] = carry as u8;
    }
    result.bytes[..count].reverse();
    Some((result, count))
}

// Binary remainder uses one extra high octet, so a shift never overflows the
// modulus width. Only canonical positive expected values are accepted.
fn remainder_matches(input: &[u8], modulus: &[u8], expected: &[u8]) -> bool {
    if modulus.is_empty()
        || modulus.len() > MAX_BYTES
        || modulus[0] == 0
        || expected.is_empty()
        || expected[0] == 0
        || !less_than(expected, modulus)
    {
        return false;
    }
    let width = modulus.len() + 1;
    let mut remainder = SecretBytes::<{ MAX_BYTES + 1 }>::new();
    let active = &mut remainder.bytes[..width];
    for &byte in input {
        for bit in (0..8).rev() {
            let mut carry = (byte >> bit) & 1;
            for slot in active.iter_mut().rev() {
                let next = *slot >> 7;
                *slot = (*slot << 1) | carry;
                carry = next;
            }
            if active[0] != 0 || active[1..] >= *modulus {
                let mut borrow = 0u16;
                for (slot, &value) in active[1..].iter_mut().rev().zip(modulus.iter().rev()) {
                    let difference = 256 + u16::from(*slot) - u16::from(value) - borrow;
                    *slot = difference as u8;
                    borrow = u16::from(difference < 256);
                }
                active[0] = active[0].wrapping_sub(borrow as u8);
            }
        }
    }
    active[0] == 0
        && active[1..width - expected.len()]
            .iter()
            .all(|&byte| byte == 0)
        && active[width - expected.len()..] == *expected
}

// Reject obvious odd composites before the private RSA operation. A divisor
// equal to the entire one-octet candidate is a valid small prime. Larger
// composites without these divisors still need full prime assurance.
pub fn passes_small_factor_screen(candidate: &[u8]) -> bool {
    const SMALL_PRIMES: [u16; 53] = [
        3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83, 89,
        97, 101, 103, 107, 109, 113, 127, 131, 137, 139, 149, 151, 157, 163, 167, 173, 179, 181,
        191, 193, 197, 199, 211, 223, 227, 229, 233, 239, 241, 251,
    ];
    if candidate.is_empty()
        || candidate.len() > MAX_BYTES
        || candidate[0] == 0
        || candidate[candidate.len() - 1] & 1 == 0
        || candidate == [1]
    {
        return false;
    }
    let mut accepted = true;
    for prime in SMALL_PRIMES {
        let mut remainder = 0u32;
        for &octet in candidate {
            remainder = (remainder * 256 + u32::from(octet)) % u32::from(prime);
        }
        if remainder == 0 && !(candidate.len() == 1 && candidate[0] == prime as u8) {
            accepted = false;
        }
    }
    accepted
}

/// Verify the canonical two-prime CRT fields from RFC 8017 A.1.2 and 3.2:
/// dP = d mod (p-1), dQ = d mod (q-1), e*dP = e*dQ = 1 modulo each
/// respective prime-minus-one, and qInv*q = 1 mod p. This is not a primality
/// test and its arithmetic has no established physical timing guarantee.
pub fn crt_relations_match(
    p: &[u8],
    q: &[u8],
    e: &[u8],
    d: &[u8],
    dp: &[u8],
    dq: &[u8],
    qi: &[u8],
) -> bool {
    if p.is_empty()
        || q.is_empty()
        || e.is_empty()
        || d.is_empty()
        || p.len() > MAX_BYTES
        || q.len() > MAX_BYTES
        || e.len() > MAX_BYTES
        || d.len() > MAX_BYTES
        || p[0] == 0
        || q[0] == 0
        || e[0] == 0
        || d[0] == 0
        || p[p.len() - 1] & 1 == 0
        || q[q.len() - 1] & 1 == 0
        || p == [1]
        || q == [1]
    {
        return false;
    }
    let mut p_minus_one = SecretBytes::<MAX_BYTES>::new();
    let mut q_minus_one = SecretBytes::<MAX_BYTES>::new();
    p_minus_one.bytes[..p.len()].copy_from_slice(p);
    q_minus_one.bytes[..q.len()].copy_from_slice(q);
    p_minus_one.bytes[p.len() - 1] -= 1;
    q_minus_one.bytes[q.len() - 1] -= 1;
    let pm1 = &p_minus_one.bytes[..p.len()];
    let qm1 = &q_minus_one.bytes[..q.len()];
    if !remainder_matches(d, pm1, dp)
        || !remainder_matches(d, qm1, dq)
        || !less_than(qi, p)
        || qi.is_empty()
        || qi[0] == 0
    {
        return false;
    }
    let Some((edp, edp_len)) = product(e, dp) else {
        return false;
    };
    let Some((edq, edq_len)) = product(e, dq) else {
        return false;
    };
    let Some((q_qi, q_qi_len)) = product(q, qi) else {
        return false;
    };
    remainder_matches(&edp.bytes[..edp_len], pm1, &[1])
        && remainder_matches(&edq.bytes[..edq_len], qm1, &[1])
        && remainder_matches(&q_qi.bytes[..q_qi_len], p, &[1])
}

pub fn two_prime_product_matches(modulus: &[u8], p: &[u8], q: &[u8]) -> bool {
    if modulus.is_empty()
        || modulus.len() > MAX_BYTES
        || p.is_empty()
        || q.is_empty()
        || p.len() > modulus.len()
        || q.len() > modulus.len()
        || p[0] == 0
        || q[0] == 0
        || p[p.len() - 1] & 1 == 0
        || q[q.len() - 1] & 1 == 0
        || p == [1]
        || q == [1]
        || p == q
        || !passes_small_factor_screen(p)
        || !passes_small_factor_screen(q)
    {
        return false;
    }
    let count = p.len() + q.len();
    if count < modulus.len() || count > modulus.len() + 1 {
        return false;
    }
    // Every slot sums at most MAX_BYTES byte products: under 2^26.
    let mut columns = [0u32; MAX_BYTES + 1];
    for (i, &left) in p.iter().rev().enumerate() {
        for (j, &right) in q.iter().rev().enumerate() {
            columns[i + j] += u32::from(left) * u32::from(right);
        }
    }
    for i in 0..count - 1 {
        let carry = columns[i] >> 8;
        columns[i] &= 0xff;
        columns[i + 1] += carry;
    }
    let mut difference = 0u32;
    for (index, &expected) in modulus.iter().rev().enumerate() {
        difference |= columns[index] ^ u32::from(expected);
    }
    for &remaining in &columns[modulus.len()..count] {
        difference |= remaining;
    }
    for word in &mut columns {
        unsafe { std::ptr::write_volatile(word, 0) };
    }
    compiler_fence(Ordering::SeqCst);
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::{
        crt_relations_match, passes_small_factor_screen, product, remainder_matches,
        two_prime_product_matches,
    };

    #[test]
    fn composite_factors_with_consistent_crt_relations_are_refused() {
        // The old shape checks admit n=9*11 and consistent declared CRT
        // relations for e=3, d=27. The factor 9 must now be refused.
        assert!(crt_relations_match(
            &[9],
            &[11],
            &[3],
            &[27],
            &[3],
            &[7],
            &[5]
        ));
        assert!(!two_prime_product_matches(&[99], &[9], &[11]));
        assert!(!passes_small_factor_screen(&[0x03, 0x03])); // 3*257
        assert!(passes_small_factor_screen(&[0x01, 0x02, 0x01])); // 257^2 remains unproved
        assert!(passes_small_factor_screen(&[3]));
        assert!(passes_small_factor_screen(&[251]));
        assert!(passes_small_factor_screen(&[0x01, 0x01])); // 257
    }

    fn magnitude(value: u128) -> Vec<u8> {
        let bytes = value.to_be_bytes();
        bytes[bytes.iter().position(|&byte| byte != 0).unwrap_or(15)..].to_vec()
    }

    #[test]
    fn crt_relations_match_independent_small_integer_arithmetic() {
        let valid = || crt_relations_match(&[61], &[53], &[17], &[0x0a, 0xc1], &[53], &[49], &[38]);
        assert!(valid());
        assert!(!crt_relations_match(
            &[61],
            &[53],
            &[17],
            &[0x0a, 0xc1],
            &[54],
            &[49],
            &[38]
        ));
        assert!(!crt_relations_match(
            &[61],
            &[53],
            &[17],
            &[0x0a, 0xc1],
            &[53],
            &[48],
            &[38]
        ));
        assert!(!crt_relations_match(
            &[61],
            &[53],
            &[17],
            &[0x0a, 0xc1],
            &[53],
            &[49],
            &[39]
        ));
        assert!(!crt_relations_match(
            &[61],
            &[53],
            &[19],
            &[0x0a, 0xc1],
            &[53],
            &[49],
            &[38]
        ));
        assert!(!crt_relations_match(
            &[61],
            &[53],
            &[17],
            &[0x0a, 0xc0],
            &[53],
            &[49],
            &[38]
        ));
        assert!(!crt_relations_match(
            &[61],
            &[53],
            &[17],
            &[0x0a, 0xc1],
            &[0, 53],
            &[49],
            &[38]
        ));
    }

    #[test]
    fn bounded_product_and_remainder_match_u128_oracle() {
        let mut state = 0x4217_6abe_f05d_1c39u64;
        for _ in 0..200 {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let left_value = (state | 1) as u128;
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let right_value = (state | 1) as u128;
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let modulus = ((state >> 1) | 3) as u128;
            let left = magnitude(left_value);
            let right = magnitude(right_value);
            let modulus = magnitude(modulus);
            let (actual, count) = product(&left, &right).unwrap();
            let expected_product = left_value * right_value;
            let mut actual_bytes = [0; 16];
            actual_bytes[16 - count..].copy_from_slice(&actual.bytes[..count]);
            assert_eq!(u128::from_be_bytes(actual_bytes), expected_product);
            let mut bytes = [0; 16];
            bytes[16 - modulus.len()..].copy_from_slice(&modulus);
            let remainder = expected_product % u128::from_be_bytes(bytes);
            if remainder != 0 {
                assert!(remainder_matches(
                    &actual.bytes[..count],
                    &modulus,
                    &magnitude(remainder)
                ));
            }
        }
    }

    #[test]
    fn exact_small_products_and_carries() {
        assert!(two_prime_product_matches(&[15], &[3], &[5]));
        assert!(two_prime_product_matches(&[0xfb, 0xfb], &[251], &[1, 1]));
        let p = 4_294_967_291u64;
        let q = 4_294_967_279u64;
        let n = p * q;
        assert!(two_prime_product_matches(
            &n.to_be_bytes(),
            &p.to_be_bytes()[4..],
            &q.to_be_bytes()[4..]
        ));
        assert!(!two_prime_product_matches(
            &(n + 1).to_be_bytes(),
            &p.to_be_bytes()[4..],
            &q.to_be_bytes()[4..]
        ));
    }

    #[test]
    fn malformed_declared_factors_refuse() {
        for (n, p, q) in [
            (&[15][..], &[1][..], &[15][..]),
            (&[15][..], &[0, 3][..], &[5][..]),
            (&[15][..], &[3][..], &[0, 5][..]),
            (&[15][..], &[3][..], &[3][..]),
            (&[15][..], &[2][..], &[5][..]),
            (&[15][..], &[3][..], &[4][..]),
            (&[15][..], &[3][..], &[7][..]),
        ] {
            assert!(!two_prime_product_matches(n, p, q));
        }
    }
}
