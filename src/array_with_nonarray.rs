//! Original Function, primitive and ordinary-Proxy admission for borrowed Array.prototype.with.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.with
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_with_nonarray_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array with requires a non-null receiver."));
        }
        let source = if matches!(&this, Value::Function(_) | Value::Object(_) | Value::Host(_)) { this } else { self.box_primitive(this)? };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args.iter().take(2) { self.push_transient_value(value)?; }
            let length = self.array_copy_source_length(&source, host)?;
            let relative = self.binary_integer(args.first(), 0.0, host)?;
            let replacement = if relative < 0.0 { length as f64 + relative } else { relative };
            if replacement < 0.0 || replacement >= length as f64 {
                return Err(Fault::exception("RangeError", "Array with index is out of range."));
            }
            let replacement = replacement as usize;
            if length > u32::MAX as usize {
                return Err(Fault::exception("RangeError", "Invalid Array copy length."));
            }
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let output = self.new_object(Some(length))?;
            let array = Value::Object(output);
            self.push_transient_value(&array)?;
            for index in 0..length {
                let item_marker = self.root_marker();
                let item: Result<(), Fault> = (|| {
                    // The replaced source property is never read, including getters.
                    // Other holes become own undefined data properties.
                    let value = if index == replacement {
                        self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?
                    } else {
                        self.array_copy_source_get(&source, &index.to_string(), host)?
                    };
                    self.push_transient_value(&value)?;
                    self.set_property(output, index.to_string(), value)
                })();
                self.restore_root_marker(item_marker);
                item?;
            }
            Ok(array)
        })();
        self.restore_root_marker(marker);
        result
    }
}
