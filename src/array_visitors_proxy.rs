//! Original ordinary-Proxy forEach/every/some live property traversal.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.foreach
//! https://262.ecma-international.org/17.0/#sec-array.prototype.every
//! https://262.ecma-international.org/17.0/#sec-array.prototype.some
use super::{Fault, Host, Runtime, Value};
impl Runtime {
    pub(super) fn array_visitors_proxy_receiver(&mut self, id: usize, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let source = Value::Object(id);
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            let length = self.binary_source_length(&source, host)?;
            if length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let callback = args.first().unwrap_or(&Value::Undefined);
            if !matches!(callback, Value::Function(_)) {
                return Err(Fault::exception("TypeError", "Array callback must be callable."));
            }
            let receiver = self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
            self.push_transient_value(&receiver)?;
            for index in 0..length {
                self.step()?;
                let item_marker = self.root_marker();
                let item: Result<Option<Value>, Fault> = (|| {
                    let key = index.to_string();
                    if !matches!(self.has_property_value(Value::String(key.clone()), source.clone(), host)?, Value::Bool(true)) { return Ok(None); }
                    let value = self.read_property(&source, &key, host)?;
                    self.push_transient_value(&value)?;
                    let argument = self.copy_value(&value)?;
                    let output = self.call_value(callback.clone(), &[argument, Value::Number(index as f64), source.clone()], receiver.clone(), host)?;
                    // ToBoolean cannot invoke author conversion hooks.
                    if method == "every" && !output.truthy() { return Ok(Some(Value::Bool(false))); }
                    if method == "some" && output.truthy() { return Ok(Some(Value::Bool(true))); }
                    Ok(None)
                })();
                self.restore_root_marker(item_marker);
                if let Some(answer) = item? { return Ok(answer); }
            }
            Ok(if method == "forEach" { Value::Undefined } else { Value::Bool(method == "every") })
        })();
        self.restore_root_marker(marker);
        result
    }
}
