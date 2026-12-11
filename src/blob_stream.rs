//! The immutable byte source for original in-memory Blob and File streams.
//! https://w3c.github.io/FileAPI/#blob-get-stream
use super::fetch_body::BODY_COPY_BATCH_BYTES;
use super::function_reachability::Edge;
use super::{binary_data, Fault, Runtime, Value};

#[derive(Clone, Copy)]
pub(super) enum WholeRead {
    Text,
    ArrayBuffer,
    Bytes,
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
    // Copy from the shared immutable Blob cursor. File work budgets apply
    // before staging any bytes, whether the caller streams or reads them all.
    pub(super) fn copy_blob_chunk(
        &mut self,
        blob: usize,
        offset: usize,
        chunk: &mut [u8; BODY_COPY_BATCH_BYTES],
    ) -> Result<(usize, bool), Fault> {
        let size = self.objects[blob].blob.as_ref().expect("Blob read has a genuine source").bytes().len();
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
        let ReadAll { bytes, output, .. } = read;
        if matches!(output, WholeRead::Text) {
            let result = self.decode_blob_utf8(&bytes).map(Value::String);
            self.value_bytes -= bytes.capacity();
            return result;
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
}
