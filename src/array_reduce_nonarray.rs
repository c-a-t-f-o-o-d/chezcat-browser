//! Original non-Array receivers for borrowed directional reductions.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.reduce
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.reduceright
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_reduce_nonarray_receiver(&mut self, this: Value, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array reduction requires a non-null receiver."));
        }
        let source = if matches!(&this, Value::Function(_) | Value::Object(_) | Value::Host(_)) { this } else { self.box_primitive(this)? };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            let native = matches!(&source, Value::Host(_));
            let length = self.array_copy_source_length(&source, host)?;
            if !native && length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let callback = args.first().unwrap_or(&Value::Undefined);
            if !matches!(callback, Value::Function(_)) {
                return Err(Fault::exception("TypeError", "Array callback must be callable."));
            }
            self.push_transient_value(callback)?;
            // Callable validation requires no seed copy or indexed search.
            // Keep the previous nonnative refusal order, and the same native
            // traversal cap before any accumulator allocation or iteration.
            if native && length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let accumulator_marker = self.root_marker();
            // Presence is distinct from a supplied undefined accumulator.
            let mut accumulator = match args.get(1) {
                Some(value) => Some(self.copy_value(value)?),
                None => None,
            };
            if let Some(value) = &accumulator { self.push_transient_value(value)?; }
            let reverse = method == "reduceRight";
            for next in 0..length {
                self.step()?;
                let index = if reverse { length - 1 - next } else { next };
                let name = index.to_string();
                if !matches!(self.has_property_value(Value::String(name.clone()), source.clone(), host)?, Value::Bool(true)) { continue; }
                let value = self.array_copy_source_get(&source, &name, host)?;
                let updated = if accumulator.is_some() {
                    self.push_transient_value(&value)?;
                    // Native Get and the previous accumulator already own their
                    // payloads. The registered accumulator/item roots remain
                    // live while call_value roots these moved arguments.
                    let previous = if native { accumulator.take().unwrap() } else { self.copy_value(accumulator.as_ref().unwrap())? };
                    let value = if native { value } else { self.copy_value(&value)? };
                    let values = [previous, value, Value::Number(index as f64), source.clone()];
                    self.call_value(callback.clone(), &values, Value::Undefined, host)?
                } else { value };
                // Replace the single accumulator root before the next live Get;
                // old accumulators and item roots do not grow with the range.
                self.restore_root_marker(accumulator_marker);
                self.push_transient_value(&updated)?;
                accumulator = Some(updated);
            }
            accumulator.ok_or_else(|| Fault::exception("TypeError", "Reduction of an empty source requires an initial value."))
        })();
        self.restore_root_marker(marker);
        result
    }
}
