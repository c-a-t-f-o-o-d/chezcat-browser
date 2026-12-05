//! Original generic receiver dispatch for Array.prototype.toString.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.tostring
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_to_string(&mut self, this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array.prototype.toString requires a non-null receiver."));
        }
        let receiver = match this {
            Value::Object(_) | Value::Function(_) | Value::Host(_) => this,
            primitive => self.box_primitive(primitive)?,
        };
        // A newly boxed receiver has no script binding yet. Retain its exact
        // identity across the join getter, the call, and the tag fallback.
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&receiver)?;
            if let Value::Host(handle) = &receiver { self.validate_native_access(*handle, host)?; }
            let join = self.read_property(&receiver, "join", host)?;
            if matches!(join, Value::Function(_)) {
                self.call_value(join, &[], receiver, host)
            } else {
                self.object_method("toString", receiver, &[], host)
            }
        })();
        self.restore_root_marker(marker);
        result
    }
}
