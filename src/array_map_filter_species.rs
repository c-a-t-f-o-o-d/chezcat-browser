//! Original actual-Array map/filter species creation and own result properties.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.map
//! https://262.ecma-international.org/17.0/#sec-array.prototype.filter
use super::{Fault, Host, PropertyKey, Runtime, Value};
impl Runtime {
    pub(super) fn array_map_filter_species_receiver(&mut self, id: usize, map: bool, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let source = Value::Object(id);
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            let length = self.binary_source_length(&source, host)?;
            let callback = args.first().unwrap_or(&Value::Undefined);
            if !matches!(callback, Value::Function(_)) {
                return Err(Fault::exception("TypeError", "Array callback must be callable."));
            }
            let receiver = self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
            self.push_transient_value(&receiver)?;
            let target = self.array_species_create(&source, if map { length } else { 0 }, host)?;
            self.push_transient_value(&target)?;
            let mut kept = 0usize;
            for index in 0..length {
                self.step()?;
                let item_marker = self.root_marker();
                let item: Result<(), Fault> = (|| {
                    let key = index.to_string();
                    if !matches!(self.has_property_value(Value::String(key.clone()), source.clone(), host)?, Value::Bool(true)) { return Ok(()); }
                    let value = self.read_property(&source, &key, host)?;
                    self.push_transient_value(&value)?;
                    let argument = self.copy_value(&value)?;
                    let output = self.call_value(callback.clone(), &[argument, Value::Number(index as f64), source.clone()], receiver.clone(), host)?;
                    self.push_transient_value(&output)?;
                    if map {
                        self.create_data_property(&target, PropertyKey::String(key), output, host)?;
                    } else if output.truthy() {
                        self.create_data_property(&target, PropertyKey::String(kept.to_string()), value, host)?;
                        kept += 1;
                    }
                    Ok(())
                })();
                self.restore_root_marker(item_marker);
                item?;
            }
            // Species supplies its own initial shape. These algorithms do not
            // Set length on arbitrary custom results after copying.
            Ok(target)
        })();
        self.restore_root_marker(marker);
        result
    }
}
