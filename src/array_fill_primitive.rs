//! Original primitive receiver admission for borrowed Array.prototype.fill.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.fill
use super::{Fault, Host, Ordinary, PropertyKey, Runtime, Value};

impl Runtime {
    pub(super) fn array_fill_primitive_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array fill requires a non-null receiver."));
        }
        let Value::Object(id) = self.box_primitive(this)? else { return Err(Fault::new("Invalid boxed Array fill receiver.")); };
        let source = Value::Object(id);
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args.iter().take(3) { self.push_transient_value(value)?; }
            let length = self.array_like_length(id, host)?;
            let start = self.binary_relative(args.get(1), length, 0, host)?;
            let end = self.binary_relative(args.get(2), length, length, host)?;
            let value = args.first().unwrap_or(&Value::Undefined);
            for index in start..end {
                let name = index.to_string();
                // String's immutable virtual own index shadows any prototype
                // setter. Refuse at Set, after both ordered index conversions.
                if self.string_object_index(id, &name).is_some()
                    || !self.reflect_set_key(Ordinary::Object(id), PropertyKey::String(name), value, &source, host)? {
                    return Err(Fault::exception("TypeError", "Array fill cannot write the indexed property."));
                }
            }
            Ok(source)
        })();
        self.restore_root_marker(marker);
        result
    }
}
