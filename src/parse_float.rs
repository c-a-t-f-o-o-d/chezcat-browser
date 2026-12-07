//! Original checked numeric-prefix parsing over exact UTF-16 input.
//! https://tc39.es/ecma262/#sec-parsefloat-string
//! https://tc39.es/ecma262/#sec-parseint-string-radix
use super::{js_space,Fault,Host,Runtime,Value,WorkKind};

#[derive(Clone)]
enum Units<'a>{Scalar(std::str::EncodeUtf16<'a>),Raw(std::iter::Copied<std::slice::Iter<'a,u16>>)}
impl Iterator for Units<'_>{type Item=u16;fn next(&mut self)->Option<u16>{match self{Self::Scalar(s)=>s.next(),Self::Raw(s)=>s.next()}}}
struct Cursor<'a>{units:std::iter::Peekable<Units<'a>>,count:usize}
impl Cursor<'_>{
 fn peek(&mut self)->Option<u16>{self.units.peek().copied()}
 fn take(&mut self,r:&mut Runtime)->Result<(),Fault>{r.step()?;self.units.next();self.count=self.count.checked_add(1).ok_or_else(||Fault::new("Numeric prefix length overflow."))?;Ok(())}
 fn digits(&mut self,r:&mut Runtime)->Result<usize,Fault>{let begin=self.count;while self.peek().is_some_and(|u|(0x30..=0x39).contains(&u)){self.take(r)?;}Ok(self.count-begin)}
}
impl Runtime{
 fn float_workspace(&mut self,bytes:usize,owned:&mut usize)->Result<(),Fault>{
  let next=self.value_bytes.checked_add(bytes).filter(|n|*n<=self.limits.heap.retained_values).ok_or_else(||Fault::new("Numeric prefix workspace limit reached."))?;
  let total=owned.checked_add(bytes).ok_or_else(||Fault::new("Numeric prefix accounting overflow."))?;
  self.value_bytes=next;*owned=total;Ok(())
 }
 fn numeric_prefix_input(&mut self,value:&Value,host:&mut dyn Host,owned:&mut usize)->Result<Value,Fault>{
  let value=self.copy_value(value)?;
  let primitive=self.primitive_with_hint(value,true,host)?;
  if let Value::BigInt(digits)=&primitive {
   if digits.len()>self.limits.capacity.string_bytes{return Err(self.string_limit_fault());}
   self.float_workspace(digits.len(),owned)?;
  }
  let value=if primitive.is_string(){self.checked_value(primitive)?}else{self.string_primitive_text(primitive)?};
  let backing=match &value{Value::String(s)=>s.capacity(),Value::StringUnits(s)=>s.capacity().checked_mul(2).ok_or_else(||Fault::new("Numeric input size overflow."))?,_=>unreachable!()};
  if backing>*owned{self.float_workspace(backing-*owned,owned)?;}
  else if backing<*owned{self.value_bytes-=*owned-backing;*owned=backing;}
  Ok(value)
 }
 pub(super) fn parse_float_value(&mut self,value:&Value,host:&mut dyn Host)->Result<Value,Fault>{
  let mut owned=0;
  let result=(||{
   let value=self.numeric_prefix_input(value,host,&mut owned)?;

   self.work_as(value.bytes().saturating_mul(3),WorkKind::NumberScratch)?;
   let units=match &value{Value::String(s)=>Units::Scalar(s.encode_utf16()),Value::StringUnits(s)=>Units::Raw(s.iter().copied()),_=>unreachable!()};
   let mut cursor=Cursor{units:units.peekable(),count:0};
   while cursor.peek().is_some_and(|u|char::from_u32(u32::from(u)).is_some_and(js_space)){cursor.take(self)?;}
   let start=cursor.units.clone();let begin=cursor.count;
   let negative=cursor.peek()==Some(0x2d);
   if matches!(cursor.peek(),Some(0x2b|0x2d)){cursor.take(self)?;}
   if cursor.peek()==Some(0x49){
    for byte in b"Infinity"{if cursor.peek()!=Some(u16::from(*byte)){return Ok(Value::Number(f64::NAN));}cursor.take(self)?;}
    return Ok(Value::Number(if negative{f64::NEG_INFINITY}else{f64::INFINITY}));
   }
   let mut digits=cursor.digits(self)?;
   if cursor.peek()==Some(0x2e){cursor.take(self)?;digits=digits.checked_add(cursor.digits(self)?).ok_or_else(||Fault::new("Numeric digit count overflow."))?;}
   if digits==0{return Ok(Value::Number(f64::NAN));}
   let mut end=cursor.count;
   if matches!(cursor.peek(),Some(0x65|0x45)){
    cursor.take(self)?;if matches!(cursor.peek(),Some(0x2b|0x2d)){cursor.take(self)?;}
    if cursor.digits(self)?>0{end=cursor.count;}
   }
   let count=end-begin;
   if count>self.limits.capacity.string_bytes{return Err(Fault::new("String limit reached while parsing numeric prefix."));}
   self.work_as(count.saturating_mul(3),WorkKind::NumberScratch)?;
   self.float_workspace(count,&mut owned)?;
   let mut prefix=String::new();prefix.try_reserve_exact(count).map_err(|_|Fault::new("Numeric prefix reservation failed."))?;
   if prefix.capacity()>count{self.float_workspace(prefix.capacity()-count,&mut owned)?;}
   // Only the admitted ASCII numeric prefix is copied. Surrogate and other
   // trailing units remain exact input and terminate parsing without repair.
   for unit in start.take(count){self.step()?;prefix.push(char::from(unit as u8));}
   Ok(Value::Number(prefix.parse::<f64>().unwrap_or(f64::NAN)))
  })();
  self.value_bytes=self.value_bytes.checked_sub(owned).ok_or_else(||Fault::new("Numeric prefix workspace refund failed."))?;
  result
 }
}

impl Runtime{
 pub(super) fn parse_int_value(&mut self,value:&Value,radix:Option<&Value>,host:&mut dyn Host)->Result<Value,Fault>{
  let mut owned=0;
  let result=(||{
   let value=self.numeric_prefix_input(value,host,&mut owned)?;
   // The captured primitive and cursor stay immutable across the radix hook.

   self.work_as(value.bytes().saturating_mul(3),WorkKind::NumberScratch)?;
   let units=match &value{Value::String(s)=>Units::Scalar(s.encode_utf16()),Value::StringUnits(s)=>Units::Raw(s.iter().copied()),_=>unreachable!()};
   let mut cursor=Cursor{units:units.peekable(),count:0};
   while cursor.peek().is_some_and(|u|char::from_u32(u32::from(u)).is_some_and(js_space)){cursor.take(self)?;}
   let negative=cursor.peek()==Some(0x2d);
   if matches!(cursor.peek(),Some(0x2b|0x2d)){cursor.take(self)?;}
   // Even empty and nonnumeric input must perform the ordered conversion.
   let radix=super::int32(self.binary_number(radix.unwrap_or(&Value::Undefined),host)?);
   let infer=radix==0;let mut radix=if infer{10}else{radix};
   if !(2..=36).contains(&radix){return Ok(Value::Number(f64::NAN));}
   if infer||radix==16{
    let mut prefix=cursor.units.clone();
    if prefix.next()==Some(0x30)&&matches!(prefix.next(),Some(0x78|0x58)){cursor.take(self)?;cursor.take(self)?;radix=16;}
   }
   let mut number=0.0;let begin=cursor.count;
   while let Some(unit)=cursor.peek(){
    let digit=match unit{0x30..=0x39=>unit-0x30,0x41..=0x5a=>unit-0x41+10,0x61..=0x7a=>unit-0x61+10,_=>break};
    if u32::from(digit)>=radix as u32{break;}
    self.work_as(8,WorkKind::NumberScratch)?;cursor.take(self)?;
    // Retain the existing accumulation policy; broader large-integer
    // rounding qualification is separate from exact prefix admission.
    number=number*f64::from(radix)+f64::from(digit);
   }
   Ok(Value::Number(if cursor.count==begin{f64::NAN}else if negative{-number}else{number}))
  })();
  self.value_bytes=self.value_bytes.checked_sub(owned).ok_or_else(||Fault::new("Numeric prefix workspace refund failed."))?;
  result
 }
}

#[cfg(test)]
#[path="numeric_prefix_conversion_tests.rs"]
mod numeric_prefix_conversion_tests;
