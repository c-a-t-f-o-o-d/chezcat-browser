//! Original Function, primitive and ordinary-Proxy admission for borrowed Array.prototype.toReversed.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.toreversed
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_copy_source_get(&mut self, source: &Value, key: &str, host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(source, Value::Host(_)) {
            self.reject_foreign_window(source, host)?;
        }
        self.read_property(source, key, host)
    }

    /// Native array-like inputs retain the ordinary lookup and native-owner
    /// checks on each Get. This does not admit hosts to binary-data inputs.
    pub(super) fn array_copy_source_length(&mut self, source: &Value, host: &mut dyn Host) -> Result<usize, Fault> {
        if !matches!(source, Value::Host(_)) {
            return self.binary_source_length(source, host);
        }
        let value = self.array_copy_source_get(source, "length", host)?;
        let number = self.binary_number(&value, host)?;
        Ok(if number.is_nan() || number <= 0.0 { 0 } else {
            number.trunc().min(9_007_199_254_740_991.0) as usize
        })
    }

    pub(super) fn array_to_reversed_nonarray_receiver(&mut self, this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array toReversed requires a non-null receiver."));
        }
        let source = if matches!(&this, Value::Function(_) | Value::Object(_) | Value::Host(_)) { this } else { self.box_primitive(this)? };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            let length = self.array_copy_source_length(&source, host)?;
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
                    // Copying reads through holes and creates own data properties;
                    // neither species nor prototype setters participate.
                    let value = self.array_copy_source_get(&source, &(length - index - 1).to_string(), host)?;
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
