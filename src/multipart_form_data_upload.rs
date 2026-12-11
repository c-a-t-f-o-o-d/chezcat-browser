//! Original UTF-8 multipart encoding for native FormData BodyInit.
//! https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#multipart-form-data-encoding-algorithm
//! https://www.rfc-editor.org/rfc/rfc7578#section-4
use super::{EntryValue, Fault, Host, Runtime, FORM_PARSE_BATCH};
use super::super::fetch_body::body_storage;

const BOUNDARY_PREFIX: &[u8] = b"----ChezCatFormData";
const BOUNDARY_LEN: usize = BOUNDARY_PREFIX.len() + 32;
const MEDIA_PREFIX: &str = "multipart/form-data; boundary=";

type Boundary = [u8; BOUNDARY_LEN];

fn overflow() -> Fault {
    Fault::new("Multipart form body size overflow.")
}

fn new_boundary(host: &mut dyn Host) -> Result<Boundary, Fault> {
    let mut entropy = [0; 16];
    host.multipart_boundary_entropy(&mut entropy).map_err(Fault::new)?;
    let mut boundary = [0; BOUNDARY_LEN];
    boundary[..BOUNDARY_PREFIX.len()].copy_from_slice(BOUNDARY_PREFIX);
    let digits = b"0123456789abcdef";
    for (byte, pair) in entropy.into_iter().zip(boundary[BOUNDARY_PREFIX.len()..].chunks_exact_mut(2)) {
        pair[0] = digits[(byte >> 4) as usize];
        pair[1] = digits[(byte & 15) as usize];
    }
    Ok(boundary)
}

#[derive(Clone, Copy)]
enum Component {
    Name,
    Text,
    Filename,
    FileType,
    FileBytes,
}

impl Component {
    fn encode_byte(self, input: &[u8], at: usize, mut push: impl FnMut(&[u8])) {
        let byte = input[at];
        let normalize = matches!(self, Self::Name | Self::Text);
        let escape = matches!(self, Self::Name | Self::Filename);
        let lone_newline = normalize && match byte {
            b'\r' => input.get(at + 1) != Some(&b'\n'),
            b'\n' => at == 0 || input[at - 1] != b'\r',
            _ => false,
        };
        let encoded = match (escape, lone_newline, byte) {
            (true, true, _) => &b"%0D%0A"[..],
            (false, true, _) => b"\r\n",
            (true, false, b'\r') => b"%0D",
            (true, false, b'\n') => b"%0A",
            (true, false, b'"') => b"%22",
            _ => &input[at..at + 1],
        };
        push(encoded);
    }
}

enum Output {
    Measure(usize),
    Emit(Vec<u8>),
}

impl Output {
    fn len(&self) -> usize {
        match self {
            Self::Measure(length) => *length,
            Self::Emit(bytes) => bytes.len(),
        }
    }

    fn advance(&mut self, added: usize, runtime: &Runtime) -> Result<Option<&mut Vec<u8>>, Fault> {
        let length = self.len().checked_add(added).ok_or_else(overflow)?;
        match self {
            Self::Measure(measured) => {
                runtime.fetch_body_room(body_storage(length)?)?;
                *measured = length;
                Ok(None)
            }
            Self::Emit(bytes) if length <= bytes.capacity() => Ok(Some(bytes)),
            Self::Emit(_) => Err(Fault::new("Multipart encoding exceeded its measured body size.")),
        }
    }

    fn append(&mut self, input: &[u8], runtime: &Runtime) -> Result<(), Fault> {
        if let Some(bytes) = self.advance(input.len(), runtime)? {
            bytes.extend_from_slice(input);
        }
        Ok(())
    }

    fn delimiter(&mut self, boundary: &Boundary, suffix: &[u8], runtime: &Runtime) -> Result<(), Fault> {
        self.append(b"--", runtime)?;
        self.append(boundary, runtime)?;
        self.append(suffix, runtime)
    }

    fn collides(
        &self, offset: usize, boundary: &Boundary, runtime: &mut Runtime,
    ) -> Result<bool, Fault> {
        let Self::Emit(bytes) = self else { return Ok(false) };
        let input = &bytes[offset..];
        runtime.work(input.len())?;
        for (index, chunk) in input.chunks(FORM_PARSE_BATCH).enumerate() {
            runtime.check_execution_time()?;
            for (position, byte) in chunk.iter().enumerate() {
                if *byte != b'-' {
                    continue;
                }
                let at = index * FORM_PARSE_BATCH + position;
                if (at == 0 || (at >= 2 && &input[at - 2..at] == b"\r\n"))
                    && input[at..].strip_prefix(b"--").is_some_and(|suffix| suffix.starts_with(boundary))
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

impl Runtime {
    pub(in crate::javascript) fn snapshot_multipart_form_data(
        &mut self, form: usize, host: &mut dyn Host,
    ) -> Result<(Vec<u8>, String), Fault> {
        let mut media_type = String::new();
        let type_length = MEDIA_PREFIX.len() + BOUNDARY_LEN;
        self.fetch_body_room(type_length)?;
        media_type.try_reserve_exact(type_length)
            .map_err(|_| Fault::new("Could not reserve multipart form media type."))?;
        self.headers_hold(media_type.capacity(), |runtime| {
            // Both passes read the same native list synchronously without
            // author callbacks. Boundary length is independent of entropy.
            let mut measurement = Output::Measure(0);
            runtime.write_multipart_form_data(form, &[0; BOUNDARY_LEN], &mut measurement)?;
            let length = measurement.len();
            runtime.step()?;
            let mut boundary = new_boundary(host)?;
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(length)
                .map_err(|_| Fault::new("Could not reserve multipart form body bytes."))?;
            runtime.fetch_body_room(body_storage(bytes.capacity())?)?;
            let mut output = Output::Emit(bytes);
            loop {
                if runtime.write_multipart_form_data(form, &boundary, &mut output)? {
                    let Output::Emit(bytes) = output else { unreachable!() };
                    if bytes.len() != length {
                        return Err(Fault::new("Multipart encoding did not match its measured body size."));
                    }
                    media_type.push_str(MEDIA_PREFIX);
                    for byte in boundary {
                        media_type.push(char::from(byte));
                    }
                    return Ok((bytes, media_type));
                }
                let Output::Emit(bytes) = &mut output else { unreachable!() };
                bytes.clear();
                runtime.step()?;
                boundary = new_boundary(host)?;
            }
        })
    }

    fn write_multipart_form_data(
        &mut self, form: usize, boundary: &Boundary, out: &mut Output,
    ) -> Result<bool, Fault> {
        for index in 0..self.form_data_entries(form).len() {
            self.step()?;
            out.delimiter(boundary, b"\r\nContent-Disposition: form-data; name=\"", self)?;
            self.write_multipart_component(form, index, Component::Name, out)?;
            let file = matches!(self.form_data_entries(form)[index].value, EntryValue::File(_));
            let body = if file {
                out.append(b"\"; filename=\"", self)?;
                self.write_multipart_component(form, index, Component::Filename, out)?;
                out.append(b"\"\r\nContent-Type: ", self)?;
                self.write_multipart_component(form, index, Component::FileType, out)?;
                Component::FileBytes
            } else {
                out.append(b"\"", self)?;
                Component::Text
            };
            out.append(b"\r\n\r\n", self)?;
            let payload_offset = out.len();
            self.write_multipart_component(form, index, body, out)?;
            if out.collides(payload_offset, boundary, self)? {
                return Ok(false);
            }
            out.append(b"\r\n", self)?;
        }
        out.delimiter(boundary, b"--\r\n", self)?;
        Ok(true)
    }

    fn multipart_component(&self, form: usize, index: usize, component: Component) -> &[u8] {
        let entry = &self.form_data_entries(form)[index];
        match (component, &entry.value) {
            (Component::Name, _) => entry.name.as_bytes(),
            (Component::Text, EntryValue::Text(text)) => text.as_bytes(),
            (component, EntryValue::File(id)) => {
                let file = self.objects[*id].blob.as_deref().expect("native FormData File");
                match component {
                    Component::FileBytes => file.bytes(),
                    Component::Filename => file.file_name().expect("native File name").as_bytes(),
                    Component::FileType if file.media_type().is_empty() => b"application/octet-stream",
                    Component::FileType => file.media_type().as_bytes(),
                    _ => unreachable!(),
                }
            }
            _ => unreachable!(),
        }
    }

    fn write_multipart_component(
        &mut self, form: usize, index: usize, component: Component, out: &mut Output,
    ) -> Result<(), Fault> {
        let length = self.multipart_component(form, index, component).len();
        self.work(length)?;
        for start in (0..length).step_by(FORM_PARSE_BATCH) {
            self.check_execution_time()?;
            let end = start.saturating_add(FORM_PARSE_BATCH).min(length);
            let input = self.multipart_component(form, index, component);
            if matches!(component, Component::FileType | Component::FileBytes) {
                out.append(&input[start..end], self)?;
                continue;
            }
            let mut encoded_len = 0;
            for at in start..end {
                component.encode_byte(input, at, |piece| encoded_len += piece.len());
            }
            self.work(encoded_len)?;
            if let Some(bytes) = out.advance(encoded_len, self)? {
                let input = self.multipart_component(form, index, component);
                for at in start..end {
                    component.encode_byte(input, at, |piece| bytes.extend_from_slice(piece));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::Value;

    struct Entropy {
        calls: u8,
    }

    impl Host for Entropy {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { unreachable!() }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { unreachable!() }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { unreachable!() }

        fn multipart_boundary_entropy(&mut self, bytes: &mut [u8; 16]) -> Result<(), String> {
            bytes.fill(self.calls);
            self.calls += 1;
            Ok(())
        }
    }

    #[test]
    fn multipart_upload_retries_boundary_prefix_collision_and_preserves_source_on_refusal() {
        let mut runtime = Runtime::for_test();
        let mut host = Entropy { calls: 0 };
        let first = String::from_utf8(new_boundary(&mut host).unwrap().to_vec()).unwrap();
        let source = format!(
            "var data=new FormData(); data.append('one','start\\n--{first}tail'); data;"
        );
        let Value::Object(id) = runtime.execute(&source, &mut host).unwrap() else { unreachable!() };
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
        let limit = runtime.limits.heap.retained_values;
        runtime.limits.heap.retained_values = runtime.value_bytes + 100;
        host.calls = 0;
        assert!(runtime.snapshot_multipart_form_data(id, &mut host).is_err());
        assert_eq!(host.calls, 0, "refuse storage before requesting entropy");
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
        runtime.limits.heap.retained_values = limit;

        runtime.begin_job();
        host.calls = 0;
        let (bytes, media) = runtime.snapshot_multipart_form_data(id, &mut host).unwrap();
        assert_eq!(host.calls, 2);
        let boundary = media.strip_prefix(MEDIA_PREFIX).unwrap();
        assert_ne!(boundary, first);
        let expected = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"one\"\r\n\r\n\
             start\r\n--{first}tail\r\n--{boundary}--\r\n"
        );
        assert_eq!(bytes, expected.as_bytes());
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
    }
}
