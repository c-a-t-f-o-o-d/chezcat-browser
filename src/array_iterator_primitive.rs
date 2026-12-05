//! Original primitive admission for borrowed Array iterator factories.
//! https://262.ecma-international.org/17.0/index.html#sec-createarrayiterator
use super::{collections::{Family, Mode}, Fault, Runtime, Value};

impl Runtime {
    pub(super) fn array_iterator_primitive_receiver(&mut self, this: Value, mode: Mode) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array iterator factories require a non-null receiver."));
        }
        let Value::Object(source) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array iterator receiver.")); };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&Value::Object(source))?;
            // Creation does not read length or indices. The iterator's existing
            // ordinary-source edge retains this exact box for every live next.
            self.new_native_iterator(source, Family::Array, mode).map(Value::Object)
        })();
        self.restore_root_marker(marker);
        result
    }
}
