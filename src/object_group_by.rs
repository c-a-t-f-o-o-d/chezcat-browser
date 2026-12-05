//! Original property- and identity-key grouping over existing checked stores.
//! https://262.ecma-international.org/17.0/index.html#sec-object.groupby
//! https://262.ecma-international.org/17.0/index.html#sec-map.groupby
use super::{Fault, Host, PropertyKey, Runtime, Value};
use super::collections::{Kind, Op};
#[cfg(test)]
#[path = "object_group_by_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "map_group_by_tests.rs"]
mod map_tests;

impl Runtime {
    pub(super) fn object_group_by(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.group_by_values(args, false, host)
    }

    pub(super) fn map_group_by(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.group_by_values(args, true, host)
    }

    fn group_by_values(&mut self, args: &[Value], collection: bool, host: &mut dyn Host) -> Result<Value, Fault> {
        // The staging object, arrays and current iterator remain unpublished
        // across author callbacks; keep their identities alive until return.
        let marker = self.inhibit_transient_collection();
        let result = self.group_by_unpublished(args, collection, host);
        self.restore_transient_marker(marker);
        result
    }

    fn group_by_unpublished(&mut self, args: &[Value], collection: bool, host: &mut dyn Host) -> Result<Value, Fault> {
        let label = if collection { "Map.groupBy" } else { "Object.groupBy" };
        let items = args.first().unwrap_or(&Value::Undefined);
        Self::require_property_receiver(items)?;
        let callback = args.get(1).unwrap_or(&Value::Undefined);
        if !matches!(callback, Value::Function(_)) {
            return Err(Fault::exception("TypeError", format!("{label} callback is not callable.")));
        }
        let method = self.iterator_method(items, host)?.ok_or_else(|| Fault::exception("TypeError", format!("{label} input is not iterable.")))?;
        let source = self.copy_value(items)?;
        let mut iterator = self.iterator_from_method(source, method, host)?;
        // Internal, inaccessible own-data buckets implement the keyed group
        // list without an unaccounted second backing store. No constructor,
        // species, inherited setter or other author hook runs on these writes.
        let groups = if collection {
            // Construct the genuine intrinsic empty Map. An absent iterable
            // does not read an author-overridden prototype adder.
            let Value::Object(id) = self.construct_collection(Kind::Map, &[], None, host)? else { unreachable!() };
            id
        } else {
            let id = self.new_object(None)?;
            self.objects[id].prototype = None;
            id
        };
        let mut index = 0u64;
        loop {
            if index >= (1u64 << 53) - 1 {
                return self.iterator_close(&mut iterator, Err(Fault::exception("TypeError", format!("{label} index exceeds the Number range."))), host);
            }
            let Some(value) = self.iterator_next(&mut iterator, host)? else { return Ok(Value::Object(groups)); };
            let grouped = (|| {
                let argument = self.copy_value(&value)?;
                let callback = self.copy_value(callback)?;
                let key = self.call_value(callback, &[argument, Value::Number(index as f64)], Value::Undefined, host)?;
                let bucket = self.group_by_bucket(groups, key, collection, host)?;
                let length = self.object(bucket)?.length.ok_or_else(|| Fault::new("GroupBy internal bucket has no length."))?;
                self.create_data_property(&Value::Object(bucket), PropertyKey::String(length.to_string()), value, host)
            })();
            if let Err(error) = grouped { return self.iterator_close(&mut iterator, Err(error), host); }
            index += 1;
        }
    }

    fn group_by_bucket(&mut self, groups: usize, key: Value, collection: bool, host: &mut dyn Host) -> Result<usize, Fault> {
        if collection {
            // Native lookup/storage canonicalizes NaN and zero and preserves
            // other key identities. No ToPrimitive or prototype method lookup.
            let lookup = self.copy_value(&key)?;
            match self.collection_builtin(Op::Method(Kind::Map, "get"), &[lookup], Value::Object(groups), host)? {
                Value::Object(bucket) => return Ok(bucket),
                Value::Undefined => {},
                _ => return Err(Fault::new("Map.groupBy internal bucket is not an array.")),
            }
            let bucket = self.new_object(Some(0))?;
            self.collection_builtin(Op::Method(Kind::Map, "set"), &[key, Value::Object(bucket)], Value::Object(groups), host)?;
            return Ok(bucket);
        }
        let key = self.property_key(key, host)?;
        self.work(match &key { PropertyKey::String(s) => s.len(), PropertyKey::StringUnits(u) => u.len().saturating_mul(2), PropertyKey::Symbol(_) => std::mem::size_of::<usize>() })?;
        if let Some(property) = self.stored_descriptor_property(groups, &key) {
            let Value::Object(bucket) = property.value.as_value()? else { return Err(Fault::new("Object.groupBy internal bucket is not an array.")); };
            return Ok(*bucket);
        }
        let bucket = self.new_object(Some(0))?;
        self.create_data_property(&Value::Object(groups), key, Value::Object(bucket), host)?;
        Ok(bucket)
    }
}
