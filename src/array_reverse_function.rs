//! Original native, Function and ordinary-Proxy admission for borrowed Array.prototype.reverse.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.reverse
use super::{Fault, Host, Ordinary, PropertyKey, Reference, Runtime, Value};

impl Runtime {
    pub(super) fn array_reverse_function_receiver(&mut self, this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let (source, receiver) = match this {
            Value::Function(id) => (Value::Function(id), Some(Ordinary::Function(id))),
            Value::Object(id) if self.object(id)?.proxy.is_some() => (Value::Object(id), Some(Ordinary::Object(id))),
            Value::Host(id) => (Value::Host(id), None),
            _ => return Err(Fault::new("Invalid checked reverse receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            let length = self.array_copy_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            for lower in 0..length / 2 {
                let upper = length - lower - 1;
                let lower = lower.to_string();
                let upper = upper.to_string();
                let pair_marker = self.root_marker();
                let pair: Result<(), Fault> = (|| {
                    let lower_value = if matches!(self.has_property_value(Value::String(lower.clone()), source.clone(), host)?, Value::Bool(true)) {
                        let value = self.array_copy_source_get(&source, &lower, host)?;
                        self.push_transient_value(&value)?;
                        Some(value)
                    } else { None };
                    let upper_value = if matches!(self.has_property_value(Value::String(upper.clone()), source.clone(), host)?, Value::Bool(true)) {
                        let value = self.array_copy_source_get(&source, &upper, host)?;
                        self.push_transient_value(&value)?;
                        Some(value)
                    } else { None };
                    let set = |runtime: &mut Runtime, key: &str, value: &Value, host: &mut dyn Host| -> Result<(), Fault> {
                        if let Some(receiver) = receiver {
                            if runtime.reflect_set_key(receiver, PropertyKey::String(key.into()), value, &source, host)? { Ok(()) }
                            else { Err(Fault::exception("TypeError", "Array reverse cannot write the indexed property.")) }
                        } else {
                            // A prior getter/setter may have revoked even the
                            // current Window's ordinary-property authority.
                            runtime.reject_foreign_window(&source, host)?;
                            let value = runtime.copy_value(value)?;
                            let previous = runtime.strict;
                            runtime.strict = true;
                            let written = runtime.write_reference(Reference::Property(source.clone(), key.into()), value, host);
                            runtime.strict = previous;
                            written
                        }
                    };
                    match (lower_value, upper_value) {
                        (Some(a), Some(b)) => { set(self, &lower, &b, host)?; set(self, &upper, &a, host)?; }
                        (None, Some(b)) => {
                            set(self, &lower, &b, host)?;
                            if matches!(&source, Value::Host(_)) { self.reject_foreign_window(&source, host)?; }
                            self.delete_reference_with_strict(Reference::Property(source.clone(), upper), host, true)?;
                        }
                        (Some(a), None) => {
                            if matches!(&source, Value::Host(_)) { self.reject_foreign_window(&source, host)?; }
                            self.delete_reference_with_strict(Reference::Property(source.clone(), lower), host, true)?;
                            set(self, &upper, &a, host)?;
                        }
                        (None, None) => {}
                    }
                    Ok(())
                })();
                self.restore_root_marker(pair_marker);
                pair?;
            }
            Ok(source)
        })();
        self.restore_root_marker(marker);
        result
    }
}
