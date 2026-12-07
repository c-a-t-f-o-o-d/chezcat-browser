//! Original String.raw checked conversion and temporary backing witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
#[test]
fn string_raw_conversion_actual_bigint_raw_order_and_abrupt_identity(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
var trace='',raw={length:2,get 0(){trace+='0';return {[Symbol.toPrimitive]:function(h){trace+='A'+h;return 12n;}};},get 1(){trace+='1';return '\udc00';}},sub={[Symbol.toPrimitive]:function(h){trace+='B'+h;return '\ud800';}};
if(String.raw({raw:raw},sub)!=='12\ud800\udc00'||trace!=='0AstringBstring1')throw 'raw ordered conversion';
if(String.raw({raw:[12n,34n]},56n)!=='125634'||String.raw({raw:['A','B']},{toString:function(){return 12n;}})!=='A12B')throw 'BigInt pieces';
var marker={},caught=undefined;try{String.raw({raw:['A',{toString:function(){throw marker;}}]},'x');}catch(e){caught=e;}if(caught!==marker)throw 'abrupt identity';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn string_raw_conversion_known_bigint_preflight_refund_and_recovery(){
 for mode in ["size","work","retained"]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let cap=r.limits.capacity.string_bytes;let heap=r.limits.heap.retained_values;r.begin_job();if mode=="size"{r.limits.capacity.string_bytes=127;r.copy_bytes=128;}else if mode=="work"{r.copy_bytes=255;}else{r.limits.heap.retained_values=before+127;}
  let initial=r.copy_bytes;let mut units=Vec::new();let mut owned=0;let e=r.raw_append(&mut units,Value::BigInt("9".repeat(128).into()),&mut owned,&mut NoHost).unwrap_err();assert!(e.exception.is_none());
  if mode=="work"{assert!(e.message.contains("String/copy work limit"));assert!(r.work_attribution.failure_report().unwrap().contains("First rejected: category=conversion-output; requested=128;"));}else{assert!(e.message.contains(if mode=="size"{"String limit"}else{"String.raw workspace limit"}),"{}",e.message);assert_eq!(initial-r.copy_bytes,128);assert!(r.work_attribution.failure_report().is_none());}
  assert_eq!(r.value_bytes,before);assert_eq!(owned,0);assert!(units.is_empty());clean(&r);r.limits.capacity.string_bytes=cap;r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(String.raw({raw:[12n]})!=='12')throw 'raw recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn string_raw_conversion_actual_temporary_capacity_shares_staging(){
 for raw in [false,true]{for short in [false,true]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let mut scalar=String::with_capacity(64);scalar.push('A');let mut raw_units=Vec::with_capacity(32);raw_units.push(0xd800);let backing=if raw{raw_units.capacity()*2}else{scalar.capacity()};r.limits.heap.retained_values=before+backing+2-usize::from(short);r.begin_job();
  let mut units=Vec::new();let mut owned=0;let result=r.raw_append(&mut units,if raw{Value::StringUnits(raw_units)}else{Value::String(scalar)},&mut owned,&mut NoHost);
  if short{let e=result.unwrap_err();assert!(e.exception.is_none()&&e.message.contains("String.raw workspace limit"));assert_eq!(owned,0);assert!(units.is_empty());assert_eq!(r.value_bytes,before);}else{result.unwrap();assert_eq!(units,vec![if raw{0xd800}else{65}]);assert_eq!(owned,units.capacity()*2);assert_eq!(r.value_bytes,before+owned);r.value_bytes-=owned;assert_eq!(r.value_bytes,before);}
  clean(&r);
 }}
}
#[test]
fn string_raw_conversion_late_refusal_preserves_staging_and_author_effects(){
 fn setup()->(Runtime,Value){let mut r=Runtime::for_capacity_test();let source=r.execute(&format!("var published=0,piece={{toString:function(){{published++;return {}n;}}}};piece;","9".repeat(128)),&mut NoHost).unwrap();r.begin_job();(r,source)}
 let(mut r,piece)=setup();let(mut control,control_piece)=setup();assert!(matches!(control.primitive_with_hint(control_piece,true,&mut NoHost).unwrap(),Value::BigInt(_)));let mut units=Vec::new();let mut owned=0;r.raw_append(&mut units,Value::String("A".into()),&mut owned,&mut NoHost).unwrap();let prior_owned=owned;let heap=r.limits.heap.retained_values;r.limits.heap.retained_values=control.value_bytes+prior_owned+127;
 let e=r.raw_append(&mut units,piece,&mut owned,&mut NoHost).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("String.raw workspace limit"));assert_eq!(owned,prior_owned);assert_eq!(units,vec![65]);assert_eq!(r.value_bytes,control.value_bytes+owned);r.value_bytes-=owned;assert_eq!(r.value_bytes,control.value_bytes);clean(&r);clean(&control);r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(published!==1||String.raw({raw:['A','B']},12n)!=='A12B')throw 'author raw recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn string_raw_conversion_intrinsic_realms_and_native_authority(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("for(var source of [{raw:[Symbol()]},{raw:['A','B']}]){var caught=undefined;try{ChildString.raw(source,Symbol());}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'foreign raw error';}if(ChildString.raw({raw:[12n]})!=='12'||Object.getPrototypeOf({})!==Object.prototype)throw 'raw realm restore';",&mut NoHost).unwrap();clean(&r);
 let before=r.value_bytes;let mut units=Vec::new();let mut owned=0;let e=r.raw_append(&mut units,Value::Host(42),&mut owned,&mut NoHost).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("No conversion permission or hook read was granted"));assert_eq!(r.value_bytes,before);assert_eq!(owned,0);assert!(units.is_empty());clean(&r);r.begin_job();r.execute("if(String.raw({raw:[12n]})!=='12')throw 'raw native recovery';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn string_raw_conversion_formatted_bigint_capacity_and_partial_staging_refund(){
 for short in [false,true]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let heap=r.limits.heap.retained_values;let receiver=Value::BigInt("12".into());let backing=receiver.script_text().unwrap().capacity();
  r.limits.heap.retained_values=before+backing+4-usize::from(short);r.begin_job();let mut units=Vec::new();let mut owned=0;let result=r.raw_append(&mut units,receiver,&mut owned,&mut NoHost);
  if short{let e=result.unwrap_err();assert!(e.exception.is_none()&&e.message.contains("String.raw workspace limit"),"{}",e.message);assert_eq!(units,vec![49]);assert_eq!(owned,2);}else{result.unwrap();assert_eq!(units,vec![49,50]);assert_eq!(owned,4);}
  assert_eq!(owned,units.capacity()*2);assert_eq!(r.value_bytes,before+owned);r.value_bytes-=owned;assert_eq!(r.value_bytes,before);clean(&r);r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(String.raw({raw:[12n]})!=='12')throw 'formatted backing recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
