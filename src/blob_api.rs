//! Native immutable Blob bytes and metadata.
//! https://w3c.github.io/FileAPI/#blob-section
use super::*;
use super::function_reachability::Edge;

#[derive(Default)]
pub(super) struct Roots {
    prototype: Option<usize>,
}

impl Roots {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        if let Some(id) = self.prototype {
            add(Edge::Object(id));
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Op {
    Constructor,
    Size,
    Type,
    Slice,
}

impl Op {
    pub(super) fn arity(self) -> usize { 0 }
}

pub(super) struct Data {
    bytes: Vec<u8>,
    media_type: String,
}

impl Data {
    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(super) fn media_type(&self) -> &str {
        &self.media_type
    }

    fn retained_bytes(&self) -> Result<usize, Fault> {
        std::mem::size_of::<Self>()
            .checked_add(self.bytes.capacity())
            .and_then(|size| size.checked_add(self.media_type.capacity()))
            .ok_or_else(|| Fault::new("Blob retained storage overflow."))
    }
}

fn normalize_type(mut media_type: String) -> String {
    if media_type.bytes().any(|byte| !(0x20..=0x7e).contains(&byte)) {
        return String::new();
    }
    media_type.make_ascii_lowercase();
    media_type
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
        self.put_binding(self.global_environment, "Blob".into(), Some(constructor), Declaration::Var, false)?;
        self.constructor_prototype("Blob", Value::Object(prototype))?;
        self.define_native_attribute(prototype, "size", Builtin::Blob(Op::Size), None)?;
        self.define_native_attribute(prototype, "type", Builtin::Blob(Op::Type), None)?;
        let slice = self.native_function(Builtin::Blob(Op::Slice), "slice")?;
        self.store_property(prototype, "slice".into(), slice, Some((true, true, true)))?;
        self.store_symbol_property(
            prototype,
            self.symbol_to_string_tag.unwrap(),
            Value::String("Blob".into()),
            Some((false, false, true)),
        )
    }

    fn blob_string(&mut self, value: Value, host: &mut dyn Host) -> Result<String, Fault> {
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

    fn blob_options(&mut self, value: Value, host: &mut dyn Host) -> Result<(bool, String), Fault> {
        if matches!(value, Value::Undefined | Value::Null) {
            return Ok((false, String::new()));
        }
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "Blob options must be a dictionary."));
        }
        // Web IDL converts dictionary members in lexicographic order.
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
        Ok((native, normalize_type(kind)))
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

    // The consumer selects and initializes the genuine receiver's realm
    // before entering its unpublished-value preparation scope.
    pub(super) fn blob_from_native_bytes(&mut self, input: &[u8], media_type: String) -> Result<Value, Fault> {
        self.work(media_type.len())?;
        let media_type = normalize_type(media_type);
        let storage = media_type.capacity().checked_add(std::mem::size_of::<Data>()).ok_or_else(overflow)?;
        let mut bytes = self.blob_reserve_bytes(input.len(), storage)?;
        bytes.extend_from_slice(input);
        self.publish_blob(Data { bytes, media_type }, None)
    }

    pub(super) fn blob_construct(&mut self, args: &[Value], new_target: Option<usize>, host: &mut dyn Host) -> Result<Value, Fault> {
        self.check_native_call_stack("Blob constructor")?;
        self.call_depth += 1;
        let result = self.blob_construct_parts(args, new_target, host);
        self.call_depth -= 1;
        result
    }

    fn blob_prototype(&mut self, new_target: Option<usize>, host: &mut dyn Host) -> Result<Option<Ordinary>, Fault> {
        let Some(target) = new_target else { return Ok(self.blob_roots.prototype.map(Ordinary::Object)); };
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
            runtime.ensure_global_intrinsics("Blob")?;
            Ok(runtime.blob_roots.prototype.map(Ordinary::Object))
        })
    }

    fn blob_construct_parts(&mut self, args: &[Value], new_target: Option<usize>, host: &mut dyn Host) -> Result<Value, Fault> {
        let part_input = self.copy_value(args.first().unwrap_or(&Value::Undefined))?;
        let (parts, held) = self.blob_parts(part_input, host)?;
        let (native, media_type) = self.headers_hold(held, |runtime| {
            let options = runtime.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
            runtime.blob_options(options, host)
        })?;
        let prototype_storage = held.checked_add(media_type.capacity()).ok_or_else(overflow)?;
        let prototype = self.headers_hold(prototype_storage, |runtime| runtime.blob_prototype(new_target, host))?;
        let storage = media_type.capacity().checked_add(std::mem::size_of::<Data>()).ok_or_else(overflow)?;
        let bytes = self.headers_hold(held, |runtime| runtime.process_blob_parts(&parts, native, storage))?;
        drop(parts);
        self.publish_blob(Data { bytes, media_type }, prototype)
    }

    fn blob_bound(&mut self, arg: Option<&Value>, host: &mut dyn Host) -> Result<Option<f64>, Fault> {
        let Some(value) = arg.filter(|value| !matches!(value, Value::Undefined)) else { return Ok(None); };
        let value = self.copy_value(value)?;
        self.primitive_with_hint(value, false, host)?.script_number().map(Some)
    }

    pub(super) fn blob_builtin(&mut self, op: Op, args: &[Value], this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(op, Op::Constructor) {
            return Err(Fault::exception("TypeError", "Blob constructor requires new."));
        }
        let Value::Object(id) = this else {
            return Err(Fault::exception("TypeError", "Blob method has an incompatible receiver."));
        };
        if self.object(id)?.blob.is_none() {
            return Err(Fault::exception("TypeError", "Blob method has an incompatible receiver."));
        }
        match op {
            Op::Size => Ok(Value::Number(self.objects[id].blob.as_ref().unwrap().bytes.len() as f64)),
            Op::Type => {
                let length = self.objects[id].blob.as_ref().unwrap().media_type.len();
                self.work(length)?;
                self.blob_room(length)?;
                let mut copy = String::new();
                copy.try_reserve_exact(length).map_err(|_| Fault::new("Could not copy Blob type."))?;
                self.blob_room(copy.capacity())?;
                copy.push_str(&self.objects[id].blob.as_ref().unwrap().media_type);
                Ok(Value::String(copy))
            }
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
                self.publish_blob(Data { bytes, media_type }, None)
            }
            Op::Constructor => unreachable!(),
        }
    }
}

#[cfg(test)]
#[path = "blob_api_tests.rs"]
mod tests;
