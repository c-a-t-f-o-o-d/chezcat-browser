//! Original primitive admission for borrowed Array.prototype.shift.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.shift
use super::{Fault, Host, Ordinary, Runtime, Value};

impl Runtime {
    pub(super) fn array_shift_primitive_receiver(&mut self, this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array shift requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array shift receiver.")); };
        let source = Value::Object(id);
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            let length = self.array_like_length(id, host)?;
            let first = if length == 0 { Value::Undefined } else {
                let first = self.read_property(&source, "0", host)?;
                self.push_transient_value(&first)?;
                first
            };
            for index in 1..length {
                let from = index.to_string();
                let to = (index - 1).to_string();
                let item_marker = self.root_marker();
                let item: Result<(), Fault> = (|| {
                    if matches!(self.has_property_value(Value::String(from.clone()), source.clone(), host)?, Value::Bool(true)) {
                        let value = self.read_property(&source, &from, host)?;
                        self.push_transient_value(&value)?;
                        let previous_strict = self.strict;
                        self.strict = true;
                        let updated = self.assign_ordinary_property(Ordinary::Object(id), to, value, host);
                        self.strict = previous_strict;
                        updated?;
                    } else {
                        if self.string_object_index(id, &to).is_some() {
                            return Err(Fault::exception("TypeError", "Array shift cannot delete a String index."));
                        }
                        self.array_delete_index(id, index - 1, host)?;
                    }
                    Ok(())
                })();
                self.restore_root_marker(item_marker);
                item?;
            }
            if length != 0 {
                if self.string_object_index(id, &(length - 1).to_string()).is_some() {
                    return Err(Fault::exception("TypeError", "Array shift cannot delete a String index."));
                }
                self.array_delete_index(id, length - 1, host)?;
            }
            // Even an empty receiver must receive the final throwing length Set.
            let previous_strict = self.strict;
            self.strict = true;
            let updated = self.array_length_throw(id, length.saturating_sub(1), host);
            self.strict = previous_strict;
            updated?;
            Ok(first)
        })();
        self.restore_root_marker(marker);
        result
    }
}
