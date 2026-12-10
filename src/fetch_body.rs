//! Shared buffered Body support for native Request and Response.
use super::*;
use std::rc::Rc;

pub(super) type Backing = Rc<Vec<u8>>;

pub(super) enum Input {
    Null,
    Text(String),
    Binary(Value),
    Params(usize),
}

fn body_storage(bytes: &Vec<u8>) -> Result<usize, Fault> {
    bytes
        .capacity()
        .checked_add(std::mem::size_of::<Vec<u8>>() + 2 * std::mem::size_of::<usize>())
        .ok_or_else(|| Fault::new("Fetch body backing overflow."))
}

impl Runtime {
    fn fetch_body_room(&self, bytes: usize) -> Result<(), Fault> {
        self.value_bytes
            .checked_add(bytes)
            .filter(|n| *n <= self.limits.heap.retained_values)
            .map(|_| ())
            .ok_or_else(|| Fault::new("Fetch body retained storage allowance exhausted."))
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
    ) -> Result<(Option<Backing>, Option<&'static str>, usize), Fault> {
        let (bytes, content_type) = match input {
            Input::Null => return Ok((None, None, 0)),
            Input::Text(text) => (text.into_bytes(), Some("text/plain;charset=UTF-8")),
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
                    Some("application/x-www-form-urlencoded;charset=UTF-8"),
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
        let storage = body_storage(&bytes)?;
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
        let release = body
            .as_ref()
            .filter(|bytes| Rc::strong_count(bytes) == 1)
            .map(|bytes| body_storage(bytes))
            .transpose()?
            .unwrap_or(0);
        let bytes = body.as_deref().map_or(&[][..], |bytes| bytes.as_slice());
        let result = (|| {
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
        })();
        drop(body);
        self.value_bytes = self
            .value_bytes
            .checked_sub(release)
            .ok_or_else(|| Fault::new("Fetch body storage ownership mismatch."))?;
        result
    }
}
