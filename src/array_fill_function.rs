//! Original actual-Function admission for borrowed Array.prototype.fill.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.fill
use super::{Fault, Host, Ordinary, PropertyKey, Runtime, Value};

impl Runtime {
    pub(super) fn array_fill_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let Value::Function(id) = this else { return Err(Fault::new("Invalid Function fill receiver.")); };
        let source = Value::Function(id);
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
                // Checked Set keeps the actual Function as receiver and honors
                // live inherited setters/descriptor refusals in sloppy callers.
                if !self.reflect_set_key(Ordinary::Function(id), PropertyKey::String(index.to_string()), value, &source, host)? {
                    return Err(Fault::exception("TypeError", "Array fill cannot write the indexed property."));
                }
            }
            Ok(source)
        })();
        self.restore_root_marker(marker);
        result
    }
}
