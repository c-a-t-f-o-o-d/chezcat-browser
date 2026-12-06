//! Original native, Function and ordinary-Proxy admission for borrowed Array.prototype.shift.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.shift
use super::{Fault, Host, Ordinary, PropertyKey, Reference, Runtime, Value};

impl Runtime {
    pub(super) fn array_shift_function_receiver(&mut self, this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let (source, target) = match this {
            Value::Function(id) => (Value::Function(id), Some(Ordinary::Function(id))),
            Value::Object(id) if self.object(id)?.proxy.is_some() => (Value::Object(id), Some(Ordinary::Object(id))),
            Value::Host(id) => (Value::Host(id), None),
            _ => return Err(Fault::new("Invalid checked shift receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            let length = self.array_copy_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let first = if length == 0 { Value::Undefined } else {
                let first = self.array_copy_source_get(&source, "0", host)?;
                self.push_transient_value(&first)?;
                first
            };
            for index in 1..length {
                let from = index.to_string();
                let to = (index - 1).to_string();
                let item_marker = self.root_marker();
                let item: Result<(), Fault> = (|| {
                    if matches!(self.has_property_value(Value::String(from.clone()), source.clone(), host)?, Value::Bool(true)) {
                        let value = self.array_copy_source_get(&source, &from, host)?;
                        self.push_transient_value(&value)?;
                        if let Some(target) = target {
                            if !self.reflect_set_key(target, PropertyKey::String(to), &value, &source, host)? {
                                return Err(Fault::exception("TypeError", "Array shift cannot write the indexed property."));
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
            if length != 0 {
                if matches!(&source, Value::Host(_)) { self.reject_foreign_window(&source, host)?; }
                self.delete_reference_with_strict(Reference::Property(source.clone(), (length - 1).to_string()), host, true)?;
            }
            // Even an empty receiver must receive the final throwing length Set.
            if let Some(target) = target {
                if !self.reflect_set_key(target, PropertyKey::String("length".into()), &Value::Number(length.saturating_sub(1) as f64), &source, host)? {
                    return Err(Fault::exception("TypeError", "Array shift cannot write the length property."));
                }
            } else {
                self.array_strict_native_set(&source, "length".into(), Value::Number(length.saturating_sub(1) as f64), host)?;
            }
            Ok(first)
        })();
        self.restore_root_marker(marker);
        result
    }
}
