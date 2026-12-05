//! Original primitive admission for borrowed Array.prototype.sort.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.sort
use super::{Fault, Host, Ordinary, Runtime, Value};

impl Runtime {
    pub(super) fn array_sort_primitive_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let comparator = args.first().filter(|value| !matches!(value, Value::Undefined));
        if comparator.is_some_and(|value| !matches!(value, Value::Function(_))) {
            return Err(Fault::exception("TypeError", "Array sort comparator must be callable."));
        }
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array sort requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array sort receiver.")); };
        let source = Value::Object(id);
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            if let Some(comparator) = comparator { self.push_transient_value(comparator)?; }
            let length = self.binary_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            self.work(length.saturating_mul(std::mem::size_of::<Value>()))?;
            let mut values = Vec::new();
            values.try_reserve_exact(length).map_err(|_| Fault::new("Array sort workspace allocation failed."))?;
            for index in 0..length {
                let key = index.to_string();
                if matches!(self.has_property_value(Value::String(key.clone()), source.clone(), host)?, Value::Bool(true)) {
                    let value = self.read_property(&source, &key, host)?;
                    self.work(8usize.saturating_add(value.bytes()))?;
                    self.push_transient_value(&value)?;
                    values.push(value);
                }
            }
            self.sort_native_values(&mut values, comparator, false, host)?;
            let count = values.len();
            for (index, value) in values.into_iter().enumerate() {
                let previous_strict = self.strict;
                self.strict = true;
                let updated = self.assign_ordinary_property(Ordinary::Object(id), index.to_string(), value, host);
                self.strict = previous_strict;
                updated?;
            }
            for index in count..length {
                if self.string_object_index(id, &index.to_string()).is_some() {
                    return Err(Fault::exception("TypeError", "Array sort cannot delete a String index."));
                }
                self.array_delete_index(id, index, host)?;
            }
            // sort never assigns length, even when it is non-writable.
            Ok(source)
        })();
        self.restore_root_marker(marker);
        result
    }
}
