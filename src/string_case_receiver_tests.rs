//! Original checked receiver admission for trim and default case methods.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
const METHODS:[&str;5]=["trim","trimStart","trimEnd","toLowerCase","toUpperCase"];
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}

#[test]
fn string_case_receiver_actual_primitives_boxed_and_raw_neighbors(){check(r#"
for(var name of ['trim','trimStart','trimEnd','toLowerCase','toUpperCase']){var f=String.prototype[name];for(var v of [true,false,123,0,NaN,Infinity,12n,new String(' Ab ')]){if(f.call(v)!==f.call(String(v)))throw 'generic receiver';}}
var receiver={toString:function(){return ' \ud800a ';}};if(String.prototype.trim.call(receiver)!=='\ud800a'||String.prototype.trimStart.call(receiver)!=='\ud800a '||String.prototype.trimEnd.call(receiver)!==' \ud800a'||String.prototype.toLowerCase.call(receiver)!==' \ud800a '||String.prototype.toUpperCase.call(receiver)!==' \ud800A ')throw 'raw receiver';
"#);}

#[test]
fn string_case_receiver_once_ignored_arguments_and_abrupt_identity(){check(r#"
for(var name of ['trim','trimStart','trimEnd','toLowerCase','toUpperCase']){var trace='',receiver={[Symbol.toPrimitive]:function(h){trace+='R'+h;return 12n;}},unused={valueOf:function(){throw 'unused number';},toString:function(){throw 'unused string';}};if(String.prototype[name].call(receiver,unused)!=='12'||trace!=='Rstring')throw 'receiver once';var marker={},caught=undefined;try{String.prototype[name].call({toString:function(){throw marker;}},unused);}catch(e){caught=e;}if(caught!==marker)throw 'receiver abrupt';}
"#);}

#[test]
fn string_case_receiver_size_output_and_retained_preflight_refund(){
 for method in METHODS{for mode in ["size","work","retained"]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let cap=r.limits.capacity.string_bytes;let heap=r.limits.heap.retained_values;r.begin_job();if mode=="size"{r.limits.capacity.string_bytes=127;r.copy_bytes=128;}else if mode=="work"{r.copy_bytes=255;}else{r.limits.heap.retained_values=before+127;}
  let initial=r.copy_bytes;let fault=r.prototype_builtin(Builtin::StringMethod(method),&[],Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap_err();assert!(fault.exception.is_none());
  if mode=="work"{assert!(fault.message.contains("String/copy work limit"),"{}",fault.message);let report=r.work_attribution.failure_report().unwrap();assert!(report.contains("First rejected: category=conversion-output; requested=128;"),"{report}");}else{assert!(fault.message.contains(if mode=="size"{"String limit"}else{"receiver workspace limit"}),"{}",fault.message);assert_eq!(initial-r.copy_bytes,128);assert!(r.work_attribution.failure_report().is_none());}
  assert_eq!(r.value_bytes,before);clean(&r);r.limits.capacity.string_bytes=cap;r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(String.prototype.trim.call(12n)!=='12')throw 'case receiver recovery';",&mut NoHost).unwrap();clean(&r);
 }}
}

#[test]
fn string_case_receiver_exact_fit_accounts_actual_receiver_and_result(){
 for digits in ["12".to_owned(),"9".repeat(128)]{
  let receiver=Value::BigInt(digits.clone().into());let backing=receiver.script_text().unwrap().capacity();let mut result_probe=String::new();result_probe.try_reserve_exact(digits.len()).unwrap();let total=backing+result_probe.capacity();
  // Formatting may overallocate a short receiver; measure its real backing.
  // The independent output reservation must coexist with that entire backing.
  for method in METHODS{for headroom in [total-1,total]{let mut r=Runtime::for_capacity_test();let before=r.value_bytes;r.limits.heap.retained_values=before+headroom;r.begin_job();let result=r.prototype_builtin(Builtin::StringMethod(method),&[],receiver.clone(),&mut NoHost);
   if headroom==total{assert!(matches!(result.unwrap(),Value::String(s) if s==digits));}else{let fault=result.unwrap_err();let label=match method{"toLowerCase"=>"String lowercase workspace","toUpperCase"=>"String uppercase workspace",_=>"String trim workspace"};assert!(fault.exception.is_none()&&fault.message.contains(label),"{}",fault.message);}
   assert_eq!(r.value_bytes,before);clean(&r);
  }}
 }
}

#[test]
fn string_case_receiver_later_output_refusal_preserves_conversion_publication(){
 fn setup()->(Runtime,Value){let mut r=Runtime::for_capacity_test();let source=format!("var published=0,receiver={{toString:function(){{published++;return {}n;}}}};receiver;","9".repeat(128));let receiver=r.execute(&source,&mut NoHost).unwrap();r.begin_job();(r,receiver)}
 for method in METHODS{
  let(mut r,receiver)=setup();let(mut control,control_receiver)=setup();let primitive=control.primitive_with_hint(control_receiver,true,&mut NoHost).unwrap();assert!(matches!(primitive,Value::BigInt(_)));let heap=r.limits.heap.retained_values;r.limits.heap.retained_values=control.value_bytes+128;
  let fault=r.prototype_builtin(Builtin::StringMethod(method),&[],receiver,&mut NoHost).unwrap_err();let label=match method{"toLowerCase"=>"String lowercase workspace","toUpperCase"=>"String uppercase workspace",_=>"String trim workspace"};assert!(fault.exception.is_none()&&fault.message.contains(label),"{}",fault.message);assert_eq!(r.value_bytes,control.value_bytes,"Only captured receiver storage is refunded; author publication remains");clean(&r);clean(&control);r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(published!==1||String.prototype.toUpperCase.call(12n)!=='12')throw 'publication recovery';",&mut NoHost).unwrap();clean(&r);
 }
}

#[test]
fn string_case_receiver_intrinsic_realms_and_native_authority(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("for(var name of ['trim','trimStart','trimEnd','toLowerCase','toUpperCase']){var f=ChildString.prototype[name],unused={valueOf:function(){throw 'ignored number';},toString:function(){throw 'ignored text';}};for(var receiver of [null,undefined,Symbol()]){var caught=undefined;try{f.call(receiver,unused);}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'foreign error';}}if(ChildString.prototype.trim.call(12n)!=='12'||Object.getPrototypeOf([])!==Array.prototype)throw 'realm restore';",&mut NoHost).unwrap();clean(&r);
 for method in METHODS{let fault=r.prototype_builtin(Builtin::StringMethod(method),&[],Value::Host(42),&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);clean(&r);r.begin_job();r.execute("if(String.prototype.trimEnd.call(12n)!=='12')throw 'native recovery';",&mut NoHost).unwrap();clean(&r);}
}
