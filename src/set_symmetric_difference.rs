//! Original symmetric difference using a snapshot and live receiver membership.
//! https://262.ecma-international.org/17.0/index.html#sec-set.prototype.symmetricdifference
use super::{Fault, Host, Kind, Runtime, Value};
#[cfg(test)]
#[path = "set_symmetric_difference_tests.rs"]
mod tests;

impl Runtime {
    pub(super) fn set_symmetric_difference(&mut self, id: usize, other: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let marker = self.inhibit_transient_collection();
        let result = self.set_symmetric_difference_unpublished(id, other, host);
        self.restore_transient_marker(marker);
        result
    }

    fn set_symmetric_difference_unpublished(&mut self, id: usize, other: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let record = self.set_record(other, host)?;
        let mut iterator = self.iterator_from_method(record.object, record.keys, host)?;
        // keys() and the next getter can mutate the receiver before this copy.
        let Value::Object(result) = self.construct_collection(Kind::Set, &[], None, host)? else { unreachable!() };
        let mut next = 0;
        while let Some((order, key, _)) = self.next_collection_entry(id, next)? {
            next = order + 1;
            self.collection_put(result, Kind::Set, &key, &Value::Undefined)?;
        }
        while let Some(key) = self.iterator_next(&mut iterator, host)? {
            let lookup = self.collection_key(&key)?;
            if self.collection(id, Kind::Set)?.lookup.contains_key(&lookup) {
                self.collection_delete(result, Kind::Set, &key)?;
            } else if !self.collection(result, Kind::Set)?.lookup.contains_key(&lookup) {
                self.collection_put(result, Kind::Set, &key, &Value::Undefined)?;
            }
        }
        Ok(Value::Object(result))
    }
}
