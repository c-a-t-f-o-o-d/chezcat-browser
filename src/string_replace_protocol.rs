//! Original ordered custom replace dispatch, retaining the existing replace engine.
use super::{Fault,Host,Runtime,Value};
impl Runtime {
    pub(super) fn string_replace_protocol_value(&mut self,receiver:Value,args:&[Value],host:&mut dyn Host)->Result<Value,Fault>{
        self.string_replace_protocol_dispatch(receiver,args,false,host)
    }
    pub(super) fn string_replace_all_protocol_value(&mut self,receiver:Value,args:&[Value],host:&mut dyn Host)->Result<Value,Fault>{
        self.string_replace_protocol_dispatch(receiver,args,true,host)
    }
    fn string_replace_protocol_dispatch(&mut self,receiver:Value,args:&[Value],all:bool,host:&mut dyn Host)->Result<Value,Fault>{
        self.step()?;
        if matches!(receiver,Value::Null|Value::Undefined){return Err(Fault::exception("TypeError","String replace receiver cannot be null or undefined."));}
        let marker=self.inhibit_transient_collection();
        let hooked=(||{
            let pattern=args.first().unwrap_or(&Value::Undefined);
            // The pinned edition performs GetMethod only for Object patterns.
            if matches!(pattern,Value::Object(_)|Value::Function(_)|Value::Host(_)){
                if all && self.string_predicate_is_regexp(pattern,host)? {
                    self.string_replace_global_flags(pattern,host)?;
                }
                let key=self.symbol_replace.ok_or_else(||Fault::new("String replace symbol identity is unavailable."))?;
                let lookup=self.copy_value(pattern)?;
                let hook=self.get_symbol_property(lookup,key,host)?;
                if !matches!(hook,Value::Null|Value::Undefined){
                    if !matches!(hook,Value::Function(_)){return Err(Fault::exception("TypeError","String replace symbol method must be callable."));}
                    let replacement=args.get(1).unwrap_or(&Value::Undefined);
                    // Refuse the known call shape and borrowed payloads before
                    // copying an arbitrarily large author-supplied replacement.
                    if 2>self.limits.capacity.arguments{return Err(self.argument_limit_fault());}
                    if receiver.bytes()>self.limits.capacity.string_bytes || replacement.bytes()>self.limits.capacity.string_bytes{return Err(self.string_limit_fault());}
                    let this=self.copy_value(pattern)?;
                    let replacement=self.copy_value(replacement)?;
                    // Exactly two original arguments, including an omitted replacement.
                    // Neither receiver nor replacement is converted before custom Call.
                    return Ok(Some((hook,this,replacement)));
                }
            }
            Ok(None)
        })();
        self.restore_transient_marker(marker);
        match hooked? {
            Some((hook,this,replacement))=>self.call_value(hook,&[receiver,replacement],this,host),
            None=>self.string_replace_after_flags(receiver,args,all,host),
        }
    }
}
