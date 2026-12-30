// Exact bounded product check for the two declared RSA primes. This verifies
// n = p*q, not primality, CRT exponents or the private/public exponent relation.

use super::MAX_BYTES;
use std::sync::atomic::{Ordering, compiler_fence};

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
    use super::two_prime_product_matches;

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
