//! Original ordered String.raw traversal with exact checked UTF-16 staging.
//! https://262.ecma-international.org/17.0/index.html#sec-string.raw
use super::{Fault,Host,Runtime,Value,WorkKind};

impl Runtime {
    fn raw_object(&mut self,value:Value)->Result<Value,Fault>{
        Self::require_property_receiver(&value)?;
        match value{Value::Object(_)|Value::Function(_)|Value::Host(_)=>Ok(value),primitive=>self.box_primitive(primitive)}
    }
    fn raw_workspace(&mut self,bytes:usize,owned:&mut usize)->Result<(),Fault>{
        let next=self.value_bytes.checked_add(bytes).filter(|n|*n<=self.limits.heap.retained_values)
            .ok_or_else(||Fault::new("String.raw workspace limit reached."))?;
        let total=owned.checked_add(bytes).ok_or_else(||Fault::new("String.raw workspace accounting overflow."))?;
        self.value_bytes=next;*owned=total;Ok(())
    }
    fn raw_push(&mut self,units:&mut Vec<u16>,unit:u16,owned:&mut usize)->Result<(),Fault>{
        self.step()?;
        let required=units.len().checked_add(1).filter(|n|*n<=self.limits.capacity.string_bytes).ok_or_else(||self.string_limit_fault())?;
        if required>units.capacity(){
            let old=units.capacity();
            let available=self.limits.heap.retained_values.saturating_sub(self.value_bytes)/2;
            let maximum=self.limits.capacity.string_bytes.min(old.saturating_add(available));
            if required>maximum{return Err(Fault::new("String.raw workspace limit reached."));}
            let target=required.max(old.saturating_mul(2)).min(maximum);
            let bytes=target.checked_sub(old).and_then(|n|n.checked_mul(2)).ok_or_else(||self.string_limit_fault())?;
            self.work_as(units.len().saturating_mul(2),WorkKind::ConversionOutput)?;
            self.raw_workspace(bytes,owned)?;
            units.try_reserve_exact(target-units.len()).map_err(|_|Fault::new("String.raw staging allocation failed."))?;
            let extra=units.capacity().checked_sub(target).and_then(|n|n.checked_mul(2)).ok_or_else(||self.string_limit_fault())?;
            self.raw_workspace(extra,owned)?;
        }
        units.push(unit);Ok(())
    }
    fn raw_append(&mut self,units:&mut Vec<u16>,value:Value,owned:&mut usize,host:&mut dyn Host)->Result<(),Fault>{
        let primitive=self.primitive_with_hint(value,true,host)?;
        self.work_as(primitive.bytes(),WorkKind::ConversionOutput)?;
        let mut temporary=0usize;
        let result=(||{
            if let Value::BigInt(digits)=&primitive {
                if digits.len()>self.limits.capacity.string_bytes{return Err(self.string_limit_fault());}
                self.raw_workspace(digits.len(),&mut temporary)?;
            }
            let text=if primitive.is_string(){primitive}else{self.string_primitive_text(primitive)?};
            let backing=match &text {
                Value::String(s)=>s.capacity(),
                Value::StringUnits(u)=>u.capacity().checked_mul(2).ok_or_else(||Fault::new("String.raw temporary backing overflow."))?,
                _=>unreachable!(),
            };
            if backing>temporary{self.raw_workspace(backing-temporary,&mut temporary)?;}
            else if backing<temporary{self.value_bytes-=temporary-backing;temporary=backing;}
            match text{
                Value::String(s)=>{for unit in s.encode_utf16(){self.raw_push(units,unit,owned)?;}},
                Value::StringUnits(u)=>{for unit in u{self.raw_push(units,unit,owned)?;}},
                _=>unreachable!(),
            }
            Ok(())
        })();
        // Outer staging and completed author effects remain owned separately.
        self.value_bytes=self.value_bytes.checked_sub(temporary).ok_or_else(||Fault::new("String.raw temporary refund accounting failed."))?;
        result
    }

    pub(super) fn string_raw_value(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault>{
        self.step()?;
        let template=self.copy_value(args.first().unwrap_or(&Value::Undefined))?;
        let cooked=self.raw_object(template)?;
        let raw=self.read_property(&cooked,"raw",host)?;
        let literals=self.raw_object(raw)?;
        let length=self.read_property(&literals,"length",host)?;
        let number=self.binary_number(&length,host)?;
        let count=if number.is_nan()||number<=0.0{0}else{number.trunc().min(9_007_199_254_740_991.0) as u64};
        let mut owned=0usize;
        let result=(||{
            let mut units=Vec::new();
            for index in 0..count{
                self.step()?;
                let literal=self.read_property(&literals,&index.to_string(),host)?;
                self.raw_append(&mut units,literal,&mut owned,host)?;
                if index+1<count&&index+1<args.len() as u64{
                    let sub=self.copy_value(&args[(index+1) as usize])?;
                    self.raw_append(&mut units,sub,&mut owned,host)?;
                }
            }
            self.string_units_output(units.iter().copied(),units.len(),units.len().saturating_mul(2),"String.raw")
        })();
        // Only our staging backing is refunded. Completed author mutations and
        // their retained charges survive a later conversion/allocation failure.
        self.value_bytes=self.value_bytes.checked_sub(owned).ok_or_else(||Fault::new("String.raw workspace refund accounting failed."))?;
        result
    }
}

#[cfg(test)]
#[path="string_raw_conversion_tests.rs"]
mod string_raw_conversion_tests;
