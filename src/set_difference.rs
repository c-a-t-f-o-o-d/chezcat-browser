//! Original Set difference over a private checked receiver snapshot.
//! https://262.ecma-international.org/17.0/index.html#sec-set.prototype.difference
use super::{Fault, Host, Kind, Runtime, Value};
#[cfg(test)]
#[path = "set_difference_tests.rs"]
mod tests;

impl Runtime {
    pub(super) fn set_difference(&mut self, id: usize, other: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let marker = self.inhibit_transient_collection();
        let result = self.set_difference_unpublished(id, other, host);
        self.restore_transient_marker(marker);
        result
    }

    fn set_difference_unpublished(&mut self, id: usize, other: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let record = self.set_record(other, host)?;
        let small = self.collection(id, Kind::Set)?.ordered.len() as f64 <= record.size;
        let Value::Object(result) = self.construct_collection(Kind::Set, &[], None, host)? else { unreachable!() };
        // Unlike union, copy before keys() or the iterator's next getter runs.
        let mut next = 0;
        while let Some((order, key, _)) = self.next_collection_entry(id, next)? {
            next = order + 1;
            self.collection_put(result, Kind::Set, &key, &Value::Undefined)?;
        }
        if small {
            // Author callbacks can mutate the receiver, but cannot reach this
            // unpublished snapshot. Visit each original snapshot key once.
            let mut next = 0;
            while let Some((order, key, _)) = self.next_collection_entry(result, next)? {
                next = order + 1;
                let has = self.copy_value(&record.has)?;
                let object = self.copy_value(&record.object)?;
                let argument = self.copy_value(&key)?;
                if self.call_value(has, &[argument], object, host)?.truthy() {
                    self.collection_delete(result, Kind::Set, &key)?;
                }
            }
        } else {
            let mut iterator = self.iterator_from_method(record.object, record.keys, host)?;
            while let Some(key) = self.iterator_next(&mut iterator, host)? {
                self.collection_delete(result, Kind::Set, &key)?;
            }
        }
        Ok(Value::Object(result))
    }
}
