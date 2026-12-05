//! Original literal escaping; this does not serialize an existing RegExp pattern.
//! https://262.ecma-international.org/17.0/index.html#sec-regexp.escape
use super::{js_space, Fault, Runtime, Value, WorkKind};

#[cfg(test)]
#[path = "regexp_escape_tests.rs"]
mod tests;

#[derive(Clone)]
struct Escaped<I: Iterator<Item = u16> + Clone> {
    source: std::iter::Peekable<I>,
    first: bool,
    paired_trail: bool,
    pending: [u16; 6],
    at: usize,
    length: usize,
}
impl<I: Iterator<Item = u16> + Clone> Escaped<I> {
    fn new(source: I) -> Self {
        Self { source: source.peekable(), first: true, paired_trail: false, pending: [0; 6], at: 0, length: 0 }
    }
    fn hex(&mut self, value: u16, wide: bool) {
        const HEX: &[u8;16] = b"0123456789abcdef";
        self.pending[0] = u16::from(b'\\');
        self.pending[1] = u16::from(if wide { b'u' } else { b'x' });
        let digits = if wide { 4 } else { 2 };
        for index in 0..digits {
            self.pending[index+2] = u16::from(HEX[usize::from((value >> (4*(digits-index-1))) & 15)]);
        }
        self.length = digits + 2;
    }
}
impl<I: Iterator<Item = u16> + Clone> Iterator for Escaped<I> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        if self.at < self.length { let value = self.pending[self.at]; self.at += 1; return Some(value); }
        let unit = self.source.next()?;
        let first = self.first;
        self.first = false;
        self.at = 1;
        self.length = 1;
        self.pending[0] = unit;
        if self.paired_trail {
            self.paired_trail = false;
        } else if (0xd800..=0xdbff).contains(&unit) && self.source.peek().is_some_and(|u| (0xdc00..=0xdfff).contains(u)) {
            // StringToCodePoints keeps an actual pair as one ordinary code
            // point. Its two output units must both remain unescaped.
            self.paired_trail = true;
        } else if first && unit <= 0x7f && (unit as u8).is_ascii_alphanumeric() {
            self.hex(unit, false);
        } else if unit <= 0x7f && b"^$\\.*+?()[]{}|/".contains(&(unit as u8)) {
            self.pending[0] = u16::from(b'\\'); self.pending[1] = unit; self.length = 2;
        } else if let Some(letter) = match unit { 9 => Some(b't'), 10 => Some(b'n'), 11 => Some(b'v'), 12 => Some(b'f'), 13 => Some(b'r'), _ => None } {
            self.pending[0] = u16::from(b'\\'); self.pending[1] = u16::from(letter); self.length = 2;
        } else if (unit <= 0x7f && b",-=<>#&!%:;@~'`\"".contains(&(unit as u8)))
            || char::from_u32(u32::from(unit)).is_some_and(js_space)
            || (0xd800..=0xdfff).contains(&unit) {
            self.hex(unit, unit > 0xff);
        }
        Some(self.pending[0])
    }
}

impl Runtime {
    fn regexp_escape_output<I: Iterator<Item = u16> + Clone>(&mut self, source: I, bytes: usize) -> Result<Value, Fault> {
        self.work_as(bytes, WorkKind::StringMethodInput)?;
        let escaped = Escaped::new(source);
        let mut count = 0usize;
        for _ in escaped.clone() {
            self.step()?;
            // Output is well-formed, so each unit needs at least one UTF-8
            // byte. Reject impossible output before allocating any backing.
            count = count.checked_add(1).filter(|n| *n <= self.limits.capacity.string_bytes)
                .ok_or_else(|| self.string_limit_fault())?;
        }
        self.string_units_output(escaped, count, bytes, "RegExp.escape")
    }

    pub(super) fn regexp_escape_value(&mut self, value: &Value) -> Result<Value, Fault> {
        // No ToString, boxing or author callback belongs to this operation.
        match value {
            Value::String(text) => self.regexp_escape_output(text.encode_utf16(), text.len()),
            Value::StringUnits(units) => self.regexp_escape_output(units.iter().copied(), value.bytes()),
            _ => Err(Fault::exception("TypeError", "RegExp.escape requires a String.")),
        }
    }
}
