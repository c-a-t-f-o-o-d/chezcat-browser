//! Original Function and ordinary-Proxy admission for borrowed Array.prototype.fill.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.fill
use super::{Fault, Host, Ordinary, PropertyKey, Runtime, Value};

impl Runtime {
    pub(super) fn array_fill_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let (source, receiver) = match this {
            Value::Function(id) => (Value::Function(id), Ordinary::Function(id)),
            Value::Object(id) if self.object(id)?.proxy.is_some() => (Value::Object(id), Ordinary::Object(id)),
            _ => return Err(Fault::new("Invalid checked fill receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args.iter().take(3) { self.push_transient_value(value)?; }
            let length = self.binary_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let start = self.binary_relative(args.get(1), length, 0, host)?;
            let end = self.binary_relative(args.get(2), length, length, host)?;
            let value = args.first().unwrap_or(&Value::Undefined);
            for index in start..end {
                // Checked Set keeps the actual Function or Proxy receiver and honors
                // live inherited setters/descriptor refusals in sloppy callers.
                if !self.reflect_set_key(receiver, PropertyKey::String(index.to_string()), value, &source, host)? {
                    return Err(Fault::exception("TypeError", "Array fill cannot write the indexed property."));
                }
            }
            Ok(source)
        })();
        self.restore_root_marker(marker);
        result
    }
}
