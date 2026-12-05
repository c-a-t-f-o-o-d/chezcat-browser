//! Original ordered Error formatting over exact ECMAScript string code units.
use super::{Fault,Host,Runtime,Value,WorkKind};
#[derive(Clone)]
enum Units<'a>{Scalar(std::str::EncodeUtf16<'a>),Raw(std::iter::Copied<std::slice::Iter<'a,u16>>)}
impl<'a> Units<'a>{
 fn of(value:&'a Value)->Self{match value{Value::String(s)=>Self::Scalar(s.encode_utf16()),Value::StringUnits(u)=>Self::Raw(u.iter().copied()),_=>unreachable!("converted Error format string")}}
}
impl Iterator for Units<'_>{type Item=u16;fn next(&mut self)->Option<u16>{match self{Self::Scalar(i)=>i.next(),Self::Raw(i)=>i.next()}}}
impl Runtime{
 fn error_format_string(&mut self,value:Value,default:&str,host:&mut dyn Host)->Result<Value,Fault>{
  if matches!(value,Value::Undefined){return self.checked_value(Value::String(default.into()));}
  let primitive=self.primitive_with_hint(value,true,host)?;
  // Exact strings are already ToString results. The scalar diagnostic-text
  // guard remains intact for all callers that genuinely require scalar text.
  let text=if primitive.is_string(){primitive}else{Value::String(primitive.script_text()?)};
  self.checked_value(text)
 }
 pub(super) fn error_text(&mut self,receiver:&Value,host:&mut dyn Host)->Result<Value,Fault>{
  let name=self.read_property(receiver,"name",host)?;
  let name=self.error_format_string(name,"Error",host)?;
  // Finish name conversion before message Get; callbacks can mutate or throw.
  let message=self.read_property(receiver,"message",host)?;
  let message=self.error_format_string(message,"",host)?;
  self.work_as(name.bytes().saturating_add(message.bytes()),WorkKind::CharacterScan)?;
  let name_count=name.string_length().expect("converted name");
  let message_count=message.string_length().expect("converted message");
  if name_count==0{return self.checked_value(message);}
  if message_count==0{return self.checked_value(name);}
  let count=name_count.checked_add(2).and_then(|n|n.checked_add(message_count)).ok_or_else(||self.string_limit_fault())?;
  let scan=count.checked_mul(2).ok_or_else(||self.string_limit_fault())?;
  // Borrow both captured strings. The common builder checks output bytes,
  // temporary retained workspace, copy work and execution checkpoints, and
  // refunds only its own allocation on either completion path.
  self.string_units_output(Units::of(&name).chain([0x003a,0x0020]).chain(Units::of(&message)),count,scan,"Error formatting")
 }
}
