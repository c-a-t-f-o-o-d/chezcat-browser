//! Original primitive admission for borrowed Array.prototype.unshift.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.unshift
use super::{Fault, Host, Ordinary, Runtime, Value};

impl Runtime {
    pub(super) fn array_unshift_primitive_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array unshift requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array unshift receiver.")); };
        let source = Value::Object(id);
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            let length = self.binary_source_length(&source, host)?;
            if args.len() as u64 > 9_007_199_254_740_991u64 - length as u64 {
                return Err(Fault::exception("TypeError", "Array unshift exceeds the maximum safe length."));
            }
            let new_length = length.checked_add(args.len()).ok_or_else(|| Fault::new("Array unshift length exceeds addressable storage."))?;
            if new_length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            // No indexed access is performed for an empty argument list.
            if !args.is_empty() {
                for index in (0..length).rev() {
                    let from = index.to_string();
                    let to = (index + args.len()).to_string();
                    let item_marker = self.root_marker();
                    let item: Result<(), Fault> = (|| {
                        if matches!(self.has_property_value(Value::String(from.clone()), source.clone(), host)?, Value::Bool(true)) {
                            let value = self.read_property(&source, &from, host)?;
                            self.push_transient_value(&value)?;
                            let previous_strict = self.strict;
                            self.strict = true;
                            let moved = self.assign_ordinary_property(Ordinary::Object(id), to, value, host);
                            self.strict = previous_strict;
                            moved?;
                        } else {
                            if self.string_object_index(id, &to).is_some() {
                                return Err(Fault::exception("TypeError", "Array unshift cannot delete a String index."));
                            }
                            self.array_delete_index(id, index + args.len(), host)?;
                        }
                        Ok(())
                    })();
                    self.restore_root_marker(item_marker);
                    item?;
                }
            }
            for (offset, value) in args.iter().enumerate() {
                let value = self.copy_value(value)?;
                let previous_strict = self.strict;
                self.strict = true;
                let written = self.assign_ordinary_property(Ordinary::Object(id), offset.to_string(), value, host);
                self.strict = previous_strict;
                written?;
            }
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
