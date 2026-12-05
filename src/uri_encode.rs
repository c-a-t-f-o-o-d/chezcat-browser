//! Original exact UTF-16 URI encoding with checked ASCII output.
//! https://tc39.es/ecma262/#sec-encode
use super::{Fault,Runtime,Value,WorkKind};
#[derive(Clone)]
enum Points<'a>{Scalar(std::str::Chars<'a>),Raw(std::char::DecodeUtf16<std::iter::Copied<std::slice::Iter<'a,u16>>>)}
impl Iterator for Points<'_>{
 type Item=Result<char,Fault>;
 fn next(&mut self)->Option<Self::Item>{match self{Self::Scalar(s)=>s.next().map(Ok),Self::Raw(s)=>s.next().map(|c|c.map_err(|_|Fault::exception("URIError","URI contains an unpaired UTF-16 surrogate.")))}}
}
fn unescaped(byte:u8,component:bool)->bool{byte.is_ascii_alphanumeric()||b"-_.!~*'()".contains(&byte)||(!component&&b";/?:@&=+$,#".contains(&byte))}
#[derive(Clone)]
struct Encoded<'a>{points:Points<'a>,pending:[u8;12],at:usize,len:usize,component:bool}
impl Iterator for Encoded<'_>{
 type Item=u16;
 fn next(&mut self)->Option<u16>{
  if self.at==self.len{
   let ch=self.points.next()?.expect("URI input was validated before output");self.at=0;self.len=0;
   let mut utf8=[0;4];
   for byte in ch.encode_utf8(&mut utf8).bytes(){
    if unescaped(byte,self.component){self.pending[self.len]=byte;self.len+=1;}
    else{const HEX:&[u8;16]=b"0123456789ABCDEF";self.pending[self.len]=b'%';self.pending[self.len+1]=HEX[usize::from(byte>>4)];self.pending[self.len+2]=HEX[usize::from(byte&15)];self.len+=3;}
   }
  }
  let unit=u16::from(self.pending[self.at]);self.at+=1;Some(unit)
 }
}
impl Runtime{
 pub(super) fn encode_uri_value(&mut self,value:&Value,component:bool)->Result<Value,Fault>{
  self.work_as(value.bytes().saturating_mul(3),WorkKind::StringMethodInput)?;
  let points=match value{Value::String(s)=>Points::Scalar(s.chars()),Value::StringUnits(s)=>Points::Raw(char::decode_utf16(s.iter().copied())),_=>return Err(Fault::new("URI encoding requires an already converted string."))};
  let mut count=0usize;
  // Validate before allocating or publishing output. Raw surrogate pairs are
  // decoded exactly; an unpaired unit is an abrupt URIError, never repaired.
  for ch in points.clone(){
   self.step()?;let ch=ch?;let mut utf8=[0;4];
   for byte in ch.encode_utf8(&mut utf8).bytes(){count=count.checked_add(if unescaped(byte,component){1}else{3}).ok_or_else(||Fault::new("URI encoded size overflow."))?;}
   if count>self.limits.capacity.string_bytes{return Err(Fault::new("String limit reached while encoding URI."));}
  }
  let encoded=Encoded{points,pending:[0;12],at:0,len:0,component};
  self.string_units_output(encoded,count,count.saturating_mul(2),"URI encoding")
 }
}
