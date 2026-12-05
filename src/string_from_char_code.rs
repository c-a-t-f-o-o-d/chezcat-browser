//! Original exact String code-unit/code-point conversion and bounded staging.
//! https://tc39.es/ecma262/#sec-string.fromcharcode
use super::{Fault,Host,Runtime,Value,WorkKind};

impl Runtime {
    fn char_code_workspace(&mut self,bytes:usize,owned:&mut usize,label:&str)->Result<(),Fault> {
        let next=self.value_bytes.checked_add(bytes).filter(|next|*next<=self.limits.heap.retained_values)
            .ok_or_else(||Fault::new(format!("{label} workspace limit reached.")))?;
        let next_owned=owned.checked_add(bytes).ok_or_else(||Fault::new(format!("{label} workspace accounting overflow.")))?;
        self.value_bytes=next;*owned=next_owned;Ok(())
    }

    pub(super) fn string_from_char_code(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        self.string_from_codes(args,host,false)
    }

    pub(super) fn string_from_codes(&mut self,args:&[Value],host:&mut dyn Host,code_points:bool)->Result<Value,Fault> {
        let label=if code_points{"String.fromCodePoint"}else{"String.fromCharCode"};
        self.step()?;
        if args.len()>self.limits.capacity.arguments{return Err(self.argument_limit_fault());}
        let count=args.len().checked_mul(if code_points{2}else{1}).ok_or_else(||self.string_limit_fault())?;
        let bytes=count.checked_mul(2).ok_or_else(||self.string_limit_fault())?;
        self.work_as(bytes,WorkKind::ConversionOutput)?;
        let mut owned=0usize;
        let result=(|| {
            // This staging buffer survives every numeric hook, including a
            // nested producer call, so it shares retained admission with
            // author publications and the independently admitted final output.
            self.char_code_workspace(bytes,&mut owned,label)?;
            let mut units=Vec::new();
            units.try_reserve_exact(count).map_err(|_|Fault::new(format!("{label} staging reservation failed.")))?;
            let actual=units.capacity().checked_mul(2).ok_or_else(||Fault::new(format!("{label} staging size overflow.")))?;
            if actual>bytes {self.char_code_workspace(actual-bytes,&mut owned,label)?;}
            for value in args {
                self.step()?;
                let number=self.binary_number(value,host)?;
                if code_points {
                    if !number.is_finite()||number.fract()!=0.0||!(0.0..=0x10ffff as f64).contains(&number){
                        return Err(Fault::exception("RangeError","Invalid Unicode code point."));
                    }
                    let point=number as u32;
                    self.work_as(if point>0xffff{4}else{2},WorkKind::ConversionOutput)?;
                    if point<=0xffff{units.push(point as u16);}else{
                        let point=point-0x10000;
                        units.push(0xd800+(point>>10) as u16);
                        units.push(0xdc00+(point&0x3ff) as u16);
                    }
                }else{
                    let unit=if number.is_finite(){number.trunc().rem_euclid(65536.0) as u16}else{0};
                    self.work_as(2,WorkKind::ConversionOutput)?;
                    units.push(unit);
                }
            }
            // Canonical scalar/raw representation, output storage and copy
            // work use the same original builder as exact string slicing.
            self.string_units_output(units.iter().copied(),units.len(),units.len().saturating_mul(2),label)
        })();
        self.value_bytes=self.value_bytes.checked_sub(owned)
            .ok_or_else(||Fault::new(format!("{label} workspace refund failed.")))?;
        result
    }
}
