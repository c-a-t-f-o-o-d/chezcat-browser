//! Original primitive and Function receivers for borrowed Array.prototype.slice.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.slice
use super::{Fault, Host, PropertyKey, Runtime, Value};

impl Runtime {
    pub(super) fn array_slice_non_array_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array.prototype.slice requires a non-null receiver."));
        }
        let receiver = if matches!(&this, Value::Function(_)) { this } else { self.box_primitive(this)? };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&receiver)?;
            let length = self.binary_source_length(&receiver, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let start = self.binary_relative(args.first(), length, 0, host)?;
            let end = self.binary_relative(args.get(1), length, length, host)?;
            // A primitive wrapper or Function is not an Array: no constructor/species read.
            let output = Value::Object(self.new_object(Some(end.saturating_sub(start)))?);
            self.push_transient_value(&output)?;
            for index in start..end {
                self.step()?;
                let key = Value::String(index.to_string());
                if matches!(self.has_property_value(key.clone(), receiver.clone(), host)?, Value::Bool(true)) {
                    let value = self.read_property(&receiver, &index.to_string(), host)?;
                    self.create_data_property(&output, PropertyKey::String((index - start).to_string()), value, host)?;
                }
            }
            Ok(output)
        })();
        self.restore_root_marker(marker);
        result
    }
}
