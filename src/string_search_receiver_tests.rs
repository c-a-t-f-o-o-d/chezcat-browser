//! Original checked receiver capture for String search methods.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
const METHODS:[&str;5]=["includes","startsWith","endsWith","indexOf","lastIndexOf"];
fn predicate(method:&str)->bool{matches!(method,"includes"|"startsWith"|"endsWith")}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}

#[test]
fn string_search_receiver_actual_bigint_raw_and_distinct_positions(){check(r#"
if(!String.prototype.includes.call(123n,2n)||!String.prototype.startsWith.call(123n,1n)||!String.prototype.endsWith.call(123n,3n)||String.prototype.indexOf.call(123n,2n)!==1||String.prototype.lastIndexOf.call(121n,1n,NaN)!==2)throw 'BigInt search result';
for(var name of ['includes','startsWith','endsWith','indexOf','lastIndexOf']){var f=String.prototype[name];for(var v of [true,false,123,0,NaN,Infinity,12n]){if(f.call(v,'')!==f.call(String(v),''))throw 'primitive receiver';}}
var receiver={toString:function(){return 'A\ud800B';}};if(!String.prototype.includes.call(receiver,'\ud800')||!String.prototype.startsWith.call(receiver,'\ud800',1)||!String.prototype.endsWith.call(receiver,'\ud800',2)||String.prototype.indexOf.call(receiver,'\ud800')!==1||String.prototype.lastIndexOf.call(receiver,'\ud800')!==1)throw 'raw receiver';
"#);}

#[test]
fn string_search_receiver_order_match_gate_and_abrupt_identity(){check(r#"
for(var name of ['includes','startsWith','endsWith','indexOf','lastIndexOf']){var isPredicate=name==='includes'||name==='startsWith'||name==='endsWith',trace='',receiver={[Symbol.toPrimitive]:function(h){trace+='R'+h;return 123n;}},needle={get [Symbol.match](){trace+='M';return false;},[Symbol.toPrimitive]:function(h){trace+='S'+h;return 2n;}},position={[Symbol.toPrimitive]:function(h){trace+='P'+h;return name==='endsWith'?2:1;}};var result=String.prototype[name].call(receiver,needle,position);if(result!==(isPredicate?true:1)||trace!==('Rstring'+(isPredicate?'M':'')+'SstringPnumber'))throw 'ordered search capture';
var marker={},caught=undefined,reads=0,badNeedle={get [Symbol.match](){reads++;return false;},toString:function(){reads++;return '';}};try{String.prototype[name].call({toString:function(){throw marker;}},badNeedle,{valueOf:function(){reads++;return 0;}});}catch(e){caught=e;}if(caught!==marker||reads!==0)throw 'receiver abrupt';}
"#);}

#[test]
fn string_search_receiver_refusal_precedes_all_hooks_and_recovers(){
 for method in METHODS{for mode in ["size","work","retained"]{
  let mut r=Runtime::for_capacity_test();let arg=r.execute("var calls=0,arg={get [Symbol.match](){calls++;return false;},toString:function(){calls++;return '';},valueOf:function(){calls++;return 0;}};arg;",&mut NoHost).unwrap();let cap=r.limits.capacity.string_bytes;let heap=r.limits.heap.retained_values;r.begin_job();let retained=r.value_bytes;let objects=r.objects.len();
  if mode=="size"{r.limits.capacity.string_bytes=127;r.copy_bytes=128;}else if mode=="work"{r.copy_bytes=255;}else{r.limits.heap.retained_values=retained+127;}
  let initial=r.copy_bytes;let fault=r.prototype_builtin(Builtin::StringMethod(method),&[arg.clone(),arg],Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap_err();assert!(fault.exception.is_none());
  if mode=="work"{assert!(fault.message.contains("String/copy work limit"),"{}",fault.message);let report=r.work_attribution.failure_report().unwrap();assert!(report.contains("First rejected: category=conversion-output; requested=128;"),"{report}");}else{assert!(fault.message.contains(if mode=="size"{"String limit"}else{"receiver workspace limit"}),"{}",fault.message);assert_eq!(initial-r.copy_bytes,128);assert!(r.work_attribution.failure_report().is_none());}
  assert_eq!(r.value_bytes,retained);assert_eq!(r.objects.len(),objects);clean(&r);r.limits.capacity.string_bytes=cap;r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(calls!==0||String.prototype.indexOf.call(123n,2n)!==1)throw 'search receiver recovery';",&mut NoHost).unwrap();clean(&r);
 }}
}

#[test]
fn string_search_receiver_exact_fit_empty_needle_refunds_without_scan_storage(){
 for method in METHODS{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;r.limits.heap.retained_values=before+128;r.begin_job();let result=r.prototype_builtin(Builtin::StringMethod(method),&[Value::String(String::new())],Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap();
  if predicate(method){assert!(matches!(result,Value::Bool(true)));}else{assert!(matches!(result,Value::Number(n) if n==if method=="lastIndexOf"{128.0}else{0.0}));}assert_eq!(r.value_bytes,before);clean(&r);
 }
}

#[test]
fn string_search_receiver_callback_publication_survives_search_conversion_error(){
 fn setup()->(Runtime,Value){let mut r=Runtime::for_capacity_test();let arg=r.execute("var published='',needle={get [Symbol.match](){published+='M';return false;},toString:function(){published+='S';return Symbol();}};needle;",&mut NoHost).unwrap();r.begin_job();(r,arg)}
 for method in METHODS{
  let(mut r,arg)=setup();let(mut control,control_arg)=setup();if predicate(method){assert!(!control.string_predicate_is_regexp(&control_arg,&mut NoHost).unwrap());}let primitive=control.primitive_with_hint(control_arg,true,&mut NoHost).unwrap();assert!(control.string_primitive_text(primitive).unwrap_err().exception.is_some());
  let fault=r.prototype_builtin(Builtin::StringMethod(method),&[arg],Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap_err();assert!(fault.exception.is_some());assert_eq!(r.value_bytes,control.value_bytes,"Refund only receiver backing, preserving protocol callback publication and arena growth");clean(&r);clean(&control);r.begin_job();let expected=if predicate(method){"MS"}else{"S"};assert_eq!(r.execute("published;",&mut NoHost).unwrap().to_text(),expected);r.begin_job();r.execute("if(!String.prototype.includes.call(123n,2n))throw 'publication recovery';",&mut NoHost).unwrap();clean(&r);
 }
}

#[test]
fn string_search_receiver_intrinsic_realms_and_native_authority(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("for(var name of ['includes','startsWith','endsWith','indexOf','lastIndexOf']){var f=ChildString.prototype[name],calls=0,arg={get [Symbol.match](){calls++;return false;},toString:function(){calls++;return '';},valueOf:function(){calls++;return 0;}};for(var receiver of [null,undefined,Symbol()]){var caught=undefined;try{f.call(receiver,arg,arg);}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype||calls!==0)throw 'foreign error';}}if(ChildString.prototype.indexOf.call(123n,2n)!==1||Object.getPrototypeOf([])!==Array.prototype)throw 'realm restore';",&mut NoHost).unwrap();clean(&r);
 for method in METHODS{let fault=r.prototype_builtin(Builtin::StringMethod(method),&[Value::String(String::new())],Value::Host(42),&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);clean(&r);r.begin_job();r.execute("if(!String.prototype.endsWith.call(123n,3n))throw 'native recovery';",&mut NoHost).unwrap();clean(&r);}
}
