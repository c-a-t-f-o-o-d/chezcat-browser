//! Original primitive admission for borrowed Array.prototype.some.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.some
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_some_primitive_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array.prototype.some requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array some receiver.")); };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&Value::Object(id))?;
            // Keep one wrapper alive across length getters and callbacks;
            // the existing traversal supplies it as the third argument.
            self.array_method(id, "some", args, host)
        })();
        self.restore_root_marker(marker);
        result
    }
}
