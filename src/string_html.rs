//! Original bounded CreateHTML for browser legacy String methods.
//! https://262.ecma-international.org/17.0/index.html#sec-createhtml
use super::{Fault, Host, Runtime, Value, WorkKind};

pub(super) fn parts(method: &str) -> Option<(&'static str, &'static str, bool)> {
    Some(match method {
        "anchor" => ("<a name=\"", "</a>", true),
        "link" => ("<a href=\"", "</a>", true),
        "fontcolor" => ("<font color=\"", "</font>", true),
        "fontsize" => ("<font size=\"", "</font>", true),
        "big" => ("<big>", "</big>", false),
        "blink" => ("<blink>", "</blink>", false),
        "bold" => ("<b>", "</b>", false),
        "fixed" => ("<tt>", "</tt>", false),
        "italics" => ("<i>", "</i>", false),
        "small" => ("<small>", "</small>", false),
        "strike" => ("<strike>", "</strike>", false),
        "sub" => ("<sub>", "</sub>", false),
        "sup" => ("<sup>", "</sup>", false),
        _ => return None,
    })
}
#[derive(Clone)]
enum Units<'a> {
    Scalar(std::str::EncodeUtf16<'a>),
    Raw(std::iter::Copied<std::slice::Iter<'a, u16>>),
}
impl<'a> Units<'a> {
    fn new(value: &'a Value) -> Result<Self, Fault> {
        match value {
            Value::String(s) => Ok(Self::Scalar(s.encode_utf16())),
            Value::StringUnits(s) => Ok(Self::Raw(s.iter().copied())),
            _ => Err(Fault::new("CreateHTML requires converted strings.")),
        }
    }
}
impl Iterator for Units<'_> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        match self { Self::Scalar(s) => s.next(), Self::Raw(s) => s.next() }
    }
}
#[derive(Clone)]
struct Quotes<'a> { units: Units<'a>, pending: &'static [u16] }
impl Iterator for Quotes<'_> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        if let Some((&unit, rest)) = self.pending.split_first() {
            self.pending = rest;
            return Some(unit);
        }
        let unit = self.units.next()?;
        if unit == 0x22 {
            self.pending = &[0x71, 0x75, 0x6f, 0x74, 0x3b];
            Some(0x26)
        } else { Some(unit) }
    }
}
fn backing(value: &Value) -> Result<usize, Fault> {
    match value {
        Value::String(s) => Ok(s.capacity()),
        Value::StringUnits(s) => s.capacity().checked_mul(2)
            .ok_or_else(|| Fault::new("CreateHTML capture size overflow.")),
        _ => Err(Fault::new("CreateHTML requires converted strings.")),
    }
}
impl Runtime {
    fn html_workspace(&mut self, bytes: usize, owned: &mut usize) -> Result<(), Fault> {
        let next = self.value_bytes.checked_add(bytes).filter(|n| *n <= self.limits.heap.retained_values)
            .ok_or_else(|| Fault::new("CreateHTML workspace limit reached."))?;
        let total = owned.checked_add(bytes).ok_or_else(|| Fault::new("CreateHTML workspace size overflow."))?;
        self.value_bytes = next; *owned = total; Ok(())
    }
    pub(super) fn string_html_value(&mut self, receiver: &Value, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let (head, tail, attribute) = parts(method).ok_or_else(|| Fault::new("Unknown legacy String method."))?;
        let mut owned = 0usize;
        let result = (|| {
            // This already converted immutable receiver survives the attribute
            // hook. Admit its actual backing before any author publication.
            self.html_workspace(backing(receiver)?, &mut owned)?;
            let value = if attribute {
                let value = self.copy_value(args.first().unwrap_or(&Value::Undefined))?;
                let value = self.primitive_with_hint(value, true, host)?;
                self.work_as(value.bytes(), WorkKind::StringMethodInput)?;
                let value = if value.is_string() { value } else { Value::String(value.script_text()?) };
                let value = self.checked_value(value)?;
                self.html_workspace(backing(&value)?, &mut owned)?;
                value
            } else {
                // Unused arguments are never converted or inspected.
                Value::String(String::new())
            };
            let middle = if attribute { "\">" } else { "" };
            let scan = value.bytes().checked_mul(6).and_then(|n| n.checked_add(receiver.bytes()))
                .and_then(|n| n.checked_add(head.len() + middle.len() + tail.len()))
                .and_then(|n| n.checked_mul(3))
                .ok_or_else(|| Fault::new("CreateHTML input size overflow."))?;
            self.work_as(scan, WorkKind::StringMethodInput)?;
            let units = head.encode_utf16()
                .chain(Quotes { units: Units::new(&value)?, pending: &[] })
                .chain(middle.encode_utf16()).chain(Units::new(receiver)?)
                .chain(tail.encode_utf16());
            let mut count = 0usize;
            for _ in units.clone() {
                self.step()?;
                count = count.checked_add(1).ok_or_else(|| Fault::new("CreateHTML output size overflow."))?;
            }
            self.string_units_output(units, count, 0, "CreateHTML")
        })();
        // Retain callback publications and nested-call accounting; only our
        // captures and the shared builder's independently owned output refund.
        self.value_bytes = self.value_bytes.checked_sub(owned)
            .ok_or_else(|| Fault::new("CreateHTML workspace refund failed."))?;
        result
    }
}
