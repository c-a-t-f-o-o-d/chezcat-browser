//! Original primitive admission for borrowed Array.prototype.splice.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.splice
use super::{Fault, Host, Ordinary, Runtime, Value};

impl Runtime {
    pub(super) fn array_splice_primitive_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array splice requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array splice receiver.")); };
        let source = Value::Object(id);
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            let length = self.binary_source_length(&source, host)?;
            let start = self.binary_relative(args.first(), length, 0, host)?;
            let deleted = if args.is_empty() { 0 } else if args.len() == 1 { length - start } else {
                self.binary_integer(args.get(1), 0.0, host)?.max(0.0).min((length - start) as f64) as usize
            };
            let items = args.get(2..).unwrap_or(&[]);
            let retained = length - deleted;
            if items.len() as u64 > 9_007_199_254_740_991u64 - retained as u64 {
                return Err(Fault::exception("TypeError", "Array splice exceeds the maximum safe length."));
            }
            let new_length = retained.checked_add(items.len()).ok_or_else(|| Fault::new("Array splice length exceeds addressable storage."))?;
            if new_length > self.limits.heap.array_length || deleted > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            // Primitive wrappers are not Arrays: ArraySpeciesCreate uses a
            // fresh callee Array without constructor or @@species lookup.
            let output = self.new_object(Some(deleted))?;
            let removed = Value::Object(output);
            self.push_transient_value(&removed)?;
            for index in 0..deleted {
                let key = (start + index).to_string();
                if matches!(self.has_property_value(Value::String(key.clone()), source.clone(), host)?, Value::Bool(true)) {
                    let value = self.read_property(&source, &key, host)?;
                    self.set_property(output, index.to_string(), value)?;
                }
            }
            if items.len() != deleted {
                let moves = length - start - deleted;
                for offset in 0..moves {
                    // Shrinking moves forward; growing moves backward so each
                    // live source is observed before an overlapping write.
                    let (from, to) = if items.len() < deleted {
                        (start + deleted + offset, start + items.len() + offset)
                    } else {
                        (length - 1 - offset, new_length - 1 - offset)
                    };
                    let destination = to;
                    let from = from.to_string();
                    let to = to.to_string();
                    let item_marker = self.root_marker();
                    let moved: Result<(), Fault> = (|| {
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
                                return Err(Fault::exception("TypeError", "Array splice cannot delete a String index."));
                            }
                            self.array_delete_index(id, destination, host)?;
                        }
                        Ok(())
                    })();
                    self.restore_root_marker(item_marker);
                    moved?;
                }
            }
            if items.len() < deleted {
                for index in (new_length..length).rev() {
                    if self.string_object_index(id, &index.to_string()).is_some() {
                        return Err(Fault::exception("TypeError", "Array splice cannot delete a String index."));
                    }
                    self.array_delete_index(id, index, host)?;
                }
            }
            for (offset, value) in items.iter().enumerate() {
                let value = self.copy_value(value)?;
                let previous_strict = self.strict;
                self.strict = true;
                let updated = self.assign_ordinary_property(Ordinary::Object(id), (start + offset).to_string(), value, host);
                self.strict = previous_strict;
                updated?;
            }
            let previous_strict = self.strict;
            self.strict = true;
            let updated = self.assign_ordinary_property(Ordinary::Object(id), "length".into(), Value::Number(new_length as f64), host);
            self.strict = previous_strict;
            updated?;
            Ok(removed)
        })();
        self.restore_root_marker(marker);
        result
    }
}
