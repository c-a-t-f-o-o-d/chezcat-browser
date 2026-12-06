//! Original Function and checked native receiver admission for borrowed Array.prototype.join.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.join
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_join_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if !matches!(this, Value::Function(_) | Value::Host(_)) {
            return Err(Fault::new("Array join requires a Function or native receiver."));
        }
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&this)?;
            let length = self.array_copy_source_length(&this, host)?;
            if matches!(this, Value::Function(_)) && length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let separator = if matches!(args.first(), None | Some(Value::Undefined)) {
                Value::String(",".into())
            } else {
                let value = self.copy_value(&args[0])?;
                Self::array_join_primitive(self.primitive_with_hint(value, true, host)?)?
            };
            if matches!(this, Value::Host(_)) && length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let text = match this {
                Value::Function(function) => self.array_like_join_function(function, length, &separator, host)?,
                Value::Host(handle) => self.array_like_join_host(handle, length, &separator, host)?,
                _ => unreachable!(),
            };
            self.checked_value(text)
        })();
        self.restore_root_marker(marker);
        result
    }
}
