//! Original checked temporary receiver ownership for String growth methods.
use super::{Fault,Host,Runtime,Value};
impl Runtime {
    fn string_growth_receiver_workspace(&mut self,bytes:usize,owned:&mut usize)->Result<(),Fault>{
        let next=self.value_bytes.checked_add(bytes).filter(|n|*n<=self.limits.heap.retained_values)
            .ok_or_else(||Fault::new("String growth receiver workspace limit reached."))?;
        let total=owned.checked_add(bytes).ok_or_else(||Fault::new("String growth receiver accounting overflow."))?;
        self.value_bytes=next;*owned=total;Ok(())
    }
    pub(super) fn string_growth_receiver_value(&mut self,receiver:Value,method:&str,args:&[Value],host:&mut dyn Host)->Result<Value,Fault>{
        if matches!(receiver,Value::Null|Value::Undefined){return Err(Fault::exception("TypeError","String method receiver cannot be null or undefined."));}
        // An original String receiver is already owned by the caller. Only
        // newly captured/formatted receiver text needs this temporary claim.
        if receiver.is_string(){return self.call_member(receiver,method,args,host);}
        let marker=self.inhibit_transient_collection();let mut owned=0;
        let result=(||{
            let primitive=self.primitive_with_hint(receiver,true,host)?;
            self.work(primitive.bytes())?;
            if let Value::BigInt(text)=&primitive {
                if text.len()>self.limits.capacity.string_bytes{return Err(self.string_limit_fault());}
                self.string_growth_receiver_workspace(text.len(),&mut owned)?;
            }
            let text=if primitive.is_string(){primitive}else{self.string_primitive_text(primitive)?};
            let backing=match &text {
                Value::String(s)=>s.capacity(),
                Value::StringUnits(u)=>u.capacity().checked_mul(2).ok_or_else(||Fault::new("String growth receiver backing overflow."))?,
                _=>unreachable!(),
            };
            if backing>owned {self.string_growth_receiver_workspace(backing-owned,&mut owned)?;}
            else if backing<owned {self.value_bytes-=owned-backing;owned=backing;}
            if method=="concat" {
                // Transfer to concat's existing prefix claim. The direct
                // primitive-string dispatch performs no author call or output
                // allocation before acquiring that claim; do not count twice.
                self.value_bytes-=owned;owned=0;
            }
            self.call_member(text,method,args,host)
        })();
        let result=match self.value_bytes.checked_sub(owned){Some(next)=>{self.value_bytes=next;result},None=>Err(Fault::new("String growth receiver refund failed."))};
        self.restore_transient_marker(marker);result
    }
}
