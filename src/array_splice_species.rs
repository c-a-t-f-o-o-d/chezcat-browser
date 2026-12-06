//! Original actual-Array splice species and checked live source mutation.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.splice
use super::{Fault, Host, PropertyKey, Reference, Runtime, Value};

impl Runtime {
    pub(super) fn array_splice_species_receiver(&mut self, id: usize, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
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
            let removed = self.array_species_create(&source, deleted, host)?;
            self.push_transient_value(&removed)?;
            for index in 0..deleted {
                let item_marker = self.root_marker();
                let copied: Result<(), Fault> = (|| {
                    let key = (start + index).to_string();
                    if matches!(self.has_property_value(Value::String(key.clone()), source.clone(), host)?, Value::Bool(true)) {
                        let value = self.read_property(&source, &key, host)?;
                        self.push_transient_value(&value)?;
                        self.create_data_property(&removed, PropertyKey::String(index.to_string()), value, host)?;
                    }
                    Ok(())
                })();
                self.restore_root_marker(item_marker);
                copied?;
            }
            // Result length is committed before any source movement, even
            // for an empty deletion; failure preserves the untouched source.
            if let Value::Object(target) = &removed {
                if self.object(*target)?.length.is_some() {
                    self.array_length_throw(*target, deleted, host)?;
                } else {
                    let owner = self.ordinary_required(&removed)?;
                    if !self.reflect_set_key(owner, PropertyKey::String("length".into()), &Value::Number(deleted as f64), &removed, host)? {
                        return Err(Fault::exception("TypeError", "Array splice cannot write the result length."));
                    }
                }
            } else {
                let owner = self.ordinary_required(&removed)?;
                if !self.reflect_set_key(owner, PropertyKey::String("length".into()), &Value::Number(deleted as f64), &removed, host)? {
                    return Err(Fault::exception("TypeError", "Array splice cannot write the result length."));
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
                    let item_marker = self.root_marker();
                    let moved: Result<(), Fault> = (|| {
                        if matches!(self.has_property_value(Value::String(from.clone()), source.clone(), host)?, Value::Bool(true)) {
                            let value = self.read_property(&source, &from, host)?;
                            self.push_transient_value(&value)?;
                            self.array_put_index(id, to, value, host)?;
                        } else {
                            self.delete_reference_with_strict(Reference::Property(source.clone(), to.to_string()), host, true)?;
                        }
                        Ok(())
                    })();
                    self.restore_root_marker(item_marker);
                    moved?;
                }
            }
            if items.len() < deleted {
                for index in (new_length..length).rev() {
                    self.delete_reference_with_strict(Reference::Property(source.clone(), index.to_string()), host, true)?;
                }
            }
            for (offset, value) in items.iter().enumerate() {
                let value = self.copy_value(value)?;
                self.array_put_index(id, start + offset, value, host)?;
            }
            self.array_length_throw(id, new_length, host)?;
            Ok(removed)
        })();
        self.restore_root_marker(marker);
        result
    }
}
