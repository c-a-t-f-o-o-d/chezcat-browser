//! Original Set union over the existing checked collection and iterator paths.
//! https://262.ecma-international.org/17.0/index.html#sec-getsetrecord
//! https://262.ecma-international.org/17.0/index.html#sec-set.prototype.union
use super::{Fault, Host, Kind, Runtime, Value};
#[cfg(test)]
#[path = "set_union_tests.rs"]
mod tests;

pub(super) struct SetRecord {
    pub(super) object: Value,
    pub(super) size: f64,
    pub(super) has: Value,
    pub(super) keys: Value,
}

impl Runtime {
    pub(super) fn set_union(&mut self, id: usize, other: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let marker = self.inhibit_transient_collection();
        let result = self.set_union_unpublished(id, other, host);
        self.restore_transient_marker(marker);
        result
    }

    pub(super) fn set_record(&mut self, other: &Value, host: &mut dyn Host) -> Result<SetRecord, Fault> {
        // Receiver brand was checked by the dispatcher before these reads.
        if !matches!(other, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "Set-like input must be an object."));
        }
        let raw = self.read_property(other, "size", host)?;
        let size = self.primitive_with_hint(raw, false, host)?.script_number()?;
        if size.is_nan() { return Err(Fault::exception("TypeError", "Set-like input size is NaN.")); }
        let size = size.trunc();
        if size < 0.0 { return Err(Fault::exception("RangeError", "Set-like input size is negative.")); }
        let has = self.read_property(other, "has", host)?;
        if !matches!(has, Value::Function(_)) { return Err(Fault::exception("TypeError", "Set-like input has is not callable.")); }
        let keys = self.read_property(other, "keys", host)?;
        if !matches!(keys, Value::Function(_)) { return Err(Fault::exception("TypeError", "Set-like input keys is not callable.")); }
        Ok(SetRecord { object: self.copy_value(other)?, size, has, keys })
    }

    fn set_union_unpublished(&mut self, id: usize, other: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let record = self.set_record(other, host)?;
        // Union validates has and size, but uses only the keys iterator.
        let mut iterator = self.iterator_from_method(record.object, record.keys, host)?;
        // keys() and its iterator's next getter can mutate the receiver. Copy
        // only after acquisition; later next() calls do not alter this copy.
        let Value::Object(result) = self.construct_collection(Kind::Set, &[], None, host)? else { unreachable!() };
        let mut next = 0;
        while let Some((order, key, _)) = self.next_collection_entry(id, next)? {
            next = order + 1;
            self.collection_put(result, Kind::Set, &key, &Value::Undefined)?;
        }
        while let Some(key) = self.iterator_next(&mut iterator, host)? {
            let lookup = self.collection_key(&key)?;
            if !self.collection(result, Kind::Set)?.lookup.contains_key(&lookup) {
                self.collection_put(result, Kind::Set, &key, &Value::Undefined)?;
            }
        }
        Ok(Value::Object(result))
    }
}
