//! Original UTF-8 multipart encoding for native FormData BodyInit.
//! https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#multipart-form-data-encoding-algorithm
//! https://www.rfc-editor.org/rfc/rfc7578#section-4
use super::{EntryValue, Fault, Host, Runtime, FORM_PARSE_BATCH};
use super::super::fetch_body::body_storage;
use crate::form_multipart_boundary::{MultipartBoundary, MEDIA_PREFIX};

fn overflow() -> Fault {
    Fault::new("Multipart form body size overflow.")
}

fn new_boundary(host: &mut dyn Host) -> Result<MultipartBoundary, Fault> {
    let mut entropy = [0; 16];
    host.multipart_boundary_entropy(&mut entropy).map_err(Fault::new)?;
    Ok(MultipartBoundary::from_entropy(entropy))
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

#[derive(Clone, Copy)]
enum Destination {
    BodyInit,
    Navigation,
}

impl Destination {
    fn check_room(self, bytes: usize, runtime: &Runtime) -> Result<(), Fault> {
        match self {
            Self::BodyInit => runtime.fetch_body_room(body_storage(bytes)?),
            Self::Navigation => {
                if bytes > crate::http::MAX_FORM_BYTES {
                    return Err(Fault::new("Encoded multipart form values exceed this browser's request limit."));
                }
                runtime.form_data_room(bytes)?;
                Ok(())
            }
        }
    }
}

enum Output {
    Measure { length: usize, destination: Destination },
    Emit(Vec<u8>),
}

impl Output {
    fn len(&self) -> usize {
        match self {
            Self::Measure { length, .. } => *length,
            Self::Emit(bytes) => bytes.len(),
        }
    }

    fn advance(&mut self, added: usize, runtime: &Runtime) -> Result<Option<&mut Vec<u8>>, Fault> {
        let length = self.len().checked_add(added).ok_or_else(overflow)?;
        match self {
            Self::Measure { length: measured, destination } => {
                destination.check_room(length, runtime)?;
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

    fn delimiter(&mut self, boundary: &MultipartBoundary, suffix: &[u8], runtime: &Runtime) -> Result<(), Fault> {
        self.append(b"--", runtime)?;
        self.append(boundary.as_bytes(), runtime)?;
        self.append(suffix, runtime)
    }

    fn collides(
        &self, offset: usize, boundary: &MultipartBoundary, runtime: &mut Runtime,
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
                    && input[at..].strip_prefix(b"--").is_some_and(|suffix| suffix.starts_with(boundary.as_bytes()))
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
        let type_length = MEDIA_PREFIX.len() + MultipartBoundary::LEN;
        self.fetch_body_room(type_length)?;
        media_type.try_reserve_exact(type_length)
            .map_err(|_| Fault::new("Could not reserve multipart form media type."))?;
        self.headers_hold(media_type.capacity(), |runtime| {
            let (bytes, boundary) = runtime.encode_multipart(form, host, Destination::BodyInit)?;
            media_type.push_str(MEDIA_PREFIX);
            media_type.push_str(boundary.as_str());
            Ok((bytes, media_type))
        })
    }

    pub(super) fn snapshot_multipart_form_navigation(
        &mut self, form: usize, host: &mut dyn Host,
    ) -> Result<(Vec<u8>, MultipartBoundary), Fault> {
        self.encode_multipart(form, host, Destination::Navigation)
    }

    fn encode_multipart(
        &mut self, form: usize, host: &mut dyn Host, destination: Destination,
    ) -> Result<(Vec<u8>, MultipartBoundary), Fault> {
        // The two passes read the same native list without author callbacks.
        // Only the boundary length matters during measurement.
        let mut measurement = Output::Measure { length: 0, destination };
        self.write_multipart_form_data(form, &MultipartBoundary::from_entropy([0; 16]), &mut measurement)?;
        let length = measurement.len();
        self.step()?;
        let mut boundary = new_boundary(host)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length)
            .map_err(|_| Fault::new("Could not reserve multipart form body bytes."))?;
        destination.check_room(bytes.capacity(), self)?;
        let mut output = Output::Emit(bytes);
        loop {
            if self.write_multipart_form_data(form, &boundary, &mut output)? {
                let Output::Emit(bytes) = output else { unreachable!() };
                if bytes.len() != length {
                    return Err(Fault::new("Multipart encoding did not match its measured body size."));
                }
                self.check_execution_time()?;
                return Ok((bytes, boundary));
            }
            let Output::Emit(bytes) = &mut output else { unreachable!() };
            bytes.clear();
            self.step()?;
            boundary = new_boundary(host)?;
        }
    }

    fn write_multipart_form_data(
        &mut self, form: usize, boundary: &MultipartBoundary, out: &mut Output,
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
        let first = new_boundary(&mut host).unwrap();
        let first = first.as_str();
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

    #[test]
    fn multipart_navigation_refuses_wire_overhead_before_entropy_and_preserves_bodyinit() {
        let mut runtime = Runtime::for_test();
        // Install the fixture through native entry admission so script string
        // construction cannot hit its own limit before the wire check.
        let mut host = Entropy { calls: 0 };
        let Value::Object(id) = runtime.execute("new FormData();", &mut host).unwrap() else { unreachable!() };
        runtime.put_form_data_entry(
            id,
            false,
            "q".into(),
            super::super::EntryInput::Text("x".repeat(crate::http::MAX_FORM_BYTES)),
            &mut host,
        ).unwrap();
        // This focused test makes two serializer passes over a large text entry.
        runtime.limits.steps = 1_048_576;
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
        runtime.begin_job();
        let error = runtime.snapshot_multipart_form_navigation(id, &mut host).unwrap_err();
        assert!(error.message.contains("request limit"), "{}", error.message);
        assert_eq!(host.calls, 0);
        runtime.begin_job();
        let (bytes, media) = runtime.snapshot_multipart_form_data(id, &mut host).unwrap();
        assert_eq!(host.calls, 1);
        assert!(bytes.len() > crate::http::MAX_FORM_BYTES);
        assert!(media.starts_with(MEDIA_PREFIX));
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
    }
}
