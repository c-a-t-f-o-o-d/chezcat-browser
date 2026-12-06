//! Original native, Function and ordinary-Proxy admission for borrowed Array.prototype.unshift.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.unshift
use super::{Fault, Host, Ordinary, PropertyKey, Reference, Runtime, Value};

impl Runtime {
    pub(super) fn array_unshift_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let (source, target) = match this {
            Value::Function(id) => (Value::Function(id), Some(Ordinary::Function(id))),
            Value::Object(id) if self.object(id)?.proxy.is_some() => (Value::Object(id), Some(Ordinary::Object(id))),
            Value::Host(id) => (Value::Host(id), None),
            _ => return Err(Fault::new("Invalid checked unshift receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            let length = self.array_copy_source_length(&source, host)?;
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
                            let value = self.array_copy_source_get(&source, &from, host)?;
                            self.push_transient_value(&value)?;
                            if let Some(target) = target {
                                if !self.reflect_set_key(target, PropertyKey::String(to), &value, &source, host)? {
                                    return Err(Fault::exception("TypeError", "Array unshift cannot move the indexed property."));
                                }
                            } else {
                                self.array_strict_native_set(&source, to, value, host)?;
                            }
                        } else {
                            if matches!(&source, Value::Host(_)) { self.reject_foreign_window(&source, host)?; }
                                self.delete_reference_with_strict(Reference::Property(source.clone(), to), host, true)?;
                        }
                        Ok(())
                    })();
                    self.restore_root_marker(item_marker);
                    item?;
                }
            }
            for (offset, value) in args.iter().enumerate() {
                if let Some(target) = target {
                    if !self.reflect_set_key(target, PropertyKey::String(offset.to_string()), value, &source, host)? {
                        return Err(Fault::exception("TypeError", "Array unshift cannot write the indexed property."));
                    }
                } else {
                    self.reject_foreign_window(&source, host)?;
                    let value = self.copy_value(value)?;
                    self.array_strict_native_set(&source, offset.to_string(), value, host)?;
                }
            }
            if let Some(target) = target {
                if !self.reflect_set_key(target, PropertyKey::String("length".into()), &Value::Number(new_length as f64), &source, host)? {
                    return Err(Fault::exception("TypeError", "Array unshift cannot write the length property."));
                }
            } else {
                self.array_strict_native_set(&source, "length".into(), Value::Number(new_length as f64), host)?;
            }
            Ok(Value::Number(new_length as f64))
        })();
        self.restore_root_marker(marker);
        result
    }
}
