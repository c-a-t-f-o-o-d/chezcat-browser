//! Exact UTF-16 default lowercase with original-input final-sigma context.
//! Unicode 17, section 3.13 and SpecialCasing.txt; existing normative property
//! data retains its provenance in tools/reference/unicode-properties/source.json.
use super::{Fault, Runtime, Value, WorkKind};
use super::regexp::CaseProperties;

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
struct Lowercase<'a> {
    points: Points<'a>,
    properties: CaseProperties,
    before_cased: bool,
    mapping: Option<std::char::ToLowercase>,
    trailing: Option<u16>,
}
impl Iterator for Lowercase<'_> {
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
            let ch = match self.points.next()? {
                Ok(ch) => ch,
                Err(unit) => { self.before_cased = false; return Some(unit); }
            };
            let final_sigma = ch == '\u{3a3}' && self.before_cased &&
                !self.points.clone().find_map(|point| match point {
                    // Case_Ignorable takes precedence even when also Cased:
                    // the context repetition is possessive (e.g. U+0345).
                    Ok(c) if self.properties.ignorable(c) => None,
                    Ok(c) => Some(self.properties.cased(c)),
                    Err(_) => Some(false),
                }).unwrap_or(false);
            // Context uses the original input, never mapped output.
            if !self.properties.ignorable(ch) {
                self.before_cased = self.properties.cased(ch);
            }
            if final_sigma { return Some(0x3c2); }
            self.mapping = Some(ch.to_lowercase());
        }
    }
}
impl Runtime {
    pub(super) fn string_lowercase_value(&mut self, value: &Value) -> Result<Value, Fault> {
        self.work_as(CaseProperties::lookup_work(), WorkKind::StringMethodInput)?;
        let properties = CaseProperties::get().ok_or_else(|| Fault::new("Unicode case properties are unavailable."))?;
        // At most one sigma lookahead visits each intervening ignorable run:
        // sigma itself is not ignorable. Three complete output scans plus
        // their context scans are linear. Charge property binary searches and
        // input traversal before any scan or allocation, including raw units.
        let scan = value.bytes().checked_mul(properties.point_work())
            .and_then(|n| n.checked_mul(6))
            .ok_or_else(|| Fault::new("Lowercase input size overflow."))?;
        self.work_as(scan, WorkKind::StringMethodInput)?;
        let points = match value {
            Value::String(text) => Points::Scalar(text.chars()),
            Value::StringUnits(units) => Points::Raw(char::decode_utf16(units.iter().copied())),
            _ => return Err(Fault::new("Lowercase requires an already converted string.")),
        };
        // Check the job while visiting every original point before contextual
        // mapping. Later bounded rescans and output use the shared builder.
        for _ in points.clone() { self.step()?; }
        let units = Lowercase { points, properties, before_cased: false, mapping: None, trailing: None };
        let mut count = 0usize;
        for _ in units.clone() {
            self.step()?;
            count = count.checked_add(1).ok_or_else(|| Fault::new("Lowercase output size overflow."))?;
        }
        self.string_units_output(units, count, 0, "String lowercase")
    }
}
