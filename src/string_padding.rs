//! Original checked directional padding over exact UTF-16 code units.
//! https://262.ecma-international.org/17.0/index.html#sec-string.prototype.padstart
use super::{Fault,Host,Runtime,Value,WorkKind};

#[derive(Clone)]
enum Units<'a>{Scalar(std::str::EncodeUtf16<'a>),Raw(std::iter::Copied<std::slice::Iter<'a,u16>>)}
impl<'a> Units<'a>{
    fn of(value:&'a Value)->Self{match value{Value::String(s)=>Self::Scalar(s.encode_utf16()),Value::StringUnits(u)=>Self::Raw(u.iter().copied()),_=>unreachable!("captured string")}}
}
impl Iterator for Units<'_>{type Item=u16;fn next(&mut self)->Option<u16>{match self{Self::Scalar(i)=>i.next(),Self::Raw(i)=>i.next()}}}

impl Runtime {
    fn padding_length(&mut self,value:&Value)->Result<usize,Fault>{
        self.work_as(value.bytes(),WorkKind::CharacterScan)?;
        match value{
            Value::String(s)=>{let mut length=0usize;for ch in s.chars(){self.step()?;length=length.checked_add(ch.len_utf16()).ok_or_else(||self.string_limit_fault())?;}Ok(length)},
            Value::StringUnits(u)=>Ok(u.len()),
            _=>Err(Fault::new("String padding requires an already converted string.")),
        }
    }
    fn padding_unchanged(&mut self,value:&Value,length:usize)->Result<Value,Fault>{
        self.string_units_output(Units::of(value),length,length.saturating_mul(2),"String padding")
    }
    pub(super) fn string_padding_value(&mut self,receiver:&Value,args:&[Value],start:bool,host:&mut dyn Host)->Result<Value,Fault>{
        self.step()?;
        if !receiver.is_string(){return Err(Fault::new("String padding requires an already converted string."));}
        // Receiver text is captured by the native String method route. ToLength
        // precedes filler conversion, which must be skipped for unused padding.
        let number=self.binary_number(args.first().unwrap_or(&Value::Undefined),host)?;
        let target=if number.is_nan()||number<=0.0{0.0}else{number.floor().min(9_007_199_254_740_991.0)};
        let length=self.padding_length(receiver)?;
        if target<=length as f64{return self.padding_unchanged(receiver,length);}
        let filler=match args.get(1){
            None|Some(Value::Undefined)=>Value::String(" ".into()),
            Some(value)=>{
                let value=self.copy_value(value)?;
                let primitive=self.primitive_with_hint(value,true,host)?;
                self.string_primitive_text(primitive)?
            }
        };
        // Empty filler is observable even for a huge target: do not reject the
        // output size until after the required conversion and empty check.
        if matches!(&filler,Value::String(s) if s.is_empty())||matches!(&filler,Value::StringUnits(u) if u.is_empty()){
            drop(filler);
            return self.padding_unchanged(receiver,length);
        }
        if target>self.limits.capacity.string_bytes as f64{return Err(self.string_limit_fault());}
        let total=target as usize;
        let fill=total.checked_sub(length).ok_or_else(||self.string_limit_fault())?;
        let scan=total.checked_mul(2).ok_or_else(||self.string_limit_fault())?;
        // Filler and output coexist. Keep the actual captured backing charged
        // until the builder finishes; author publications preceded this charge.
        let backing=match &filler {
            Value::String(s)=>s.capacity(),
            Value::StringUnits(u)=>u.capacity().checked_mul(2).ok_or_else(||self.string_limit_fault())?,
            _=>unreachable!(),
        };
        self.value_bytes=self.value_bytes.checked_add(backing).filter(|n|*n<=self.limits.heap.retained_values)
            .ok_or_else(||Fault::new(format!("String padding workspace limit reached ({} bytes).",self.limits.heap.retained_values)))?;
        let repeated=Units::of(&filler).cycle().take(fill);
        let receiver=Units::of(receiver);
        // Canonicalize only the completed concatenation, so pairs may compose
        // across the truncation/receiver boundary without replacing lone units.
        let result=if start{self.string_units_output(repeated.chain(receiver),total,scan,"String padding")}
        else{self.string_units_output(receiver.chain(repeated),total,scan,"String padding")};
        self.value_bytes=self.value_bytes.checked_sub(backing).ok_or_else(||Fault::new("String padding workspace refund failed."))?;
        result
    }
}
