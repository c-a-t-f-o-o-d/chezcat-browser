//! Original native, Function and ordinary-Proxy admission for borrowed Array.prototype.pop.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.pop
use super::{Fault, Host, Ordinary, PropertyKey, Reference, Runtime, Value};

impl Runtime {
    pub(super) fn array_pop_function_receiver(&mut self, this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let (source, target) = match this {
            Value::Function(id) => (Value::Function(id), Some(Ordinary::Function(id))),
            Value::Object(id) if self.object(id)?.proxy.is_some() => (Value::Object(id), Some(Ordinary::Object(id))),
            Value::Host(id) => (Value::Host(id), None),
            _ => return Err(Fault::new("Invalid checked pop receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            let length = self.array_copy_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let new_length = length.saturating_sub(1);
            let value = if length == 0 { Value::Undefined } else {
                let key = new_length.to_string();
                let value = self.array_copy_source_get(&source, &key, host)?;
                self.push_transient_value(&value)?;
                if matches!(&source, Value::Host(_)) { self.reject_foreign_window(&source, host)?; }
                self.delete_reference_with_strict(Reference::Property(source.clone(), key), host, true)?;
                value
            };
            // This Set is required even for an empty receiver. Refusal retains
            // the preceding deletion rather than rolling back author effects.
            if let Some(target) = target {
                if !self.reflect_set_key(target, PropertyKey::String("length".into()), &Value::Number(new_length as f64), &source, host)? {
                    return Err(Fault::exception("TypeError", "Array pop cannot write the length property."));
                }
            } else {
                self.array_push_pop_native_set(&source, "length".into(), Value::Number(new_length as f64), host)?;
            }
            Ok(value)
        })();
        self.restore_root_marker(marker);
        result
    }
}
