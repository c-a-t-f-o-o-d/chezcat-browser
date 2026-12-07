//! Original checked numeric-prefix input conversion witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn parse(r:&mut Runtime,int:bool,value:&Value)->Result<Value,Fault>{if int{r.parse_int_value(value,Some(&Value::Number(10.0)),&mut NoHost)}else{r.parse_float_value(value,&mut NoHost)}}
#[test]
fn numeric_prefix_conversion_actual_generic_raw_and_order(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
if(parseFloat(12n)!==12||parseInt(12n,10)!==12||parseFloat(' \u2028-12.5e1\ud800rest')!==-125||parseInt(' \u2028-0x1f\ud800',0)!==-31||1/parseInt('-0x',10)!==-Infinity||1/parseFloat('-0x')!==-Infinity)throw 'prefix neighbors';
var log='',input={[Symbol.toPrimitive]:function(h){log+='V'+h;return 12n;}},radix={[Symbol.toPrimitive]:function(h){log+='R'+h;return 10;}};if(parseInt(input,radix)!==12||log!=='VstringRnumber')throw 'ordered input radix';log='';if(parseFloat(input)!==12||log!=='Vstring')throw 'once input';
var marker={},caught=undefined;try{parseInt({toString:function(){throw marker;}},{valueOf:function(){throw 'later radix';}});}catch(e){caught=e;}if(caught!==marker)throw 'abrupt identity';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn numeric_prefix_conversion_known_bigint_preflight_refund_and_recovery(){
 for int in [false,true]{for mode in ["size","work","retained"]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let cap=r.limits.capacity.string_bytes;let heap=r.limits.heap.retained_values;r.begin_job();if mode=="size"{r.limits.capacity.string_bytes=127;r.copy_bytes=128;}else if mode=="work"{r.copy_bytes=255;}else{r.limits.heap.retained_values=before+127;}
  let initial=r.copy_bytes;let e=parse(&mut r,int,&Value::BigInt("9".repeat(128).into())).unwrap_err();assert!(e.exception.is_none());
  if mode=="work"{assert!(e.message.contains("String/copy work limit"));assert!(r.work_attribution.failure_report().unwrap().contains("First rejected: category=conversion-output; requested=128;"));}else{assert!(e.message.contains(if mode=="size"{"String limit"}else{"Numeric prefix workspace limit"}),"{}",e.message);assert_eq!(initial-r.copy_bytes,128);assert!(r.work_attribution.failure_report().is_none());}
  assert_eq!(r.value_bytes,before);clean(&r);r.limits.capacity.string_bytes=cap;r.limits.heap.retained_values=heap;r.begin_job();assert!(matches!(parse(&mut r,int,&Value::BigInt("12".into())).unwrap(),Value::Number(n) if n==12.0));assert_eq!(r.value_bytes,before);clean(&r);
 }}
}
#[test]
fn numeric_prefix_conversion_actual_formatted_backing_shares_prefix_scratch(){
 for int in [false,true]{for short in [false,true]{
  let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let value=Value::BigInt("12".into());let backing=value.script_text().unwrap().capacity();r.limits.heap.retained_values=before+backing+if int{0}else{2}-usize::from(short);r.begin_job();
  let result=parse(&mut r,int,&value);if short{let e=result.unwrap_err();assert!(e.exception.is_none()&&e.message.contains("Numeric prefix workspace limit"),"{}",e.message);}else{assert!(matches!(result.unwrap(),Value::Number(n) if n==12.0));}assert_eq!(r.value_bytes,before);clean(&r);
 }}
}
#[test]
fn numeric_prefix_conversion_refusal_keeps_author_effects_before_radix(){
 fn setup()->(Runtime,Value,Value){let mut r=Runtime::for_capacity_test();let source=r.execute(&format!("var published=0,radixRuns=0,input={{toString:function(){{published++;return {}n;}}}},radix={{valueOf:function(){{radixRuns++;return 10;}}}};input;","9".repeat(128)),&mut NoHost).unwrap();let radix=r.binding_value(r.global_environment,"radix").unwrap();r.begin_job();(r,source,radix)}
 for int in [false,true]{let(mut r,input,radix)=setup();let(mut control,control_input,_)=setup();assert!(matches!(control.primitive_with_hint(control_input,true,&mut NoHost).unwrap(),Value::BigInt(_)));let heap=r.limits.heap.retained_values;r.limits.heap.retained_values=control.value_bytes+127;
  let e=if int{r.parse_int_value(&input,Some(&radix),&mut NoHost)}else{r.parse_float_value(&input,&mut NoHost)}.unwrap_err();assert!(e.exception.is_none()&&e.message.contains("Numeric prefix workspace limit"));assert_eq!(r.value_bytes,control.value_bytes);clean(&r);clean(&control);r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(published!==1||radixRuns!==0||parseInt(12n,10)!==12||parseFloat(12n)!==12)throw 'numeric author recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn numeric_prefix_conversion_intrinsic_realms_and_native_authority(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["parseFloat","parseInt","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("for(var f of [ChildparseFloat,ChildparseInt]){var caught=undefined;try{f(Symbol());}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'numeric foreign error';if(f(12n)!==12||Object.getPrototypeOf({})!==Object.prototype)throw 'numeric realm restore';}",&mut NoHost).unwrap();clean(&r);
 for int in [false,true]{let before=r.value_bytes;let e=parse(&mut r,int,&Value::Host(42)).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("No conversion permission or hook read was granted"),"{}",e.message);assert_eq!(r.value_bytes,before);clean(&r);r.begin_job();assert!(matches!(parse(&mut r,int,&Value::BigInt("12".into())).unwrap(),Value::Number(n) if n==12.0));clean(&r);}
}
