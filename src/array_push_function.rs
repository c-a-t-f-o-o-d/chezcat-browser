//! Original Function and ordinary-Proxy admission for borrowed Array.prototype.push.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.push
use super::{Fault, Host, Ordinary, PropertyKey, Runtime, Value};

impl Runtime {
    pub(super) fn array_push_function_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let (source, target) = match this {
            Value::Function(id) => (Value::Function(id), Ordinary::Function(id)),
            Value::Object(id) if self.object(id)?.proxy.is_some() => (Value::Object(id), Ordinary::Object(id)),
            _ => return Err(Fault::new("Invalid checked push receiver.")),
        };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            let length = self.binary_source_length(&source, host)?;
            if args.len() as u64 > 9_007_199_254_740_991u64 - length as u64 {
                return Err(Fault::exception("TypeError", "Array push exceeds the maximum safe length."));
            }
            let new_length = length.checked_add(args.len()).ok_or_else(|| Fault::new("Array push length exceeds addressable storage."))?;
            if new_length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            for (offset, value) in args.iter().enumerate() {
                if !self.reflect_set_key(target, PropertyKey::String((length + offset).to_string()), value, &source, host)? {
                    return Err(Fault::exception("TypeError", "Array push cannot write the indexed property."));
                }
            }
            if !self.reflect_set_key(target, PropertyKey::String("length".into()), &Value::Number(new_length as f64), &source, host)? {
                return Err(Fault::exception("TypeError", "Array push cannot write the length property."));
            }
            Ok(Value::Number(new_length as f64))
        })();
        self.restore_root_marker(marker);
        result
    }
}
