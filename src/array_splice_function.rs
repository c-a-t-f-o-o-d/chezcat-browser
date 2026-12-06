//! Original native and actual-Function admission for borrowed Array.prototype.splice.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.splice
use super::{Fault, Host, Ordinary, PropertyKey, Reference, Runtime, Value};

impl Runtime {
    pub(super) fn array_splice_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let (source, receiver) = match this {
            Value::Function(id) => (Value::Function(id), Some(Ordinary::Function(id))),
            Value::Host(id) => (Value::Host(id), None),
            _ => return Err(Fault::new("Invalid checked splice receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            let length = self.array_copy_source_length(&source, host)?;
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
            if deleted > u32::MAX as usize {
                return Err(Fault::exception("RangeError", "Invalid removed Array length."));
            }
            if new_length > self.limits.heap.array_length || deleted > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            // A Function or native receiver is not an Array: ArraySpeciesCreate uses a fresh
            // callee Array without looking up constructor or @@species.
            let output = self.new_object(Some(deleted))?;
            let removed = Value::Object(output);
            self.push_transient_value(&removed)?;
            for index in 0..deleted {
                let key = (start + index).to_string();
                if matches!(self.has_property_value(Value::String(key.clone()), source.clone(), host)?, Value::Bool(true)) {
                    let value = self.array_copy_source_get(&source, &key, host)?;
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
                    let from = from.to_string();
                    let to = to.to_string();
                    let item_marker = self.root_marker();
                    let moved: Result<(), Fault> = (|| {
                        if matches!(self.has_property_value(Value::String(from.clone()), source.clone(), host)?, Value::Bool(true)) {
                            let value = self.array_copy_source_get(&source, &from, host)?;
                            self.push_transient_value(&value)?;
                            if let Some(receiver) = receiver {
                                if !self.reflect_set_key(receiver, PropertyKey::String(to), &value, &source, host)? {
                                    return Err(Fault::exception("TypeError", "Array splice cannot write the indexed property."));
                                }
                            } else {
                                self.array_splice_native_set(&source, to, value, host)?;
                            }
                        } else {
                            if matches!(&source, Value::Host(_)) { self.reject_foreign_window(&source, host)?; }
                            self.delete_reference_with_strict(Reference::Property(source.clone(), to), host, true)?;
                        }
                        Ok(())
                    })();
                    self.restore_root_marker(item_marker);
                    moved?;
                }
            }
            if items.len() < deleted {
                for index in (new_length..length).rev() {
                    if matches!(&source, Value::Host(_)) { self.reject_foreign_window(&source, host)?; }
                    self.delete_reference_with_strict(Reference::Property(source.clone(), index.to_string()), host, true)?;
                }
            }
            for (offset, value) in items.iter().enumerate() {
                let key = (start + offset).to_string();
                if let Some(receiver) = receiver {
                    if !self.reflect_set_key(receiver, PropertyKey::String(key), value, &source, host)? {
                        return Err(Fault::exception("TypeError", "Array splice cannot write the inserted property."));
                    }
                } else {
                    self.reject_foreign_window(&source, host)?;
                    let value = self.copy_value(value)?;
                    self.array_splice_native_set(&source, key, value, host)?;
                }
            }
            if let Some(receiver) = receiver {
                if !self.reflect_set_key(receiver, PropertyKey::String("length".into()), &Value::Number(new_length as f64), &source, host)? {
                    return Err(Fault::exception("TypeError", "Array splice cannot write the length property."));
                }
            } else {
                self.array_splice_native_set(&source, "length".into(), Value::Number(new_length as f64), host)?;
            }
            Ok(removed)
        })();
        self.restore_root_marker(marker);
        result
    }

    // The caller moves an already-owned Get result, or explicitly copies an
    // original insertion argument. Native Set must throw on refusal even when
    // the surrounding script is sloppy, then restore that caller's strictness.
    fn array_splice_native_set(&mut self, source: &Value, key: String, value: Value, host: &mut dyn Host) -> Result<(), Fault> {
        self.reject_foreign_window(source, host)?;
        let previous = self.strict;
        self.strict = true;
        let written = self.write_reference(Reference::Property(source.clone(), key), value, host);
        self.strict = previous;
        written
    }

}
