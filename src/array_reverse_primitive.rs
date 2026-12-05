//! Original primitive admission for borrowed Array.prototype.reverse.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.reverse
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_reverse_primitive_receiver(&mut self, this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array reverse requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array reverse receiver.")); };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&Value::Object(id))?;
            // Reuse the existing single length capture, live presence/read order
            // and throwing writes/deletes with this exact wrapper as receiver.
            self.array_method(id, "reverse", &[], host)
        })();
        self.restore_root_marker(marker);
        result
    }
}
