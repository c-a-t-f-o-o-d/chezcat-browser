//! Original Function and ordinary-Proxy receivers for borrowed Array predicate searches.
//! https://262.ecma-international.org/17.0/index.html#sec-findviapredicate
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_find_function_receiver(&mut self, this: Value, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let source = match this {
            Value::Function(id) => Value::Function(id),
            Value::Object(id) if self.object(id)?.proxy.is_some() => Value::Object(id),
            _ => return Err(Fault::new("Invalid checked predicate search receiver.")),
        };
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
            let reverse = matches!(method, "findLast" | "findLastIndex");
            let index_result = matches!(method, "findIndex" | "findLastIndex");
            for next in 0..length {
                self.step()?;
                let index = if reverse { length - 1 - next } else { next };
                // Predicate searches Get every index, including absent ones.
                let value = self.read_property(&source, &index.to_string(), host)?;
                let values = [self.copy_value(&value)?, Value::Number(index as f64), source.clone()];
                if self.call_value(callback.clone(), &values, receiver.clone(), host)?.truthy() {
                    return Ok(if index_result { Value::Number(index as f64) } else { value });
                }
            }
            Ok(if index_result { Value::Number(-1.0) } else { Value::Undefined })
        })();
        self.restore_root_marker(marker);
        result
    }
}
