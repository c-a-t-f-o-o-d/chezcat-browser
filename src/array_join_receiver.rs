//! Original primitive receiver admission for borrowed Array.prototype.join.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.join
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_join_primitive_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array.prototype.join requires a non-null receiver."));
        }
        let receiver = self.box_primitive(this)?;
        let Value::Object(id) = receiver else { return Err(Fault::new("Invalid boxed Array join receiver.")); };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&Value::Object(id))?;
            // The existing algorithm captures length, converts the separator,
            // then reads live indexed values into checked exact string output.
            self.array_method(id, "join", args, host)
        })();
        self.restore_root_marker(marker);
        result
    }
}
