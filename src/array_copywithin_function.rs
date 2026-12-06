//! Original native, Function and ordinary-Proxy admission for borrowed Array.prototype.copyWithin.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.copywithin
use super::{Fault, Host, Ordinary, PropertyKey, Reference, Runtime, Value};

impl Runtime {
    pub(super) fn array_copywithin_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let (source, receiver) = match this {
            Value::Function(id) => (Value::Function(id), Some(Ordinary::Function(id))),
            Value::Object(id) if self.object(id)?.proxy.is_some() => (Value::Object(id), Some(Ordinary::Object(id))),
            Value::Host(id) => (Value::Host(id), None),
            _ => return Err(Fault::new("Invalid checked copyWithin receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args.iter().take(3) { self.push_transient_value(value)?; }
            let length = self.array_copy_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let target = self.binary_relative(args.first(), length, 0, host)?;
            let start = self.binary_relative(args.get(1), length, 0, host)?;
            let end = self.binary_relative(args.get(2), length, length, host)?;
            let count = end.saturating_sub(start).min(length - target);
            let backwards = start < target && target < start + count;
            for next in 0..count {
                let step = if backwards { count - next - 1 } else { next };
                let from = (start + step).to_string();
                let to = (target + step).to_string();
                let item_marker = self.root_marker();
                let item: Result<(), Fault> = (|| {
                    if matches!(self.has_property_value(Value::String(from.clone()), source.clone(), host)?, Value::Bool(true)) {
                        let value = self.array_copy_source_get(&source, &from, host)?;
                        self.push_transient_value(&value)?;
                        if let Some(receiver) = receiver {
                            if !self.reflect_set_key(receiver, PropertyKey::String(to), &value, &source, host)? {
                                return Err(Fault::exception("TypeError", "Array copyWithin cannot write the indexed property."));
                            }
                        } else {
                            // Get returned an owned value; move it into the native
                            // write without charging an unrelated payload copy.
                            self.reject_foreign_window(&source, host)?;
                            let previous = self.strict;
                            self.strict = true;
                            let written = self.write_reference(Reference::Property(source.clone(), to), value, host);
                            self.strict = previous;
                            written?;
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
            Ok(source)
        })();
        self.restore_root_marker(marker);
        result
    }
}
