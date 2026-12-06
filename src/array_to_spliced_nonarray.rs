//! Original Function, primitive and ordinary-Proxy admission for borrowed Array.prototype.toSpliced.
//! https://262.ecma-international.org/17.0/#sec-array.prototype.tospliced
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_to_spliced_nonarray_receiver(&mut self, this: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array toSpliced requires a non-null receiver."));
        }
        let source = if matches!(&this, Value::Function(_) | Value::Object(_) | Value::Host(_)) { this } else { self.box_primitive(this)? };
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            for value in args { self.push_transient_value(value)?; }
            let length = self.array_copy_source_length(&source, host)?;
            let start = self.binary_relative(args.first(), length, 0, host)?;
            let skip = if args.is_empty() { 0 } else if args.len() == 1 { length - start } else {
                self.binary_integer(args.get(1), 0.0, host)?.max(0.0).min((length - start) as f64) as usize
            };
            let items = args.get(2..).unwrap_or(&[]);
            let retained = length - skip;
            if items.len() as u64 > 9_007_199_254_740_991u64 - retained as u64 {
                return Err(Fault::exception("TypeError", "Array toSpliced exceeds the maximum safe length."));
            }
            let new_length = retained.checked_add(items.len()).ok_or_else(|| Fault::new("Array toSpliced length exceeds addressable storage."))?;
            if new_length > u32::MAX as usize {
                return Err(Fault::exception("RangeError", "Invalid Array copy length."));
            }
            if new_length > self.limits.heap.array_length {
                return Err(Fault::new(format!("Array-like length limit reached ({}).", self.limits.heap.array_length)));
            }
            let output = self.new_object(Some(new_length))?;
            let array = Value::Object(output);
            self.push_transient_value(&array)?;
            for index in 0..new_length {
                let item_marker = self.root_marker();
                let item: Result<(), Fault> = (|| {
                    // The removed range is never read. All copied holes become
                    // own undefined data properties without species or setters.
                    let value = if index < start {
                        self.array_copy_source_get(&source, &index.to_string(), host)?
                    } else if index < start + items.len() {
                        self.copy_value(&items[index - start])?
                    } else {
                        self.array_copy_source_get(&source, &(index - items.len() + skip).to_string(), host)?
                    };
                    self.push_transient_value(&value)?;
                    self.set_property(output, index.to_string(), value)
                })();
                self.restore_root_marker(item_marker);
                item?;
            }
            Ok(array)
        })();
        self.restore_root_marker(marker);
        result
    }
}
