//! The immutable byte source for original in-memory Blob and File streams.
//! https://w3c.github.io/FileAPI/#blob-get-stream
use super::fetch_body::BODY_COPY_BATCH_BYTES;
use super::function_reachability::Edge;
use super::{binary_data, Fault, Runtime, Value};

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
    pub(super) fn read_blob_stream_chunk(
        &mut self,
        blob: usize,
        offset: usize,
    ) -> Result<(Value, bool, Source), Fault> {
        let data = self.objects[blob].blob.as_ref().expect("Blob stream has a genuine source");
        let bytes = data.bytes();
        if offset == bytes.len() {
            return Ok((Value::Undefined, true, Source::Closed));
        }
        let end = offset.saturating_add(BODY_COPY_BATCH_BYTES).min(bytes.len());
        let length = end - offset;
        let next = if end == bytes.len() {
            Source::Closed
        } else {
            Source::Open { blob, offset: end }
        };
        // Copy a bounded chunk before allocating the new result in the stream realm.
        self.work(length)?;
        let data = self.objects[blob].blob.as_ref().expect("Blob stream has a genuine source");
        let mut chunk = [0; BODY_COPY_BATCH_BYTES];
        chunk[..length].copy_from_slice(&data.bytes()[offset..end]);
        let view = self.new_typed(binary_data::Kind::U8, length)?;
        let buffer = self.typed_view(view).expect("new Uint8Array has a view").buffer;
        self.buffer_bytes_mut(buffer)?.copy_from_slice(&chunk[..length]);
        Ok((Value::Object(view), false, next))
    }
}
