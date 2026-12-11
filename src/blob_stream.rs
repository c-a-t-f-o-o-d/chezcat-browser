//! The immutable byte source for original in-memory Blob and File streams.
//! https://w3c.github.io/FileAPI/#blob-get-stream
use super::base64::base64_length;
use super::fetch_body::BODY_COPY_BATCH_BYTES;
use super::function_reachability::Edge;
use super::{binary_data, mime, Fault, Runtime, Value};

#[derive(Clone, Copy)]
pub(super) enum WholeRead {
    Text,
    ArrayBuffer,
    Bytes,
    BinaryString,
    FileText(Option<&'static str>),
    DataUrl,
}

pub(super) struct ReadAll {
    pub(super) blob: usize,
    output: WholeRead,
    bytes: Vec<u8>,
}

impl ReadAll {
    pub(super) fn new(blob: usize, output: WholeRead) -> Self {
        Self { blob, output, bytes: Vec::new() }
    }

    pub(super) fn loaded(&self) -> usize { self.bytes.len() }
}

pub(super) struct PullInto {
    view: binary_data::ReadIntoView,
    minimum_bytes: usize,
    buffer: Vec<u8>,
}

pub(super) struct PreparedPullInto {
    value: Value,
    backing: usize,
}

impl PreparedPullInto {
    pub(super) fn discard(self, runtime: &mut Runtime) {
        let buffer = runtime.take_accounted_fixed_buffer(self.backing);
        let capacity = buffer.capacity();
        drop(buffer);
        runtime.release_fixed_buffer_storage(capacity);
    }

    pub(super) fn resolve(
        self, runtime: &mut Runtime, promise: usize, host: &mut dyn super::Host,
    ) -> Result<(), Fault> {
        let mut observed = false;
        let resolved = runtime.resolve_promise_observing_value(promise, self.value.clone(), host, &mut observed);
        if !observed {
            self.discard(runtime);
        }
        resolved
    }
}

impl PullInto {
    pub(super) fn take(runtime: &mut Runtime, view: binary_data::ReadIntoView, minimum: usize) -> Self {
        let buffer = runtime.take_accounted_fixed_buffer(view.buffer);
        Self { view, minimum_bytes: minimum * view.element_size(), buffer }
    }

    pub(super) fn discard(self, runtime: &mut Runtime) {
        let capacity = self.buffer.capacity();
        drop(self);
        runtime.release_fixed_buffer_storage(capacity);
    }

    pub(super) fn minimum_ready(&self, available: usize) -> bool {
        available >= self.minimum_bytes
    }

    pub(super) fn copy_from(
        &mut self, runtime: &mut Runtime, blob: usize, offset: usize,
    ) -> Result<(usize, bool, Source), Fault> {
        let available = runtime.blob_stream_length(blob) - offset;
        let (length, done) = self.fill_ready(runtime, available, |runtime, copied, chunk| {
            let (length, _) = runtime.copy_blob_chunk(blob, offset + copied, chunk)?;
            debug_assert_eq!(length, chunk.len());
            Ok(())
        })?;
        let next = if length == available {
            Source::Closed
        } else {
            Source::Open { blob, offset: offset + length }
        };
        Ok((length, done, next))
    }

    // A progressive source first waits for minimum_ready. A terminal source
    // can provide an aligned short result or report an incomplete element.
    pub(super) fn fill_ready(
        &mut self,
        runtime: &mut Runtime,
        available: usize,
        mut copy: impl FnMut(&mut Runtime, usize, &mut [u8]) -> Result<(), Fault>,
    ) -> Result<(usize, bool), Fault> {
        let offered = self.view.byte_length.min(available);
        let element = self.view.element_size();
        let length = offered - offered % element;
        let done = length < self.minimum_bytes;
        if done && length != available {
            return Err(Fault::exception("TypeError", "Byte stream ended with an incomplete view element."));
        }
        let start = self.view.offset;
        for (index, chunk) in self.buffer[start..start + length].chunks_mut(BODY_COPY_BATCH_BYTES).enumerate() {
            runtime.check_execution_time()?;
            copy(runtime, index * BODY_COPY_BATCH_BYTES, chunk)?;
        }
        Ok((length, done))
    }

    pub(super) fn result(self, runtime: &mut Runtime, length: usize, done: bool) -> Result<PreparedPullInto, Fault> {
        let Self { view, buffer, .. } = self;
        let capacity = buffer.capacity();
        let result = runtime.ensure_global_intrinsics(view.intrinsic())
            .and_then(|()| runtime.prepare_fetch_values(|runtime| {
                let target = runtime.new_object(None)?;
                runtime.install_accounted_fixed_buffer(target, buffer);
                let view = view.create(runtime, target, length)?;
                let result = runtime.new_body_read_result(Value::Object(view), done)?;
                runtime.push_transient_value(&result)?;
                Ok(PreparedPullInto { value: result, backing: target })
            }));
        if result.is_err() {
            runtime.release_fixed_buffer_storage(capacity);
        }
        result
    }
}

#[derive(Clone, Copy)]
pub(super) enum Source {
    Open { blob: usize, offset: usize },
    Closed,
    Errored { reason: Option<usize> },
}

impl Source {
    pub(super) fn reachability_edges(self, add: &mut impl FnMut(Edge)) {
        match self {
            Self::Open { blob, .. } => add(Edge::Object(blob)),
            Self::Errored { reason: Some(reason) } => add(Edge::Object(reason)),
            Self::Closed | Self::Errored { reason: None } => {}
        }
    }
}

impl Runtime {
    fn blob_stream_length(&self, blob: usize) -> usize {
        self.objects[blob].blob.as_ref().expect("Blob read has a genuine source").bytes().len()
    }

    // Copy from the shared immutable Blob cursor. File work budgets apply
    // before staging any bytes, whether the caller streams or reads them all.
    pub(super) fn copy_blob_chunk(
        &mut self,
        blob: usize,
        offset: usize,
        chunk: &mut [u8],
    ) -> Result<(usize, bool), Fault> {
        let size = self.blob_stream_length(blob);
        let end = offset.saturating_add(chunk.len()).min(size);
        let length = end - offset;
        if length != 0 {
            self.work(length)?;
            let data = self.objects[blob].blob.as_ref().expect("Blob read has a genuine source");
            chunk[..length].copy_from_slice(&data.bytes()[offset..end]);
        }
        Ok((length, end == size))
    }

    pub(super) fn read_blob_stream_chunk(
        &mut self,
        blob: usize,
        offset: usize,
    ) -> Result<(Value, bool, Source), Fault> {
        let mut chunk = [0; BODY_COPY_BATCH_BYTES];
        let (length, exhausted) = self.copy_blob_chunk(blob, offset, &mut chunk)?;
        if length == 0 {
            return Ok((Value::Undefined, true, Source::Closed));
        }
        let next = if exhausted {
            Source::Closed
        } else {
            Source::Open { blob, offset: offset + length }
        };
        let view = self.new_typed(binary_data::Kind::U8, length)?;
        let buffer = self.typed_view(view).expect("new Uint8Array has a view").buffer;
        self.buffer_bytes_mut(buffer)?.copy_from_slice(&chunk[..length]);
        Ok((Value::Object(view), false, next))
    }

    pub(super) fn append_whole_blob_chunk(&mut self, read: &mut ReadAll) -> Result<bool, Fault> {
        if read.bytes.capacity() == 0 {
            let size = self.objects[read.blob].blob.as_ref().expect("Blob read has a genuine source").bytes().len();
            self.fetch_body_room(size)?;
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(size)
                .map_err(|_| Fault::exception("RangeError", "Could not allocate Blob read storage."))?;
            self.fetch_body_room(bytes.capacity())?;
            self.value_bytes += bytes.capacity();
            read.bytes = bytes;
        }
        let mut chunk = [0; BODY_COPY_BATCH_BYTES];
        let (length, exhausted) = self.copy_blob_chunk(read.blob, read.bytes.len(), &mut chunk)?;
        read.bytes.extend_from_slice(&chunk[..length]);
        Ok(exhausted)
    }

    pub(super) fn discard_whole_blob_read(&mut self, read: ReadAll) {
        self.value_bytes -= read.bytes.capacity();
    }

    pub(super) fn finish_whole_blob_read(&mut self, read: ReadAll) -> Result<Value, Fault> {
        let ReadAll { blob, bytes, output } = read;
        let text = match output {
            WholeRead::Text => Some(self.decode_blob_utf8(&bytes)),
            WholeRead::BinaryString => Some(self.file_binary_string(&bytes)),
            WholeRead::FileText(label) => Some(self.decode_file_text(blob, &bytes, label)),
            WholeRead::DataUrl => Some(self.file_data_url(blob, &bytes)),
            WholeRead::ArrayBuffer | WholeRead::Bytes => None,
        };
        if let Some(result) = text {
            self.value_bytes -= bytes.capacity();
            return result.map(Value::String);
        }
        // Initialize realm roots outside the staged result allocation.
        let intrinsic = if matches!(output, WholeRead::Bytes) { "Uint8Array" } else { "ArrayBuffer" };
        let initialized = self.ensure_global_intrinsics(intrinsic);
        self.value_bytes -= bytes.capacity();
        initialized?;
        self.prepare_fetch_values(|runtime| {
            let len = bytes.len();
            let buffer = runtime.buffer_from_owned_bytes(bytes)?;
            let result = if matches!(output, WholeRead::Bytes) {
                runtime.new_typed_view(binary_data::Kind::U8, buffer, 0, len)?
            } else {
                buffer
            };
            runtime.push_transient_root(Edge::Object(result))?;
            Ok(Value::Object(result))
        })
    }

    fn reserve_file_output(&mut self, length: usize) -> Result<String, Fault> {
        if length > self.limits.capacity.string_bytes {
            return Err(Fault::new(format!("String limit reached ({} KiB).", self.limits.capacity.string_bytes / 1024)));
        }
        self.work(length)?;
        self.fetch_body_room(length)?;
        let mut output = String::new();
        output.try_reserve_exact(length)
            .map_err(|_| Fault::new("Could not reserve FileReader text."))?;
        self.fetch_body_room(output.capacity())?;
        Ok(output)
    }

    fn file_binary_string(&mut self, bytes: &[u8]) -> Result<String, Fault> {
        self.work(bytes.len())?;
        let mut length = bytes.len();
        for chunk in bytes.chunks(BODY_COPY_BATCH_BYTES) {
            self.check_execution_time()?;
            length = length.checked_add(chunk.iter().filter(|byte| **byte >= 0x80).count())
                .ok_or_else(|| Fault::new("FileReader binary string size overflow."))?;
        }
        let mut output = self.reserve_file_output(length)?;
        for chunk in bytes.chunks(BODY_COPY_BATCH_BYTES) {
            self.check_execution_time()?;
            output.extend(chunk.iter().copied().map(char::from));
        }
        Ok(output)
    }

    fn file_blob_media_type(&self, blob: usize) -> &str {
        self.objects[blob].blob.as_ref().expect("FileReader has a genuine Blob").media_type()
    }

    pub(super) fn file_blob_mime(&mut self, blob: usize) -> Result<Option<mime::Mime>, Fault> {
        let length = self.file_blob_media_type(blob).len();
        self.work(length)?;
        self.check_execution_time()?;
        let deadline = self.job_deadline;
        let interrupt = self.execution_interrupt.clone();
        let check = || {
            super::check_interrupt(interrupt.as_ref()).map_err(Fault::display)?;
            if std::time::Instant::now() >= deadline {
                return Err("Execution time limit reached while inspecting FileReader MIME metadata.".into());
            }
            Ok(())
        };
        let media = self.file_blob_media_type(blob);
        let mut parameter_slots = 0usize;
        for batch in media.as_bytes().chunks(BODY_COPY_BATCH_BYTES) {
            check().map_err(Fault::new)?;
            parameter_slots += batch.iter().filter(|byte| **byte == b';').count();
        }
        let scratch = length.saturating_mul(8).saturating_add(parameter_slots.saturating_mul(256));
        self.fetch_body_room(scratch)?;
        let result = mime::parse_checked(media, parameter_slots, check).map_err(Fault::new);
        self.check_execution_time()?;
        result
    }

    fn file_data_url(&mut self, blob: usize, bytes: &[u8]) -> Result<String, Fault> {
        let media = self.file_blob_mime(blob)?;
        let mut retained = 0;
        if let Some(media) = &media {
            retained = media.essence.capacity().saturating_add(
                media.parameters.capacity().saturating_mul(std::mem::size_of::<(String, String)>()),
            );
            for (name, value) in &media.parameters {
                self.check_execution_time()?;
                retained = retained.saturating_add(name.capacity()).saturating_add(value.capacity());
            }
        }
        self.fetch_body_room(retained)?;
        self.value_bytes += retained;
        let result = self.pack_file_data_url(media.as_ref(), bytes);
        self.value_bytes -= retained;
        result
    }

    fn pack_file_data_url(&mut self, media: Option<&mime::Mime>, bytes: &[u8]) -> Result<String, Fault> {
        const SCHEME: &str = "data:";
        const SEPARATOR: &str = ";base64,";
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        const fn direct(byte: u8, essence: bool) -> bool {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'+' | b'$')
                || (essence && byte == b'/')
        }
        let length_of = |runtime: &mut Self, text: &str, essence| {
            let mut length = 0usize;
            for batch in text.as_bytes().chunks(BODY_COPY_BATCH_BYTES) {
                runtime.check_execution_time()?;
                let escapes = batch.iter().filter(|&&byte| !direct(byte, essence)).count();
                length = length.saturating_add(batch.len() + 2 * escapes);
            }
            Ok::<_, Fault>(length)
        };
        self.work(bytes.len())?;
        let mut length = SCHEME.len() + SEPARATOR.len();
        if let Some(media) = media {
            length = length.saturating_add(length_of(self, &media.essence, true)?);
            for (name, value) in &media.parameters {
                self.check_execution_time()?;
                length = length.saturating_add(2).saturating_add(length_of(self, name, false)?)
                    .saturating_add(length_of(self, value, false)?);
            }
        }
        let encoded = base64_length(bytes.len())?;
        let capacity = length.checked_add(encoded)
            .ok_or_else(|| Fault::new("FileReader data URL size overflow."))?;
        let mut output = self.reserve_file_output(capacity)?;
        output.push_str(SCHEME);
        let append_text = |runtime: &mut Self, output: &mut String, text: &str, essence| {
            for batch in text.as_bytes().chunks(BODY_COPY_BATCH_BYTES) {
                runtime.check_execution_time()?;
                for &byte in batch {
                    if direct(byte, essence) {
                        output.push(char::from(byte));
                    } else {
                        output.push('%');
                        output.push(char::from(HEX[usize::from(byte >> 4)]));
                        output.push(char::from(HEX[usize::from(byte & 15)]));
                    }
                }
            }
            Ok::<_, Fault>(())
        };
        if let Some(media) = media {
            append_text(self, &mut output, &media.essence, true)?;
            for (name, value) in &media.parameters {
                self.check_execution_time()?;
                output.push(';');
                append_text(self, &mut output, name, false)?;
                output.push('=');
                append_text(self, &mut output, value, false)?;
            }
        }
        self.check_execution_time()?;
        output.push_str(SEPARATOR);
        self.append_base64(bytes, &mut output)?;
        Ok(output)
    }
}
