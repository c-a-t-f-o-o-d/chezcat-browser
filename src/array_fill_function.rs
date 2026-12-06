//! Original native, Function and ordinary-Proxy admission for borrowed Array.prototype.fill.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.fill
use super::{Fault, Host, Ordinary, PropertyKey, Reference, Runtime, Value};

impl Runtime {
    pub(super) fn array_fill_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let (source, receiver) = match this {
            Value::Function(id) => (Value::Function(id), Some(Ordinary::Function(id))),
            Value::Object(id) if self.object(id)?.proxy.is_some() => (Value::Object(id), Some(Ordinary::Object(id))),
            Value::Host(id) => (Value::Host(id), None),
            _ => return Err(Fault::new("Invalid checked fill receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args.iter().take(3) { self.push_transient_value(value)?; }
            let length = self.array_copy_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let start = self.binary_relative(args.get(1), length, 0, host)?;
            let end = self.binary_relative(args.get(2), length, length, host)?;
            let value = args.first().unwrap_or(&Value::Undefined);
            for index in start..end {
                // Checked Set keeps the actual Function or Proxy receiver and honors
                // live inherited setters/descriptor refusals in sloppy callers.
                if let Some(receiver) = receiver {
                    if !self.reflect_set_key(receiver, PropertyKey::String(index.to_string()), value, &source, host)? {
                        return Err(Fault::exception("TypeError", "Array fill cannot write the indexed property."));
                    }
                } else {
                    // Coercion or an earlier setter may revoke even the current
                    // Window's ordinary-property access. Retain the real copy
                    // needed to export this borrowed argument on each write.
                    self.reject_foreign_window(&source, host)?;
                    let value = self.copy_value(value)?;
                    let previous = self.strict;
                    self.strict = true;
                    let written = self.write_reference(Reference::Property(source.clone(), index.to_string()), value, host);
                    self.strict = previous;
                    written?;
                }
            }
            Ok(source)
        })();
        self.restore_root_marker(marker);
        result
    }
}
