//! Original Map insertion branches over the existing checked native store.
//! https://262.ecma-international.org/17.0/index.html#sec-map.prototype.getorinsert
//! https://262.ecma-international.org/17.0/index.html#sec-map.prototype.getorinsertcomputed
use super::{Fault, Host, Kind, Runtime, Value};
#[cfg(test)]
#[path = "map_get_or_insert_tests.rs"]
mod tests;

impl Runtime {
    pub(super) fn map_get_or_insert(&mut self, id: usize, key: &Value, input: &Value, computed: bool, host: &mut dyn Host) -> Result<Value, Fault> {
        // The caller has already checked the receiver's native Map slot.
        // Callback validation precedes even an existing-key return.
        if computed && !matches!(input, Value::Function(_)) {
            return Err(Fault::exception("TypeError", "Map getOrInsertComputed callback is not callable."));
        }
        let key = match key {
            Value::Number(n) if *n == 0.0 => Value::Number(0.0),
            _ => self.copy_value(key)?,
        };
        let lookup = self.collection_key(&key)?;
        if let Some(order) = self.collection(id, Kind::Map)?.lookup.get(&lookup).copied() {
            let bytes = self.collection(id, Kind::Map)?.ordered[&order].value.bytes();
            self.work(bytes)?;
            return Ok(self.collection(id, Kind::Map)?.ordered[&order].value.clone());
        }
        let value = if computed {
            let callback = self.copy_value(input)?;
            let argument = self.copy_value(&key)?;
            self.call_value(callback, &[argument], Value::Undefined, host)?
        } else {
            self.copy_value(input)?
        };
        // Recheck the live store after author code. It may have cleared the
        // Map or inserted this key; update that entry without moving its order.
        self.collection_put(id, Kind::Map, &key, &value)?;
        Ok(value)
    }
}
