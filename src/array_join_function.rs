//! Original Function receiver admission for borrowed Array.prototype.join.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.join
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_join_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let Value::Function(function) = this else { return Err(Fault::new("Function Array join requires a function receiver.")); };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&Value::Function(function))?;
            let length = self.binary_source_length(&Value::Function(function), host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let separator = if matches!(args.first(), None | Some(Value::Undefined)) {
                Value::String(",".into())
            } else {
                let value = self.copy_value(&args[0])?;
                Self::array_join_primitive(self.primitive_with_hint(value, true, host)?)?
            };
            let text = self.array_like_join_function(function, length, &separator, host)?;
            self.checked_value(text)
        })();
        self.restore_root_marker(marker);
        result
    }
}
