//! Original bounded code-unit codecs for browser legacy escape/unescape.
//! https://262.ecma-international.org/17.0/index.html#sec-escape-string
use super::{Fault, Runtime, Value, WorkKind};
#[derive(Clone)]
enum Units<'a> {
    Scalar(std::str::EncodeUtf16<'a>),
    Raw(std::iter::Copied<std::slice::Iter<'a, u16>>),
}
impl Iterator for Units<'_> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        match self { Self::Scalar(s) => s.next(), Self::Raw(s) => s.next() }
    }
}
fn allowed(unit: u16) -> bool {
    matches!(unit, 0x30..=0x39 | 0x41..=0x5a | 0x61..=0x7a | 0x5f | 0x40 | 0x2a | 0x2b | 0x2d | 0x2e | 0x2f)
}
#[derive(Clone)]
struct Encoded<'a> { units: Units<'a>, pending: [u16; 6], at: usize, len: usize }
impl Iterator for Encoded<'_> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        if self.at == self.len {
            let unit = self.units.next()?;
            if allowed(unit) { return Some(unit); }
            self.pending[0] = 0x25;
            let (start, digits) = if unit <= 0xff { (1, 2) } else { self.pending[1] = 0x75; (2, 4) };
            for index in 0..digits {
                self.pending[start + index] = b"0123456789ABCDEF"[((unit >> ((digits - index - 1) * 4)) & 15) as usize] as u16;
            }
            self.at = 0; self.len = start + digits;
        }
        let unit = self.pending[self.at]; self.at += 1; Some(unit)
    }
}
fn hex(unit: u16) -> Option<u16> {
    match unit { 0x30..=0x39 => Some(unit - 0x30), 0x41..=0x46 => Some(unit - 0x41 + 10), 0x61..=0x66 => Some(unit - 0x61 + 10), _ => None }
}
#[derive(Clone)]
struct Decoded<'a> { units: Units<'a> }
impl Iterator for Decoded<'_> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        let unit = self.units.next()?;
        if unit != 0x25 { return Some(unit); }
        let mut probe = self.units.clone();
        let Some(first) = probe.next() else { return Some(unit); };
        let digits = if first == 0x75 { 4 } else { 2 };
        let mut value = 0u16;
        for index in 0..digits {
            let part = if first != 0x75 && index == 0 { first } else {
                let Some(part) = probe.next() else { return Some(unit); }; part
            };
            let Some(digit) = hex(part) else { return Some(unit); };
            value = value * 16 + digit;
        }
        // Only a complete valid sequence advances the original input. A
        // produced percent is not inspected again; malformed text is literal.
        self.units = probe;
        Some(value)
    }
}
impl Runtime {
    pub(super) fn legacy_escape_value(&mut self, value: &Value, encode: bool) -> Result<Value, Fault> {
        // Six output units per input unit is the structural maximum. Charge
        // all three bounded iterator passes before scanning or allocating.
        let scan = value.bytes().checked_mul(18).ok_or_else(|| Fault::new("Legacy escape input size overflow."))?;
        self.work_as(scan, WorkKind::StringMethodInput)?;
        let units = match value {
            Value::String(s) => Units::Scalar(s.encode_utf16()),
            Value::StringUnits(s) => Units::Raw(s.iter().copied()),
            _ => return Err(Fault::new("Legacy escape requires an already converted string.")),
        };
        if encode {
            let output = Encoded { units, pending: [0; 6], at: 0, len: 0 };
            self.legacy_escape_output(output, "Legacy escape")
        } else {
            self.legacy_escape_output(Decoded { units }, "Legacy unescape")
        }
    }
    fn legacy_escape_output<I: Iterator<Item = u16> + Clone>(&mut self, output: I, label: &str) -> Result<Value, Fault> {
        let mut count = 0usize;
        for _ in output.clone() {
            self.step()?;
            count = count.checked_add(1).ok_or_else(|| Fault::new("Legacy escape output size overflow."))?;
        }
        self.string_units_output(output, count, 0, label)
    }
}
