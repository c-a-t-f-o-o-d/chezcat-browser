//! Original primitive admission for borrowed Array predicate searches.
//! https://262.ecma-international.org/17.0/index.html#sec-findviapredicate
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_find_primitive_receiver(&mut self, this: Value, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array predicate search requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array predicate search receiver.")); };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&Value::Object(id))?;
            // Existing search traversal visits holes with Get, captures length,
            // and returns the matched value/index according to this method.
            self.array_method(id, method, args, host)
        })();
        self.restore_root_marker(marker);
        result
    }
}
