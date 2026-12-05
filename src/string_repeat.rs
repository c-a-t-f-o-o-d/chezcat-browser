//! Original exact UTF-16 repetition over captured receiver text.
//! https://262.ecma-international.org/17.0/index.html#sec-string.prototype.repeat
use super::{Fault,Host,Runtime,Value,WorkKind};

impl Runtime {
    pub(super) fn string_repeat_value(&mut self,receiver:&Value,args:&[Value],host:&mut dyn Host)->Result<Value,Fault>{
        self.step()?;
        if !receiver.is_string(){return Err(Fault::new("String repeat requires an already converted string."));}
        // The native method route has captured ToString(receiver). Count must
        // still be converted exactly once, including for an empty receiver.
        let number=self.binary_number(args.first().unwrap_or(&Value::Undefined),host)?;
        let count=if number.is_nan(){0.0}else{number.trunc()};
        if count<0.0||count==f64::INFINITY{return Err(Fault::exception("RangeError","Invalid String repetition count."));}
        if count==0.0||matches!(receiver,Value::String(s) if s.is_empty())||matches!(receiver,Value::StringUnits(u) if u.is_empty()){
            return Ok(Value::String(String::new()));
        }
        self.work_as(receiver.bytes(),WorkKind::CharacterScan)?;
        let length=match receiver {
            Value::String(text)=>{
                let mut length=0usize;
                for ch in text.chars(){self.step()?;length=length.checked_add(ch.len_utf16()).ok_or_else(||self.string_limit_fault())?;}
                length
            }
            Value::StringUnits(units)=>units.len(),
            _=>unreachable!(),
        };
        // Nonempty output has at least one byte per code unit. Check the
        // floating count before casting; huge finite empty repeats already
        // returned above. The shared builder admits the actual representation.
        if count>self.limits.capacity.string_bytes as f64{return Err(self.string_limit_fault());}
        let total=length.checked_mul(count as usize).filter(|n|*n<=self.limits.capacity.string_bytes).ok_or_else(||self.string_limit_fault())?;
        let scan=total.checked_mul(2).ok_or_else(||self.string_limit_fault())?;
        match receiver {
            Value::String(text)=>self.string_units_output(text.encode_utf16().cycle().take(total),total,scan,"String repeat"),
            Value::StringUnits(units)=>self.string_units_output(units.iter().copied().cycle().take(total),total,scan,"String repeat"),
            _=>unreachable!(),
        }
    }
}
