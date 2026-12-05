//! Exact UTF-16 uppercase using the existing Rust/std Unicode mapping boundary.
//! https://tc39.es/ecma262/#sec-string.prototype.touppercase
use super::{Fault, Runtime, Value, WorkKind};

#[derive(Clone)]
enum Points<'a> {
    Scalar(std::str::Chars<'a>),
    Raw(std::char::DecodeUtf16<std::iter::Copied<std::slice::Iter<'a, u16>>>),
}
impl Iterator for Points<'_> {
    type Item = Result<char, u16>;
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Scalar(s) => s.next().map(Ok),
            Self::Raw(s) => s.next().map(|c| c.map_err(|e| e.unpaired_surrogate())),
        }
    }
}
#[derive(Clone)]
struct Uppercase<'a> {
    points: Points<'a>,
    mapping: Option<std::char::ToUppercase>,
    trailing: Option<u16>,
}
impl Iterator for Uppercase<'_> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        if let Some(unit) = self.trailing.take() { return Some(unit); }
        loop {
            if let Some(ch) = self.mapping.as_mut().and_then(Iterator::next) {
                let mut pair = [0; 2];
                let units = ch.encode_utf16(&mut pair);
                if units.len() == 2 { self.trailing = Some(units[1]); }
                return Some(units[0]);
            }
            match self.points.next()? {
                Ok(ch) => self.mapping = Some(ch.to_uppercase()),
                // A lone unit is a code point with no uppercase mapping. Keep
                // its identity, without replacement or a scalar-string copy.
                Err(unit) => return Some(unit),
            }
        }
    }
}
impl Runtime {
    pub(super) fn string_uppercase_value(&mut self, value: &Value) -> Result<Value, Fault> {
        let scan = value.bytes().checked_mul(3).ok_or_else(|| Fault::new("Uppercase input size overflow."))?;
        self.work_as(scan, WorkKind::StringMethodInput)?;
        let points = match value {
            Value::String(text) => Points::Scalar(text.chars()),
            Value::StringUnits(units) => Points::Raw(char::decode_utf16(units.iter().copied())),
            _ => return Err(Fault::new("Uppercase requires an already converted string.")),
        };
        // The cloneable standard mapping iterator handles expansions without a
        // whole intermediate allocation or an artificial mapping-length cap.
        let units = Uppercase { points, mapping: None, trailing: None };
        let mut count = 0usize;
        for _ in units.clone() {
            self.step()?;
            count = count.checked_add(1).ok_or_else(|| Fault::new("Uppercase output size overflow."))?;
        }
        self.string_units_output(units, count, 0, "String uppercase")
    }
}
