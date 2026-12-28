//! Original AES-128/AES-192/AES-256 GCM with bounded IVs and selected tags.
//!
//! AES follows FIPS 197 (2023 update), sections 4–5. GCM follows NIST
//! SP 800-38D, sections 6–7. No external implementation or crate is used.
//! S-box evaluation uses finite-field arithmetic on sixteen byte lanes;
//! GHASH uses fixed masked multiplication. Neither uses key-indexed tables.
//! These source-level properties do not guarantee compiler/CPU constant time
//! or guaranteed erasure, and this experimental code has not been audited.
//!
//! The caller must never repeat an IV with the same key and must manage key
//! lifetimes. This module does not generate entropy or manage record counters.
//! <https://doi.org/10.6028/NIST.FIPS.197-upd1>
//! <https://doi.org/10.6028/NIST.SP.800-38D>

use std::sync::atomic::{compiler_fence, Ordering};

pub const MAX_INPUT_BYTES: usize = 1024 * 1024;
pub const TAG_BYTES: usize = 16;

/// Encrypt a message and append its complete 16-byte authentication tag.
/// 16-, 24- and 32-byte keys are supported. AAD is authenticated unchanged.
pub fn seal(key: &[u8], nonce: &[u8; 12], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    seal_with_tag(key, nonce, aad, plaintext, TAG_BYTES)
}

/// Seal with a selected 4-, 8- or 12-through-16-byte tag. Short tags require
/// caller-enforced key lifetime and verification-attempt limits.
pub fn seal_with_tag(key: &[u8], nonce: &[u8; 12], aad: &[u8], plaintext: &[u8], tag_bytes: usize) -> Result<Vec<u8>, String> {
    seal_with_iv(key, nonce, aad, plaintext, tag_bytes)
}

/// Seal with a bounded 1-through-64-byte IV, including the 96-bit fast path.
pub fn seal_with_iv(key: &[u8], iv: &[u8], aad: &[u8], plaintext: &[u8], tag_bytes: usize) -> Result<Vec<u8>, String> {
    check_iv_tag(iv, tag_bytes)?;
    check_lengths(aad.len(), plaintext.len())?;
    check_short_tag_packet(tag_bytes, aad.len(), plaintext.len())?;
    let aes = Aes::new(key)?;
    let initial = initial_counter(&aes, iv);
    let capacity = plaintext
        .len()
        .checked_add(tag_bytes)
        .ok_or("AES-GCM output length overflow.")?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(capacity)
        .map_err(|_| "Cannot allocate AES-GCM output.")?;
    output.extend_from_slice(plaintext);
    counter_xor(&aes, &initial, &mut output);
    let tag = authenticate(&aes, &initial, aad, &output);
    output.extend_from_slice(&tag[..tag_bytes]);
    Ok(output)
}

/// Authenticate ciphertext and its appended tag before allocating or computing
/// any plaintext. Truncated tags and all authentication failures return errors.
pub fn open(
    key: &[u8],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext_with_tag: &[u8],
) -> Result<Vec<u8>, String> {
    open_with_tag(key, nonce, aad, ciphertext_with_tag, TAG_BYTES)
}

/// Check the complete supplied tag prefix before allocating or exposing plaintext.
pub fn open_with_tag(key: &[u8], nonce: &[u8; 12], aad: &[u8], ciphertext_with_tag: &[u8], tag_bytes: usize) -> Result<Vec<u8>, String> {
    open_with_iv(key, nonce, aad, ciphertext_with_tag, tag_bytes)
}

/// Authenticate before allocating or computing plaintext for a bounded IV.
pub fn open_with_iv(key: &[u8], iv: &[u8], aad: &[u8], ciphertext_with_tag: &[u8], tag_bytes: usize) -> Result<Vec<u8>, String> {
    check_iv_tag(iv, tag_bytes)?;
    let length = ciphertext_with_tag
        .len()
        .checked_sub(tag_bytes)
        .ok_or("AES-GCM input is missing its authentication tag.")?;
    check_lengths(aad.len(), length)?;
    check_short_tag_packet(tag_bytes, aad.len(), length)?;
    let aes = Aes::new(key)?;
    let initial = initial_counter(&aes, iv);
    let (ciphertext, received) = ciphertext_with_tag.split_at(length);
    let expected = authenticate(&aes, &initial, aad, ciphertext);
    if !tags_equal(&expected, received) {
        return Err("AES-GCM authentication failed.".into());
    }
    let mut plaintext = Vec::new();
    plaintext
        .try_reserve_exact(length)
        .map_err(|_| "Cannot allocate AES-GCM plaintext.")?;
    plaintext.extend_from_slice(ciphertext);
    counter_xor(&aes, &initial, &mut plaintext);
    Ok(plaintext)
}

fn check_tag_bytes(tag_bytes: usize) -> Result<(), String> {
    if !matches!(tag_bytes, 4 | 8 | 12..=TAG_BYTES) {
        return Err("AES-GCM tag must be 32, 64 or 96-128 bits.".into());
    }
    Ok(())
}

fn check_iv_tag(iv: &[u8], tag_bytes: usize) -> Result<(), String> {
    check_tag_bytes(tag_bytes)?;
    if !(1..=64).contains(&iv.len()) {
        return Err("AES-GCM IV must be between 8 and 512 bits.".into());
    }
    Ok(())
}

fn check_short_tag_packet(tag_bytes: usize, aad_length: usize, text_length: usize) -> Result<(), String> {
    if tag_bytes == 4 && aad_length.checked_add(text_length).is_none_or(|length| length > 1024) {
        return Err("AES-GCM 32-bit tag requires at most 1024 combined AAD and text bytes.".into());
    }
    // The existing 1 MiB bounds for each input keep 64-bit-tag packets within
    // the 2^21-byte row of SP 800-38D Appendix C, Table 2.
    Ok(())
}

fn check_lengths(aad_length: usize, text_length: usize) -> Result<(), String> {
    if aad_length > MAX_INPUT_BYTES || text_length > MAX_INPUT_BYTES {
        return Err("AES-GCM inputs are limited to 1 MiB each.".into());
    }
    // At most 65536 payload blocks use distinct inc32 counters, none equal
    // to J0. Both 64-bit bit-length fields fit exactly.
    Ok(())
}

#[inline(never)]
fn tags_equal(expected: &[u8; TAG_BYTES], received: &[u8]) -> bool {
    debug_assert!(matches!(received.len(), 4 | 8 | 12..=TAG_BYTES));
    let mut difference = 0u8;
    for index in 0..received.len() {
        difference |= expected[index] ^ received[index];
    }
    difference == 0
}

// The low bit of each of sixteen independent byte lanes in a u128.
const BYTE_ONES: u128 = 0x0101_0101_0101_0101_0101_0101_0101_0101;
const LOW_SEVEN: u128 = BYTE_ONES * 0x7f;

// Multiply each byte by x modulo x^8+x^4+x^3+x+1 (the AES polynomial).
#[inline]
fn times_x(bytes: u128) -> u128 {
    ((bytes & LOW_SEVEN) << 1) ^ (((bytes >> 7) & BYTE_ONES).wrapping_mul(0x1b))
}

// Each selected low bit expands to an entire byte mask. The factors occupy
// disjoint byte lanes, so integer multiplication by 0xff creates no carries
// between lanes. Exactly eight iterations handle every possible input byte.
#[inline]
fn field_multiply(mut left: u128, mut right: u128) -> u128 {
    let mut product = 0u128;
    for _ in 0..8 {
        product ^= left & (right & BYTE_ONES).wrapping_mul(0xff);
        left = times_x(left);
        right = (right >> 1) & LOW_SEVEN;
    }
    product
}

// Squaring is linear in characteristic two. Squaring the eight polynomial
// basis values and reducing modulo 0x11b gives 01,04,10,40,1b,6c,ab,9a.
// Apply those fixed coefficients to every byte in parallel, with no lookup.
#[inline]
fn field_square(bytes: u128) -> u128 {
    (bytes & BYTE_ONES)
        ^ (((bytes >> 1) & BYTE_ONES) << 2)
        ^ (((bytes >> 2) & BYTE_ONES) << 4)
        ^ (((bytes >> 3) & BYTE_ONES) << 6)
        ^ ((bytes >> 4) & BYTE_ONES).wrapping_mul(0x1b)
        ^ ((bytes >> 5) & BYTE_ONES).wrapping_mul(0x6c)
        ^ ((bytes >> 6) & BYTE_ONES).wrapping_mul(0xab)
        ^ ((bytes >> 7) & BYTE_ONES).wrapping_mul(0x9a)
}

#[inline]
fn rotate_each_byte(bytes: u128, count: u32) -> u128 {
    let high_mask = BYTE_ONES * u128::from((0xffu8) << count);
    let low_mask = BYTE_ONES * ((1u128 << count) - 1);
    ((bytes << count) & high_mask) | ((bytes >> (8 - count)) & low_mask)
}

fn invert_bytes(bytes: u128) -> u128 {
    // A fixed addition chain for a^254 = a^-1 in GF(2^8); it also maps zero
    // to zero. Four multiplications and seven squarings work on all 16 bytes.
    let a2 = field_square(bytes);
    let a3 = field_multiply(a2, bytes);
    let a6 = field_square(a3);
    let a7 = field_multiply(a6, bytes);
    let a14 = field_square(a7);
    let a15 = field_multiply(a14, bytes);
    let a30 = field_square(a15);
    let a60 = field_square(a30);
    let a120 = field_square(a60);
    let a127 = field_multiply(a120, a7);
    field_square(a127)
}

fn sub_bytes(bytes: u128) -> u128 {
    let inverse = invert_bytes(bytes);
    // FIPS 197 equation 5.3, expressed as byte-local rotations and XOR.
    inverse
        ^ rotate_each_byte(inverse, 1)
        ^ rotate_each_byte(inverse, 2)
        ^ rotate_each_byte(inverse, 3)
        ^ rotate_each_byte(inverse, 4)
        ^ (BYTE_ONES * 0x63)
}

fn inverse_sub_bytes(bytes: u128) -> u128 {
    // Inverse of FIPS 197's affine map, followed by the same multiplicative
    // inverse as encryption. Every byte lane follows the same arithmetic.
    invert_bytes(
        rotate_each_byte(bytes, 1)
            ^ rotate_each_byte(bytes, 3)
            ^ rotate_each_byte(bytes, 6)
            ^ (BYTE_ONES * 0x05),
    )
}

// State bytes are packed little-endian in the FIPS column-major order:
// byte 4*c+r is row r, column c. These masks select fixed, public positions.
fn shift_rows(state: u128) -> u128 {
    const ROW_ZERO: u128 = 0x0000_00ff_0000_00ff_0000_00ff_0000_00ff;
    (state & ROW_ZERO)
        | (state.rotate_right(32) & (ROW_ZERO << 8))
        | (state.rotate_right(64) & (ROW_ZERO << 16))
        | (state.rotate_right(96) & (ROW_ZERO << 24))
}

fn inverse_shift_rows(state: u128) -> u128 {
    const ROW_ZERO: u128 = 0x0000_00ff_0000_00ff_0000_00ff_0000_00ff;
    (state & ROW_ZERO)
        | (state.rotate_left(32) & (ROW_ZERO << 8))
        | (state.rotate_left(64) & (ROW_ZERO << 16))
        | (state.rotate_left(96) & (ROW_ZERO << 24))
}

fn mix_columns(state: u128) -> u128 {
    // Rotate one byte within each 32-bit column, without crossing columns.
    let next = ((state >> 8) & 0x00ff_ffff_00ff_ffff_00ff_ffff_00ff_ffff)
        | ((state << 24) & 0xff00_0000_ff00_0000_ff00_0000_ff00_0000);
    let adjacent = state ^ next;
    let opposite = ((adjacent >> 16) & 0x0000_ffff_0000_ffff_0000_ffff_0000_ffff)
        | ((adjacent << 16) & 0xffff_0000_ffff_0000_ffff_0000_ffff_0000);
    // Each output byte is a_i XOR (a_0 XOR ... XOR a_3)
    // XOR 2*(a_i XOR a_(i+1)), equivalent to the specified AES matrix.
    state ^ adjacent ^ opposite ^ times_x(adjacent)
}

fn inverse_mix_columns(state: u128) -> u128 {
    // Multiplying by the inverse AES matrix is equivalent to adding
    // 4*(a_i XOR a_(i+2)) in each column before the forward matrix.
    let opposite = ((state >> 16) & 0x0000_ffff_0000_ffff_0000_ffff_0000_ffff)
        | ((state << 16) & 0xffff_0000_ffff_0000_ffff_0000_ffff_0000);
    mix_columns(state ^ times_x(times_x(state ^ opposite)))
}

/// Shared original AES block primitive for GCM and TLS 1.2 CBC. Callers must
/// supply an authenticated mode; a raw AES block is not a secure protocol.
pub(crate) struct Aes {
    round_keys: [u128; 15],
    rounds: usize,
}

impl Drop for Aes {
    fn drop(&mut self) {
        // Best effort for this owned schedule, not a guarantee that the compiler
        // or CPU never created other copies in registers or stack storage.
        for round_key in &mut self.round_keys {
            unsafe { std::ptr::write_volatile(round_key, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

impl Aes {
    pub(crate) fn new(key: &[u8]) -> Result<Self, String> {
        if !matches!(key.len(), 16 | 24 | 32) {
            return Err("AES requires a 16-byte, 24-byte or 32-byte key.".into());
        }
        let key_words = key.len() / 4;
        let rounds = key_words + 6;
        let mut words = [0u32; 60];
        for (word, bytes) in words.iter_mut().zip(key.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        let mut round_constant = 1u8;
        for index in key_words..4 * (rounds + 1) {
            let mut previous = words[index - 1];
            if index % key_words == 0 {
                previous = sub_bytes(u128::from(previous.rotate_left(8))) as u32
                    ^ (u32::from(round_constant) << 24);
                round_constant = times_x(u128::from(round_constant)) as u8;
            } else if key_words == 8 && index % key_words == 4 {
                previous = sub_bytes(u128::from(previous)) as u32;
            }
            words[index] = words[index - key_words] ^ previous;
        }
        let mut aes = Self { round_keys: [0u128; 15], rounds };
        for (key, chunk) in aes.round_keys.iter_mut().zip(words.as_chunks::<4>().0) {
            let mut block = [0u8; 16];
            for (destination, word) in block.as_chunks_mut::<4>().0.iter_mut().zip(chunk) {
                *destination = word.to_be_bytes();
            }
            *key = u128::from_le_bytes(block);
            for byte in &mut block {
                unsafe { std::ptr::write_volatile(byte, 0) };
            }
        }
        for word in &mut words {
            unsafe { std::ptr::write_volatile(word, 0) };
        }
        compiler_fence(Ordering::SeqCst);
        Ok(aes)
    }

    pub(crate) fn encrypt(&self, block: &[u8; 16]) -> [u8; 16] {
        let mut state = u128::from_le_bytes(*block) ^ self.round_keys[0];
        for round in 1..self.rounds {
            state = mix_columns(shift_rows(sub_bytes(state))) ^ self.round_keys[round];
        }
        state = shift_rows(sub_bytes(state)) ^ self.round_keys[self.rounds];
        state.to_le_bytes()
    }

    pub(crate) fn decrypt(&self, block: &[u8; 16]) -> [u8; 16] {
        let mut state = u128::from_le_bytes(*block) ^ self.round_keys[self.rounds];
        for round in (1..self.rounds).rev() {
            state = inverse_mix_columns(
                inverse_sub_bytes(inverse_shift_rows(state)) ^ self.round_keys[round],
            );
        }
        state = inverse_sub_bytes(inverse_shift_rows(state)) ^ self.round_keys[0];
        state.to_le_bytes()
    }
}

fn check_cbc_blocks(input: &[u8]) -> Result<(), String> {
    if input.is_empty() || !input.len().is_multiple_of(16) {
        return Err("AES-CBC requires one or more complete 16-byte blocks.".into());
    }
    if input.len() > MAX_INPUT_BYTES {
        return Err("AES-CBC input is limited to 1 MiB.".into());
    }
    Ok(())
}

/// Encrypt complete blocks using the supplied IV exactly as SP 800-38A 6.2.
/// The caller supplies an unpredictable IV and handles padding and integrity.
pub(crate) fn cbc_encrypt_aligned(key: &[u8], iv: &[u8; 16], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    check_cbc_blocks(plaintext)?;
    let aes = Aes::new(key)?;
    let mut output = Vec::new();
    output.try_reserve_exact(plaintext.len()).map_err(|_| "Cannot allocate AES-CBC output.")?;
    let mut previous = *iv;
    for block in plaintext.as_chunks::<16>().0 {
        let mut chained = *block;
        for (byte, prior) in chained.iter_mut().zip(previous) {
            *byte ^= prior;
        }
        previous = aes.encrypt(&chained);
        output.extend_from_slice(&previous);
    }
    Ok(output)
}

/// Decrypt complete blocks without interpreting padding or authenticating data.
/// A caller must verify integrity before exposing any returned plaintext.
pub(crate) fn cbc_decrypt_aligned(key: &[u8], iv: &[u8; 16], ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    check_cbc_blocks(ciphertext)?;
    let aes = Aes::new(key)?;
    let mut output = Vec::new();
    output.try_reserve_exact(ciphertext.len()).map_err(|_| "Cannot allocate AES-CBC output.")?;
    let mut previous = *iv;
    for block in ciphertext.as_chunks::<16>().0 {
        let mut decoded = aes.decrypt(block);
        for (byte, prior) in decoded.iter_mut().zip(previous) {
            *byte ^= prior;
        }
        output.extend_from_slice(&decoded);
        previous = *block;
    }
    Ok(output)
}

/// XOR input with AES-CTR using the caller's complete initial counter block.
/// Only the rightmost `counter_bits` change; the caller must keep counter blocks
/// unique across messages under one key and authenticate data separately.
pub(crate) fn ctr_xor_selected(
    key: &[u8], initial_counter: &[u8; 16], counter_bits: usize, input: &[u8],
) -> Result<Vec<u8>, String> {
    if !(1..=128).contains(&counter_bits) {
        return Err("AES-CTR counter length must be between 1 and 128 bits.".into());
    }
    if input.len() > MAX_INPUT_BYTES {
        return Err("AES-CTR input is limited to 1 MiB.".into());
    }
    let blocks = input.len().div_ceil(16);
    if counter_bits < 128 && (blocks as u128) > (1u128 << counter_bits) {
        return Err("AES-CTR input would repeat a counter block.".into());
    }
    let aes = Aes::new(key)?;
    let mut output = Vec::new();
    output.try_reserve_exact(input.len()).map_err(|_| "Cannot allocate AES-CTR output.")?;
    output.extend_from_slice(input);
    let mask = if counter_bits == 128 { u128::MAX } else { (1u128 << counter_bits) - 1 };
    let initial = u128::from_be_bytes(*initial_counter);
    let fixed = initial & !mask;
    let start = initial & mask;
    for (index, chunk) in output.chunks_mut(16).enumerate() {
        let counter = (fixed | (start.wrapping_add(index as u128) & mask)).to_be_bytes();
        let stream = aes.encrypt(&counter);
        for (byte, key_byte) in chunk.iter_mut().zip(stream) {
            *byte ^= key_byte;
        }
    }
    Ok(output)
}

fn counter_xor(aes: &Aes, initial: &[u8; 16], bytes: &mut [u8]) {
    debug_assert!(bytes.len() <= MAX_INPUT_BYTES);
    let mut counter = *initial;
    let start = u32::from_be_bytes(initial[12..].try_into().unwrap());
    for (index, chunk) in bytes.chunks_mut(16).enumerate() {
        // At most 65536 blocks are used; inc32 never repeats within this call.
        counter[12..].copy_from_slice(&start.wrapping_add((index as u32) + 1).to_be_bytes());
        let mask = aes.encrypt(&counter);
        for (byte, stream) in chunk.iter_mut().zip(mask) {
            *byte ^= stream;
        }
    }
}

// NIST SP 800-38D Algorithm 1. The most significant encoded bit represents
// the constant polynomial coefficient; reduction therefore shifts right.
fn ghash_multiply(mut left: u128, mut right: u128) -> u128 {
    const REDUCTION: u128 = 0xe100_0000_0000_0000_0000_0000_0000_0000;
    let mut product = 0u128;
    for _ in 0..128 {
        product ^= right & 0u128.wrapping_sub(left >> 127);
        right = (right >> 1) ^ (REDUCTION & 0u128.wrapping_sub(right & 1));
        left <<= 1;
    }
    product
}

fn ghash_part(accumulator: &mut u128, hash_key: u128, bytes: &[u8]) {
    let (blocks, tail) = bytes.as_chunks::<16>();
    for block in blocks {
        *accumulator = ghash_multiply(*accumulator ^ u128::from_be_bytes(*block), hash_key);
    }
    if !tail.is_empty() {
        let mut padded = [0u8; 16];
        padded[..tail.len()].copy_from_slice(tail);
        *accumulator = ghash_multiply(*accumulator ^ u128::from_be_bytes(padded), hash_key);
    }
}

fn initial_counter(aes: &Aes, iv: &[u8]) -> [u8; 16] {
    if iv.len() == 12 {
        let mut initial = [0u8; 16];
        initial[..12].copy_from_slice(iv);
        initial[15] = 1;
        return initial;
    }
    let hash_key = u128::from_be_bytes(aes.encrypt(&[0u8; 16]));
    let mut accumulator = 0u128;
    ghash_part(&mut accumulator, hash_key, iv);
    ghash_multiply(accumulator ^ (iv.len() as u128 * 8), hash_key).to_be_bytes()
}

fn authenticate(aes: &Aes, initial: &[u8; 16], aad: &[u8], ciphertext: &[u8]) -> [u8; 16] {
    let hash_key = u128::from_be_bytes(aes.encrypt(&[0u8; 16]));
    let mut accumulator = 0u128;
    // Padding is applied to each input separately, not to their concatenation.
    ghash_part(&mut accumulator, hash_key, aad);
    ghash_part(&mut accumulator, hash_key, ciphertext);
    let length_block = ((aad.len() as u128 * 8) << 64) | (ciphertext.len() as u128 * 8);
    accumulator = ghash_multiply(accumulator ^ length_block, hash_key);
    (accumulator ^ u128::from_be_bytes(aes.encrypt(initial))).to_be_bytes()
}

/// RFC 3394 key wrap with the default integrity value. This accepts whole
/// 64-bit data blocks, with at least two blocks, and no padded-wrap variant.
pub(crate) fn kw_wrap(kek: &[u8], key_data: &[u8]) -> Result<Vec<u8>, String> {
    let aes = Aes::new(kek)?;
    if key_data.len() < 16 || !key_data.len().is_multiple_of(8) || key_data.len() > MAX_INPUT_BYTES {
        return Err("AES-KW requires 16 bytes to 1 MiB of whole 8-byte blocks.".into());
    }
    let count = key_data.len() / 8;
    let mut output = Vec::new();
    output.try_reserve_exact(key_data.len() + 8).map_err(|_| "Cannot allocate AES-KW output.")?;
    output.extend_from_slice(&[0xa6; 8]);
    output.extend_from_slice(key_data);
    let mut a = u64::from_be_bytes([0xa6; 8]);
    for round in 0..6 {
        for index in 0..count {
            let offset = 8 + index * 8;
            let mut block = [0u8; 16];
            block[..8].copy_from_slice(&a.to_be_bytes());
            block[8..].copy_from_slice(&output[offset..offset + 8]);
            block = aes.encrypt(&block);
            a = u64::from_be_bytes(block[..8].try_into().unwrap()) ^ (round * count + index + 1) as u64;
            output[offset..offset + 8].copy_from_slice(&block[8..]);
        }
    }
    output[..8].copy_from_slice(&a.to_be_bytes());
    Ok(output)
}

/// RFC 3394 unwrap. No key data is returned before the default IV matches.
pub(crate) fn kw_unwrap(kek: &[u8], wrapped: &[u8]) -> Result<Vec<u8>, String> {
    let aes = Aes::new(kek)?;
    if wrapped.len() < 24 || !wrapped.len().is_multiple_of(8) || wrapped.len() > MAX_INPUT_BYTES + 8 {
        return Err("AES-KW wrapped input requires 24 bytes to 1 MiB plus IV in whole 8-byte blocks.".into());
    }
    let count = wrapped.len() / 8 - 1;
    let mut data = Vec::new();
    data.try_reserve_exact(wrapped.len() - 8).map_err(|_| "Cannot allocate AES-KW plaintext buffer.")?;
    data.extend_from_slice(&wrapped[8..]);
    let mut a = u64::from_be_bytes(wrapped[..8].try_into().unwrap());
    for round in (0..6).rev() {
        for index in (0..count).rev() {
            let offset = index * 8;
            let mut block = [0u8; 16];
            block[..8].copy_from_slice(&(a ^ (round * count + index + 1) as u64).to_be_bytes());
            block[8..].copy_from_slice(&data[offset..offset + 8]);
            block = aes.decrypt(&block);
            a = u64::from_be_bytes(block[..8].try_into().unwrap());
            data[offset..offset + 8].copy_from_slice(&block[8..]);
        }
    }
    let mut difference = 0u8;
    for byte in a.to_be_bytes() { difference |= byte ^ 0xa6; }
    if difference != 0 {
        for byte in &mut data { unsafe { std::ptr::write_volatile(byte, 0) }; }
        compiler_fence(Ordering::SeqCst);
        return Err("AES-KW integrity check failed.".into());
    }
    Ok(data)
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

    // An independent polynomial-product/remainder calculation for testing
    // packed lane boundaries, rather than repeating the runtime xtime method.
    fn polynomial_product(a: u8, b: u8) -> u8 {
        let mut product = 0u16;
        for bit in 0..8 {
            if b & (1 << bit) != 0 {
                product ^= u16::from(a) << bit;
            }
        }
        for bit in (8..=14).rev() {
            if product & (1 << bit) != 0 {
                product ^= 0x11b << (bit - 8);
            }
        }
        product as u8
    }

    #[test]
    fn packed_field_and_sbox_match_the_polynomial_definition() {
        for value in 0..=255u8 {
            let lanes: [u8; 16] = std::array::from_fn(|i| value.wrapping_add(i as u8));
            let packed = u128::from_le_bytes(lanes);
            let squared = field_square(packed).to_le_bytes();
            let substituted = sub_bytes(packed).to_le_bytes();
            for i in 0..16 {
                assert_eq!(squared[i], polynomial_product(lanes[i], lanes[i]));
                let inverse = if lanes[i] == 0 {
                    0
                } else {
                    (1..=255u8)
                        .find(|&candidate| polynomial_product(lanes[i], candidate) == 1)
                        .unwrap()
                };
                let mut expected = 0x63u8;
                for bit in 0..8 {
                    let output = ((inverse >> bit)
                        ^ (inverse >> ((bit + 4) % 8))
                        ^ (inverse >> ((bit + 5) % 8))
                        ^ (inverse >> ((bit + 6) % 8))
                        ^ (inverse >> ((bit + 7) % 8)))
                        & 1;
                    expected ^= output << bit;
                }
                assert_eq!(substituted[i], expected);
            }
            assert_eq!(inverse_sub_bytes(sub_bytes(packed)), packed);
            assert_eq!(sub_bytes(inverse_sub_bytes(packed)), packed);
            assert_eq!(inverse_shift_rows(shift_rows(packed)), packed);
            assert_eq!(inverse_mix_columns(mix_columns(packed)), packed);
        }
    }

    #[test]
    fn fips197_block_examples() {
        let input: [u8; 16] = hex("00112233445566778899aabbccddeeff").try_into().unwrap();
        for (key, output) in [
            (
                "000102030405060708090a0b0c0d0e0f",
                "69c4e0d86a7b0430d8cdb78070b4c55a",
            ),
            (
                "000102030405060708090a0b0c0d0e0f1011121314151617",
                "dda97ca4864cdfe06eaf70a0ec0d7191",
            ),
            (
                "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
                "8ea2b7ca516745bfeafc49904b496089",
            ),
        ] {
            assert_eq!(
                Aes::new(&hex(key)).unwrap().encrypt(&input).as_slice(),
                hex(output)
            );
            let ciphertext: [u8; 16] = hex(output).try_into().unwrap();
            assert_eq!(Aes::new(&hex(key)).unwrap().decrypt(&ciphertext), input);
        }
    }

    // FIPS 197 (2001), Appendix A.1 and C.1. These are published values at
    // distinct stages, so a matching final ciphertext alone cannot hide a
    // swapped state byte or a round-key error canceled by another transform.
    #[test]
    fn fips197_aes128_round_keys_and_state_steps() {
        let expanded = Aes::new(&hex("000102030405060708090a0b0c0d0e0f")).unwrap();
        assert_eq!(expanded.rounds, 10);
        for (round, expected) in [
            "000102030405060708090a0b0c0d0e0f",
            "d6aa74fdd2af72fadaa678f1d6ab76fe",
            "b692cf0b643dbdf1be9bc5006830b3fe",
            "b6ff744ed2c2c9bf6c590cbf0469bf41",
            "47f7f7bc95353e03f96c32bcfd058dfd",
            "3caaa3e8a99f9deb50f3af57adf622aa",
            "5e390f7df7a69296a7553dc10aa31f6b",
            "14f9701ae35fe28c440adf4d4ea9c026",
            "47438735a41c65b9e016baf4aebf7ad2",
            "549932d1f08557681093ed9cbe2c974e",
            "13111d7fe3944a17f307a78b4d2b30c5",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(expanded.round_keys[round].to_le_bytes().as_slice(), hex(expected),
                       "round key {round}");
        }

        let appendix_key = Aes::new(&hex("2b7e151628aed2a6abf7158809cf4f3c")).unwrap();
        for (round, expected) in [
            (1, "a0fafe1788542cb123a339392a6c7605"),
            (2, "f2c295f27a96b9435935807a7359f67f"),
            (3, "3d80477d4716fe3e1e237e446d7a883b"),
            (10, "d014f9a8c9ee2589e13f0cc8b6630ca6"),
        ] {
            assert_eq!(appendix_key.round_keys[round].to_le_bytes().as_slice(), hex(expected),
                       "Appendix A.1 round key {round}");
        }

        let plaintext: [u8; 16] = hex("00112233445566778899aabbccddeeff").try_into().unwrap();
        let mut state = u128::from_le_bytes(plaintext) ^ expanded.round_keys[0];
        assert_eq!(state.to_le_bytes().as_slice(), hex("00102030405060708090a0b0c0d0e0f0"));
        let mut next_round = 1;
        for (round, sbox, shifted, mixed, next) in [
            (1, "63cab7040953d051cd60e0e7ba70e18c", "6353e08c0960e104cd70b751bacad0e7",
             "5f72641557f5bc92f7be3b291db9f91a", "89d810e8855ace682d1843d8cb128fe4"),
            (5, "36400926f9336d2d9fb59d23c42c3950", "36339d50f9b539269f2c092dc4406d23",
             "f4bcd45432e554d075f1d6c51dd03b3c", "c81677bc9b7ac93b25027992b0261996"),
            (9, "5411f4b56bd9700e96a0902fa1bb9aa1", "54d990a16ba09ab596bbf40ea111702f",
             "e9f74eec023020f61bf2ccf2353c21c7", "bd6e7c3df2b5779e0b61216e8b10b689"),
        ] {
            // Advance the rounds between the selected published checkpoints.
            while next_round < round {
                state = mix_columns(shift_rows(sub_bytes(state))) ^ expanded.round_keys[next_round];
                next_round += 1;
            }
            let after_sub = sub_bytes(state);
            assert_eq!(after_sub.to_le_bytes().as_slice(), hex(sbox), "SubBytes round {round}");
            let after_shift = shift_rows(after_sub);
            assert_eq!(after_shift.to_le_bytes().as_slice(), hex(shifted), "ShiftRows round {round}");
            let after_mix = mix_columns(after_shift);
            assert_eq!(after_mix.to_le_bytes().as_slice(), hex(mixed), "MixColumns round {round}");
            state = after_mix ^ expanded.round_keys[round];
            assert_eq!(state.to_le_bytes().as_slice(), hex(next), "round {round} start of next");
            next_round = round + 1;
        }
        let final_state = shift_rows(sub_bytes(state)) ^ expanded.round_keys[10];
        assert_eq!(final_state.to_le_bytes().as_slice(), hex("69c4e0d86a7b0430d8cdb78070b4c55a"));
        assert_eq!(expanded.decrypt(&final_state.to_le_bytes()), plaintext);
    }

    // FIPS 197 (2001), Appendices A.2 and C.2. AES-192 crosses a six-word
    // key boundary in the middle of a four-word round key.
    #[test]
    fn fips197_aes192_round_keys_and_state_steps() {
        let expanded = Aes::new(&hex("000102030405060708090a0b0c0d0e0f1011121314151617")).unwrap();
        assert_eq!(expanded.rounds, 12);
        for (round, expected) in [
            "000102030405060708090a0b0c0d0e0f",
            "10111213141516175846f2f95c43f4fe",
            "544afef55847f0fa4856e2e95c43f4fe",
            "40f949b31cbabd4d48f043b810b7b342",
            "58e151ab04a2a5557effb5416245080c",
            "2ab54bb43a02f8f662e3a95d66410c08",
            "f501857297448d7ebdf1c6ca87f33e3c",
            "e510976183519b6934157c9ea351f1e0",
            "1ea0372a995309167c439e77ff12051e",
            "dd7e0e887e2fff68608fc842f9dcc154",
            "859f5f237a8d5a3dc0c02952beefd63a",
            "de601e7827bcdf2ca223800fd8aeda32",
            "a4970a331a78dc09c418c271e3a41d5d",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(expanded.round_keys[round].to_le_bytes().as_slice(), hex(expected),
                       "Appendix C.2 round key {round}");
        }

        let appendix_key = Aes::new(&hex("8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b")).unwrap();
        for (round, expected) in [
            (1, "62f8ead2522c6b7bfe0c91f72402f5a5"),
            (2, "ec12068e6c827f6b0e7a95b95c56fec2"),
            (12, "e98ba06f448c773c8ecc720401002202"),
        ] {
            assert_eq!(appendix_key.round_keys[round].to_le_bytes().as_slice(), hex(expected),
                       "Appendix A.2 round key {round}");
        }

        let plaintext: [u8; 16] = hex("00112233445566778899aabbccddeeff").try_into().unwrap();
        let mut state = u128::from_le_bytes(plaintext) ^ expanded.round_keys[0];
        assert_eq!(state.to_le_bytes().as_slice(), hex("00102030405060708090a0b0c0d0e0f0"));
        let mut next_round = 1;
        for (round, sbox, shifted, mixed, next) in [
            (2, "84fb386f1ae1ac977941dd70832dd769", "84e1dd691a41d76f792d389783fbac70",
             "9f487f794f955f662afc86abd7f1ab29", "cb02818c17d2af9c62aa64428bb25fd7"),
            (6, "cdc972c53854a47e5d64c765904cc028", "cd54c7283864c0c55d4c727e90c9a465",
             "921f748fd96e937d622d7725ba8ba50c", "671ef1fd4e2a1e03dfdcb1ef3d789b30"),
            (11, "c4cedcabe694694e4b23bfdd6fb522fa", "c494bffae62322ab4bb5dc4e6fce69dd",
             "71d720933b6d677dc00b8f28238e0fb7", "afb73eeb1cd1b85162280f27fb20d585"),
        ] {
            while next_round < round {
                state = mix_columns(shift_rows(sub_bytes(state))) ^ expanded.round_keys[next_round];
                next_round += 1;
            }
            let after_sub = sub_bytes(state);
            assert_eq!(after_sub.to_le_bytes().as_slice(), hex(sbox), "SubBytes round {round}");
            let after_shift = shift_rows(after_sub);
            assert_eq!(after_shift.to_le_bytes().as_slice(), hex(shifted), "ShiftRows round {round}");
            let after_mix = mix_columns(after_shift);
            assert_eq!(after_mix.to_le_bytes().as_slice(), hex(mixed), "MixColumns round {round}");
            state = after_mix ^ expanded.round_keys[round];
            assert_eq!(state.to_le_bytes().as_slice(), hex(next), "round {round} start of next");
            next_round = round + 1;
        }
        let final_state = shift_rows(sub_bytes(state)) ^ expanded.round_keys[12];
        assert_eq!(final_state.to_le_bytes().as_slice(), hex("dda97ca4864cdfe06eaf70a0ec0d7191"));
        assert_eq!(expanded.decrypt(&final_state.to_le_bytes()), plaintext);
    }

    // FIPS 197 (2001), Appendices A.3 and C.3. AES-256 applies an extra
    // SubWord halfway through each eight-word key expansion cycle.
    #[test]
    fn fips197_aes256_round_keys_and_state_steps() {
        let expanded = Aes::new(&hex("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")).unwrap();
        assert_eq!(expanded.rounds, 14);
        for (round, expected) in [
            "000102030405060708090a0b0c0d0e0f",
            "101112131415161718191a1b1c1d1e1f",
            "a573c29fa176c498a97fce93a572c09c",
            "1651a8cd0244beda1a5da4c10640bade",
            "ae87dff00ff11b68a68ed5fb03fc1567",
            "6de1f1486fa54f9275f8eb5373b8518d",
            "c656827fc9a799176f294cec6cd5598b",
            "3de23a75524775e727bf9eb45407cf39",
            "0bdc905fc27b0948ad5245a4c1871c2f",
            "45f5a66017b2d387300d4d33640a820a",
            "7ccff71cbeb4fe5413e6bbf0d261a7df",
            "f01afafee7a82979d7a5644ab3afe640",
            "2541fe719bf500258813bbd55a721c0a",
            "4e5a6699a9f24fe07e572baacdf8cdea",
            "24fc79ccbf0979e9371ac23c6d68de36",
        ].iter().enumerate() {
            assert_eq!(expanded.round_keys[round].to_le_bytes().as_slice(), hex(expected),
                       "Appendix C.3 round key {round}");
        }

        let appendix_key = Aes::new(&hex("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4")).unwrap();
        for (round, expected) in [
            (2, "9ba354118e6925afa51a8b5f2067fcde"),
            (3, "a8b09c1a93d194cdbe49846eb75d5b9a"),
            (14, "fe4890d1e6188d0b046df344706c631e"),
        ] {
            assert_eq!(appendix_key.round_keys[round].to_le_bytes().as_slice(), hex(expected),
                       "Appendix A.3 round key {round}");
        }

        let plaintext: [u8; 16] = hex("00112233445566778899aabbccddeeff").try_into().unwrap();
        let mut state = u128::from_le_bytes(plaintext) ^ expanded.round_keys[0];
        assert_eq!(state.to_le_bytes().as_slice(), hex("00102030405060708090a0b0c0d0e0f0"));
        let mut next_round = 1;
        for (round, sbox, shifted, mixed, next) in [
            (2, "84fb386f1ae1ac97df5cfd237c49946b", "84e1fd6b1a5c946fdf4938977cfbac23",
             "bd2a395d2b6ac438d192443e615da195", "1859fbc28a1c00a078ed8aadc42f6109"),
            (6, "2e5bacf8af6ea9e73ac67a34c286ee2d", "2e6e7a2dafc6eef83a86ace7c25ba934",
             "b951c33c02e9bd29ae25cdb1efa08cc7", "7f074143cb4e243ec10c815d8375d54c"),
            (13, "d133f22a1aed2a7bfa0f44697c4f3ffd", "d1ed44fd1a0f3f2afa4ff27b7c332a69",
             "2c21a820306f154ab712c75eee0da04f", "627bceb9999d5aaac945ecf423f56da5"),
        ] {
            while next_round < round {
                state = mix_columns(shift_rows(sub_bytes(state))) ^ expanded.round_keys[next_round];
                next_round += 1;
            }
            let after_sub = sub_bytes(state);
            assert_eq!(after_sub.to_le_bytes().as_slice(), hex(sbox), "SubBytes round {round}");
            let after_shift = shift_rows(after_sub);
            assert_eq!(after_shift.to_le_bytes().as_slice(), hex(shifted), "ShiftRows round {round}");
            let after_mix = mix_columns(after_shift);
            assert_eq!(after_mix.to_le_bytes().as_slice(), hex(mixed), "MixColumns round {round}");
            state = after_mix ^ expanded.round_keys[round];
            assert_eq!(state.to_le_bytes().as_slice(), hex(next), "round {round} start of next");
            next_round = round + 1;
        }
        let final_state = shift_rows(sub_bytes(state)) ^ expanded.round_keys[14];
        assert_eq!(final_state.to_le_bytes().as_slice(), hex("8ea2b7ca516745bfeafc49904b496089"));
        assert_eq!(expanded.decrypt(&final_state.to_le_bytes()), plaintext);
    }

    // NIST SP 800-38A (2001), section 6.2 and Appendix F.2. Each prefix
    // checks the first block's IV and every subsequent ciphertext dependency.
    #[test]
    fn sp800_38a_cbc_all_key_widths_and_block_boundaries() {
        let iv: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let plaintext = hex(concat!(
            "6bc1bee22e409f96e93d7e117393172a",
            "ae2d8a571e03ac9c9eb76fac45af8e51",
            "30c81c46a35ce411e5fbc1191a0a52ef",
            "f69f2445df4f9b17ad2b417be66c3710",
        ));
        for (key, published) in [
            ("2b7e151628aed2a6abf7158809cf4f3c", concat!(
                "7649abac8119b246cee98e9b12e9197d",
                "5086cb9b507219ee95db113a917678b2",
                "73bed6b8e3c1743b7116e69e22229516",
                "3ff1caa1681fac09120eca307586e1a7")),
            ("8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b", concat!(
                "4f021db243bc633d7178183a9fa071e8",
                "b4d9ada9ad7dedf4e5e738763f69145a",
                "571b242012fb7ae07fa9baac3df102e0",
                "08b0e27988598881d920a9e64f5615cd")),
            ("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4", concat!(
                "f58c4c04d6e5f1ba779eabfb5f7bfbd6",
                "9cfc4e967edb808d679f777bc6702c7d",
                "39f23369a9d9bacfa530e26304231461",
                "b2eb05e2c39be9fcda6c19078c6a9d1b")),
        ] {
            let key = hex(key);
            let ciphertext = hex(published);
            for blocks in 1..=4 {
                let bytes = blocks * 16;
                assert_eq!(cbc_encrypt_aligned(&key, &iv, &plaintext[..bytes]).unwrap(), ciphertext[..bytes]);
                assert_eq!(cbc_decrypt_aligned(&key, &iv, &ciphertext[..bytes]).unwrap(), plaintext[..bytes]);
            }
        }
    }

    #[test]
    fn cbc_refuses_incomplete_oversize_and_wrong_keys() {
        let iv = [0u8; 16];
        let key = [0u8; 16];
        for length in [0, 1, 15, 17, MAX_INPUT_BYTES + 16] {
            let input = vec![0u8; length];
            assert!(cbc_encrypt_aligned(&key, &iv, &input).is_err(), "encrypt length {length}");
            assert!(cbc_decrypt_aligned(&key, &iv, &input).is_err(), "decrypt length {length}");
        }
        for length in [0, 15, 17, 23, 25, 31, 33] {
            let key = vec![0u8; length];
            assert!(cbc_encrypt_aligned(&key, &iv, &[0; 16]).is_err(), "encrypt key {length}");
            assert!(cbc_decrypt_aligned(&key, &iv, &[0; 16]).is_err(), "decrypt key {length}");
        }
        let changed_iv = [1u8; 16];
        assert_ne!(cbc_encrypt_aligned(&key, &iv, &[0; 16]).unwrap(),
                   cbc_encrypt_aligned(&key, &changed_iv, &[0; 16]).unwrap());
    }

    // NIST SP 800-38A (2001), section 6.5 and Appendix F.5. Every byte
    // prefix also checks the most-significant part of a final partial block.
    #[test]
    fn sp800_38a_ctr_all_key_widths_and_partial_blocks() {
        let counter: [u8; 16] = hex("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff").try_into().unwrap();
        let plaintext = hex(concat!(
            "6bc1bee22e409f96e93d7e117393172a",
            "ae2d8a571e03ac9c9eb76fac45af8e51",
            "30c81c46a35ce411e5fbc1191a0a52ef",
            "f69f2445df4f9b17ad2b417be66c3710",
        ));
        for (key, published) in [
            ("2b7e151628aed2a6abf7158809cf4f3c", concat!(
                "874d6191b620e3261bef6864990db6ce",
                "9806f66b7970fdff8617187bb9fffdff",
                "5ae4df3edbd5d35e5b4f09020db03eab",
                "1e031dda2fbe03d1792170a0f3009cee")),
            ("8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b", concat!(
                "1abc932417521ca24f2b0459fe7e6e0b",
                "090339ec0aa6faefd5ccc2c6f4ce8e94",
                "1e36b26bd1ebc670d1bd1d665620abf7",
                "4f78a7f6d29809585a97daec58c6b050")),
            ("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4", concat!(
                "601ec313775789a5b7a7f504bbf3d228",
                "f443e3ca4d62b59aca84e990cacaf5c5",
                "2b0930daa23de94ce87017ba2d84988d",
                "dfc9c58db67aada613c2dd08457941a6")),
        ] {
            let key = hex(key);
            let ciphertext = hex(published);
            for length in 0..=plaintext.len() {
                for counter_bits in [32, 128] {
                    assert_eq!(ctr_xor_selected(&key, &counter, counter_bits, &plaintext[..length]).unwrap(),
                               ciphertext[..length], "key {} length {length} bits {counter_bits}", key.len());
                    assert_eq!(ctr_xor_selected(&key, &counter, counter_bits, &ciphertext[..length]).unwrap(),
                               plaintext[..length]);
                }
            }
        }
    }

    #[test]
    fn ctr_counter_field_wrap_and_refusals() {
        let key = [0u8; 16];
        let aes = Aes::new(&key).unwrap();
        let initial = [0xffu8; 16];
        for (bits, second) in [
            (1, [0xff; 15].into_iter().chain([0xfe]).collect::<Vec<_>>()),
            (127, [0x80].into_iter().chain([0u8; 15]).collect::<Vec<_>>()),
            (128, vec![0u8; 16]),
        ] {
            let output = ctr_xor_selected(&key, &initial, bits, &[0u8; 32]).unwrap();
            assert_eq!(&output[..16], &aes.encrypt(&initial));
            let second: [u8; 16] = second.try_into().unwrap();
            assert_eq!(&output[16..], &aes.encrypt(&second));
        }
        let mut nine_bits = [0u8; 16];
        nine_bits[14] = 0xab;
        nine_bits[15] = 0xff;
        let output = ctr_xor_selected(&key, &nine_bits, 9, &[0u8; 32]).unwrap();
        nine_bits[14] = 0xaa;
        nine_bits[15] = 0;
        assert_eq!(&output[16..], &aes.encrypt(&nine_bits));
        assert!(ctr_xor_selected(&key, &initial, 1, &[0u8; 33]).is_err());
        assert!(ctr_xor_selected(&key, &initial, 0, &[]).is_err());
        assert!(ctr_xor_selected(&key, &initial, 129, &[]).is_err());
        assert!(ctr_xor_selected(&key, &initial, 128, &vec![0u8; MAX_INPUT_BYTES + 1]).is_err());
        assert!(ctr_xor_selected(&[0u8; 15], &initial, 128, &[0]).is_err());
    }

    // NIST's AES_GCM.pdf, AES-128 and AES-256 examples 1–5 (128-bit tags).
    // https://csrc.nist.gov/CSRC/media/Projects/Cryptographic-Standards-and-Guidelines/documents/examples/AES_GCM.pdf
    #[test]
    fn nist_gcm_published_examples() {
        let key = hex("feffe9928665731c6d6a8f9467308308");
        let nonce: [u8; 12] = hex("cafebabefacedbaddecaf888").try_into().unwrap();
        let plaintext = hex(concat!(
            "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a72",
            "1c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b391aafd255"
        ));
        let aad = hex(concat!(
            "3ad77bb40d7a3660a89ecaf32466ef97f5d3d58503b9699de785895a96fdbaaf",
            "43b1cd7f598ece23881b00e3ed0306887b0c785e27e8ad3f8223207104725dd4"
        ));
        for (key, ciphertext, tags) in [
            (
                key.clone(),
                concat!(
                    "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e",
                    "21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091473f5985"
                ),
                [
                    "3247184b3c4f69a44dbcd22887bbb418",
                    "4d5c2af327cd64a62cf35abd2ba6fab4",
                    "5f91d77123ef5eb9997913849b8dc1e9",
                    "64c0232904af398a5b67c10b53a5024d",
                    "f07c2528eea2fca1211f905e1b6a881b",
                ],
            ),
            (
                [key.as_slice(), key.as_slice()].concat(),
                concat!(
                    "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa",
                    "8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662898015ad"
                ),
                [
                    "fd2caa16a5832e76aa132c1453eeda7e",
                    "b094dac5d93471bdec1a502270e3cc6c",
                    "de34b6dcd4cee2fdbec3cea01af1ee44",
                    "c06d76f31930fef37acae23ed465ae62",
                    "e097195f4532da895fb917a5a55c6aa0",
                ],
            ),
        ] {
            let ciphertext = hex(ciphertext);
            for ((a, p), tag) in [(0, 0), (0, 64), (64, 0), (64, 64), (20, 60)]
                .into_iter()
                .zip(tags)
            {
                let mut expected = ciphertext[..p].to_vec();
                expected.extend_from_slice(&hex(tag));
                assert_eq!(
                    seal(&key, &nonce, &aad[..a], &plaintext[..p]).unwrap(),
                    expected
                );
                assert_eq!(
                    open(&key, &nonce, &aad[..a], &expected).unwrap(),
                    plaintext[..p]
                );
            }
        }
    }

    // NIST proposed GCM specification, Appendix B AES-192 cases 1 and 2.
    // https://csrc.nist.rip/groups/ST/toolkit/BCM/documents/proposedmodes/gcm/gcm-spec.pdf
    #[test]
    fn nist_gcm_192_published_examples() {
        let key = [0u8; 24];
        let nonce = [0u8; 12];
        let empty = hex("cd33b28ac773f74ba00ed1f312572435");
        assert_eq!(seal(&key, &nonce, b"", b"").unwrap(), empty);
        assert_eq!(open(&key, &nonce, b"", &empty).unwrap(), b"");
        let plaintext = [0u8; 16];
        let mut sealed = hex("98e7247c07f0fe411c267e4384b0f600");
        sealed.extend_from_slice(&hex("2ff58d80033927ab8ef4d4587514f0fb"));
        assert_eq!(seal(&key, &nonce, b"", &plaintext).unwrap(), sealed);
        assert_eq!(open(&key, &nonce, b"", &sealed).unwrap(), plaintext);
    }

    #[test]
    fn tampering_each_input_never_returns_plaintext() {
        let nonce = [0x42; 12];
        let aad = b"authenticated header";
        let plaintext = b"secret message with a partial last block";
        for key_length in [16, 24, 32] {
            let key = vec![0x91; key_length];
            let sealed = seal(&key, &nonce, aad, plaintext).unwrap();
            for index in 0..sealed.len() {
                let mut changed = sealed.clone();
                changed[index] ^= 1;
                assert!(open(&key, &nonce, aad, &changed).is_err());
            }
            for index in 0..key.len() {
                let mut changed = key.clone();
                changed[index] ^= 1;
                assert!(open(&changed, &nonce, aad, &sealed).is_err());
            }
            for index in 0..nonce.len() {
                let mut changed = nonce;
                changed[index] ^= 1;
                assert!(open(&key, &changed, aad, &sealed).is_err());
            }
            for index in 0..aad.len() {
                let mut changed = aad.to_vec();
                changed[index] ^= 1;
                assert!(open(&key, &nonce, &changed, &sealed).is_err());
            }
            assert!(open(&key, &nonce, aad, &sealed[..sealed.len() - 1]).is_err());
            let mut extended = sealed;
            extended.push(0);
            assert!(open(&key, &nonce, aad, &extended).is_err());
        }
    }

    #[test]
    fn exact_key_tag_and_resource_limits() {
        let nonce = [0u8; 12];
        for length in [0, 1, 15, 17, 23, 25, 31, 33, 64] {
            let key = vec![0u8; length];
            assert!(seal(&key, &nonce, b"", b"").is_err());
            assert!(open(&key, &nonce, b"", &[0; 16]).is_err());
        }
        for length in 0..16 {
            assert!(open(&[0; 16], &nonce, b"", &vec![0; length]).is_err());
        }
        assert!(check_lengths(MAX_INPUT_BYTES, MAX_INPUT_BYTES).is_ok());
        for (aad, text) in [
            (MAX_INPUT_BYTES + 1, 0),
            (0, MAX_INPUT_BYTES + 1),
            (usize::MAX, 0),
            (0, usize::MAX),
        ] {
            assert!(check_lengths(aad, text).is_err());
        }
        let too_large = vec![0; MAX_INPUT_BYTES + 1];
        assert!(seal(&[0; 16], &nonce, &too_large, b"").is_err());
        assert!(seal(&[0; 16], &nonce, b"", &too_large).is_err());
        assert!(open(&[0; 16], &nonce, &too_large, &[0; 16]).is_err());
        assert!(open(
            &[0; 16],
            &nonce,
            b"",
            &vec![0; MAX_INPUT_BYTES + TAG_BYTES + 1]
        )
        .is_err());
    }
    #[test]
    fn selected_tag_prefixes_authenticate_before_plaintext() {
        let nonce = [0x41; 12];
        let aad = b"header";
        let plaintext = b"private note";
        for key_length in [16, 24, 32] {
            let key = vec![0x51; key_length];
            let complete = seal(&key, &nonce, aad, plaintext).unwrap();
            for tag_bytes in [4, 8, 12, 13, 14, 15, 16] {
                let sealed = seal_with_tag(&key, &nonce, aad, plaintext, tag_bytes).unwrap();
                assert_eq!(sealed.len(), plaintext.len() + tag_bytes);
                assert_eq!(&sealed[..plaintext.len()], &complete[..plaintext.len()]);
                assert_eq!(&sealed[plaintext.len()..], &complete[plaintext.len()..plaintext.len() + tag_bytes]);
                assert_eq!(open_with_tag(&key, &nonce, aad, &sealed, tag_bytes).unwrap(), plaintext);
                for index in 0..sealed.len() {
                    let mut changed = sealed.clone();
                    changed[index] ^= 1;
                    assert!(open_with_tag(&key, &nonce, aad, &changed, tag_bytes).is_err());
                }
                assert!(open_with_tag(&key, &nonce, b"wrong", &sealed, tag_bytes).is_err());
                assert!(open_with_tag(&key, &nonce, aad, &sealed[..tag_bytes - 1], tag_bytes).is_err());
            }
        }
        for short in [0, 1, 3, 5, 7, 9, 11, 17] {
            assert!(seal_with_tag(&[0; 16], &nonce, b"", b"", short).is_err());
            assert!(open_with_tag(&[0; 16], &nonce, b"", &[0; 16], short).is_err());
        }
    }

    #[test]
    fn short_tag_packet_limit_and_general_iv_authentication() {
        let aad = vec![0x61; 1000];
        let plaintext = [0x42; 24];
        for key_length in [16, 24, 32] {
            let key = vec![0x51; key_length];
            for iv_length in [1, 8, 12, 16, 60, 64] {
                let iv = vec![0x31; iv_length];
                let complete = seal_with_iv(&key, &iv, &aad, &plaintext, 16).unwrap();
                for tag_bytes in [4, 8] {
                    let sealed = seal_with_iv(&key, &iv, &aad, &plaintext, tag_bytes).unwrap();
                    assert_eq!(&sealed[..plaintext.len()], &complete[..plaintext.len()]);
                    assert_eq!(&sealed[plaintext.len()..],
                               &complete[plaintext.len()..plaintext.len() + tag_bytes]);
                    assert_eq!(open_with_iv(&key, &iv, &aad, &sealed, tag_bytes).unwrap(), plaintext);
                    let mut changed = sealed.clone();
                    changed[0] ^= 1;
                    assert!(open_with_iv(&key, &iv, &aad, &changed, tag_bytes).is_err());
                    let mut changed = sealed.clone();
                    *changed.last_mut().unwrap() ^= 1;
                    assert!(open_with_iv(&key, &iv, &aad, &changed, tag_bytes).is_err());
                    assert!(open_with_iv(&key, &iv, b"wrong", &sealed, tag_bytes).is_err());
                }
                assert!(seal_with_iv(&key, &iv, &aad, &[0; 25], 4).is_err());
                let mut oversized = seal_with_iv(&key, &iv, &aad, &[0; 25], 8).unwrap();
                oversized.truncate(25 + 4);
                assert!(open_with_iv(&key, &iv, &aad, &oversized, 4).is_err());
            }
        }
    }

    // NIST proposed GCM specification, Appendix B, Test Case 11 (64-bit IV).
    // https://csrc.nist.rip/groups/ST/toolkit/BCM/documents/proposedmodes/gcm/gcm-spec.pdf
    #[test]
    fn nist_gcm_64_bit_iv_published_case11() {
        let key = hex("feffe9928665731c6d6a8f9467308308feffe9928665731c");
        let iv = hex("cafebabefacedbad");
        let aad = hex("feedfacedeadbeeffeedfacedeadbeefabaddad2");
        let plaintext = hex(concat!(
            "d9313225f88406e5a55909c5aff5269a",
            "86a7a9531534f7da2e4c303d8a318a72",
            "1c3c0c95956809532fcf0e2449a6b525",
            "b16aedf5aa0de657ba637b39",
        ));
        let mut expected = hex(concat!(
            "0f10f599ae14a154ed24b36e25324db8",
            "c566632ef2bbb34f8347280fc4507057",
            "fddc29df9a471f75c66541d4d4dad1c9",
            "e93a19a58e8b473fa0f062f7",
        ));
        expected.extend_from_slice(&hex("65dcc57fcf623a24094fcca40d3533f8"));
        let aes = Aes::new(&key).unwrap();
        assert_eq!(initial_counter(&aes, &iv), hex("a14378078d27258a6292737e1802ada5").as_slice());
        assert_eq!(seal_with_iv(&key, &iv, &aad, &plaintext, 16).unwrap(), expected);
        assert_eq!(open_with_iv(&key, &iv, &aad, &expected, 16).unwrap(), plaintext);
        for index in 0..expected.len() {
            let mut changed = expected.clone();
            changed[index] ^= 1;
            assert!(open_with_iv(&key, &iv, &aad, &changed, 16).is_err());
        }
        for tag_bytes in [8, 12, 16] {
            let short = seal_with_iv(&key, &iv, &aad, &plaintext, tag_bytes).unwrap();
            assert_eq!(&short[..plaintext.len()], &expected[..plaintext.len()]);
            assert_eq!(&short[plaintext.len()..], &expected[plaintext.len()..plaintext.len() + tag_bytes]);
            assert_eq!(open_with_iv(&key, &iv, &aad, &short, tag_bytes).unwrap(), plaintext);
        }
    }

    #[test]
    fn bounded_128_bit_iv_uses_full_tag_before_plaintext() {
        let key = [0x51; 32];
        let iv = [0x42; 16];
        let sealed = seal_with_iv(&key, &iv, b"header", b"private note", 16).unwrap();
        assert_eq!(open_with_iv(&key, &iv, b"header", &sealed, 16).unwrap(), b"private note");
        let mut changed = sealed.clone();
        changed[sealed.len() - 1] ^= 1;
        assert!(open_with_iv(&key, &iv, b"header", &changed, 16).is_err());
        for iv_length in [0, 65] {
            assert!(seal_with_iv(&key, &vec![0; iv_length], b"", b"", 16).is_err());
        }
        for iv_length in [1, 7] {
            let iv = vec![0x39; iv_length];
            let sealed = seal_with_iv(&key, &iv, b"header", b"private note", 12).unwrap();
            assert_eq!(open_with_iv(&key, &iv, b"header", &sealed, 12).unwrap(), b"private note");
        }
        assert_eq!(open_with_iv(&key, &iv, b"", &seal_with_iv(&key, &iv, b"", b"", 12).unwrap(), 12).unwrap(), b"");
    }

    // NIST proposed GCM specification, Appendix B, Test Case 12 (480-bit IV).
    #[test]
    fn nist_gcm_480_bit_iv_published_case12() {
        let key = hex("feffe9928665731c6d6a8f9467308308feffe9928665731c");
        let iv = hex(concat!(
            "9313225df88406e555909c5aff5269aa",
            "6a7a9538534f7da1e4c303d2a318a728",
            "c3c0c95156809539fcf0e2429a6b5254",
            "16aedbf5a0de6a57a637b39b",
        ));
        let aad = hex("feedfacedeadbeeffeedfacedeadbeefabaddad2");
        let plaintext = hex(concat!(
            "d9313225f88406e5a55909c5aff5269a",
            "86a7a9531534f7da2e4c303d8a318a72",
            "1c3c0c95956809532fcf0e2449a6b525",
            "b16aedf5aa0de657ba637b39",
        ));
        let mut expected = hex(concat!(
            "d27e88681ce3243c4830165a8fdcf9ff",
            "1de9a1d8e6b447ef6ef7b79828666e45",
            "81e79012af34ddd9e2f037589b292db3",
            "e67c036745fa22e7e9b7373b",
        ));
        expected.extend_from_slice(&hex("dcf566ff291c25bbb8568fc3d376a6d9"));
        assert_eq!(iv.len(), 60);
        let aes = Aes::new(&key).unwrap();
        assert_eq!(initial_counter(&aes, &iv), <[u8; 16]>::try_from(hex("4505cdc367a054c5002820e96aebef27")).unwrap());
        assert_eq!(seal_with_iv(&key, &iv, &aad, &plaintext, 16).unwrap(), expected);
        assert_eq!(open_with_iv(&key, &iv, &aad, &expected, 16).unwrap(), plaintext);
        let mut altered = expected.clone(); altered[0] ^= 1;
        assert!(open_with_iv(&key, &iv, &aad, &altered, 16).is_err());
        let short = seal_with_iv(&key, &iv, &aad, &plaintext, 12).unwrap();
        assert_eq!(&short[..plaintext.len()], &expected[..plaintext.len()]);
        assert_eq!(&short[plaintext.len()..], &expected[plaintext.len()..plaintext.len() + 12]);
        assert_eq!(open_with_iv(&key, &iv, &aad, &short, 12).unwrap(), plaintext);
        let edge = [0x5a; 64];
        let sealed = seal_with_iv(&key, &edge, &aad, &plaintext, 16).unwrap();
        assert_eq!(open_with_iv(&key, &edge, &aad, &sealed, 16).unwrap(), plaintext);
        assert!(seal_with_iv(&key, &[0; 65], &aad, &plaintext, 16).is_err());
    }

    #[test]
    fn rfc3394_all_six_published_wrap_and_unwrap_vectors() {
        // RFC 3394 section 4, including every published KEK width and data length.
        let cases = [
            ("000102030405060708090A0B0C0D0E0F",
             "00112233445566778899AABBCCDDEEFF",
             "1FA68B0A8112B447AEF34BD8FB5A7B829D3E862371D2CFE5"),
            ("000102030405060708090A0B0C0D0E0F1011121314151617",
             "00112233445566778899AABBCCDDEEFF",
             "96778B25AE6CA435F92B5B97C050AED2468AB8A17AD84E5D"),
            ("000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
             "00112233445566778899AABBCCDDEEFF",
             "64E8C3F9CE0F5BA263E9777905818A2A93C8191E7D6E8AE7"),
            ("000102030405060708090A0B0C0D0E0F1011121314151617",
             "00112233445566778899AABBCCDDEEFF0001020304050607",
             "031D33264E15D33268F24EC260743EDCE1C6C7DDEE725A936BA814915C6762D2"),
            ("000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
             "00112233445566778899AABBCCDDEEFF0001020304050607",
             "A8F9BC1612C68B3FF6E6F4FBE30E71E4769C8B80A32CB8958CD5D17D6B254DA1"),
            ("000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
             "00112233445566778899AABBCCDDEEFF000102030405060708090A0B0C0D0E0F",
             "28C9F404C4B810F4CBCCB35CFB87F8263F5786E2D80ED326CBC7F0E71A99F43BFB988B9B7A02DD21"),
        ];
        for (key, plain, expected) in cases {
            let key = hex(key);
            let plain = hex(plain);
            let expected = hex(expected);
            assert_eq!(kw_wrap(&key, &plain).unwrap(), expected);
            assert_eq!(kw_unwrap(&key, &expected).unwrap(), plain);
            let mut wrong_key = key.clone();
            wrong_key[0] ^= 1;
            assert!(kw_unwrap(&wrong_key, &expected).is_err());
            for index in 0..expected.len() {
                let mut altered = expected.clone();
                altered[index] ^= 1;
                assert!(kw_unwrap(&key, &altered).is_err(), "tampered byte {index}");
            }
        }
    }

    #[test]
    fn rfc3394_length_and_default_iv_refusals() {
        let key = hex("000102030405060708090A0B0C0D0E0F");
        for length in [0, 1, 8, 15, 17, 23, MAX_INPUT_BYTES + 8] {
            assert!(kw_wrap(&key, &vec![0; length]).is_err(), "wrap length {length}");
        }
        for length in [0, 8, 16, 23, 25, MAX_INPUT_BYTES + 16] {
            assert!(kw_unwrap(&key, &vec![0; length]).is_err(), "unwrap length {length}");
        }
        assert!(kw_wrap(&[0; 15], &[0; 16]).is_err());
        assert!(kw_unwrap(&[0; 33], &[0; 24]).is_err());
        let wrapped = kw_wrap(&key, &[0x5a; 16]).unwrap();
        assert!(kw_unwrap(&key, &wrapped).is_ok());
        let mut changed = wrapped;
        changed[0] ^= 1;
        assert!(kw_unwrap(&key, &changed).is_err());
    }

}
