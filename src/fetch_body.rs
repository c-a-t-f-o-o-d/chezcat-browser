//! Shared buffered Body support for native Request and Response.
use super::*;
use super::fetch_network::Download;
use super::function_reachability::Edge;
use std::borrow::Cow;
use std::rc::Rc;

#[path = "script_xhr_mime.rs"]
mod mime;

pub(super) type Backing = Rc<Vec<u8>>;
pub(super) type ContentType = Cow<'static, str>;

pub(super) fn content_type_scratch(value: &Option<ContentType>) -> usize {
    match value {
        Some(Cow::Owned(text)) => text.capacity(),
        _ => 0,
    }
}

enum BufferedState {
    Null,
    Readable(Backing),
    Live(LiveBranch),
    Disturbed,
}

pub(super) struct LiveBranch {
    pub(super) download: Download,
    pub(super) cursor: usize,
    pub(super) disturbed: bool,
    pub(super) ended: bool,
}

pub(super) struct BufferedBody {
    state: BufferedState,
    pub(super) stream: Option<usize>,
    pub(super) internally_locked: bool,
    pub(super) request_source: Option<usize>,
}

impl BufferedBody {
    pub(super) fn from_backing(backing: Option<Backing>) -> Self {
        Self {
            state: backing.map_or(BufferedState::Null, BufferedState::Readable),
            stream: None,
            internally_locked: false,
            request_source: None,
        }
    }

    pub(super) fn from_download(download: Download) -> Self {
        Self {
            state: BufferedState::Live(LiveBranch {
                download,
                cursor: 0,
                disturbed: false,
                ended: false,
            }),
            stream: None,
            internally_locked: false,
            request_source: None,
        }
    }

    pub(super) fn live(&self) -> Option<&LiveBranch> {
        match &self.state {
            BufferedState::Live(branch) => Some(branch),
            _ => None,
        }
    }

    pub(super) fn live_mut(&mut self) -> Option<&mut LiveBranch> {
        match &mut self.state {
            BufferedState::Live(branch) => Some(branch),
            _ => None,
        }
    }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        if let Some(branch) = self.live() {
            branch.download.reachability_edges(add);
        }
    }

    pub(super) fn is_null(&self) -> bool {
        matches!(self.state, BufferedState::Null)
    }

    pub(super) fn disturbed(&self) -> bool {
        matches!(self.state, BufferedState::Disturbed)
            || self.live().is_some_and(|branch| branch.disturbed)
    }

    pub(super) fn backing(&self) -> Option<&Backing> {
        match &self.state {
            BufferedState::Readable(backing) => Some(backing),
            BufferedState::Null | BufferedState::Live(_) | BufferedState::Disturbed => None,
        }
    }

    pub(super) fn take(&mut self) -> Option<Backing> {
        if !matches!(self.state, BufferedState::Readable(_)) {
            return None;
        }
        match std::mem::replace(&mut self.state, BufferedState::Disturbed) {
            BufferedState::Readable(backing) => Some(backing),
            _ => unreachable!("a readable body has backing"),
        }
    }

    pub(super) fn fully_read(&mut self) -> Option<Backing> {
        let backing = self.take();
        // Fully reading a body acquires a default reader and leaves the
        // stream locked. The buffered path needs no exposed reader object.
        if backing.is_some() {
            self.internally_locked = true;
        }
        backing
    }
}

pub(super) enum Input {
    Null,
    Blob(usize),
    Text(String),
    Binary(Value),
    Params(usize),
}

fn body_storage(capacity: usize) -> Result<usize, Fault> {
    capacity
        .checked_add(std::mem::size_of::<Vec<u8>>() + 2 * std::mem::size_of::<usize>())
        .ok_or_else(|| Fault::new("Fetch body backing overflow."))
}

impl Runtime {
    // The selected guard-filtered header list is the only metadata source.
    pub(super) fn fetch_body_blob(&mut self, input: &[u8], headers: usize) -> Result<Value, Fault> {
        let length = self.native_content_type(headers).map_or(0, str::len);
        self.work(length)?;
        let media_type = if let Some(value) = self.native_content_type(headers) {
            // Charge the parser's temporary strings and parameter tables
            // before allocation. The output's actual capacity is checked
            // together with the immutable Blob bytes before publication.
            let parameter_slots = value.bytes().filter(|byte| *byte == b';').count();
            let scratch = length.saturating_mul(8).saturating_add(parameter_slots.saturating_mul(256));
            self.fetch_body_room(scratch)?;
            mime::extract_content_type(value).map_err(Fault::new)?
                .map(|media_type| media_type.serialize()).transpose().map_err(Fault::new)?
                .unwrap_or_default()
        } else {
            String::new()
        };
        self.blob_from_native_bytes(input, media_type)
    }

    // This scope stages unpublished identities without invoking author code.
    // Callers initialize needed realm intrinsics before entering it.
    pub(super) fn prepare_fetch_values<T>(
        &mut self,
        prepare: impl FnOnce(&mut Self) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let (objects, properties, values, binary) = (
            self.objects.len(),
            self.properties,
            self.value_bytes,
            self.retained_binary,
        );
        let result = prepare(self);
        if result.is_err() {
            self.objects.truncate(objects);
            self.properties = properties;
            self.value_bytes = values;
            self.retained_binary = binary;
        }
        result
    }

    pub(super) fn fetch_body_room(&self, bytes: usize) -> Result<(), Fault> {
        self.value_bytes
            .checked_add(bytes)
            .filter(|n| *n <= self.limits.heap.retained_values)
            .map(|_| ())
            .ok_or_else(|| Fault::new("Fetch body retained storage allowance exhausted."))
    }

    pub(super) fn release_body_backing(&mut self, body: Option<Backing>) -> Result<(), Fault> {
        if let Some(bytes) = body.filter(|bytes| Rc::strong_count(bytes) == 1) {
            self.value_bytes = self
                .value_bytes
                .checked_sub(body_storage(bytes.capacity())?)
                .ok_or_else(|| Fault::new("Fetch body storage ownership mismatch."))?;
        }
        Ok(())
    }
    pub(super) fn fetch_usv(&mut self, value: Value, host: &mut dyn Host) -> Result<String, Fault> {
        let primitive = self.primitive_with_hint(value, true, host)?;
        self.work(primitive.bytes())?;
        if let Value::StringUnits(units) = primitive {
            let mut text = String::new();
            for c in std::char::decode_utf16(units.iter().copied()) {
                let mut bytes = [0; 4];
                self.append_string(&mut text, c.unwrap_or('\u{fffd}').encode_utf8(&mut bytes))?;
            }
            return Ok(text);
        }
        primitive.script_text()
    }
    pub(super) fn fetch_body_input(
        &mut self,
        value: Value,
        host: &mut dyn Host,
    ) -> Result<Input, Fault> {
        if matches!(value, Value::Null | Value::Undefined) {
            return Ok(Input::Null);
        }
        if let Value::Object(id) = value {
            if self.objects[id].blob.is_some() {
                return Ok(Input::Blob(id));
            }
            if self.is_fetch_body_stream(id) {
                return Err(Fault::new("Streaming Fetch BodyInit is not implemented."));
            }
            if matches!(
                self.objects[id].binary,
                Some(
                    binary_data::Data::Buffer(_)
                        | binary_data::Data::Typed(_)
                        | binary_data::Data::View(_)
                )
            ) {
                return Ok(Input::Binary(value));
            }
            if matches!(self.objects[id].url, Some(url_api::Data::Params { .. })) {
                return Ok(Input::Params(id));
            }
        }
        Ok(Input::Text(self.fetch_usv(value, host)?))
    }
    pub(super) fn fetch_body_extract(
        &mut self,
        input: Input,
        host: &mut dyn Host,
    ) -> Result<(Option<Backing>, Option<ContentType>, usize), Fault> {
        let (bytes, content_type) = match input {
            Input::Null => return Ok((None, None, 0)),
            Input::Blob(id) => {
                let blob = self.objects[id].blob.as_ref().unwrap();
                let length = blob.bytes().len();
                let type_length = blob.media_type().len();
                let combined = |capacity, metadata| {
                    body_storage(capacity)?.checked_add(metadata)
                        .ok_or_else(|| Fault::new("Fetch Blob BodyInit storage overflow."))
                };
                self.work(length.saturating_add(type_length))?;
                self.fetch_body_room(combined(length, type_length)?)?;
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(length)
                    .map_err(|_| Fault::new("Could not reserve Fetch Blob body bytes."))?;
                self.fetch_body_room(combined(bytes.capacity(), type_length)?)?;
                let mut media_type = String::new();
                media_type.try_reserve_exact(type_length)
                    .map_err(|_| Fault::new("Could not reserve Fetch Blob media type."))?;
                self.fetch_body_room(combined(bytes.capacity(), media_type.capacity())?)?;
                let blob = self.objects[id].blob.as_ref().unwrap();
                bytes.extend_from_slice(blob.bytes());
                media_type.push_str(blob.media_type());
                (bytes, (!media_type.is_empty()).then_some(Cow::Owned(media_type)))
            }
            Input::Text(text) => (text.into_bytes(), Some(Cow::Borrowed("text/plain;charset=UTF-8"))),
            Input::Params(id) => {
                let text = self.url_builtin(
                    url_api::Op::Params("toString"),
                    &[],
                    Value::Object(id),
                    host,
                )?;
                let Value::String(text) = text else {
                    unreachable!()
                };
                (
                    text.into_bytes(),
                    Some(Cow::Borrowed("application/x-www-form-urlencoded;charset=UTF-8")),
                )
            }
            Input::Binary(value) => {
                let range = self.binary_source_range(&value)?;
                let (_, _, length) = range;
                self.work(length)?;
                self.fetch_body_room(length)?;
                let mut bytes = Vec::new();
                bytes
                    .try_reserve_exact(length)
                    .map_err(|_| Fault::new("Could not reserve Fetch body bytes."))?;
                bytes.extend_from_slice(self.binary_source_bytes(range)?);
                (bytes, None)
            }
        };
        let storage = body_storage(bytes.capacity())?;
        self.fetch_body_room(storage)?;
        Ok((Some(Rc::new(bytes)), content_type, storage))
    }
    pub(super) fn fetch_body_consume(
        &mut self,
        body: Option<Backing>,
        realm: Option<usize>,
        kind: &str,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        // A consumed branch releases its source. The last branch refunds the
        // shared immutable byte backing after processing, including failures.
        let bytes = body.as_deref().map_or(&[][..], |bytes| bytes.as_slice());
        let result = self.fetch_body_consume_bytes(bytes, realm, kind, host);
        self.release_body_backing(body)?;
        result
    }

    pub(super) fn fetch_body_consume_bytes(
        &mut self,
        bytes: &[u8],
        realm: Option<usize>,
        kind: &str,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.work(bytes.len())?;
        if matches!(kind, "arrayBuffer" | "bytes") {
            return self.with_intrinsic_realm(realm, |runtime| {
                let id = if kind == "arrayBuffer" {
                    runtime.new_buffer(bytes.len())?
                } else {
                    runtime.new_typed(binary_data::Kind::U8, bytes.len())?
                };
                let buffer = if kind == "arrayBuffer" {
                    id
                } else {
                    runtime.typed_view(id).unwrap().buffer
                };
                runtime.buffer_bytes_mut(buffer)?.copy_from_slice(bytes);
                Ok(Value::Object(id))
            });
        }
        let text = self.decode_body_utf8(bytes)?;
        if kind == "json" {
            self.json_parse_builtin(&[Value::String(text)], host)
        } else {
            self.checked_value(Value::String(text))
        }
    }
}
