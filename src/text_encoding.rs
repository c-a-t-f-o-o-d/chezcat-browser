//! Original bounded text/binary conversion. Unicode, legacy single-byte,
//! x-user-defined, legacy multibyte and internal replacement decoding include
//! streaming, BOM handling and fatal errors. No platform codec, network,
//! filesystem or device capability is used here.

#[cfg(test)]
#[path = "text_encoding_single_byte_tests.rs"]
mod single_byte_tests;
#[cfg(test)]
#[path = "text_encoding_east_asian_tests.rs"]
mod east_asian_tests;
#[cfg(test)]
#[path = "text_encoding_multibyte_tests.rs"]
mod multibyte_tests;
#[cfg(test)]
#[path = "text_encoding_replacement_tests.rs"]
mod replacement_tests;
#[cfg(test)]
#[path = "text_encoding_utf16_tests.rs"]
mod utf16_tests;
#[cfg(test)]
#[path = "text_encoding_utf16_boundary_tests.rs"]
mod utf16_boundary_tests;

use super::{
    binary_data::Kind as BinaryKind, Builtin, Declaration, Fault, Host, NativeGetter, Ordinary,
    Runtime, Value,
};

use crate::text_codec::{DecodeError, Decoder, Encoding};
#[path = "text_encoding_xml.rs"]
pub(crate) mod xml;

#[derive(Debug)]
struct TextInput {
    value: Value,
    owned: usize,
}

enum TextScalars<'a> {
    Scalar(std::str::Chars<'a>),
    Units(std::char::DecodeUtf16<std::iter::Copied<std::slice::Iter<'a, u16>>>),
}

impl Iterator for TextScalars<'_> {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        match self {
            Self::Scalar(chars) => chars.next(),
            Self::Units(units) => units.next().map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER)),
        }
    }
}

impl TextInput {
    fn scalars(&self) -> TextScalars<'_> {
        match &self.value {
            Value::String(text) => TextScalars::Scalar(text.chars()),
            Value::StringUnits(units) => TextScalars::Units(char::decode_utf16(units.iter().copied())),
            _ => unreachable!("converted text input"),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Data {
    Encoder,
    Decoder(Decoder),
}
impl Data {
    pub(super) fn tag(&self) -> &'static str {
        match self {
            Self::Encoder => "TextEncoder",
            Self::Decoder(_) => "TextDecoder",
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum Field {
    EncoderEncoding,
    DecoderEncoding,
    Fatal,
    IgnoreBom,
}
#[derive(Clone, Copy)]
pub(super) enum Op {
    Constructor(bool),
    Getter(Field),
    Encode,
    EncodeInto,
    Decode,
}
impl Op {
    pub(super) fn arity(self) -> usize {
        if matches!(self, Self::EncodeInto) {
            2
        } else {
            0
        }
    }
}
#[derive(Default)]
pub(super) struct Roots {
    encoder: Option<usize>,
    decoder: Option<usize>,
}

impl Roots {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(super::function_reachability::Edge)) {
        for id in [self.encoder, self.decoder].into_iter().flatten() { add(super::function_reachability::Edge::Object(id)); }
    }
}

impl Runtime {
    pub(super) fn initialize_text_encoding(&mut self) -> Result<(), Fault> {
        for (name, encoder) in [("TextEncoder", true), ("TextDecoder", false)] {
            let prototype = self.new_object(None)?;
            if encoder {
                self.text_roots.encoder = Some(prototype);
            } else {
                self.text_roots.decoder = Some(prototype);
            }
            let constructor =
                self.native_function(Builtin::TextEncoding(Op::Constructor(encoder)), name)?;
            self.put_binding(self.global_environment, name.into(), Some(constructor), Declaration::Var, false)?;
            self.constructor_prototype(name, Value::Object(prototype))?;
            self.store_symbol_property(prototype, self.symbol_to_string_tag.unwrap(), Value::String(name.into()), Some((false, false, true)))?;
            let fields: &[(&str, Field)] = if encoder {
                &[("encoding", Field::EncoderEncoding)]
            } else {
                &[
                    ("encoding", Field::DecoderEncoding),
                    ("fatal", Field::Fatal),
                    ("ignoreBOM", Field::IgnoreBom),
                ]
            };
            for (name, field) in fields {
                self.native_accessor(
                    prototype,
                    name,
                    Builtin::TextEncoding(Op::Getter(*field)),
                    NativeGetter::TextEncoding(*field),
                )?;
                self.objects[prototype]
                    .properties
                    .get_mut(*name)
                    .unwrap()
                    .enumerable = true;
            }
            let methods: &[(&str, Op)] = if encoder {
                &[("encode", Op::Encode), ("encodeInto", Op::EncodeInto)]
            } else {
                &[("decode", Op::Decode)]
            };
            for (name, operation) in methods {
                self.prototype_method(prototype, name, Builtin::TextEncoding(*operation))?;
                self.objects[prototype]
                    .properties
                    .get_mut(*name)
                    .unwrap()
                    .enumerable = true;
            }
        }
        Ok(())
    }
    fn text_receiver(&self, this: &Value, encoder: bool) -> Result<usize, Fault> {
        let Value::Object(id) = this else {
            return Err(Fault::exception(
                "TypeError",
                "Text codec method has an incompatible receiver.",
            ));
        };
        if self
            .object(*id)?
            .text
            .is_none_or(|data| matches!(data, Data::Encoder) != encoder)
        {
            return Err(Fault::exception(
                "TypeError",
                "Text codec method has an incompatible receiver.",
            ));
        }
        Ok(*id)
    }
    pub(super) fn text_getter(&mut self, field: Field, this: Value) -> Result<Value, Fault> {
        self.step()?;
        let id = self.text_receiver(&this, matches!(field, Field::EncoderEncoding))?;
        if matches!(field, Field::EncoderEncoding) {
            return self.checked_value(Value::String("utf-8".into()));
        }
        let Some(Data::Decoder(decoder)) = self.objects[id].text else {
            unreachable!()
        };
        Ok(match field {
            Field::DecoderEncoding => Value::String(decoder.encoding.name().into()),
            Field::Fatal => Value::Bool(decoder.fatal),
            Field::IgnoreBom => Value::Bool(decoder.ignore_bom),
            _ => unreachable!(),
        })
    }
    fn text_workspace_fault(&self) -> Fault {
        Fault::new(format!("Text codec input workspace limit reached ({} bytes).", self.limits.heap.retained_values))
    }

    fn text_hold_string(&mut self, value: Value) -> Result<TextInput, Fault> {
        if value.bytes() > self.limits.capacity.string_bytes { return Err(self.string_limit_fault()); }
        let owned = match &value {
            Value::String(text) => text.capacity(),
            Value::StringUnits(units) => units.capacity().checked_mul(2).ok_or_else(|| self.text_workspace_fault())?,
            _ => return Err(Fault::new("Text codec input requires an already converted string.")),
        };
        let retained = self.value_bytes.checked_add(owned)
            .filter(|&bytes| bytes <= self.limits.heap.retained_values)
            .ok_or_else(|| self.text_workspace_fault())?;
        self.value_bytes = retained;
        Ok(TextInput { value, owned })
    }

    fn text_release_string(&mut self, input: TextInput) -> Result<(), Fault> {
        let owned = input.owned;
        drop(input);
        self.value_bytes = self.value_bytes.checked_sub(owned)
            .ok_or_else(|| Fault::new("Text codec input workspace refund accounting failed."))?;
        Ok(())
    }

    fn text_dom_string(&mut self, input: &Value, host: &mut dyn Host) -> Result<TextInput, Fault> {
        let input = self.copy_value(input)?;
        let input = self.primitive_with_hint(input, true, host)?;
        self.work(input.bytes())?;
        let text = match input {
            Value::String(_) | Value::StringUnits(_) => input,
            other => Value::String(other.script_text()?),
        };
        self.work(text.bytes())?;
        self.text_hold_string(text)
    }

    fn text_encoder_length(&mut self, input: &TextInput) -> Result<usize, Fault> {
        let length = if let Value::String(text) = &input.value {
            text.len()
        } else {
            // USVString conversion replaces isolated code units at this API
            // boundary. A scalar iterator avoids expanded temporary storage.
            self.work(input.value.bytes())?;
            let mut length = 0usize;
            for scalar in input.scalars() {
                self.step()?;
                length = length.checked_add(scalar.len_utf8()).ok_or_else(|| self.string_limit_fault())?;
            }
            length
        };
        if length > self.limits.capacity.string_bytes { return Err(self.string_limit_fault()); }
        Ok(length)
    }

    fn text_encoding_label(&mut self, input: &TextInput) -> Result<Option<Encoding>, Fault> {
        self.work(input.value.bytes())?;
        let Value::StringUnits(units) = &input.value else {
            let Value::String(text) = &input.value else { unreachable!("converted decoder label") };
            return Ok(Encoding::label(text));
        };
        // Native callers can supply well-formed unit storage too. Preserve
        // exact DOMString semantics: only ASCII units can name an encoding,
        // and no surrogate replacement or projection participates in lookup.
        let mut units = units.as_slice();
        while units.first().is_some_and(|unit| matches!(*unit, 9 | 10 | 12 | 13 | 32)) { units = &units[1..]; }
        while units.last().is_some_and(|unit| matches!(*unit, 9 | 10 | 12 | 13 | 32)) { units = &units[..units.len()-1]; }
        if units.iter().any(|&unit| unit > 0x7f) { return Ok(None); }
        let available = self.limits.heap.retained_values.saturating_sub(self.value_bytes);
        if units.len() > available { return Err(self.text_workspace_fault()); }
        self.work(units.len())?;
        let mut text = String::new();
        text.try_reserve_exact(units.len()).map_err(|_| Fault::new("Text codec label allocation failed."))?;
        let mut converted = self.text_hold_string(Value::String(text))?;
        let result: Result<Option<Encoding>, Fault> = (|| {
            let Value::String(text) = &mut converted.value else { unreachable!() };
            for &unit in units {
                self.step()?;
                text.push(char::from(unit as u8));
            }
            Ok(Encoding::label(text))
        })();
        self.text_release_string(converted)?;
        result
    }
    fn text_options(
        &mut self,
        input: Option<&Value>,
        names: &[&str],
        host: &mut dyn Host,
    ) -> Result<Vec<bool>, Fault> {
        let Some(input) = input.filter(|input| !matches!(input, Value::Null | Value::Undefined))
        else {
            return Ok(vec![false; names.len()]);
        };
        let object = self.ordinary_required(input)?;
        names
            .iter()
            .map(|name| {
                self.get_ordinary_property_with_host(object, name, host)
                    .map(|value| value.truthy())
            })
            .collect()
    }
    pub(super) fn construct_text_encoding(
        &mut self,
        encoder: bool,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("Function call")?;
        self.call_depth += 1;
        let result = (|| {
            self.ensure_global_intrinsics("TextEncoder")?;
            let data = if encoder {
                Data::Encoder
            } else {
                let label = if args
                    .first()
                    .is_none_or(|arg| matches!(arg, Value::Undefined))
                {
                    None
                } else {
                    Some(self.text_dom_string(&args[0], host)?)
                };
                // WebIDL dictionary members are converted before constructor
                // steps validate the already-converted encoding label.
                let result: Result<Data, Fault> = (|| {
                    let options = self.text_options(args.get(1), &["fatal", "ignoreBOM"], host)?;
                    let encoding = if let Some(label) = &label {
                        self.text_encoding_label(label)?
                    } else {
                        Some(Encoding::UTF8)
                    }.filter(|encoding| *encoding != Encoding::REPLACEMENT)
                        .ok_or_else(|| {
                            Fault::exception("RangeError", "TextDecoder does not support this encoding label.")
                        })?;
                    Ok(Data::Decoder(Decoder::new(encoding, options[0], options[1])))
                })();
                if let Some(label) = label { self.text_release_string(label)?; }
                result?
            };
            let id = self.new_object(None)?;
            self.objects[id].text = Some(data);
            self.objects[id].prototype = if encoder {
                self.text_roots.encoder
            } else {
                self.text_roots.decoder
            }
            .map(Ordinary::Object);
            Ok(Value::Object(id))
        })();
        self.call_depth -= 1;
        result
    }
    pub(super) fn text_encoding_builtin(
        &mut self,
        operation: Op,
        args: &[Value],
        this: Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("Function call")?;
        self.call_depth += 1;
        let result = self.text_encoding_inner(operation, args, this, host);
        self.call_depth -= 1;
        result
    }
    fn text_encoding_inner(
        &mut self,
        operation: Op,
        args: &[Value],
        this: Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        match operation {
            Op::Constructor(_) => Err(Fault::exception(
                "TypeError",
                "Text codec constructors require new.",
            )),
            Op::Getter(field) => self.text_getter(field, this),
            Op::Encode | Op::EncodeInto => {
                self.text_receiver(&this, true)?;
                if matches!(operation, Op::EncodeInto) && args.len() < 2 {
                    return Err(Fault::exception(
                        "TypeError",
                        "encodeInto requires a source and destination.",
                    ));
                }
                let text = if matches!(operation, Op::Encode)
                    && args
                        .first()
                        .is_none_or(|arg| matches!(arg, Value::Undefined))
                {
                    self.text_hold_string(Value::String(String::new()))?
                } else {
                    self.text_dom_string(args.first().unwrap_or(&Value::Undefined), host)?
                };
                let result: Result<Value, Fault> = (|| {
                    let length = self.text_encoder_length(&text)?;
                    if matches!(operation, Op::Encode) {
                        self.work(length)?;
                        let result = self.new_typed(BinaryKind::U8, length)?;
                        let view = self.typed_view(result).unwrap();
                        if let Value::String(value) = &text.value {
                            self.buffer_bytes_mut(view.buffer)?.copy_from_slice(value.as_bytes());
                        } else {
                            let mut written = 0;
                            for scalar in text.scalars() {
                                let mut bytes = [0; 4];
                                let bytes = scalar.encode_utf8(&mut bytes).as_bytes();
                                self.buffer_bytes_mut(view.buffer)?[written..written + bytes.len()].copy_from_slice(bytes);
                                written += bytes.len();
                            }
                        }
                        return Ok(Value::Object(result));
                    }
                    let Some(Value::Object(destination)) = args.get(1) else {
                        return Err(Fault::exception(
                            "TypeError",
                            "encodeInto destination must be a Uint8Array.",
                        ));
                    };
                    let view = self
                        .typed_view(*destination)
                        .filter(|view| view.kind == BinaryKind::U8)
                        .ok_or_else(|| {
                            Fault::exception(
                                "TypeError",
                                "encodeInto destination must be a Uint8Array.",
                            )
                        })?;
                    let mut read = 0;
                    let mut written = 0;
                    for scalar in text.scalars() {
                        if scalar.len_utf8() > view.length - written {
                            break;
                        }
                        self.work(scalar.len_utf8())?;
                        let mut bytes = [0; 4];
                        let bytes = scalar.encode_utf8(&mut bytes).as_bytes();
                        self.buffer_bytes_mut(view.buffer)?
                            [view.offset + written..view.offset + written + bytes.len()]
                            .copy_from_slice(bytes);
                        written += bytes.len();
                        read += scalar.len_utf16();
                    }
                    let result = self.new_object(None)?;
                    self.set_property(result, "read".into(), Value::Number(read as f64))?;
                    self.set_property(result, "written".into(), Value::Number(written as f64))?;
                    Ok(Value::Object(result))
                })();
                self.text_release_string(text)?;
                result
            }
            Op::Decode => {
                let id = self.text_receiver(&this, false)?;
                let input = args
                    .first()
                    .filter(|arg| !matches!(arg, Value::Undefined));
                if let Some(input) = input {
                    self.binary_source_range(input)?;
                }
                let stream = self.text_options(args.get(1), &["stream"], host)?[0];
                let range = input.map(|input| self.binary_source_range(input)).transpose()?;
                let Some(Data::Decoder(mut decoder)) = self.objects[id].text else {
                    unreachable!()
                };
                if !decoder.streaming {
                    decoder.reset();
                }
                decoder.streaming = stream;
                let length = range.map_or(0, |(_, _, length)| length);
                self.work(length + decoder.pending_len)?;
                let mut bytes = Vec::new();
                bytes
                    .try_reserve_exact(length + decoder.pending_len)
                    .map_err(|_| Fault::new("Unable to allocate bounded text decode input."))?;
                bytes.extend_from_slice(&decoder.pending[..decoder.pending_len]);
                if let Some(range) = range {
                    bytes.extend_from_slice(self.binary_source_bytes(range)?);
                }
                decoder.pending_len = 0;
                let result = self.decode_text_bytes(&mut decoder, &bytes, stream);
                if result.is_err() {
                    // No output is returned and the unread local input is
                    // discarded. A later job must start a fresh decoder even
                    // when this refusal came from output/work admission.
                    decoder.streaming = false;
                    decoder.pending_len = 0;
                }
                self.objects[id].text = Some(Data::Decoder(decoder));
                result.map(Value::String)
            }
        }
    }
    fn decode_text_bytes(
        &mut self,
        decoder: &mut Decoder,
        bytes: &[u8],
        stream: bool,
    ) -> Result<String, Fault> {
        self.decode_text_bytes_with(decoder, bytes, stream, Self::append_string)
    }

    fn decode_text_bytes_with(
        &mut self,
        decoder: &mut Decoder,
        bytes: &[u8],
        stream: bool,
        mut append: impl FnMut(&mut Self, &mut String, &str) -> Result<(), Fault>,
    ) -> Result<String, Fault> {
        let mut output = String::new();
        decoder.decode_to(bytes, stream, |text| append(self, &mut output, text))
            .map_err(|error| match error {
                DecodeError::Invalid => Fault::exception(
                    "TypeError", "The encoded input is not valid for this TextDecoder.",
                ),
                DecodeError::State => Fault::new("Text decoder fragment exceeded its fixed state."),
                DecodeError::Sink(error) => error,
            })?;
        Ok(output)
    }
}

impl Runtime {
    /// XML declaration selection borrows admitted request bytes. Charge its
    /// finite scan independently of the subsequent shared decoder work.
    pub(crate) fn xml_request_text_encoding(&mut self, bytes: &[u8]) -> Result<Option<&'static str>, String> {
        self.work(bytes.len()).map_err(Fault::display)?;
        Ok(xml::determine(bytes))
    }

    /// Resolve Encoding's complete label set for native request algorithms.
    /// Unknown labels remain distinct from the recognized replacement decoder;
    /// the caller, rather than the codec, owns its default-encoding policy.
    pub(crate) fn request_text_encoding_label(label: &str) -> Option<&'static str> {
        Encoding::label(label).map(Encoding::name)
    }

    /// Original decoder shared with document-owned request adapters. This does
    /// not expose a new JS API or bypass the active job's work/string budgets.
    pub(crate) fn decode_request_text(&mut self, bytes: &[u8], label: &str) -> Result<String, String> {
        let encoding = Encoding::bom(bytes).or_else(|| Encoding::label(label))
            .ok_or_else(|| format!("Request text encoding {label} is not implemented."))?;
        self.work(bytes.len()).map_err(Fault::display)?;
        let mut decoder = Decoder::new(encoding, false, false);
        self.decode_text_bytes(&mut decoder, bytes, false).map_err(Fault::display)
    }
}

impl Runtime {
    /// Fetch Body always decodes UTF-8 (with its BOM), never XHR MIME sniffing.
    pub(super) fn decode_body_utf8(&mut self,bytes:&[u8])->Result<String,Fault> {
        self.work(bytes.len())?;
        let mut decoder = Decoder::new(Encoding::UTF8, false, false);
        self.decode_text_bytes(&mut decoder,bytes,false)
    }

    pub(super) fn decode_form_utf8(&mut self, bytes: &[u8]) -> Result<String, Fault> {
        self.decode_admitted_utf8(bytes, true)
    }

    pub(super) fn decode_blob_utf8(&mut self, bytes: &[u8]) -> Result<String, Fault> {
        self.decode_admitted_utf8(bytes, false)
    }

    pub(super) fn file_encoding_label(&mut self, label: &str) -> Result<Option<Encoding>, Fault> {
        const BATCH: usize = 4096;
        let space = |byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c);
        let mut start = 0;
        for batch in label.as_bytes().chunks(BATCH) {
            self.check_execution_time()?;
            let spaces = batch.iter().take_while(|&&byte| space(byte)).count();
            start += spaces;
            if spaces != batch.len() {
                break;
            }
        }
        let mut end = label.len();
        for batch in label.as_bytes()[start..].rchunks(BATCH) {
            self.check_execution_time()?;
            let spaces = batch.iter().rev().take_while(|&&byte| space(byte)).count();
            end -= spaces;
            if spaces != batch.len() {
                break;
            }
        }
        Ok(Encoding::label(&label[start..end]))
    }

    pub(super) fn decode_file_text(
        &mut self, blob: usize, bytes: &[u8], label: Option<&'static str>,
    ) -> Result<String, Fault> {
        let encoding = match Encoding::bom(bytes).or_else(|| label.and_then(Encoding::label)) {
            Some(encoding) => encoding,
            None => {
                let mime = self.file_blob_mime(blob)?;
                if let Some(charset) = mime.as_ref().and_then(|mime| mime.charset()) {
                    self.file_encoding_label(charset)?.unwrap_or(Encoding::UTF8)
                } else {
                    Encoding::UTF8
                }
            }
        };
        // The resource codec walks the input twice to reserve its exact output
        // and checks cancellation even when the decoder emits no characters.
        self.work(bytes.len().saturating_mul(2))?;
        self.check_execution_time()?;
        let limit = self.limits.heap.retained_values.saturating_sub(self.value_bytes)
            .min(self.limits.capacity.string_bytes);
        let deadline = self.job_deadline;
        let interrupt = self.execution_interrupt.clone();
        let decoded = crate::text_codec::decode(bytes, encoding, limit, &|| {
            super::check_interrupt(interrupt.as_ref()).map_err(Fault::display)?;
            if std::time::Instant::now() >= deadline {
                return Err("Execution time limit reached while decoding FileReader text.".into());
            }
            Ok(())
        });
        self.check_execution_time()?;
        let decoded = decoded.map_err(Fault::new)?;
        self.fetch_body_room(decoded.capacity())?;
        self.work(decoded.len())?;
        Ok(decoded)
    }

    // The caller keeps the input admitted while the decoded output grows.
    fn decode_admitted_utf8(&mut self, bytes: &[u8], ignore_bom: bool) -> Result<String, Fault> {
        const DECODE_CHECK_BATCH: usize = 4096;
        self.check_execution_time()?;
        self.work(bytes.len())?;
        let mut decoder = Decoder::new(Encoding::UTF8, false, ignore_bom);
        let limit = self.limits.capacity.string_bytes;
        let room = self.limits.heap.retained_values.saturating_sub(self.value_bytes).min(limit);
        let mut next_check = DECODE_CHECK_BATCH;
        // The UTF-8 decoder emits scalars or replacement immediately. Its
        // small pending prefix cannot bypass this output-side checkpoint.
        self.decode_text_bytes_with(&mut decoder, bytes, false, |runtime, output, text| {
            if output.len() >= next_check {
                runtime.check_execution_time()?;
                next_check = output.len().saturating_add(DECODE_CHECK_BATCH);
            }
            let length = output.len().checked_add(text.len())
                .ok_or_else(|| Fault::new("Decoded text size overflow."))?;
            if length > limit {
                return runtime.append_string(output, text);
            }
            runtime.fetch_body_room(length)?;
            if length > output.capacity() {
                let capacity = output.capacity().saturating_mul(2).min(room).max(length);
                output.try_reserve_exact(capacity - output.len())
                    .map_err(|_| Fault::new("Could not reserve decoded text."))?;
                runtime.fetch_body_room(output.capacity())?;
            }
            runtime.append_string(output, text)
        })
    }
}
