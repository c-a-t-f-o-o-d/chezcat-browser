//! Original ordered custom split dispatch, retaining the existing split engine.
use super::{Fault,Host,Runtime,Value};
impl Runtime {
    pub(super) fn string_split_protocol_value(&mut self,receiver:Value,args:&[Value],host:&mut dyn Host)->Result<Value,Fault>{
        self.step()?;
        if matches!(receiver,Value::Null|Value::Undefined){return Err(Fault::exception("TypeError","String split receiver cannot be null or undefined."));}
        let marker=self.inhibit_transient_collection();
        let result=(||{
            let separator=args.first().unwrap_or(&Value::Undefined);
            // The pinned edition performs GetMethod only for Object separators.
            if matches!(separator,Value::Object(_)|Value::Function(_)|Value::Host(_)){
                let key=self.symbol_split.ok_or_else(||Fault::new("String split symbol identity is unavailable."))?;
                let lookup=self.copy_value(separator)?;
                let hook=self.get_symbol_property(lookup,key,host)?;
                if !matches!(hook,Value::Null|Value::Undefined){
                    if !matches!(hook,Value::Function(_)){return Err(Fault::exception("TypeError","String split symbol method must be callable."));}
                    let limit=args.get(1).unwrap_or(&Value::Undefined);
                    // Refuse the known call shape and borrowed payloads before
                    // copying an arbitrarily large author-supplied limit.
                    if 2>self.limits.capacity.arguments{return Err(self.argument_limit_fault());}
                    if receiver.bytes()>self.limits.capacity.string_bytes || limit.bytes()>self.limits.capacity.string_bytes{return Err(self.string_limit_fault());}
                    let this=self.copy_value(separator)?;
                    let limit=self.copy_value(limit)?;
                    // Exactly two original arguments, including an omitted limit.
                    // Neither receiver nor limit is converted before custom Call.
                    return self.call_value(hook,&[receiver,limit],this,host);
                }
            }
            if receiver.is_string(){return self.string_split_value(&receiver,args,host); }
            let primitive=self.primitive_with_hint(receiver,true,host)?;
            let text=self.string_primitive_text(primitive)?;
            self.string_split_value(&text,args,host)
        })();
        self.restore_transient_marker(marker);
        result
    }
}
