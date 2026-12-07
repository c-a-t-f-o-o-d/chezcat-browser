//! Original checked receiver capture for String slicing methods.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
const METHODS:[&str;3]=["slice","substring","substr"];
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}

#[test]
fn string_slicing_receiver_actual_bigint_and_distinct_normalization(){check(r#"
if(String.prototype.slice.call(123n,-2)!=='23'||String.prototype.substring.call(123n,2,1)!=='2'||String.prototype.substr.call(123n,-2,1)!=='2')throw 'distinct BigInt slicing';
for(var name of ['slice','substring','substr']){var f=String.prototype[name];for(var v of [true,false,123,0,NaN,Infinity,12n]){if(f.call(v,0,1)!==f.call(String(v),0,1))throw 'primitive receiver';}}
var receiver={toString:function(){return 'A\ud800B';}};if(String.prototype.slice.call(receiver,1,2)!=='\ud800'||String.prototype.substring.call(receiver,2,1)!=='\ud800'||String.prototype.substr.call(receiver,1,1)!=='\ud800')throw 'raw receiver';
"#);}

#[test]
fn string_slicing_receiver_order_capture_and_abrupt_identity(){check(r#"
for(var name of ['slice','substring','substr']){var trace='',receiver={[Symbol.toPrimitive]:function(h){trace+='R'+h;return 123n;}},start={[Symbol.toPrimitive]:function(h){trace+='S'+h;return 1;}},end={[Symbol.toPrimitive]:function(h){trace+='E'+h;return 2;}};if(String.prototype[name].call(receiver,start,end)!==(name==='substr'?'23':'2')||trace!=='RstringSnumberEnumber')throw 'receiver bounds order';
var marker={},caught=undefined,reads=0;try{String.prototype[name].call({toString:function(){throw marker;}},{valueOf:function(){reads++;return 0;}},{valueOf:function(){reads++;return 0;}});}catch(e){caught=e;}if(caught!==marker||reads!==0)throw 'receiver abrupt';
var text='A\ud800B',capture={toString:function(){return text;}};if(String.prototype[name].call(capture,{valueOf:function(){text='changed';return 1;}},name==='substr'?1:2)!=='\ud800')throw 'captured receiver';}
"#);}

#[test]
fn string_slicing_receiver_refusal_precedes_bounds_and_recovers(){
 for method in METHODS{for mode in ["size","work","retained"]{
  let mut r=Runtime::for_capacity_test();let arg=r.execute("var calls=0,bound={valueOf:function(){calls++;return 0;}};bound;",&mut NoHost).unwrap();let cap=r.limits.capacity.string_bytes;let heap=r.limits.heap.retained_values;r.begin_job();let retained=r.value_bytes;let objects=r.objects.len();
  if mode=="size"{r.limits.capacity.string_bytes=127;r.copy_bytes=128;}else if mode=="work"{r.copy_bytes=255;}else{r.limits.heap.retained_values=retained+127;}
  let initial=r.copy_bytes;let fault=r.prototype_builtin(Builtin::StringMethod(method),&[arg.clone(),arg],Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap_err();assert!(fault.exception.is_none());
  if mode=="work"{assert!(fault.message.contains("String/copy work limit"),"{}",fault.message);let report=r.work_attribution.failure_report().unwrap();assert!(report.contains("First rejected: category=conversion-output; requested=128;"),"{report}");}else{assert!(fault.message.contains(if mode=="size"{"String limit"}else{"receiver workspace limit"}),"{}",fault.message);assert_eq!(initial-r.copy_bytes,128);assert!(r.work_attribution.failure_report().is_none());}
  assert_eq!(r.value_bytes,retained);assert_eq!(r.objects.len(),objects);clean(&r);r.limits.capacity.string_bytes=cap;r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(calls!==0||String.prototype.slice.call(123n,-2)!=='23')throw 'slicing receiver recovery';",&mut NoHost).unwrap();clean(&r);
 }}
}

#[test]
fn string_slicing_receiver_exact_retained_fit_and_empty_result_refund(){
 for method in METHODS{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;r.limits.heap.retained_values=before+128;r.begin_job();let result=r.prototype_builtin(Builtin::StringMethod(method),&[Value::Number(f64::INFINITY),Value::Number(f64::INFINITY)],Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap();assert!(matches!(result,Value::String(s) if s.is_empty()));assert_eq!(r.value_bytes,before);clean(&r);
 }
}

#[test]
fn string_slicing_receiver_callback_publication_survives_second_numeric_error(){
 fn setup()->(Runtime,Value,Value){let mut r=Runtime::for_capacity_test();r.execute("var published='',start={valueOf:function(){published+='S';return 0;}},end={valueOf:function(){published+='E';return Symbol();}};",&mut NoHost).unwrap();let start=r.execute("start;",&mut NoHost).unwrap();let end=r.execute("end;",&mut NoHost).unwrap();r.begin_job();(r,start,end)}
 for method in METHODS{
  let(mut r,start,end)=setup();let(mut control,control_start,control_end)=setup();assert_eq!(control.binary_number(&control_start,&mut NoHost).unwrap(),0.0);assert!(control.binary_number(&control_end,&mut NoHost).unwrap_err().exception.is_some());
  let fault=r.prototype_builtin(Builtin::StringMethod(method),&[start,end],Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap_err();assert!(fault.exception.is_some());assert_eq!(r.value_bytes,control.value_bytes,"Refund only receiver storage, preserving both numeric callback effects and arena growth");clean(&r);clean(&control);r.begin_job();r.execute("if(published!=='SE'||String.prototype.substr.call(123n,-2,1)!=='2')throw 'published recovery';",&mut NoHost).unwrap();clean(&r);
 }
}

#[test]
fn string_slicing_receiver_intrinsic_realms_and_native_authority(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("for(var name of ['slice','substring','substr']){var f=ChildString.prototype[name],calls=0,bound={valueOf:function(){calls++;return 0;}};for(var receiver of [null,undefined,Symbol()]){var caught=undefined;try{f.call(receiver,bound,bound);}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype||calls!==0)throw 'foreign error';}}if(ChildString.prototype.slice.call(123n,-2)!=='23'||Object.getPrototypeOf([])!==Array.prototype)throw 'realm restore';",&mut NoHost).unwrap();clean(&r);
 for method in METHODS{let fault=r.prototype_builtin(Builtin::StringMethod(method),&[Value::Number(0.0)],Value::Host(42),&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);clean(&r);r.begin_job();r.execute("if(String.prototype.substring.call(123n,2,1)!=='2')throw 'native recovery';",&mut NoHost).unwrap();clean(&r);}
}
