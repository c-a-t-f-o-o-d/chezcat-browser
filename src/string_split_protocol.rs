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
                    let this=self.copy_value(separator)?;
                    let limit=self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
                    // Exactly two original arguments, including an omitted limit.
                    // Neither receiver nor limit is converted before custom Call.
                    return self.call_value(hook,&[receiver,limit],this,host);
                }
            }
            let primitive=self.primitive_with_hint(receiver,true,host)?;
            let text=self.string_primitive_text(primitive)?;
            self.string_split_value(&text,args,host)
        })();
        self.restore_transient_marker(marker);
        result
    }
}
