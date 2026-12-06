//! Original native, actual-Function and ordinary-Proxy admission for borrowed Array.prototype.sort.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.sort
use super::{Fault, Host, Ordinary, PropertyKey, Reference, Runtime, Value};

impl Runtime {
    pub(super) fn array_sort_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let comparator = args.first().filter(|value| !matches!(value, Value::Undefined));
        if comparator.is_some_and(|value| !matches!(value, Value::Function(_))) {
            return Err(Fault::exception("TypeError", "Array sort comparator must be callable."));
        }
        let (source, target) = match this {
            Value::Function(id) => (Value::Function(id), Some(Ordinary::Function(id))),
            Value::Object(id) => (Value::Object(id), Some(Ordinary::Object(id))),
            Value::Host(id) => (Value::Host(id), None),
            _ => return Err(Fault::new("Invalid checked sort receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            if let Some(comparator) = comparator { self.push_transient_value(comparator)?; }
            let length = self.array_copy_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            self.work(length.saturating_mul(std::mem::size_of::<Value>()))?;
            let mut values = Vec::new();
            values.try_reserve_exact(length).map_err(|_| Fault::new("Array sort workspace allocation failed."))?;
            for index in 0..length {
                let key = index.to_string();
                if matches!(self.has_property_value(Value::String(key.clone()), source.clone(), host)?, Value::Bool(true)) {
                    let value = self.array_copy_source_get(&source, &key, host)?;
                    self.work(8usize.saturating_add(value.bytes()))?;
                    self.push_transient_value(&value)?;
                    values.push(value);
                }
            }
            self.sort_native_values(&mut values, comparator, false, host)?;
            let count = values.len();
            for (index, value) in values.into_iter().enumerate() {
                if let Some(target) = target {
                    if !self.reflect_set_key(target, PropertyKey::String(index.to_string()), &value, &source, host)? {
                        return Err(Fault::exception("TypeError", "Array sort cannot write the indexed property."));
                    }
                } else {
                    // Native Window ordinary writes also revalidate after a
                    // comparator or an earlier indexed setter changes authority.
                    self.reject_foreign_window(&source, host)?;
                    let previous = self.strict;
                    self.strict = true;
                    let written = self.write_reference(Reference::Property(source.clone(), index.to_string()), value, host);
                    self.strict = previous;
                    written?;
                }
            }
            for index in count..length {
                if matches!(&source, Value::Host(_)) { self.reject_foreign_window(&source, host)?; }
                self.delete_reference_with_strict(Reference::Property(source.clone(), index.to_string()), host, true)?;
            }
            // sort never assigns length, even when it is non-writable.
            Ok(source)
        })();
        self.restore_root_marker(marker);
        result
    }
}
