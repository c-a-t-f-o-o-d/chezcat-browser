//! Original non-Array receiver admission for borrowed Array.prototype.concat.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.concat
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_concat_nonarray_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array concat requires a non-null receiver."));
        }
        let source = if matches!(&this, Value::Object(_) | Value::Function(_)) { this } else { self.box_primitive(this)? };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            // A Function or primitive box is not an Array. No constructor or
            // species lookup is performed before creating this callee Array.
            let output = self.new_object(Some(0))?;
            let array = Value::Object(output);
            self.push_transient_value(&array)?;
            let key = self.symbol_is_concat_spreadable.ok_or_else(|| Fault::new("Concat spreadability key is unavailable."))?;
            let mut at = 0usize;
            for item in std::iter::once(&source).chain(args) {
                let spread = if matches!(item, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
                    let flag = self.get_symbol_property(item.clone(), key, host)?;
                    if matches!(flag, Value::Undefined) { self.proxy_checked_is_array(item)? } else { flag.truthy() }
                } else { false };
                if spread {
                    let length = self.binary_source_length(item, host)?;
                    if length as u64 > 9_007_199_254_740_991u64 - at as u64 {
                        return Err(Fault::exception("TypeError", "Array concat exceeds the maximum safe length."));
                    }
                    let end = at.checked_add(length).ok_or_else(|| Fault::new("Array concat length exceeds addressable storage."))?;
                    if end > self.limits.heap.array_length {
                        return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
                    }
                    for index in 0..length {
                        let item_marker = self.root_marker();
                        let copied: Result<(), Fault> = (|| {
                            let property = index.to_string();
                            if matches!(self.has_property_value(Value::String(property.clone()), item.clone(), host)?, Value::Bool(true)) {
                                let value = self.read_property(item, &property, host)?;
                                self.push_transient_value(&value)?;
                                self.set_property(output, (at + index).to_string(), value)?;
                            }
                            Ok(())
                        })();
                        self.restore_root_marker(item_marker);
                        copied?;
                    }
                    at = end;
                } else {
                    if at as u64 >= 9_007_199_254_740_991u64 {
                        return Err(Fault::exception("TypeError", "Array concat exceeds the maximum safe length."));
                    }
                    if at >= self.limits.heap.array_length {
                        return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
                    }
                    let value = self.copy_value(item)?;
                    self.set_property(output, at.to_string(), value)?;
                    at += 1;
                }
            }
            self.set_array_length(output, at)?;
            Ok(array)
        })();
        self.restore_root_marker(marker);
        result
    }
}
