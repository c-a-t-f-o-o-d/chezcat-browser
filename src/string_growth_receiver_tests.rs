//! Original receiver admission and ordered growth-method conversion witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}

#[test]
fn string_growth_receiver_bigint_actual_methods_and_primitive_neighbors(){check(r#"
if(String.prototype.concat.call(12n,3n)!=='123'||String.prototype.repeat.call(12n,2)!=='1212')throw 'bigint concat/repeat';
if(String.prototype.padStart.call(12n,4,7n)!=='7712'||String.prototype.padEnd.call(12n,4,7n)!=='1277')throw 'bigint padding';
for(var v of [true,false,123,0,NaN,Infinity,12n]){if(String.prototype.concat.call(v)!==String(v)||String.prototype.repeat.call(v,1)!==String(v))throw 'primitive receiver';}
if(String.prototype.concat.call({toString:function(){return 'A\ud800';}},'\udc00')!=='A\u{10000}')throw 'raw receiver pair';
"#);}

#[test]
fn string_growth_receiver_order_zero_and_unused_filler(){check(r#"
var trace='',receiver={toString:function(){trace+='R';return 12n;}},arg={toString:function(){trace+='A';return 3n;}};
if(String.prototype.concat.call(receiver,arg)!=='123'||trace!=='RA')throw 'concat order';
var target={valueOf:function(){trace+='N';return 4;}},filler={toString:function(){trace+='F';return 7n;}};
for(var name of ['padStart','padEnd']){trace='';if(String.prototype[name].call(receiver,target,filler)!==(name==='padStart'?'7712':'1277')||trace!=='RNF')throw 'padding order';trace='';if(String.prototype[name].call(receiver,{valueOf:function(){trace+='N';return 1;}},filler)!=='12'||trace!=='RN')throw 'unused filler';}
trace='';if(String.prototype.repeat.call(receiver,{valueOf:function(){trace+='N';return 0;}})!==''||trace!=='RN')throw 'zero repeat order';
var marker={},caught,reads=0;try{String.prototype.repeat.call({toString:function(){throw marker;}},{valueOf:function(){reads++;return 0;}});}catch(e){caught=e;}if(caught!==marker||reads!==0)throw 'receiver abrupt first';
"#);}

#[test]
fn string_growth_receiver_size_and_output_work_refuse_before_arguments(){
 for method in ["concat","padStart","padEnd","repeat"]{for mode in ["size","work"]{
  let mut r=Runtime::for_capacity_test();let arg=r.execute("var calls=0,arg={toString:function(){calls++;return 'x';},valueOf:function(){calls++;return 0;}};arg;",&mut NoHost).unwrap();let cap=r.limits.capacity.string_bytes;r.begin_job();let retained=r.value_bytes;let objects=r.objects.len();
  if mode=="size"{r.limits.capacity.string_bytes=127;r.copy_bytes=128;}else{r.copy_bytes=255;}
  let fault=r.prototype_builtin(Builtin::StringMethod(method),&[arg.clone(),arg],Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap_err();
  assert!(fault.exception.is_none());if mode=="size"{assert!(fault.message.contains("String limit"),"{}",fault.message);assert_eq!(r.copy_bytes,0);assert!(r.work_attribution.failure_report().is_none());}else{assert!(fault.message.contains("String/copy work limit"),"{}",fault.message);let report=r.work_attribution.failure_report().unwrap();assert!(report.contains("First rejected: category=conversion-output; requested=128;"),"{report}");}
  assert_eq!(r.value_bytes,retained);assert_eq!(r.objects.len(),objects);clean(&r);
  r.limits.capacity.string_bytes=cap;r.begin_job();r.execute("if(calls!==0||String.prototype.repeat.call(12n,0)!==''||String.prototype.padEnd.call(12n,1)!=='12'||String.prototype.concat.call(12n,3n)!=='123')throw 'fresh receiver recovery';",&mut NoHost).unwrap();clean(&r);
 }}
}

#[test]
fn string_growth_receiver_foreign_method_results_and_error_realm(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
 for name in ["String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("for(var name of ['concat','padStart','padEnd','repeat']){var f=ChildString.prototype[name],calls=0,arg={valueOf:function(){calls++;return 0;},toString:function(){calls++;return 'x';}};for(var receiver of [null,undefined,Symbol()]){var caught=undefined;try{f.call(receiver,arg);}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype||calls!==0)throw 'foreign error order';}}if(ChildString.prototype.repeat.call(12n,2)!=='1212'||ChildString.prototype.padStart.call(12n,4,7n)!=='7712'||Object.getPrototypeOf([])!==Array.prototype)throw 'realm restore';",&mut NoHost).unwrap();assert_eq!(r.global_environment,0);assert_eq!(r.native_access_caller,None);clean(&r);
}

#[test]
fn string_growth_receiver_native_conversion_gate_and_fresh_recovery(){
 for method in ["concat","padStart","padEnd","repeat"]{
  let mut r=Runtime::for_capacity_test();let arg=r.execute("var calls=0,arg={valueOf:function(){calls++;return 0;},toString:function(){calls++;return 'x';}};arg;",&mut NoHost).unwrap();r.begin_job();
  let fault=r.prototype_builtin(Builtin::StringMethod(method),&[arg],Value::Host(42),&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);clean(&r);
  r.begin_job();r.execute("if(calls!==0||String.prototype.repeat.call(12n,2)!=='1212')throw 'native gate recovery';",&mut NoHost).unwrap();clean(&r);
 }
}

#[test]
fn string_growth_receiver_retained_preflight_and_exact_refund(){
 for headroom in [127,128]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let heap=r.limits.heap.retained_values;r.limits.heap.retained_values=before+headroom;r.begin_job();let work_before=r.copy_bytes;
  let result=r.prototype_builtin(Builtin::StringMethod("repeat"),&[Value::Number(0.0)],Value::BigInt("9".repeat(128).into()),&mut NoHost);
  if headroom==128{assert!(matches!(result.unwrap(),Value::String(s) if s.is_empty()));}else{let fault=result.unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("String growth receiver workspace limit"),"{}",fault.message);assert_eq!(work_before-r.copy_bytes,128,"Only legacy receiver input work is consumed before retained refusal");assert!(r.work_attribution.failure_report().is_none(),"Retained refusal precedes output-work admission");}
  assert_eq!(r.value_bytes,before);clean(&r);r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(String.prototype.repeat.call(12n,0)!=='')throw 'retained recovery';",&mut NoHost).unwrap();clean(&r);
 }
}

#[test]
fn string_growth_receiver_callback_publication_survives_later_refusal(){
 fn setup()->(Runtime,Value){let mut r=Runtime::for_capacity_test();let count=r.execute("var published='before',count={valueOf:function(){published='converted';return 2;}};count;",&mut NoHost).unwrap();r.limits.capacity.string_bytes=200;r.begin_job();(r,count)}
 let(mut r,count)=setup();let(mut control,control_count)=setup();assert_eq!(control.binary_number(&control_count,&mut NoHost).unwrap(),2.0);
 let fault=r.prototype_builtin(Builtin::StringMethod("repeat"),&[count],Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("String limit"),"{}",fault.message);assert_eq!(r.value_bytes,control.value_bytes,"Refund receiver backing only; preserve callback publication and arena bookkeeping");clean(&r);clean(&control);
 r.limits.capacity.string_bytes=Runtime::for_capacity_test().limits.capacity.string_bytes;r.begin_job();r.execute("if(published!=='converted'||String.prototype.repeat.call(12n,2)!=='1212')throw 'publication recovery';",&mut NoHost).unwrap();clean(&r);
}
