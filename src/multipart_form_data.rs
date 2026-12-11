//! Native receiving profile for Fetch Body.formData().
//! https://www.rfc-editor.org/rfc/rfc2046#section-5.1.1
//! https://www.rfc-editor.org/rfc/rfc7578#section-4
use super::{Entry, EntryValue, Fault, Host, Ordinary, Runtime, State, Value, FORM_PARSE_BATCH};

fn malformed() -> Fault {
    Fault::exception("TypeError", "Malformed multipart form data.")
}

fn valid_boundary(boundary: &[u8]) -> bool {
    (1..=70).contains(&boundary.len())
        && boundary.last() != Some(&b' ')
        && boundary.iter().all(|byte| {
            byte.is_ascii_alphanumeric() || b"'()+_,-./:=? ".contains(byte)
        })
}

struct Delimiter {
    start: usize,
    following_part: Option<usize>,
}

fn find_delimiter(
    input: &[u8], boundary: &[u8], from: usize, runtime: &mut Runtime,
) -> Result<Delimiter, Fault> {
    for (batch, chunk) in input[from..].chunks(FORM_PARSE_BATCH).enumerate() {
        runtime.check_execution_time()?;
        let base = from + batch * FORM_PARSE_BATCH;
        for (offset, &byte) in chunk.iter().enumerate() {
            if byte != b'-' {
                continue;
            }
            let start = base + offset;
            if start != 0 && (start < 2 || &input[start - 2..start] != b"\r\n") {
                continue;
            }
            let Some(marker) = input[start..].strip_prefix(b"--") else { continue };
            if marker.starts_with(boundary) {
                return read_delimiter(input, start, start + 2 + boundary.len(), runtime);
            }
        }
    }
    Err(malformed())
}

fn read_delimiter(
    input: &[u8], start: usize, mut at: usize, runtime: &mut Runtime,
) -> Result<Delimiter, Fault> {
    let closing = input[at..].starts_with(b"--");
    if closing {
        at += 2;
    }
    let mut next_check = at;
    while matches!(input.get(at), Some(b' ' | b'\t')) {
        if at == next_check {
            runtime.check_execution_time()?;
            next_check = at.saturating_add(FORM_PARSE_BATCH);
        }
        at += 1;
    }
    if input[at..].starts_with(b"\r\n") {
        return Ok(Delimiter { start, following_part: (!closing).then_some(at + 2) });
    }
    if closing && at == input.len() {
        return Ok(Delimiter { start, following_part: None });
    }
    Err(malformed())
}

struct Parts<'a> {
    input: &'a [u8],
    boundary: &'a [u8],
    following_part: Option<usize>,
}

impl<'a> Parts<'a> {
    fn start(
        input: &'a [u8], boundary: &'a [u8], runtime: &mut Runtime,
    ) -> Result<Self, Fault> {
        if !valid_boundary(boundary) {
            return Err(malformed());
        }
        runtime.work(input.len())?;
        let first = find_delimiter(input, boundary, 0, runtime)?;
        Ok(Self { input, boundary, following_part: first.following_part })
    }

    fn next(&mut self, runtime: &mut Runtime) -> Result<Option<&'a [u8]>, Fault> {
        let Some(start) = self.following_part else { return Ok(None) };
        let delimiter = find_delimiter(self.input, self.boundary, start, runtime)?;
        // The delimiter's leading CRLF must be inside the current raw part.
        // It cannot reuse the preceding delimiter's final CRLF.
        let end = delimiter.start.checked_sub(2)
            .filter(|end| *end >= start).ok_or_else(malformed)?;
        self.following_part = delimiter.following_part;
        Ok(Some(&self.input[start..end]))
    }
}

fn horizontal_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

fn field_byte(byte: u8) -> bool {
    byte == b'\t' || (byte >= b' ' && byte != 0x7f)
}

fn mime_token_byte(byte: u8) -> bool {
    (b'!'..=b'~').contains(&byte) && !b"()<>@,;:\\\"/[]?=".contains(&byte)
}

struct Cursor<'a> {
    input: &'a [u8],
    at: usize,
    next_check: usize,
}

impl<'a> Cursor<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self { input, at: 0, next_check: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.at).copied()
    }

    fn take(&mut self, runtime: &mut Runtime) -> Result<u8, Fault> {
        if self.at >= self.next_check {
            runtime.check_execution_time()?;
            self.next_check = self.at.saturating_add(FORM_PARSE_BATCH);
        }
        let byte = self.peek().ok_or_else(malformed)?;
        self.at += 1;
        Ok(byte)
    }

    fn expect(&mut self, byte: u8, runtime: &mut Runtime) -> Result<(), Fault> {
        if self.take(runtime)? == byte { Ok(()) } else { Err(malformed()) }
    }

    fn take_while(
        &mut self, predicate: impl Fn(u8) -> bool, runtime: &mut Runtime,
    ) -> Result<&'a [u8], Fault> {
        let start = self.at;
        while self.peek().is_some_and(&predicate) {
            self.take(runtime)?;
        }
        Ok(&self.input[start..self.at])
    }

    fn line_end(&mut self, runtime: &mut Runtime) -> Result<(), Fault> {
        self.expect(b'\r', runtime)?;
        self.expect(b'\n', runtime)
    }

    fn field_value(&mut self, runtime: &mut Runtime) -> Result<HeaderValue<'a>, Fault> {
        let start = self.at;
        let mut folded = false;
        loop {
            self.take_while(field_byte, runtime)?;
            let end = self.at;
            self.line_end(runtime)?;
            if !self.peek().is_some_and(horizontal_space) {
                return Ok(HeaderValue { bytes: &self.input[start..end], folded });
            }
            folded = true;
        }
    }

    fn token(&mut self, runtime: &mut Runtime) -> Result<&'a [u8], Fault> {
        let token = self.take_while(mime_token_byte, runtime)?;
        if token.is_empty() { Err(malformed()) } else { Ok(token) }
    }

    fn skip_spacing(&mut self, runtime: &mut Runtime) -> Result<(), Fault> {
        loop {
            self.take_while(horizontal_space, runtime)?;
            if self.peek() != Some(b'(') {
                return Ok(());
            }
            self.take(runtime)?;
            let mut depth = 1usize;
            while depth != 0 {
                match self.take(runtime)? {
                    b'(' => depth = depth.checked_add(1).ok_or_else(malformed)?,
                    b')' => depth -= 1,
                    b'\\' => { self.take(runtime)?; }
                    _ => {}
                }
            }
        }
    }

    fn parameter(&mut self, runtime: &mut Runtime) -> Result<Parameter<'a>, Fault> {
        if self.peek() != Some(b'"') {
            return Ok(Parameter { bytes: self.token(runtime)?, escaped: false });
        }
        self.take(runtime)?;
        let start = self.at;
        let mut escaped = false;
        loop {
            match self.take(runtime)? {
                b'"' => return Ok(Parameter { bytes: &self.input[start..self.at - 1], escaped }),
                b'\\' => { self.take(runtime)?; escaped = true; }
                _ => {}
            }
        }
    }
}

#[derive(Clone, Copy)]
struct HeaderValue<'a> {
    bytes: &'a [u8],
    folded: bool,
}

fn trim_field<'a>(bytes: &'a [u8], runtime: &mut Runtime) -> Result<&'a [u8], Fault> {
    let mut cursor = Cursor::new(bytes);
    cursor.take_while(horizontal_space, runtime)?;
    let start = cursor.at;
    let mut end = bytes.len();
    while end > start && horizontal_space(bytes[end - 1]) {
        if (bytes.len() - end) % FORM_PARSE_BATCH == 0 {
            runtime.check_execution_time()?;
        }
        end -= 1;
    }
    Ok(&bytes[start..end])
}

impl HeaderValue<'_> {
    fn with_unfolded<T>(
        self, runtime: &mut Runtime, action: impl FnOnce(&[u8], &mut Runtime) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        if !self.folded {
            return action(trim_field(self.bytes, runtime)?, runtime);
        }
        let mut unfolded = reserve_scratch(self.bytes.len(), runtime)?;
        let mut cursor = Cursor::new(self.bytes);
        while cursor.peek().is_some() {
            let byte = cursor.take(runtime)?;
            if byte == b'\r' {
                cursor.expect(b'\n', runtime)?;
            } else {
                unfolded.push(byte);
            }
        }
        runtime.headers_hold(unfolded.capacity(), |runtime| {
            action(trim_field(&unfolded, runtime)?, runtime)
        })
    }
}

fn reserve_scratch(length: usize, runtime: &mut Runtime) -> Result<Vec<u8>, Fault> {
    runtime.work(length)?;
    runtime.form_data_room(length)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length)
        .map_err(|_| Fault::new("Could not reserve multipart form bytes."))?;
    runtime.form_data_room(bytes.capacity())?;
    Ok(bytes)
}

struct Part<'a> {
    disposition: HeaderValue<'a>,
    media_type: Option<HeaderValue<'a>>,
    body: &'a [u8],
}

impl<'a> Part<'a> {
    fn parse(bytes: &'a [u8], runtime: &mut Runtime) -> Result<Self, Fault> {
        let mut cursor = Cursor::new(bytes);
        let mut disposition = None;
        let mut media_type = None;
        while cursor.peek() != Some(b'\r') {
            runtime.step()?;
            let name = cursor.take_while(|byte| (b'!'..=b'~').contains(&byte) && byte != b':', runtime)?;
            if name.is_empty() {
                return Err(malformed());
            }
            cursor.expect(b':', runtime)?;
            let value = cursor.field_value(runtime)?;
            let selected = if name.eq_ignore_ascii_case(b"content-disposition") {
                &mut disposition
            } else if name.eq_ignore_ascii_case(b"content-type") {
                &mut media_type
            } else {
                continue;
            };
            if selected.replace(value).is_some() {
                return Err(malformed());
            }
        }
        cursor.line_end(runtime)?;
        Ok(Self { disposition: disposition.ok_or_else(malformed)?, media_type, body: &bytes[cursor.at..] })
    }
}

struct Parameter<'a> {
    bytes: &'a [u8],
    escaped: bool,
}

impl Parameter<'_> {
    fn decode(self, runtime: &mut Runtime) -> Result<String, Fault> {
        if !self.escaped {
            return runtime.decode_form_utf8(self.bytes);
        }
        let mut unquoted = reserve_scratch(self.bytes.len(), runtime)?;
        let mut cursor = Cursor::new(self.bytes);
        while cursor.peek().is_some() {
            let byte = cursor.take(runtime)?;
            unquoted.push(if byte == b'\\' { cursor.take(runtime)? } else { byte });
        }
        runtime.headers_hold(unquoted.capacity(), |runtime| runtime.decode_form_utf8(&unquoted))
    }
}

struct Disposition<'a> {
    name: Parameter<'a>,
    filename: Option<Parameter<'a>>,
}

impl<'a> Disposition<'a> {
    fn parse(bytes: &'a [u8], runtime: &mut Runtime) -> Result<Self, Fault> {
        runtime.work(bytes.len())?;
        let mut cursor = Cursor::new(bytes);
        cursor.skip_spacing(runtime)?;
        if !cursor.token(runtime)?.eq_ignore_ascii_case(b"form-data") {
            return Err(malformed());
        }
        let mut name = None;
        let mut filename = None;
        cursor.skip_spacing(runtime)?;
        while cursor.peek().is_some() {
            runtime.step()?;
            cursor.expect(b';', runtime)?;
            cursor.skip_spacing(runtime)?;
            let attribute = cursor.token(runtime)?;
            cursor.skip_spacing(runtime)?;
            cursor.expect(b'=', runtime)?;
            cursor.skip_spacing(runtime)?;
            let parameter = cursor.parameter(runtime)?;
            let selected = if attribute.eq_ignore_ascii_case(b"name") {
                Some(&mut name)
            } else if attribute.eq_ignore_ascii_case(b"filename") {
                Some(&mut filename)
            } else {
                None
            };
            if selected.is_some_and(|slot| slot.replace(parameter).is_some()) {
                return Err(malformed());
            }
            cursor.skip_spacing(runtime)?;
        }
        Ok(Self { name: name.ok_or_else(malformed)?, filename })
    }
}

impl Runtime {
    // The caller owns the unpublished-value transaction and has initialized
    // the receiver realm's intrinsics before any entry can retain a File.
    pub(in crate::javascript) fn form_data_from_multipart(
        &mut self, input: &[u8], boundary: &[u8], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let mut parts = Parts::start(input, boundary, self)?;
        let mut entries = Vec::new();
        while let Some(bytes) = parts.next(self)? {
            self.step()?;
            let part = Part::parse(bytes, self)?;
            self.reserve_form_data_entry(&mut entries)?;
            let entry = part.disposition.with_unfolded(self, |bytes, runtime| {
                let disposition = Disposition::parse(bytes, runtime)?;
                let name = disposition.name.decode(runtime)?;
                runtime.value_bytes = runtime.form_data_room(name.capacity())?;
                let value = if let Some(filename) = disposition.filename {
                    let filename = filename.decode(runtime)?;
                    let media_type = runtime.headers_hold(filename.capacity(), |runtime| match part.media_type {
                        Some(value) => value.with_unfolded(runtime, |bytes, runtime| runtime.multipart_file_type(bytes)),
                        None => runtime.multipart_file_type(b"text/plain"),
                    })?;
                    EntryValue::File(runtime.file_from_native_bytes(part.body, filename, media_type, host)?)
                } else {
                    let text = runtime.decode_form_utf8(part.body)?;
                    runtime.value_bytes = runtime.form_data_room(text.capacity())?;
                    EntryValue::Text(text)
                };
                Ok(Entry { name, value })
            })?;
            entries.push(entry);
        }
        let prototype = self.form_data_roots.prototype.map(Ordinary::Object);
        self.publish_form_data(State::Entries(entries), prototype)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multipart_delimiters_preserve_raw_ranges_and_ignore_preamble_and_epilogue() {
        let mut runtime = Runtime::for_test();
        let input = b"preamble--X\r\n--X \t\r\nfirst\r\npayload--X\r\n\r\n--X\r\nsecond\x00\r\n--X--\t\r\n--Xbad";
        let mut parts = Parts::start(input, b"X", &mut runtime).unwrap();
        assert_eq!(parts.next(&mut runtime).unwrap(), Some(&b"first\r\npayload--X\r\n"[..]));
        assert_eq!(parts.next(&mut runtime).unwrap(), Some(&b"second\x00"[..]));
        assert_eq!(parts.next(&mut runtime).unwrap(), None);
    }

    #[test]
    fn multipart_delimiters_distinguish_empty_ranges_and_invalid_framing() {
        let mut runtime = Runtime::for_test();
        let mut none = Parts::start(b"--X-- \t", b"X", &mut runtime).unwrap();
        assert_eq!(none.next(&mut runtime).unwrap(), None);
        let mut empty = Parts::start(b"--X\r\n\r\n--X--", b"X", &mut runtime).unwrap();
        assert_eq!(empty.next(&mut runtime).unwrap(), Some(&b""[..]));

        for input in [&b"--X\r\n--X--"[..], b"--X\r\npart", b"--X\r\npart\r\n--Xbad\r\n--X--"] {
            let mut parts = Parts::start(input, b"X", &mut runtime).unwrap();
            assert!(parts.next(&mut runtime).is_err());
        }
        for input in [&b""[..], b"--X\n", b"--x--", b"--X \t"] {
            assert!(Parts::start(input, b"X", &mut runtime).is_err());
        }
        for invalid in [&b""[..], b"bad ", b"a\tb", b"\xff", &[b'x'; 71]] {
            assert!(!valid_boundary(invalid));
        }
        assert!(valid_boundary(b"internal space/=?"));
    }
}
