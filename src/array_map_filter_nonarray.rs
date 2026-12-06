//! Original non-Array receivers for borrowed map and filter.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.map
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.filter
use super::{Fault, Host, PropertyKey, Runtime, Value};

impl Runtime {
    pub(super) fn array_map_filter_nonarray_receiver(&mut self, this: Value, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array map/filter requires a non-null receiver."));
        }
        let source = if matches!(&this, Value::Function(_) | Value::Host(_)) { this } else { self.box_primitive(this)? };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            let native = matches!(&source, Value::Host(_));
            let length = self.array_copy_source_length(&source, host)?;
            if !native && length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let callback = args.first().unwrap_or(&Value::Undefined);
            if !matches!(callback, Value::Function(_)) {
                return Err(Fault::exception("TypeError", "Array callback must be callable."));
            }
            self.push_transient_value(callback)?;
            // Non-Arrays use ArrayCreate without observing constructor/species.
            let map = method == "map";
            if native && map && length > u32::MAX as usize {
                return Err(Fault::exception("RangeError", "Invalid Array map length."));
            }
            if native && length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let output = Value::Object(self.new_object(Some(if map { length } else { 0 }))?);
            self.push_transient_value(&output)?;
            let this_arg = args.get(1).unwrap_or(&Value::Undefined);
            self.push_transient_value(this_arg)?;
            // Native callbacks copy their receiver only when actually invoked;
            // keep the existing Function/primitive copy contract unchanged.
            let receiver = if native { None } else { Some(self.copy_value(this_arg)?) };
            let mut kept = 0;
            for index in 0..length {
                self.step()?;
                let name = index.to_string();
                if !matches!(self.has_property_value(Value::String(name.clone()), source.clone(), host)?, Value::Bool(true)) { continue; }
                let value = self.array_copy_source_get(&source, &name, host)?;
                // Retain the original filter value across callback mutation and
                // property creation, without accumulating roots per iteration.
                let item_marker = self.root_marker();
                let item: Result<(), Fault> = (|| {
                    self.push_transient_value(&value)?;
                    let mut retained = Some(value);
                    let argument = if native { retained.take().unwrap() } else { self.copy_value(retained.as_ref().unwrap())? };
                    let values = [argument, Value::Number(index as f64), source.clone()];
                    let receiver = if let Some(receiver) = &receiver { receiver.clone() } else { self.copy_value(this_arg)? };
                    let mapped = self.call_value(callback.clone(), &values, receiver, host)?;
                    if map {
                        self.create_data_property(&output, PropertyKey::String(name), mapped, host)?;
                    } else if mapped.truthy() {
                        // The predicate may have changed the source. Filter
                        // retains its original Get value, not a second read.
                        let value = if let Some(value) = retained { value } else { let [value, _, _] = values; value };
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
