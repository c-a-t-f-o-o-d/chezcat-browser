//! Original primitive receiver admission for borrowed Array.prototype.forEach.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.foreach
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_for_each_primitive_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array.prototype.forEach requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array forEach receiver.")); };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&Value::Object(id))?;
            // The existing traversal captures length before callback validation,
            // and supplies this exact wrapper as every callback's source.
            self.array_method(id, "forEach", args, host)
        })();
        self.restore_root_marker(marker);
        result
    }
}
