//! Original native, primitive and Function receivers for borrowed Array searches.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.includes
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.indexof
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.lastindexof
use super::{strict_equal, Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_search_non_array_receiver(&mut self, this: Value, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if !matches!(method, "includes" | "indexOf" | "lastIndexOf") {
            return Err(Fault::new("Invalid nonarray search method."));
        }
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array search requires a non-null receiver."));
        }
        let receiver = if matches!(&this, Value::Function(_) | Value::Object(_) | Value::Host(_)) { this } else { self.box_primitive(this)? };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&receiver)?;
            let includes = method == "includes";
            let reverse = method == "lastIndexOf";
            let missing = if includes { Value::Bool(false) } else { Value::Number(-1.0) };
            let length = self.array_copy_source_length(&receiver, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            if length == 0 { return Ok(missing); }
            let needle = args.first().unwrap_or(&Value::Undefined);
            self.push_transient_value(needle)?;
            let from = if reverse && args.len() < 2 { length as f64 - 1.0 } else { self.binary_integer(args.get(1), 0.0, host)? };
            let start = if reverse {
                if from < 0.0 { length as f64 + from } else { from.min(length as f64 - 1.0) }
            } else if from < 0.0 { (length as f64 + from).max(0.0) } else { from };
            if start < 0.0 || start >= length as f64 { return Ok(missing); }
            let mut index = start as usize;
            loop {
                self.step()?;
                let name = index.to_string();
                if includes || matches!(self.has_property_value(Value::String(name.clone()), receiver.clone(), host)?, Value::Bool(true)) {
                    let value = self.array_copy_source_get(&receiver, &name, host)?;
                    self.work(value.bytes().saturating_add(needle.bytes()))?;
                    let equal = match (needle, &value) {
                        (Value::String(a), Value::StringUnits(b)) | (Value::StringUnits(b), Value::String(a)) => a.encode_utf16().eq(b.iter().copied()),
                        _ => strict_equal(needle, &value)
                            || (includes && matches!((needle, &value), (Value::Number(a), Value::Number(b)) if a.is_nan() && b.is_nan())),
                    };
                    if equal { return Ok(if includes { Value::Bool(true) } else { Value::Number(index as f64) }); }
                }
                if reverse {
                    if index == 0 { break; }
                    index -= 1;
                } else {
                    index += 1;
                    if index == length { break; }
                }
            }
            Ok(missing)
        })();
        self.restore_root_marker(marker);
        result
    }
}
