//! Original exact UTF-16 URI decoding with strict percent-encoded UTF-8.
//! https://tc39.es/ecma262/#sec-decode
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
fn malformed() -> Fault { Fault::exception("URIError", "Malformed percent-encoded URI UTF-8.") }
fn hex(unit: u16) -> Result<u8, Fault> {
    match unit {
        0x30..=0x39 => Ok((unit - 0x30) as u8),
        0x41..=0x46 => Ok((unit - 0x41 + 10) as u8),
        0x61..=0x66 => Ok((unit - 0x61 + 10) as u8),
        _ => Err(malformed()),
    }
}
#[derive(Clone)]
struct Decoded<'a> {
    units: Units<'a>,
    pending: [u16; 3],
    at: usize,
    len: usize,
    component: bool,
}
impl Decoded<'_> {
    // The percent sign was already consumed. Preserve the actual spelling
    // separately: decodeURI leaves reserved ASCII escapes byte-for-byte intact.
    fn escape(&mut self) -> Result<(u8, u16, u16), Fault> {
        let high = self.units.next().ok_or_else(malformed)?;
        let low = self.units.next().ok_or_else(malformed)?;
        Ok(((hex(high)? << 4) | hex(low)?, high, low))
    }
    fn unit(&mut self) -> Result<Option<u16>, Fault> {
        if self.at < self.len {
            let unit = self.pending[self.at]; self.at += 1; return Ok(Some(unit));
        }
        let Some(unit) = self.units.next() else { return Ok(None) };
        // Literal UTF-16 is not UTF-8 input, and lone surrogates are literal
        // code units here. Only percent escapes enter the UTF-8 decoder.
        if unit != 0x25 { return Ok(Some(unit)); }
        let (first, high, low) = self.escape()?;
        self.at = 1;
        self.len = 1;
        if first < 0x80 {
            if !self.component && b";/?:@&=+$,#".contains(&first) {
                self.pending = [0x25, high, low]; self.len = 3;
            } else { self.pending[0] = u16::from(first); }
        } else {
            let length = match first { 0xc2..=0xdf => 2, 0xe0..=0xef => 3, 0xf0..=0xf4 => 4, _ => return Err(malformed()) };
            let mut bytes = [first, 0, 0, 0];
            for byte in bytes.iter_mut().take(length).skip(1) {
                if self.units.next() != Some(0x25) { return Err(malformed()); }
                *byte = self.escape()?.0;
            }
            // std's existing strict scalar boundary rejects overlong forms,
            // surrogate encodings, bad continuations and values above U+10FFFF.
            let text = std::str::from_utf8(&bytes[..length]).map_err(|_| malformed())?;
            let ch = text.chars().next().ok_or_else(malformed)?;
            self.len = ch.encode_utf16(&mut self.pending[..2]).len();
        }
        Ok(Some(self.pending[0]))
    }
}
#[derive(Clone)]
struct Validated<'a>(Decoded<'a>);
impl Iterator for Validated<'_> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        self.0.unit().expect("immutable URI input was validated before output")
    }
}
impl Runtime {
    pub(super) fn decode_uri_value(&mut self, value: &Value, component: bool) -> Result<Value, Fault> {
        // Three complete bounded traversals: validation, representation sizing,
        // and final output. No author callback can change this captured value.
        let scan_bytes = value.bytes().checked_mul(3).ok_or_else(|| Fault::new("URI input size overflow."))?;
        self.work_as(scan_bytes, WorkKind::StringMethodInput)?;
        let units = match value {
            Value::String(text) => Units::Scalar(text.encode_utf16()),
            Value::StringUnits(units) => Units::Raw(units.iter().copied()),
            _ => return Err(Fault::new("URI decoding requires an already converted string.")),
        };
        let decoded = Decoded { units, pending: [0; 3], at: 0, len: 0, component };
        let mut validation = decoded.clone();
        let mut count = 0usize;
        while validation.unit()?.is_some() {
            self.step()?;
            count = count.checked_add(1).ok_or_else(|| Fault::new("URI decoded size overflow."))?;
        }
        // This common builder checks exact representation size, allocation,
        // retained workspace, copy work and output steps, refunding only its own
        // workspace on every exit. Validation cannot publish a partial result.
        self.string_units_output(Validated(decoded), count, 0, "URI decoding")
    }
}
