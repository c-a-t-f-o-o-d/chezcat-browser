//! Original receiver admission for exact String well-formed methods.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
const METHODS:[&str;2]=["isWellFormed","toWellFormed"];
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}

#[test]
fn string_well_formed_receiver_actual_primitives_raw_and_once_only_conversion(){check(r#"
for(var v of [true,false,123,0,NaN,Infinity,12n,new String('A😀')]){if(!String.prototype.isWellFormed.call(v)||String.prototype.toWellFormed.call(v)!==String(v))throw 'generic receiver';}
var receiver={toString:function(){return 'A\ud800😀\udfffB';}};if(String.prototype.isWellFormed.call(receiver)!==false||String.prototype.toWellFormed.call(receiver)!=='A\ufffd😀\ufffdB'||!String.prototype.isWellFormed.call({toString:function(){return 'A\ufffdB';}}))throw 'raw scalar boundary';
for(var name of ['isWellFormed','toWellFormed']){var trace='',value={[Symbol.toPrimitive]:function(h){trace+='R'+h;return 12n;}},unused={valueOf:function(){throw 'unused number';},toString:function(){throw 'unused text';}};if(String.prototype[name].call(value,unused)!==(name==='isWellFormed'?true:'12')||trace!=='Rstring')throw 'receiver once';var marker={},caught=undefined;try{String.prototype[name].call({toString:function(){throw marker;}},unused);}catch(e){caught=e;}if(caught!==marker)throw 'receiver abrupt';}
"#);}

#[test]
fn string_well_formed_receiver_preflight_size_work_retained_and_recovery(){
 for method in METHODS{for mode in ["size","work","retained"]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let cap=r.limits.capacity.string_bytes;let heap=r.limits.heap.retained_values;r.begin_job();if mode=="size"{r.limits.capacity.string_bytes=127;r.copy_bytes=128;}else if mode=="work"{r.copy_bytes=255;}else{r.limits.heap.retained_values=before+127;}
  let initial=r.copy_bytes;let fault=r.prototype_builtin(Builtin::StringMethod(method),&[],Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap_err();assert!(fault.exception.is_none());
  if mode=="work"{assert!(fault.message.contains("String/copy work limit"),"{}",fault.message);let report=r.work_attribution.failure_report().unwrap();assert!(report.contains("First rejected: category=conversion-output; requested=128;"),"{report}");}else{assert!(fault.message.contains(if mode=="size"{"String limit"}else{"receiver workspace limit"}),"{}",fault.message);assert_eq!(initial-r.copy_bytes,128);assert!(r.work_attribution.failure_report().is_none());}
  assert_eq!(r.value_bytes,before);clean(&r);r.limits.capacity.string_bytes=cap;r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(!String.prototype.isWellFormed.call(12n)||String.prototype.toWellFormed.call(12n)!=='12')throw 'wellformed receiver recovery';",&mut NoHost).unwrap();clean(&r);
 }}
}

#[test]
fn string_well_formed_receiver_single_backing_exact_fit_and_final_work_charge(){
 for method in METHODS{let required=if method=="isWellFormed"{384}else{512};for allowance in [required-1,required]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;r.limits.heap.retained_values=before+128;r.begin_job();r.copy_bytes=allowance;let result=r.prototype_builtin(Builtin::StringMethod(method),&[],Value::BigInt("9".repeat(128).into()),&mut NoHost);
  if allowance==required{let value=result.unwrap();if method=="isWellFormed"{assert!(matches!(value,Value::Bool(true)));}else{assert!(matches!(value,Value::String(s) if s=="9".repeat(128)));}assert_eq!(r.copy_bytes,0);}else{let fault=result.unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("String/copy work limit"),"{}",fault.message);let report=r.work_attribution.failure_report().unwrap();assert!(report.contains(if method=="isWellFormed"{"First rejected: category=character-index-scan; requested=128;"}else{"First rejected: category=conversion-output; requested=128;"}),"{report}");}
  assert_eq!(r.value_bytes,before);clean(&r);
 }}
}

#[test]
fn string_well_formed_receiver_retained_refusal_preserves_author_conversion(){
 fn setup()->(Runtime,Value){let mut r=Runtime::for_capacity_test();let source=format!("var published=0,receiver={{toString:function(){{published++;return {}n;}}}};receiver;","9".repeat(128));let receiver=r.execute(&source,&mut NoHost).unwrap();r.begin_job();(r,receiver)}
 for method in METHODS{let(mut r,receiver)=setup();let(mut control,control_receiver)=setup();assert!(matches!(control.primitive_with_hint(control_receiver,true,&mut NoHost).unwrap(),Value::BigInt(_)));let heap=r.limits.heap.retained_values;r.limits.heap.retained_values=control.value_bytes+127;let fault=r.prototype_builtin(Builtin::StringMethod(method),&[],receiver,&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("receiver workspace limit"),"{}",fault.message);assert_eq!(r.value_bytes,control.value_bytes);clean(&r);clean(&control);r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(published!==1||String.prototype.toWellFormed.call(12n)!=='12')throw 'publication recovery';",&mut NoHost).unwrap();clean(&r);}
}

#[test]
fn string_well_formed_receiver_intrinsic_realms_and_native_authority(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("for(var name of ['isWellFormed','toWellFormed']){var f=ChildString.prototype[name];for(var receiver of [null,undefined,Symbol()]){var caught=undefined;try{f.call(receiver);}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'foreign error';}}if(!ChildString.prototype.isWellFormed.call(12n)||ChildString.prototype.toWellFormed.call(12n)!=='12'||Object.getPrototypeOf([])!==Array.prototype)throw 'realm restore';",&mut NoHost).unwrap();clean(&r);
 for method in METHODS{let fault=r.prototype_builtin(Builtin::StringMethod(method),&[],Value::Host(42),&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);clean(&r);r.begin_job();r.execute("if(!String.prototype.isWellFormed.call(12n))throw 'native recovery';",&mut NoHost).unwrap();clean(&r);}
}
