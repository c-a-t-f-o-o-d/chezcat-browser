//! Original Function receivers for borrowed Array.prototype.every.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.every
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_every_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let Value::Function(function) = this else { return Err(Fault::new("Function every requires a function receiver.")); };
        let source = Value::Function(function);
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            let length = self.binary_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let callback = args.first().unwrap_or(&Value::Undefined);
            if !matches!(callback, Value::Function(_)) {
                return Err(Fault::exception("TypeError", "Array callback must be callable."));
            }
            self.push_transient_value(callback)?;
            let receiver = self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
            self.push_transient_value(&receiver)?;
            for index in 0..length {
                self.step()?;
                let name = index.to_string();
                if matches!(self.has_property_value(Value::String(name.clone()), source.clone(), host)?, Value::Bool(true)) {
                    let value = self.read_property(&source, &name, host)?;
                    let values = [self.copy_value(&value)?, Value::Number(index as f64), source.clone()];
                    if !self.call_value(callback.clone(), &values, receiver.clone(), host)?.truthy() {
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
