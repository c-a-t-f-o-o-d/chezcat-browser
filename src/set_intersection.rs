//! Original size-directed Set intersection using checked live native stores.
//! https://262.ecma-international.org/17.0/index.html#sec-set.prototype.intersection
use super::{Fault, Host, Kind, Runtime, Value};
#[cfg(test)]
#[path = "set_intersection_tests.rs"]
mod tests;

impl Runtime {
    pub(super) fn set_intersection(&mut self, id: usize, other: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let marker = self.inhibit_transient_collection();
        let result = self.set_intersection_unpublished(id, other, host);
        self.restore_transient_marker(marker);
        result
    }

    fn set_intersection_unpublished(&mut self, id: usize, other: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let record = self.set_record(other, host)?;
        let small = self.collection(id, Kind::Set)?.ordered.len() as f64 <= record.size;
        let Value::Object(result) = self.construct_collection(Kind::Set, &[], None, host)? else { unreachable!() };
        if small {
            let mut next = 0;
            while let Some((order, key, _)) = self.next_collection_entry(id, next)? {
                next = order + 1;
                let has = self.copy_value(&record.has)?;
                let object = self.copy_value(&record.object)?;
                let argument = self.copy_value(&key)?;
                if self.call_value(has, &[argument], object, host)?.truthy() {
                    self.set_result_insert(result, &key)?;
                }
            }
        } else {
            let mut iterator = self.iterator_from_method(record.object, record.keys, host)?;
            while let Some(key) = self.iterator_next(&mut iterator, host)? {
                let lookup = self.collection_key(&key)?;
                if self.collection(id, Kind::Set)?.lookup.contains_key(&lookup) {
                    self.set_result_insert(result, &key)?;
                }
            }
        }
        Ok(Value::Object(result))
    }

    fn set_result_insert(&mut self, result: usize, key: &Value) -> Result<(), Fault> {
        let lookup = self.collection_key(key)?;
        if !self.collection(result, Kind::Set)?.lookup.contains_key(&lookup) {
            self.collection_put(result, Kind::Set, key, &Value::Undefined)?;
        }
        Ok(())
    }
}
