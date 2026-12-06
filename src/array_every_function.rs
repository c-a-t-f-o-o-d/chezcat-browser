//! Original native and Function receivers for borrowed Array.prototype.every.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.every
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_every_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let source = match this {
            Value::Function(id) => Value::Function(id),
            Value::Host(id) => Value::Host(id),
            _ => return Err(Fault::new("Invalid checked every receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            let length = self.array_copy_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let callback = args.first().unwrap_or(&Value::Undefined);
            if !matches!(callback, Value::Function(_)) {
                return Err(Fault::exception("TypeError", "Array callback must be callable."));
            }
            self.push_transient_value(callback)?;
            let this_arg = args.get(1).unwrap_or(&Value::Undefined);
            self.push_transient_value(this_arg)?;
            // Keep the existing Function copy contract. Native receivers copy
            // thisArg only for an actual callback, charging every such copy.
            let receiver = if matches!(&source, Value::Host(_)) { None } else { Some(self.copy_value(this_arg)?) };
            for index in 0..length {
                self.step()?;
                let name = index.to_string();
                if matches!(self.has_property_value(Value::String(name.clone()), source.clone(), host)?, Value::Bool(true)) {
                    let value = self.array_copy_source_get(&source, &name, host)?;
                    // A native Get already supplied an owned payload. The
                    // callback's own parameter copies retain their real charges.
                    let value = if matches!(&source, Value::Host(_)) { value } else { self.copy_value(&value)? };
                    let values = [value, Value::Number(index as f64), source.clone()];
                    let receiver = if let Some(receiver) = &receiver { receiver.clone() } else { self.copy_value(this_arg)? };
                    if !self.call_value(callback.clone(), &values, receiver, host)?.truthy() {
                        return Ok(Value::Bool(false));
                    }
                }
            }
            Ok(Value::Bool(true))
        })();
        self.restore_root_marker(marker);
        result
    }
}
