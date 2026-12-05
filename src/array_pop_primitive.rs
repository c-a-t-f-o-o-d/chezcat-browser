//! Original primitive admission for borrowed Array.prototype.pop.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.pop
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_pop_primitive_receiver(&mut self, this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array pop requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array pop receiver.")); };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&Value::Object(id))?;
            let length = self.array_like_length(id, host)?;
            let new_length = length.saturating_sub(1);
            let value = if length == 0 { Value::Undefined } else {
                let key = new_length.to_string();
                let value = self.get_property_with_host(id, &key, host)?;
                self.push_transient_value(&value)?;
                // String indices are virtual, nonconfigurable own properties;
                // reject their deletion before attempting the length update.
                if self.string_object_index(id, &key).is_some() {
                    return Err(Fault::exception("TypeError", "Array pop cannot delete a String index."));
                }
                self.array_delete_index(id, new_length, host)?;
                value
            };
            let previous_strict = self.strict;
            self.strict = true;
            let updated = self.array_length_throw(id, new_length, host);
            self.strict = previous_strict;
            updated?;
            Ok(value)
        })();
        self.restore_root_marker(marker);
        result
    }
}
