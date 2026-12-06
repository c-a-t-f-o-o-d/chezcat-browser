//! Original actual-Array slice species, live sparse copying and checked result writes.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.slice
use super::{Fault, Host, PropertyKey, Runtime, Value};
impl Runtime {
    pub(super) fn array_slice_species_receiver(&mut self, id: usize, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let source = Value::Object(id);
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            let length = self.binary_source_length(&source, host)?;
            let start = self.binary_relative(args.first(), length, 0, host)?;
            let end = self.binary_relative(args.get(1), length, length, host)?;
            let count = end.saturating_sub(start);
            let target = self.array_species_create(&source, count, host)?;
            self.push_transient_value(&target)?;
            for offset in 0..count {
                let item_marker = self.root_marker();
                let copied: Result<(), Fault> = (|| {
                    let key = (start + offset).to_string();
                    if matches!(self.has_property_value(Value::String(key.clone()), source.clone(), host)?, Value::Bool(true)) {
                        let value = self.read_property(&source, &key, host)?;
                        self.push_transient_value(&value)?;
                        self.create_data_property(&target, PropertyKey::String(offset.to_string()), value, host)?;
                    }
                    Ok(())
                })();
                self.restore_root_marker(item_marker);
                copied?;
            }
            if let Value::Object(id) = &target {
                if self.object(*id)?.length.is_some() {
                    self.array_length_throw(*id, count, host)?;
                    return Ok(target);
                }
            }
            let owner = self.ordinary_required(&target)?;
            if !self.reflect_set_key(owner, PropertyKey::String("length".into()), &Value::Number(count as f64), &target, host)? {
                return Err(Fault::exception("TypeError", "Array slice cannot write the result length."));
            }
            Ok(target)
        })();
        self.restore_root_marker(marker);
        result
    }
}
