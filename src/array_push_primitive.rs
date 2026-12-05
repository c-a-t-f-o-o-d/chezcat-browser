//! Original primitive admission for borrowed Array.prototype.push.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.push
use super::{Fault, Host, Ordinary, Runtime, Value};

impl Runtime {
    pub(super) fn array_push_primitive_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array push requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array push receiver.")); };
        let source = Value::Object(id);
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            let length = self.binary_source_length(&source, host)?;
            if args.len() as u64 > 9_007_199_254_740_991u64 - length as u64 {
                return Err(Fault::exception("TypeError", "Array push exceeds the maximum safe length."));
            }
            let new_length = length.checked_add(args.len()).ok_or_else(|| Fault::new("Array push length exceeds addressable storage."))?;
            if new_length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            for (offset, value) in args.iter().enumerate() {
                let value = self.copy_value(value)?;
                let previous_strict = self.strict;
                self.strict = true;
                let written = self.assign_ordinary_property(Ordinary::Object(id), (length + offset).to_string(), value, host);
                self.strict = previous_strict;
                written?;
            }
            // Appended String properties may already be visible when this
            // required update rejects the immutable virtual length property.
            let previous_strict = self.strict;
            self.strict = true;
            let updated = self.array_length_throw(id, new_length, host);
            self.strict = previous_strict;
            updated?;
            Ok(Value::Number(new_length as f64))
        })();
        self.restore_root_marker(marker);
        result
    }
}
