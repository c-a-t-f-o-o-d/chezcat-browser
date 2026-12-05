//! Original Set predicates with live traversal and protocol-aware early close.
//! https://262.ecma-international.org/17.0/index.html#sec-set.prototype.isdisjointfrom
//! https://262.ecma-international.org/17.0/index.html#sec-set.prototype.issubsetof
//! https://262.ecma-international.org/17.0/index.html#sec-set.prototype.issupersetof
use super::{Fault, Host, Kind, Runtime, Value};
#[cfg(test)]
#[path = "set_predicates_tests.rs"]
mod tests;

impl Runtime {
    pub(super) fn set_predicate(&mut self, id: usize, other: &Value, method: &str, host: &mut dyn Host) -> Result<Value, Fault> {
        let marker = self.inhibit_transient_collection();
        let result = self.set_predicate_unpublished(id, other, method, host);
        self.restore_transient_marker(marker);
        result
    }

    fn set_predicate_unpublished(&mut self, id: usize, other: &Value, method: &str, host: &mut dyn Host) -> Result<Value, Fault> {
        let record = self.set_record(other, host)?;
        let size = self.collection(id, Kind::Set)?.ordered.len() as f64;
        let disjoint = method == "isDisjointFrom";
        let subset = method == "isSubsetOf";
        if (subset && size > record.size) || (!disjoint && !subset && size < record.size) {
            return Ok(Value::Bool(false));
        }
        if subset || (disjoint && size <= record.size) {
            let mut next = 0;
            while let Some((order, key, _)) = self.next_collection_entry(id, next)? {
                next = order + 1;
                let has = self.copy_value(&record.has)?;
                let object = self.copy_value(&record.object)?;
                let argument = self.copy_value(&key)?;
                if self.call_value(has, &[argument], object, host)?.truthy() == disjoint {
                    return Ok(Value::Bool(false));
                }
            }
        } else {
            let mut iterator = self.iterator_from_method(record.object, record.keys, host)?;
            while let Some(key) = self.iterator_next(&mut iterator, host)? {
                let lookup = self.collection_key(&key)?;
                if self.collection(id, Kind::Set)?.lookup.contains_key(&lookup) == disjoint {
                    return self.iterator_close(&mut iterator, Ok(Value::Bool(false)), host);
                }
            }
        }
        Ok(Value::Bool(true))
    }
}
