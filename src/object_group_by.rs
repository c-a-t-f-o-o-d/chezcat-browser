//! Original property-key grouping using the existing iterator and own-data paths.
//! https://262.ecma-international.org/17.0/index.html#sec-object.groupby
use super::{Fault, Host, PropertyKey, Runtime, Value};
#[cfg(test)]
#[path = "object_group_by_tests.rs"]
mod tests;

impl Runtime {
    pub(super) fn object_group_by(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        // The staging object, arrays and current iterator remain unpublished
        // across author callbacks; keep their identities alive until return.
        let marker = self.inhibit_transient_collection();
        let result = self.object_group_by_unpublished(args, host);
        self.restore_transient_marker(marker);
        result
    }

    fn object_group_by_unpublished(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let items = args.first().unwrap_or(&Value::Undefined);
        Self::require_property_receiver(items)?;
        let callback = args.get(1).unwrap_or(&Value::Undefined);
        if !matches!(callback, Value::Function(_)) {
            return Err(Fault::exception("TypeError", "Object.groupBy callback is not callable."));
        }
        let method = self.iterator_method(items, host)?.ok_or_else(|| Fault::exception("TypeError", "Object.groupBy input is not iterable."))?;
        let source = self.copy_value(items)?;
        let mut iterator = self.iterator_from_method(source, method, host)?;
        // Internal, inaccessible own-data buckets implement the keyed group
        // list without an unaccounted second backing store. No constructor,
        // species, inherited setter or other author hook runs on these writes.
        let groups = self.new_object(None)?;
        self.objects[groups].prototype = None;
        let mut index = 0u64;
        loop {
            if index >= (1u64 << 53) - 1 {
                return self.iterator_close(&mut iterator, Err(Fault::exception("TypeError", "Object.groupBy index exceeds the Number range.")), host);
            }
            let Some(value) = self.iterator_next(&mut iterator, host)? else { return Ok(Value::Object(groups)); };
            let grouped = (|| {
                let argument = self.copy_value(&value)?;
                let callback = self.copy_value(callback)?;
                let key = self.call_value(callback, &[argument, Value::Number(index as f64)], Value::Undefined, host)?;
                let key = self.property_key(key, host)?;
                self.work(match &key { PropertyKey::String(s) => s.len(), PropertyKey::StringUnits(u) => u.len().saturating_mul(2), PropertyKey::Symbol(_) => std::mem::size_of::<usize>() })?;
                let bucket = if let Some(property) = self.stored_descriptor_property(groups, &key) {
                    let Value::Object(bucket) = property.value.as_value()? else { return Err(Fault::new("Object.groupBy internal bucket is not an array.")); };
                    *bucket
                } else {
                    let bucket = self.new_object(Some(0))?;
                    self.create_data_property(&Value::Object(groups), key, Value::Object(bucket), host)?;
                    bucket
                };
                let length = self.object(bucket)?.length.ok_or_else(|| Fault::new("Object.groupBy internal bucket has no length."))?;
                self.create_data_property(&Value::Object(bucket), PropertyKey::String(length.to_string()), value, host)
            })();
            if let Err(error) = grouped { return self.iterator_close(&mut iterator, Err(error), host); }
            index += 1;
        }
    }
}
