//! Original ordered custom match/search dispatch with the existing fallback.
use super::{Fault,Host,Runtime,Value};

impl Runtime {
    pub(super) fn string_match_search_value(&mut self,receiver:Value,method:&str,args:&[Value],host:&mut dyn Host)->Result<Value,Fault>{
        self.step()?;
        if matches!(receiver,Value::Null|Value::Undefined){
            return Err(Fault::exception("TypeError","String method receiver cannot be null or undefined."));
        }
        let marker=self.inhibit_transient_collection();
        let result=(||{
            let pattern=args.first().unwrap_or(&Value::Undefined);
            // The pinned edition performs GetMethod only for Object patterns;
            // primitive patterns proceed directly to RegExp creation.
            if matches!(pattern,Value::Object(_)|Value::Function(_)|Value::Host(_)){
                let key=match method {"match"=>self.symbol_match,"search"=>self.symbol_search,_=>None}
                    .ok_or_else(||Fault::new("String pattern symbol identity is unavailable."))?;
                let lookup=self.copy_value(pattern)?;
                let hook=self.get_symbol_property(lookup,key,host)?;
                if !matches!(hook,Value::Null|Value::Undefined){
                    if !matches!(hook,Value::Function(_)){
                        return Err(Fault::exception("TypeError","String pattern symbol method must be callable."));
                    }
                    let this=self.copy_value(pattern)?;
                    // GetMethod precedes any ToString of the original receiver.
                    // Call supplies one actual argument and preserves its result.
                    return self.call_value(hook,std::slice::from_ref(&receiver),this,host);
                }
            }
            if receiver.is_string() && receiver.bytes()>self.limits.capacity.string_bytes{return Err(self.string_limit_fault());}
            // Owned strings already satisfy ToString; preserve existing work.
            match &receiver {
                Value::String(text)=>return self.regexp_string_method(text,method,args,host),
                Value::StringUnits(units)=>return self.regexp_string_method_units(units,method,args,host),
                _=>{}
            }
            let primitive=self.primitive_with_hint(receiver,true,host)?;
            let text=self.string_primitive_text(primitive)?;
            match text {
                Value::String(text)=>self.regexp_string_method(&text,method,args,host),
                Value::StringUnits(units)=>self.regexp_string_method_units(&units,method,args,host),
                _=>unreachable!(),
            }
        })();
        self.restore_transient_marker(marker);
        result
    }
}
