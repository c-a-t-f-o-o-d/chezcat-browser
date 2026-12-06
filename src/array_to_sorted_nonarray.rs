//! Original Function, primitive and ordinary-Proxy admission for borrowed Array.prototype.toSorted.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.tosorted
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_to_sorted_nonarray_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let comparator = args.first().filter(|value| !matches!(value, Value::Undefined));
        if comparator.is_some_and(|value| !matches!(value, Value::Function(_))) {
            return Err(Fault::exception("TypeError", "Array toSorted comparator must be callable."));
        }
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array toSorted requires a non-null receiver."));
        }
        let source = if matches!(&this, Value::Function(_) | Value::Object(_) | Value::Host(_)) { this } else { self.box_primitive(this)? };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            if let Some(comparator) = comparator { self.push_transient_value(comparator)?; }
            let length = self.array_copy_source_length(&source, host)?;
            if length > u32::MAX as usize {
                return Err(Fault::exception("RangeError", "Invalid Array copy length."));
            }
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            // Allocate the callee Array before indexed reads. Its dense own
            // values also retain every collected object during comparisons.
            let output = self.new_object(Some(length))?;
            let array = Value::Object(output);
            self.push_transient_value(&array)?;
            self.work(length.saturating_mul(std::mem::size_of::<Value>()))?;
            let mut values = Vec::new();
            values.try_reserve_exact(length).map_err(|_| Fault::new("Array toSorted workspace allocation failed."))?;
            for index in 0..length {
                let value = self.array_copy_source_get(&source, &index.to_string(), host)?;
                self.work(8usize.saturating_add(value.bytes()))?;
                let stored = self.copy_value(&value)?;
                self.set_property(output, index.to_string(), stored)?;
                values.push(value);
            }
            self.sort_native_values(&mut values, comparator, false, host)?;
            for (index, value) in values.into_iter().enumerate() {
                self.set_property(output, index.to_string(), value)?;
            }
            Ok(array)
        })();
        self.restore_root_marker(marker);
        result
    }
}
