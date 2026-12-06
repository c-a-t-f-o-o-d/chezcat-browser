//! Original native, primitive and Function receivers for borrowed Array.prototype.at.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.at
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_at_non_array_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array.prototype.at requires a non-null receiver."));
        }
        let receiver = if matches!(&this, Value::Function(_) | Value::Host(_)) { this } else { self.box_primitive(this)? };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&receiver)?;
            let length = self.array_copy_source_length(&receiver, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            // Index conversion is required even when the captured length is zero.
            let index = self.binary_integer(args.first(), 0.0, host)?;
            let index = if index < 0.0 { length as f64 + index } else { index };
            if index < 0.0 || index >= length as f64 {
                Ok(Value::Undefined)
            } else {
                self.array_copy_source_get(&receiver, &(index as usize).to_string(), host)
            }
        })();
        self.restore_root_marker(marker);
        result
    }
}
