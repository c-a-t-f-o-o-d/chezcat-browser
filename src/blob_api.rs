//! Native immutable Blob bytes and metadata.
//! https://w3c.github.io/FileAPI/#blob-section
use super::*;
use super::blob_stream::WholeRead;
use super::function_reachability::Edge;

#[derive(Default)]
pub(super) struct Roots {
    prototype: Option<usize>,
    constructor: Option<usize>,
    file_prototype: Option<usize>,
}

impl Roots {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        for id in [self.prototype, self.file_prototype].into_iter().flatten() {
            add(Edge::Object(id));
        }
        if let Some(id) = self.constructor {
            add(Edge::Function(id));
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Op {
    Constructor,
    Size,
    Type,
    Slice,
    Stream,
    Read(WholeRead),
    FileConstructor,
    Name,
    LastModified,
}

impl Op {
    pub(super) fn arity(self) -> usize {
        if matches!(self, Self::FileConstructor) { 2 } else { 0 }
    }

    fn interface(self) -> &'static str {
        if matches!(self, Self::FileConstructor) { "File" } else { "Blob" }
    }
}

pub(crate) struct Data {
    bytes: Vec<u8>,
    media_type: String,
    file: Option<Box<FileMetadata>>,
}

#[cfg(test)]
crate::wire::wire!(struct Data { bytes, media_type, file });
#[cfg(test)]
crate::wire::wire!(struct FileMetadata { name, last_modified });

impl std::fmt::Debug for Data {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("BlobData").field("length", &self.bytes.len()).finish_non_exhaustive()
    }
}

struct FileMetadata {
    name: String,
    last_modified: i64,
}

pub(super) enum SnapshotSource<'a> {
    Object(usize),
    Graph(&'a Data),
}

impl SnapshotSource<'_> {
    fn data<'a>(&'a self, runtime: &'a Runtime) -> &'a Data {
        match self {
            Self::Object(id) => runtime.objects[*id].blob.as_deref().expect("admitted Blob snapshot source"),
            Self::Graph(data) => data,
        }
    }
}

impl Data {
    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(super) fn media_type(&self) -> &str {
        &self.media_type
    }

    pub(super) fn file_name(&self) -> Option<&str> {
        self.file.as_ref().map(|file| file.name.as_str())
    }

    fn storage_bytes(bytes: usize, media_type: usize, name: Option<usize>) -> Result<usize, Fault> {
        std::mem::size_of::<Self>()
            .checked_add(bytes)
            .and_then(|size| size.checked_add(media_type))
            .and_then(|size| match name {
                Some(length) => size.checked_add(std::mem::size_of::<FileMetadata>())?
                    .checked_add(length),
                None => Some(size),
            })
            .ok_or_else(|| Fault::new("Blob retained storage overflow."))
    }

    pub(super) fn retained_bytes(&self) -> Result<usize, Fault> {
        Self::storage_bytes(self.bytes.capacity(), self.media_type.capacity(),
            self.file.as_ref().map(|file| file.name.capacity()))
    }

    pub(crate) fn snapshot_payload_bytes(&self) -> usize {
        self.retained_bytes().unwrap_or(usize::MAX)
    }
}

fn normalize_type(mut media_type: String) -> String {
    if media_type.bytes().any(|byte| !(0x20..=0x7e).contains(&byte)) {
        return String::new();
    }
    media_type.make_ascii_lowercase();
    media_type
}

// Unannotated Web IDL long long conversion truncates and wraps to signed 64 bits.
fn file_timestamp(value: f64) -> i64 {
    if !value.is_finite() {
        return 0;
    }
    const SIGN: f64 = 9_223_372_036_854_775_808.0;
    const MODULUS: f64 = 2.0 * SIGN;
    let truncated = value.trunc() % MODULUS;
    if truncated >= SIGN {
        (truncated - MODULUS) as i64
    } else if truncated < -SIGN {
        (truncated + MODULUS) as i64
    } else {
        truncated as i64
    }
}

fn relative_offset(value: f64, size: usize) -> usize {
    let offset = value.round_ties_even() as i64;
    if offset < 0 {
        size.saturating_sub(usize::try_from(offset.unsigned_abs()).unwrap_or(usize::MAX))
    } else {
        size.min(usize::try_from(offset).unwrap_or(usize::MAX))
    }
}

// Only U+000D and U+000A need inspection. All other UTF-8 bytes are retained.
fn line_chunks(mut text: &[u8], mut consume: impl FnMut(&[u8]) -> Result<(), Fault>) -> Result<(), Fault> {
    let newline = if cfg!(windows) { &b"\r\n"[..] } else { &b"\n"[..] };
    while let Some(index) = text.iter().position(|byte| matches!(byte, b'\r' | b'\n')) {
        consume(&text[..index])?;
        consume(newline)?;
        let pair = text[index] == b'\r' && text.get(index + 1) == Some(&b'\n');
        text = &text[index + 1 + usize::from(pair)..];
    }
    consume(text)
}

enum Part {
    Blob(usize),
    Binary(usize),
    Text(String),
}

fn overflow() -> Fault { Fault::new("Blob byte and storage size overflow.") }

impl Runtime {
    pub(super) fn initialize_blob_api(&mut self) -> Result<(), Fault> {
        let prototype = self.new_object(None)?;
        self.blob_roots.prototype = Some(prototype);
        let constructor = self.native_function(Builtin::Blob(Op::Constructor), "Blob")?;
        let Value::Function(id) = constructor else { unreachable!() };
        self.blob_roots.constructor = Some(id);
        self.put_binding(self.global_environment, "Blob".into(), Some(constructor), Declaration::Var, false)?;
        self.constructor_prototype("Blob", Value::Object(prototype))?;
        self.define_native_attribute(prototype, "size", Builtin::Blob(Op::Size), None)?;
        self.define_native_attribute(prototype, "type", Builtin::Blob(Op::Type), None)?;
        let slice = self.native_function(Builtin::Blob(Op::Slice), "slice")?;
        self.store_property(prototype, "slice".into(), slice, Some((true, true, true)))?;
        for (name, operation) in [
            ("stream", Op::Stream),
            ("text", Op::Read(WholeRead::Text)),
            ("arrayBuffer", Op::Read(WholeRead::ArrayBuffer)),
            ("bytes", Op::Read(WholeRead::Bytes)),
        ] {
            let method = self.native_function(Builtin::Blob(operation), name)?;
            self.store_property(prototype, name.into(), method, Some((true, true, true)))?;
        }
        self.store_symbol_property(
            prototype,
            self.symbol_to_string_tag.unwrap(),
            Value::String("Blob".into()),
            Some((false, false, true)),
        )
    }

    pub(super) fn initialize_file_api(&mut self) -> Result<(), Fault> {
        let prototype = self.blob_roots.prototype.unwrap();
        let constructor = self.blob_roots.constructor.unwrap();
        let file_prototype = self.new_object(None)?;
        self.set_prototype(Ordinary::Object(file_prototype), Some(Ordinary::Object(prototype)))?;
        self.blob_roots.file_prototype = Some(file_prototype);
        let file = self.native_function(Builtin::Blob(Op::FileConstructor), "File")?;
        self.set_prototype(Ordinary::from_value(&file).unwrap(), Some(Ordinary::Function(constructor)))?;
        self.put_binding(self.global_environment, "File".into(), Some(file), Declaration::Var, false)?;
        self.constructor_prototype("File", Value::Object(file_prototype))?;
        self.define_native_attribute(file_prototype, "name", Builtin::Blob(Op::Name), None)?;
        self.define_native_attribute(file_prototype, "lastModified", Builtin::Blob(Op::LastModified), None)?;
        self.store_symbol_property(
            file_prototype,
            self.symbol_to_string_tag.unwrap(),
            Value::String("File".into()),
            Some((false, false, true)),
        )
    }

    pub(super) fn blob_string(&mut self, value: Value, host: &mut dyn Host) -> Result<String, Fault> {
        let text = match self.primitive_with_hint(value, true, host)? {
            Value::StringUnits(units) => {
                self.work(units.len())?;
                let length = char::decode_utf16(units.iter().copied()).try_fold(0usize, |length, scalar| {
                    length.checked_add(scalar.unwrap_or(char::REPLACEMENT_CHARACTER).len_utf8())
                        .ok_or_else(overflow)
                })?;
                self.blob_room(length)?;
                let text = self.usv_string_units(&units)?;
                self.blob_room(text.capacity())?;
                return Ok(text);
            }
            Value::String(text) => text,
            Value::BigInt(decimal) => {
                self.work(decimal.len())?;
                self.blob_room(decimal.len())?;
                let mut text = String::new();
                text.try_reserve_exact(decimal.len()).map_err(|_| Fault::new("Could not copy Blob text."))?;
                self.blob_room(text.capacity())?;
                text.push_str(&decimal);
                return Ok(text);
            }
            value => value.script_text()?,
        };
        self.work(text.len())?;
        self.blob_room(text.capacity())?;
        Ok(text)
    }

    fn blob_room(&self, added: usize) -> Result<usize, Fault> {
        self.value_bytes.checked_add(added)
            .filter(|total| *total <= self.limits.heap.retained_values)
            .ok_or_else(|| Fault::new("Blob retained storage allowance exhausted."))
    }

    fn blob_convert_part(&mut self, value: Value, host: &mut dyn Host) -> Result<Part, Fault> {
        if let Value::Object(id) = value {
            let object = self.object(id)?;
            if object.blob.is_some() {
                return Ok(Part::Blob(id));
            }
            if object.binary.is_some() {
                return Ok(Part::Binary(id));
            }
        }
        self.blob_string(value, host).map(Part::Text)
    }

    fn blob_parts(&mut self, value: Value, host: &mut dyn Host) -> Result<(Vec<Part>, usize), Fault> {
        if matches!(value, Value::Undefined) {
            return Ok((Vec::new(), 0));
        }
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "Blob parts require an iterable object."));
        }
        let method = self.iterator_method(&value, host)?
            .ok_or_else(|| Fault::exception("TypeError", "Blob parts require an iterable object."))?;
        let mut iterator = self.iterator_from_method(value, method, host)?;
        let mut parts = Vec::new();
        let mut held = 0usize;
        let mut text_storage = 0usize;
        loop {
            let converted = self.headers_hold(held, |runtime| {
                runtime.iterator_next(&mut iterator, host)?
                    .map(|value| runtime.blob_convert_part(value, host))
                    .transpose()
            });
            let part = match converted {
                Ok(Some(part)) => part,
                Ok(None) => return Ok((parts, held)),
                Err(error) => {
                    drop(parts);
                    return self.iterator_close(&mut iterator, Err(error), host);
                }
            };
            let pushed = (|| {
                let extra = match &part {
                    Part::Text(text) => text.capacity(),
                    _ => 0,
                };
                text_storage = text_storage.checked_add(extra).ok_or_else(overflow)?;
                if parts.len() == parts.capacity() {
                    let additional = parts.len().max(1);
                    let slots = parts.len().checked_add(additional).ok_or_else(overflow)?;
                    let bytes = slots.checked_mul(std::mem::size_of::<Part>()).ok_or_else(overflow)?;
                    self.blob_room(text_storage.checked_add(bytes).ok_or_else(overflow)?)?;
                    parts.try_reserve_exact(additional)
                        .map_err(|_| Fault::new("Could not reserve Blob parts."))?;
                }
                let slots = parts.capacity().checked_mul(std::mem::size_of::<Part>()).ok_or_else(overflow)?;
                held = text_storage.checked_add(slots).ok_or_else(overflow)?;
                self.blob_room(held)?;
                parts.push(part);
                Ok(())
            })();
            if let Err(error) = pushed {
                drop(parts);
                return self.iterator_close(&mut iterator, Err(error), host);
            }
        }
    }

    fn blob_options(
        &mut self, value: Value, file: bool, host: &mut dyn Host,
    ) -> Result<(bool, String, Option<i64>), Fault> {
        if matches!(value, Value::Undefined | Value::Null) {
            return Ok((false, String::new(), None));
        }
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "Blob options must be a dictionary."));
        }
        // Web IDL converts inherited members first, then each dictionary's
        // members in lexicographic order.
        let endings = self.read_property(&value, "endings", host)?;
        let native = if matches!(endings, Value::Undefined) {
            false
        } else {
            match self.blob_string(endings, host)?.as_str() {
                "native" => true,
                "transparent" => false,
                _ => return Err(Fault::exception("TypeError", "Invalid Blob endings option.")),
            }
        };
        let kind = self.read_property(&value, "type", host)?;
        let kind = if matches!(kind, Value::Undefined) { String::new() } else { self.blob_string(kind, host)? };
        let kind = normalize_type(kind);
        let mut timestamp = None;
        if file {
            timestamp = self.headers_hold(kind.capacity(), |runtime| {
                let value = runtime.read_property(&value, "lastModified", host)?;
                if matches!(value, Value::Undefined) {
                    return Ok(None);
                }
                let number = runtime.primitive_with_hint(value, false, host)?.script_number()?;
                Ok(Some(file_timestamp(number)))
            })?;
        }
        Ok((native, kind, timestamp))
    }

    fn blob_part_bytes<'a>(&'a self, part: &'a Part) -> Result<&'a [u8], Fault> {
        match *part {
            Part::Blob(id) => Ok(&self.object(id)?.blob.as_ref().unwrap().bytes),
            Part::Binary(id) => self.binary_source_bytes(self.binary_source_range(&Value::Object(id))?),
            Part::Text(ref text) => Ok(text.as_bytes()),
        }
    }

    fn process_blob_parts(&mut self, parts: &[Part], native: bool, metadata_storage: usize) -> Result<Vec<u8>, Fault> {
        let mut length = 0usize;
        for part in parts {
            let input_len = self.blob_part_bytes(part)?.len();
            self.work(input_len)?;
            if native && matches!(part, Part::Text(_)) {
                line_chunks(self.blob_part_bytes(part)?, |chunk| {
                    length = length.checked_add(chunk.len()).ok_or_else(overflow)?;
                    Ok(())
                })?;
            } else {
                length = length.checked_add(input_len).ok_or_else(overflow)?;
            }
        }
        let mut bytes = self.blob_reserve_bytes(length, metadata_storage)?;
        for part in parts {
            let input = self.blob_part_bytes(part)?;
            if native && matches!(part, Part::Text(_)) {
                line_chunks(input, |chunk| {
                    bytes.extend_from_slice(chunk);
                    Ok(())
                })?;
            } else {
                bytes.extend_from_slice(input);
            }
        }
        Ok(bytes)
    }

    fn blob_reserve_bytes(&mut self, length: usize, metadata_storage: usize) -> Result<Vec<u8>, Fault> {
        self.work(length)?;
        self.blob_room(length.checked_add(metadata_storage).ok_or_else(overflow)?)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length).map_err(|_| Fault::new("Could not reserve Blob bytes."))?;
        self.blob_room(bytes.capacity().checked_add(metadata_storage).ok_or_else(overflow)?)?;
        Ok(bytes)
    }

    fn publish_blob(&mut self, data: Data, prototype: Option<Ordinary>) -> Result<Value, Fault> {
        let retained = self.blob_room(data.retained_bytes()?)?;
        let id = self.new_object(None)?;
        self.objects[id].prototype = prototype.or(self.blob_roots.prototype.map(Ordinary::Object));
        self.objects[id].blob = Some(Box::new(data));
        self.value_bytes = retained;
        Ok(Value::Object(id))
    }

    // Copy a genuine in-memory snapshot without consulting author properties.
    // The caller admits the surrounding graph before exposing the new value.
    pub(super) fn copy_blob_snapshot(&mut self, source: SnapshotSource<'_>, room: usize) -> Result<Data, Fault> {
        use super::fetch_body::BODY_COPY_BATCH_BYTES;
        let data = source.data(self);
        let length = data.bytes.len();
        let media_length = data.media_type.len();
        let file = data.file.as_ref().map(|file| (file.name.len(), file.last_modified));
        let needed = Data::storage_bytes(length, media_length, file.map(|(name, _)| name))?;
        let refuse = || Fault::new("Blob snapshot storage allowance exceeded.");
        if needed > room { return Err(refuse()); }
        self.check_execution_time()?;
        self.work(needed)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length).map_err(|_| refuse())?;
        let mut media_type = String::new();
        media_type.try_reserve_exact(media_length).map_err(|_| refuse())?;
        let mut name = String::new();
        if let Some((length, _)) = file {
            name.try_reserve_exact(length).map_err(|_| refuse())?;
        }
        let capacity = Data::storage_bytes(bytes.capacity(), media_type.capacity(), file.map(|_| name.capacity()))?;
        if capacity > room { return Err(refuse()); }
        for start in (0..length).step_by(BODY_COPY_BATCH_BYTES) {
            self.check_execution_time()?;
            let end = start.saturating_add(BODY_COPY_BATCH_BYTES).min(length);
            bytes.extend_from_slice(&source.data(self).bytes[start..end]);
        }
        self.copy_blob_snapshot_text(&source, &mut media_type, Data::media_type)?;
        if file.is_some() {
            self.copy_blob_snapshot_text(&source, &mut name, |data| data.file_name().expect("File snapshot"))?;
        }
        let file = file.map(|(_, last_modified)| Box::new(FileMetadata { name, last_modified }));
        Ok(Data { bytes, media_type, file })
    }

    fn copy_blob_snapshot_text(
        &mut self, source: &SnapshotSource<'_>, output: &mut String, field: fn(&Data) -> &str,
    ) -> Result<(), Fault> {
        use super::fetch_body::BODY_COPY_BATCH_BYTES;
        let length = field(source.data(self)).len();
        while output.len() < length {
            self.check_execution_time()?;
            let text = field(source.data(self));
            let end = text.floor_char_boundary(output.len().saturating_add(BODY_COPY_BATCH_BYTES).min(length));
            output.push_str(&text[output.len()..end]);
        }
        Ok(())
    }

    pub(super) fn restore_blob_snapshot(&mut self, snapshot: &Data) -> Result<Value, Fault> {
        let room = self.limits.heap.retained_values.saturating_sub(self.value_bytes);
        let data = self.copy_blob_snapshot(SnapshotSource::Graph(snapshot), room)?;
        let operation = if data.file.is_some() { Op::FileConstructor } else { Op::Constructor };
        let prototype = self.blob_interface_prototype(operation)
            .ok_or_else(|| Fault::new("Blob snapshot receiver intrinsic unavailable."))?;
        self.publish_blob(data, Some(prototype))
    }

    // The consumer selects and initializes the genuine receiver's realm
    // before entering its unpublished-value preparation scope.
    pub(super) fn blob_from_native_bytes(&mut self, input: &[u8], mut media_type: String) -> Result<Value, Fault> {
        use super::fetch_body::BODY_COPY_BATCH_BYTES;
        self.work(media_type.len())?;
        self.blob_room(media_type.capacity())?;
        for start in (0..media_type.len()).step_by(BODY_COPY_BATCH_BYTES) {
            self.check_execution_time()?;
            let end = (start + BODY_COPY_BATCH_BYTES).min(media_type.len());
            let bytes = &media_type.as_bytes()[start..end];
            if !bytes.iter().all(|byte| (b' '..=b'~').contains(byte)) {
                media_type = String::new();
                break;
            }
            // The previous and current batches are ASCII and end at valid boundaries.
            media_type[start..end].make_ascii_lowercase();
        }
        let storage = media_type.capacity().checked_add(std::mem::size_of::<Data>()).ok_or_else(overflow)?;
        self.check_execution_time()?;
        let mut bytes = self.blob_reserve_bytes(input.len(), storage)?;
        for chunk in input.chunks(super::fetch_body::BODY_COPY_BATCH_BYTES) {
            self.check_execution_time()?;
            bytes.extend_from_slice(chunk);
        }
        self.publish_blob(Data { bytes, media_type, file: None }, None)
    }

    pub(super) fn file_from_native_bytes(
        &mut self, input: &[u8], name: String, media_type: String, host: &mut dyn Host,
    ) -> Result<usize, Fault> {
        let metadata = std::mem::size_of::<Data>() + std::mem::size_of::<FileMetadata>();
        let storage = metadata.checked_add(name.capacity())
            .and_then(|bytes| bytes.checked_add(media_type.capacity())).ok_or_else(overflow)?;
        let mut bytes = self.blob_reserve_bytes(input.len(), storage)?;
        for chunk in input.chunks(super::form_data_api::FORM_PARSE_BATCH) {
            self.check_execution_time()?;
            bytes.extend_from_slice(chunk);
        }
        let last_modified = file_timestamp(host.date_now().map_err(Fault::new)?);
        let file = Some(Box::new(FileMetadata { name, last_modified }));
        let prototype = self.blob_interface_prototype(Op::FileConstructor);
        let Value::Object(id) = self.publish_blob(Data { bytes, media_type, file }, prototype)? else { unreachable!() };
        Ok(id)
    }

    pub(super) fn file_for_form_data(
        &mut self, source: usize, name: Option<String>, host: &mut dyn Host,
    ) -> Result<usize, Fault> {
        let source_data = self.object(source)?.blob.as_deref().unwrap();
        if name.is_none() && source_data.file.is_some() {
            return Ok(source);
        }
        let timestamp = source_data.file.as_ref().map(|file| file.last_modified);
        let length = source_data.bytes.len();
        let name = name.unwrap_or_else(|| String::from("blob"));
        self.headers_hold(name.capacity(), |runtime| runtime.ensure_global_intrinsics("File"))?;
        let fixed = std::mem::size_of::<Data>()
            .checked_add(std::mem::size_of::<FileMetadata>())
            .and_then(|bytes| bytes.checked_add(name.capacity()))
            .ok_or_else(overflow)?;
        let Value::String(media_type) = self.headers_hold(fixed, |runtime| {
            runtime.blob_metadata_string(source, |data| &data.media_type)
        })? else { unreachable!() };
        let storage = fixed.checked_add(media_type.capacity()).ok_or_else(overflow)?;
        let mut bytes = self.blob_reserve_bytes(length, storage)?;
        bytes.extend_from_slice(&self.objects[source].blob.as_deref().unwrap().bytes);
        let last_modified = match timestamp {
            Some(value) => value,
            None => file_timestamp(host.date_now().map_err(Fault::new)?),
        };
        let data = Data { bytes, media_type, file: Some(Box::new(FileMetadata { name, last_modified })) };
        let prototype = self.blob_interface_prototype(Op::FileConstructor);
        let Value::Object(file) = self.publish_blob(data, prototype)? else { unreachable!() };
        Ok(file)
    }

    pub(super) fn blob_construct(
        &mut self, op: Op, args: &[Value], new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("Blob constructor")?;
        self.call_depth += 1;
        let result = self.blob_construct_parts(op, args, new_target, host);
        self.call_depth -= 1;
        result
    }

    fn blob_interface_prototype(&self, op: Op) -> Option<Ordinary> {
        let prototype = if matches!(op, Op::FileConstructor) {
            self.blob_roots.file_prototype
        } else {
            self.blob_roots.prototype
        };
        prototype.map(Ordinary::Object)
    }

    fn blob_prototype(
        &mut self, op: Op, new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Option<Ordinary>, Fault> {
        let Some(target) = new_target else { return Ok(self.blob_interface_prototype(op)); };
        let prototype = self.get_ordinary_property_with_host(Ordinary::Function(target), "prototype", host)?;
        if let Some(prototype) = Ordinary::from_value(&prototype) {
            return Ok(Some(prototype));
        }
        if matches!(prototype, Value::Host(_)) {
            return Err(Fault::new("Native host object class prototypes are not implemented."));
        }
        let mut constructor = target;
        while let Some(Function::Bound(bound)) = self.functions.get(constructor) {
            let target = bound.target;
            self.step()?;
            constructor = target;
        }
        self.with_intrinsic_realm(self.function_realms[constructor], |runtime| {
            runtime.ensure_global_intrinsics(op.interface())?;
            Ok(runtime.blob_interface_prototype(op))
        })
    }

    fn blob_construct_parts(
        &mut self, op: Op, args: &[Value], new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let is_file = matches!(op, Op::FileConstructor);
        if is_file && (args.len() < 2 || matches!(args[0], Value::Undefined)) {
            return Err(Fault::exception("TypeError", "File requires an iterable and a name."));
        }
        let part_input = self.copy_value(args.first().unwrap_or(&Value::Undefined))?;
        let (parts, held) = self.blob_parts(part_input, host)?;
        let name = if is_file {
            Some(self.headers_hold(held, |runtime| {
                let name = runtime.copy_value(&args[1])?;
                runtime.blob_string(name, host)
            })?)
        } else {
            None
        };
        let name_storage = name.as_ref().map_or(0, String::capacity);
        let (native, media_type, timestamp) = self.headers_hold(
            held.checked_add(name_storage).ok_or_else(overflow)?, |runtime| {
                let options = runtime.copy_value(args.get(if is_file { 2 } else { 1 }).unwrap_or(&Value::Undefined))?;
                runtime.blob_options(options, is_file, host)
            },
        )?;
        let text_storage = media_type.capacity().checked_add(name_storage).ok_or_else(overflow)?;
        let prototype_storage = held.checked_add(text_storage).ok_or_else(overflow)?;
        let prototype = self.headers_hold(prototype_storage, |runtime| runtime.blob_prototype(op, new_target, host))?;
        let metadata_storage = text_storage.checked_add(std::mem::size_of::<Data>())
            .and_then(|size| size.checked_add(if is_file { std::mem::size_of::<FileMetadata>() } else { 0 }))
            .ok_or_else(overflow)?;
        let bytes = self.headers_hold(held, |runtime| runtime.process_blob_parts(&parts, native, metadata_storage))?;
        drop(parts);
        let file = match name {
            Some(name) => {
                let last_modified = match timestamp {
                    Some(timestamp) => timestamp,
                    None => file_timestamp(host.date_now().map_err(Fault::new)?),
                };
                Some(Box::new(FileMetadata { name, last_modified }))
            }
            None => None,
        };
        self.publish_blob(Data { bytes, media_type, file }, prototype)
    }

    fn blob_bound(&mut self, arg: Option<&Value>, host: &mut dyn Host) -> Result<Option<f64>, Fault> {
        let Some(value) = arg.filter(|value| !matches!(value, Value::Undefined)) else { return Ok(None); };
        let value = self.copy_value(value)?;
        self.primitive_with_hint(value, false, host)?.script_number().map(Some)
    }

    fn blob_metadata_string(&mut self, id: usize, get: impl Fn(&Data) -> &str) -> Result<Value, Fault> {
        let length = get(self.objects[id].blob.as_deref().unwrap()).len();
        self.work(length)?;
        self.blob_room(length)?;
        let mut copy = String::new();
        copy.try_reserve_exact(length).map_err(|_| Fault::new("Could not copy Blob metadata."))?;
        self.blob_room(copy.capacity())?;
        copy.push_str(get(self.objects[id].blob.as_deref().unwrap()));
        Ok(Value::String(copy))
    }

    pub(super) fn blob_builtin(&mut self, op: Op, args: &[Value], this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(op, Op::Constructor | Op::FileConstructor) {
            return Err(Fault::exception("TypeError", format!("{} constructor requires new.", op.interface())));
        }
        let incompatible = || Fault::exception("TypeError", "Blob method has an incompatible receiver.");
        let receiver = (|| {
            let Value::Object(id) = this else { return Err(incompatible()); };
            let data = self.object(id)?.blob.as_deref().ok_or_else(incompatible)?;
            Ok((id, data))
        })();
        let (id, data) = match receiver {
            Ok(receiver) => receiver,
            Err(error) if matches!(op, Op::Read(_)) => return self.rejected_native_operation(error),
            Err(error) => return Err(error),
        };
        if matches!(op, Op::Name | Op::LastModified) && data.file.is_none() {
            return Err(Fault::exception("TypeError", "File getter has an incompatible receiver."));
        }
        match op {
            Op::Size => Ok(Value::Number(self.objects[id].blob.as_ref().unwrap().bytes.len() as f64)),
            Op::Type => self.blob_metadata_string(id, |data| &data.media_type),
            Op::Name => self.blob_metadata_string(id, |data| &data.file.as_ref().unwrap().name),
            Op::LastModified => Ok(Value::Number(data.file.as_ref().unwrap().last_modified as f64)),
            Op::Stream => self.new_blob_stream(id),
            Op::Read(output) => self.queue_whole_blob_read(id, output),
            Op::Slice => {
                let start = self.blob_bound(args.first(), host)?;
                let end = self.blob_bound(args.get(1), host)?;
                let media_type = match args.get(2) {
                    None | Some(Value::Undefined) => String::new(),
                    Some(value) => {
                        let value = self.copy_value(value)?;
                        normalize_type(self.blob_string(value, host)?)
                    }
                };
                let size = self.objects[id].blob.as_ref().unwrap().bytes.len();
                let start = start.map_or(0, |bound| relative_offset(bound, size));
                let end = end.map_or(size, |bound| relative_offset(bound, size)).max(start);
                let storage = media_type.capacity().checked_add(std::mem::size_of::<Data>()).ok_or_else(overflow)?;
                let mut bytes = self.blob_reserve_bytes(end - start, storage)?;
                bytes.extend_from_slice(&self.objects[id].blob.as_ref().unwrap().bytes[start..end]);
                self.publish_blob(Data { bytes, media_type, file: None }, None)
            }
            Op::Constructor | Op::FileConstructor => unreachable!(),
        }
    }
}

#[cfg(test)]
#[path = "blob_api_tests.rs"]
mod tests;
