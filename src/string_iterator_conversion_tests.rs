//! Original String iterator conversion admission and persistent backing witnesses.
use super::*;
use super::iterator_protocol::Op;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn drain(r:&mut Runtime,id:usize)->String{let mut s=String::new();while let Some(v)=r.next_native_iterator(id,&mut NoHost).unwrap(){s.push_str(&v.script_text().unwrap());}s}
#[test]
fn string_iterator_conversion_actual_generic_raw_and_observable_order(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
var iter=String.prototype[Symbol.iterator];
for(var v of [true,false,123,NaN,Infinity,12n,new String('A😀')]){var it=iter.call(v),s='',step;while(!(step=it.next()).done)s+=step.value;if(s!==String(v))throw 'generic iterator';}
var log='',source={[Symbol.toPrimitive]:function(h){log+=h;return 'A\ud800😀\udfff';}},it=iter.call(source),a=Array.from(it);if(log!=='string'||a.length!==4||a[1]!=='\ud800'||a[2]!=='😀'||a[3]!=='\udfff'||!it.next().done||!it.next().done)throw 'exact capture and completion';
var marker={},caught=undefined;try{iter.call({toString:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'conversion abrupt';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn string_iterator_conversion_known_bigint_preflight_and_recovery(){
 for mode in ["size","work","retained"]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let objects=r.objects.len();let cap=r.limits.capacity.string_bytes;let heap=r.limits.heap.retained_values;r.begin_job();
  if mode=="size"{r.limits.capacity.string_bytes=127;r.copy_bytes=128;}else if mode=="work"{r.copy_bytes=255;}else{r.limits.heap.retained_values=before+127;}
  let initial=r.copy_bytes;let e=r.iterator_builtin(Op::String,Value::BigInt("9".repeat(128).into()),&mut NoHost).unwrap_err();assert!(e.exception.is_none());
  if mode=="work"{assert!(e.message.contains("String/copy work limit"));assert!(r.work_attribution.failure_report().unwrap().contains("First rejected: category=conversion-output; requested=128;"));}else{assert!(e.message.contains(if mode=="size"{"String limit"}else{"receiver workspace limit"}),"{}",e.message);assert_eq!(initial-r.copy_bytes,128);assert!(r.work_attribution.failure_report().is_none());}
  assert_eq!(r.objects.len(),objects);assert_eq!(r.value_bytes,before);clean(&r);r.limits.capacity.string_bytes=cap;r.limits.heap.retained_values=heap;r.begin_job();let Value::Object(id)=r.iterator_builtin(Op::String,Value::BigInt("12".into()),&mut NoHost).unwrap() else{panic!("iterator")};assert_eq!(drain(&mut r,id),"12");assert_eq!(r.value_bytes,before);clean(&r);
 }
}
#[test]
fn string_iterator_conversion_exact_work_and_object_refusal_publish_nothing(){
 for mode in ["short-work","object","exact"]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let objects=r.objects.len();r.limits.heap.retained_values=before+128;r.begin_job();r.copy_bytes=if mode=="short-work"{383}else{384};if mode=="object"{r.limits.heap.objects=objects;}
  let result=r.iterator_builtin(Op::String,Value::BigInt("9".repeat(128).into()),&mut NoHost);
  if mode=="exact"{let Value::Object(id)=result.unwrap() else{panic!("iterator")};assert_eq!(r.copy_bytes,0);assert_eq!(r.value_bytes,before+128);r.begin_job();assert_eq!(drain(&mut r,id),"9".repeat(128));assert_eq!(r.value_bytes,before);assert!(r.next_native_iterator(id,&mut NoHost).unwrap().is_none());assert_eq!(r.value_bytes,before);}else{let e=result.unwrap_err();assert!(e.exception.is_none());assert!(e.message.contains(if mode=="object"{"Object identity limit"}else{"String/copy work limit"}),"{}",e.message);if mode=="short-work"{assert!(r.work_attribution.failure_report().unwrap().contains("First rejected: category=other; requested=128;"));}assert_eq!(r.objects.len(),objects);assert_eq!(r.value_bytes,before);}
  clean(&r);
 }
}
#[test]
fn string_iterator_conversion_actual_backing_owned_once_and_released(){
 for raw in [false,true]{for short in [false,true]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let objects=r.objects.len();let mut scalar=String::with_capacity(64);scalar.push('A');let mut units=Vec::with_capacity(32);units.push(0xd800);
  let backing=if raw{units.capacity()*2}else{scalar.capacity()};r.limits.heap.retained_values=before+backing-usize::from(short);r.begin_job();
  let result=r.iterator_builtin(Op::String,if raw{Value::StringUnits(units)}else{Value::String(scalar)},&mut NoHost);
  if short{let e=result.unwrap_err();assert!(e.exception.is_none()&&e.message.contains("Retained value limit"));assert_eq!(r.objects.len(),objects);assert_eq!(r.value_bytes,before);}else{let Value::Object(id)=result.unwrap() else{panic!("iterator")};assert_eq!(r.value_bytes,before+backing);let value=r.next_native_iterator(id,&mut NoHost).unwrap().unwrap();if raw{assert!(matches!(value,Value::StringUnits(v) if v==[0xd800]));}else{assert!(matches!(value,Value::String(v) if v=="A"));}assert_eq!(r.value_bytes,before+backing);assert!(r.next_native_iterator(id,&mut NoHost).unwrap().is_none());assert_eq!(r.value_bytes,before);assert!(r.next_native_iterator(id,&mut NoHost).unwrap().is_none());assert_eq!(r.value_bytes,before);}
  clean(&r);
 }}
}
#[test]
fn string_iterator_conversion_refusal_preserves_author_effects(){
 fn setup()->(Runtime,Value){let mut r=Runtime::for_capacity_test();let receiver=r.execute(&format!("var published=0,source={{toString:function(){{published++;return {}n;}}}};source;","9".repeat(128)),&mut NoHost).unwrap();r.begin_job();(r,receiver)}
 let(mut r,source)=setup();let(mut control,control_source)=setup();assert!(matches!(control.primitive_with_hint(control_source,true,&mut NoHost).unwrap(),Value::BigInt(_)));let heap=r.limits.heap.retained_values;let objects=r.objects.len();r.limits.heap.retained_values=control.value_bytes+127;
 let e=r.iterator_builtin(Op::String,source,&mut NoHost).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("receiver workspace limit"));assert_eq!(r.value_bytes,control.value_bytes);assert_eq!(r.objects.len(),objects);clean(&r);clean(&control);r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(published!==1||Array.from(String.prototype[Symbol.iterator].call(12n)).join('')!=='12')throw 'author recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn string_iterator_conversion_intrinsic_realms_and_native_authority(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["String","TypeError","Object"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("var f=ChildString.prototype[Symbol.iterator];for(var v of [null,undefined,Symbol()]){var caught=undefined;try{f.call(v);}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'foreign error';}var step=f.call(12n).next();if(step.value!=='1'||Object.getPrototypeOf(step)!==ChildObject.prototype||Object.getPrototypeOf({})!==Object.prototype)throw 'iterator realm restore';",&mut NoHost).unwrap();clean(&r);
 let e=r.iterator_builtin(Op::String,Value::Host(42),&mut NoHost).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("No conversion permission or hook read was granted"),"{}",e.message);clean(&r);r.begin_job();r.execute("if(Array.from('😀').length!==1)throw 'native recovery';",&mut NoHost).unwrap();clean(&r);
}
