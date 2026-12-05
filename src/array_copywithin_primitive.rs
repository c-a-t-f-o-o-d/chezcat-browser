//! Original primitive admission for borrowed Array.prototype.copyWithin.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.copywithin
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_copywithin_primitive_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array copyWithin requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array copyWithin receiver.")); };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&Value::Object(id))?;
            for value in args.iter().take(3) { self.push_transient_value(value)?; }
            // The existing Object path captures length once, converts bounds in
            // order and preserves live moves, overlap and throwing writes/deletes.
            self.array_method(id, "copyWithin", args, host)
        })();
        self.restore_root_marker(marker);
        result
    }
}
