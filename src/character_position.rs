//! Original character-position conversion over captured exact strings.
//! https://tc39.es/ecma262/#sec-string.prototype.charat
//! https://tc39.es/ecma262/#sec-string.prototype.charcodeat
//! https://tc39.es/ecma262/#sec-string.prototype.codepointat
use super::{Fault,Host,Runtime,Value,WorkKind};

impl Runtime {
    pub(super) fn string_character_value(
        &mut self,receiver:&Value,method:&str,args:&[Value],host:&mut dyn Host,
    )->Result<Value,Fault> {
        self.step()?;
        // Receiver conversion already completed on the native method route.
        // Keep that immutable scalar/raw value while the numeric hook runs;
        // conversion is mandatory even for empty and out-of-range receivers.
        let position=self.binary_number(args.first().unwrap_or(&Value::Undefined),host)?;
        let position=[Value::Number(position)];
        // Existing consumers own exact unit results, pre-cast range checks,
        // scalar scan charging, raw indexing and output admission. Passing the
        // converted number cannot invoke another author hook.
        match receiver {
            Value::String(text)=>self.string_character(text,method,&position),
            Value::StringUnits(units)=>self.raw_string_character(units,method,&position),
            _=>Err(Fault::new("Character access requires an already converted string.")),
        }
    }
}

// Original relative UTF-16 access over captured receiver text.
impl Runtime {
    pub(super) fn string_relative_at(&mut self,receiver:&Value,args:&[Value],host:&mut dyn Host)->Result<Value,Fault>{
        self.step()?;
        self.work_as(receiver.bytes(),WorkKind::CharacterScan)?;
        // Receiver conversion has finished. Capture its length before the
        // numeric callback; the callback cannot change the captured text.
        let length=match receiver {
            Value::String(text)=>{
                let mut length=0usize;
                for ch in text.chars(){self.step()?;length=length.checked_add(ch.len_utf16()).ok_or_else(||Fault::new("String length overflow."))?;}
                length
            }
            Value::StringUnits(units)=>units.len(),
            _=>return Err(Fault::new("String at requires an already converted string.")),
        };
        let number=self.binary_number(args.first().unwrap_or(&Value::Undefined),host)?;
        let relative=if number.is_nan(){0.0}else{number.trunc()};
        let index=if relative<0.0{length as f64+relative}else{relative};
        if index<0.0||index>=length as f64{return Ok(Value::Undefined);}
        let index=index as usize;
        let unit=match receiver {
            Value::String(text)=>{
                self.work_as(text.len(),WorkKind::CharacterScan)?;
                let mut selected=None;
                for (position,unit) in text.encode_utf16().enumerate(){self.step()?;if position==index{selected=Some(unit);break;}}
                selected.ok_or_else(||Fault::new("String at index invariant failed."))?
            }
            Value::StringUnits(units)=>units[index],
            _=>unreachable!(),
        };
        self.string_units_output(std::iter::once(unit),1,2,"String at")
    }
}
