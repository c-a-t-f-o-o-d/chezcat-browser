//! Original primitive admission for borrowed Array flat and flatMap.
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.flat
//! https://262.ecma-international.org/17.0/index.html#sec-array.prototype.flatmap
use super::{Fault, Host, Runtime, Value};

impl Runtime {
    pub(super) fn array_flat_primitive_receiver(&mut self, this: Value, map: bool, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if matches!(this, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "Array flattening requires a non-null receiver."));
        }
        let source = self.box_primitive(this)?;
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_value(&source)?;
            // Reuse checked length/depth/mapper ordering, live traversal,
            // rooted partial results and the existing bounded work frames.
            self.array_flat(source, map, args, host)
        })();
        self.restore_root_marker(marker);
        result
    }
}
