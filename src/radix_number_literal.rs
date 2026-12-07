//! Original single-round binary64 conversion of power-of-two integer text.
use super::Fault;

pub(super) fn parse(text: &str, radix: u32) -> Option<f64> {
    // This entry supplies a non-failing checkpoint; grammar failure stays None.
    parse_checked(text, radix, || Ok(())).ok().flatten()
}

pub(super) fn parse_checked(
    text: &str, radix: u32, mut checkpoint: impl FnMut() -> Result<(), Fault>,
) -> Result<Option<f64>, Fault> {
    let width = match radix { 2 => 1, 8 => 3, 16 => 4, _ => return Ok(None) };
    if text.is_empty() { return Ok(None); }
    let mut bits = 0usize;
    let mut significand = 0u64;
    let mut guard = false;
    let mut sticky = false;
    for (offset, byte) in text.bytes().enumerate() {
        if offset % 65_536 == 0 { checkpoint()?; }
        let Some(digit) = (byte as char).to_digit(radix) else { return Ok(None); };
        // A radix digit contributes an exact fixed-width binary group. Ignore
        // leading zero bits, retain 53, then preserve all rounding information.
        for shift in (0..width).rev() {
            let one = digit & (1 << shift) != 0;
            if bits == 0 && !one { continue; }
            bits = bits.saturating_add(1).min(1025);
            match bits {
                1..=53 => significand = (significand << 1) | u64::from(one),
                54 => guard = one,
                _ => sticky |= one,
            }
        }
    }
    checkpoint()?;
    if bits <= 53 { return Ok(Some(significand as f64)); }
    // One round-to-nearest, ties-to-even, including a carry into the exponent.
    if guard && (sticky || significand & 1 != 0) {
        significand += 1;
        if significand == 1 << 53 { significand >>= 1; bits += 1; }
    }
    if bits > 1024 { return Ok(Some(f64::INFINITY)); }
    let exponent = (bits as u64 - 1 + 1023) << 52;
    Ok(Some(f64::from_bits(exponent | (significand & ((1 << 52) - 1)))))
}
