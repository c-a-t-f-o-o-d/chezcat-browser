//! Original checked ArraySpeciesCreate and realm-normalized default creation.
//! https://262.ecma-international.org/17.0/#sec-arrayspeciescreate
use super::{Builtin, Fault, Function, Host, Runtime, Value};
impl Runtime {
    pub(super) fn array_species_create(&mut self, source: &Value, length: usize, host: &mut dyn Host) -> Result<Value, Fault> {
        if !self.proxy_checked_is_array(source)? { return Ok(Value::Object(self.new_object(Some(length))?)); }
        let marker = self.root_marker();
        let result = (|| {
            let mut constructor = self.read_property(source, "constructor", host)?;
            self.push_transient_value(&constructor)?;
            // Only the actual foreign intrinsic Array receives this default.
            // A wrapper, bound function or modified same-realm species still
            // follows its own observable symbol Get below.
            if let Value::Function(id) = &constructor {
                if matches!(self.functions.get(*id), Some(Function::Native(Builtin::Array)))
                    && self.function_realms[*id] != self.active_realm {
                    constructor = Value::Undefined;
                }
            }
            if matches!(constructor, Value::Host(_)) {
                return Err(Fault::new("Native array species constructors are not supported."));
            }
            if matches!(constructor, Value::Object(_) | Value::Function(_)) {
                constructor = self.get_symbol_property(constructor, self.symbol_species.unwrap(), host)?;
                self.push_transient_value(&constructor)?;
                if matches!(constructor, Value::Null) { constructor = Value::Undefined; }
            }
            if matches!(constructor, Value::Undefined) { return Ok(Value::Object(self.new_object(Some(length))?)); }
            if !self.from_constructor(&constructor)? {
                return Err(Fault::exception("TypeError", "Array species must be a constructor."));
            }
            if length == 0 && self.objects.len() >= self.limits.heap.objects && self.free_objects.is_empty()
                && matches!(&constructor, Value::Function(id)
                    if matches!(self.functions.get(*id), Some(Function::Native(Builtin::Array))))
            {
                // The source and the observed species are live. Reclaim a
                // slot before entering the guarded zero-length constructor.
                self.push_transient_value(source)?;
                self.collect_plain_object_candidates_at_entry()?;
            }
            let target = self.construct_value(constructor, &[Value::Number(length as f64)], host)?;
            self.ordinary_required(&target)?;
            Ok(target)
        })();
        self.restore_root_marker(marker);
        result
    }
}
