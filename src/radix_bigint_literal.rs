//! Exact compiler-owned conversion of validated power-of-two BigInt digits.
use super::{compilation_storage_limit, limits, Fault};
use std::{fmt::Write, mem::size_of, sync::Arc};

pub(super) fn convert(
    digits: &[u8], radix: u32, available: usize, capacity: limits::Capacities,
    mut checkpoint: impl FnMut() -> Result<(), Fault>,
) -> Result<Arc<str>, Fault> {
    let width = match radix { 16 => 7, 8 => 9, 2 => 28, _ => unreachable!("validated literal radix") };
    let storage = || compilation_storage_limit(capacity);
    let mut words = Vec::<u32>::new();
    let mut work = 0usize;
    // Poll word operations as well as source progress: conversion is quadratic
    // for large integers, even when the lexer already scanned the whole token.
    let mut poll = || -> Result<(), Fault> {
        if work % 4096 == 0 { checkpoint()?; }
        work = work.wrapping_add(1);
        Ok(())
    };
    let mut chunk = 0u32;
    let mut count = 0u32;
    let mut input = digits.iter().copied().peekable();
    while let Some(byte) = input.next() {
        poll()?;
        if byte == b'_' { continue; }
        chunk = chunk * radix + (byte as char).to_digit(radix).expect("validated literal digit");
        count += 1;
        if count != width && input.peek().is_some() { continue; }
        let base = u64::from(radix.pow(count));
        let mut carry = u64::from(chunk);
        for word in &mut words {
            poll()?;
            let total = u64::from(*word) * base + carry;
            *word = (total % 1_000_000_000) as u32;
            carry = total / 1_000_000_000;
        }
        // Every flushed unsigned prefix is monotone. Refuse an impossible
        // payload before growing another word or doing more quadratic work.
        let length = if carry != 0 {
            words.len().saturating_mul(9).saturating_add(carry.ilog10() as usize + 1)
        } else { decimal_length(&words) };
        if length > capacity.string_bytes { return Err(Fault::new("BigInt literal payload exceeds the string capacity.")); }
        if carry != 0 {
            if words.len() == words.capacity() {
                let old = words.capacity().saturating_mul(size_of::<u32>());
                let needed = words.len().checked_add(1).ok_or_else(storage)?;
                let geometric = words.capacity().saturating_mul(2).max(1);
                let target = if old.saturating_add(geometric.saturating_mul(size_of::<u32>())) <= available {
                    geometric
                } else { needed };
                if old.saturating_add(target.saturating_mul(size_of::<u32>())) > available { return Err(storage()); }
                // Growth can temporarily retain both allocations. Admit before
                // reserving, then verify the allocator's actual returned capacity.
                words.try_reserve_exact(target - words.len()).map_err(|_| storage())?;
                if old.saturating_add(words.capacity().saturating_mul(size_of::<u32>())) > available { return Err(storage()); }
            }
            words.push(carry as u32);
        }
        chunk = 0;
        count = 0;
    }
    let length = decimal_length(&words);
    if length > capacity.string_bytes { return Err(Fault::new("BigInt literal payload exceeds the string capacity.")); }
    let scratch = words.capacity().saturating_mul(size_of::<u32>());
    let backing = length.saturating_add(2 * size_of::<usize>());
    if scratch.saturating_add(length).saturating_add(backing) > available { return Err(storage()); }
    let mut text = String::new();
    text.try_reserve_exact(length).map_err(|_| storage())?;
    if scratch.saturating_add(text.capacity()).saturating_add(backing) > available { return Err(storage()); }
    match words.last() {
        Some(last) => {
            write!(text, "{last}").expect("String formatting cannot fail");
            for word in words[..words.len() - 1].iter().rev() {
                poll()?;
                write!(text, "{word:09}").expect("String formatting cannot fail");
            }
        }
        None => text.push('0'),
    }
    checkpoint()?;
    debug_assert_eq!(text.len(), length);
    Ok(Arc::from(text))
}

fn decimal_length(words: &[u32]) -> usize {
    match words.last() {
        Some(last) => (words.len() - 1).saturating_mul(9).saturating_add(last.ilog10() as usize + 1),
        None => 1,
    }
}
