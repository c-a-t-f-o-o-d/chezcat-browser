//! Original non-Array receivers for borrowed map and filter.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.map
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.filter
use super::{Fault, Host, PropertyKey, Runtime, Value};

impl Runtime {
    pub(super) fn array_map_filter_nonarray_receiver(&mut self, this: Value, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array map/filter requires a non-null receiver."));
        }
        let source = if matches!(&this, Value::Function(_)) { this } else { self.box_primitive(this)? };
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
            // Non-Arrays use ArrayCreate without observing constructor/species.
            let map = method == "map";
            let output = Value::Object(self.new_object(Some(if map { length } else { 0 }))?);
            self.push_transient_value(&output)?;
            let receiver = self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
            self.push_transient_value(&receiver)?;
            let mut kept = 0;
            for index in 0..length {
                self.step()?;
                let name = index.to_string();
                if !matches!(self.has_property_value(Value::String(name.clone()), source.clone(), host)?, Value::Bool(true)) { continue; }
                let value = self.read_property(&source, &name, host)?;
                // Retain the original filter value across callback mutation and
                // property creation, without accumulating roots per iteration.
                let item_marker = self.root_marker();
                let item: Result<(), Fault> = (|| {
                    self.push_transient_value(&value)?;
                    let values = [self.copy_value(&value)?, Value::Number(index as f64), source.clone()];
                    let mapped = self.call_value(callback.clone(), &values, receiver.clone(), host)?;
                    if map {
                        self.create_data_property(&output, PropertyKey::String(name), mapped, host)?;
                    } else if mapped.truthy() {
                        self.create_data_property(&output, PropertyKey::String(kept.to_string()), value, host)?;
                        kept += 1;
                    }
                    Ok(())
                })();
                self.restore_root_marker(item_marker);
                item?;
            }
            Ok(output)
        })();
        self.restore_root_marker(marker);
        result
    }
}
