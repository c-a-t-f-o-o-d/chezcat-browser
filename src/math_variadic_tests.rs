//! Original checked variadic Math staging and callback witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self, _:u32, _:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn math_variadic_workspace_identities_signed_zero_precedence_and_extremes(){
 check(r#"if(Math.min()!==Infinity||Math.max()!==-Infinity||!Object.is(Math.hypot(),0)||!Object.is(Math.hypot(-0,0),0)||!Object.is(Math.min(0,-0),-0)||!Object.is(Math.min(-0,0),-0)||!Object.is(Math.max(0,-0),0)||!Object.is(Math.max(-0,0),0))throw 'identities';if(Math.hypot(NaN,Infinity)!==Infinity||Math.hypot(-Infinity,NaN)!==Infinity||!Number.isNaN(Math.min(Infinity,NaN))||!Number.isNaN(Math.max(-Infinity,NaN))||!Number.isNaN(Math.hypot(undefined)))throw 'precedence';if(Math.hypot(3,4)!==5||Math.hypot(-3,0,4)!==5||Math.min(3,-4,9)!==-4||Math.max(3,-4,9)!==9)throw 'ordinary';if(Math.abs(Math.hypot(3e200,4e200)/5e200-1)>1e-15||Math.abs(Math.hypot(3e-200,4e-200)/5e-200-1)>1e-15||Math.hypot(Number.MIN_VALUE,0)!==Number.MIN_VALUE||!Number.isFinite(Math.hypot(1e308,1e308)))throw 'scaled';"#);
}
#[test]
fn math_variadic_workspace_all_conversions_once_order_reentry_and_late_throws(){
 check(r#"for(var name of ['hypot','min','max']){var log='',a={[Symbol.toPrimitive]:function(h){if(h!=='number'||Math.hypot(3,4)!==5)throw 'hint';log+='a';return NaN;}},b={valueOf:function(){log+='b';return Infinity;}},c={valueOf:function(){log+='c';return 4;}};var result=Math[name](a,b,c);if(log!=='abc'||(name==='hypot'?result!==Infinity:!Number.isNaN(result)))throw 'all before result';var marker={},caught;log='';try{Math[name](NaN,Infinity,{valueOf:function(){log+='x';throw marker;}},{valueOf:function(){log+='y';return 0;}});}catch(e){caught=e;}if(caught!==marker||log!=='x')throw 'late abrupt';for(var bad of [Symbol(),BigInt(1)]){caught=undefined;try{Math[name](Infinity,bad);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'numeric restriction';}}"#);
}
#[test]
fn math_variadic_workspace_refuses_before_hook_and_preserves_native_denial(){
 let mut r=Runtime::for_test();r.execute("var calls=0,argument={valueOf:function(){calls++;return 3;}};",&mut NoHost).unwrap();let argument=r.binding_value(r.global_environment,"argument").unwrap();let bytes=r.value_bytes;let heap=r.limits.heap;r.limits.heap.retained_values=bytes+7;r.begin_job();let fault=r.math_variadic_value("hypot",&[argument],&mut NoHost).unwrap_err();assert!(fault.message.contains("workspace limit"));assert_eq!(r.value_bytes,bytes);r.limits.heap=heap;r.begin_job();assert_eq!(r.binding_value(r.global_environment,"calls").unwrap().to_text(),"0");
 for name in ["hypot","min","max"] {r.begin_job();let fault=r.math_variadic_value(name,&[Value::Host(42)],&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}
}
#[test]
fn math_variadic_workspace_argument_work_steps_and_conversion_refund(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let cap=r.limits.capacity.arguments;let args=[Value::String("3".into()),Value::String("4".into())];
 for name in ["hypot","min","max"] {for mode in ["arguments","workspace","prework","conversionwork","steps"] {r.limits.heap=heap;r.limits.capacity.arguments=cap;r.begin_job();match mode{"arguments"=>r.limits.capacity.arguments=1,"workspace"=>r.limits.heap.retained_values=bytes+15,"prework"=>r.copy_bytes=0,"conversionwork"=>r.copy_bytes=96,_=>r.steps=0};let fault=r.math_variadic_value(name,&args,&mut NoHost).expect_err(mode);assert!(fault.exception.is_none());assert_eq!(r.value_bytes,bytes,"{name} {mode}: {}",fault.message);assert!(r.transient_registration_is_empty());}}
 r.limits.heap=heap;r.limits.capacity.arguments=cap;r.begin_job();assert_eq!(r.math_variadic_value("hypot",&args,&mut NoHost).unwrap().to_text(),"5");assert_eq!(r.value_bytes,bytes);
}
#[test]
fn math_variadic_workspace_exact_refund_preserves_callback_publications(){
 let setup="var published,argument={valueOf:function(){published={kept:7};return Math.hypot(3,4);}};";
 for name in ["hypot","min","max"] {let mut r=Runtime::for_test();r.execute(setup,&mut NoHost).unwrap();let argument=r.binding_value(r.global_environment,"argument").unwrap();let args=[argument,Value::Number(12.0)];let heap=r.limits.heap;let bytes=r.value_bytes;r.limits.heap.retained_values=bytes+16384;r.begin_job();let value=r.math_variadic_value(name,&args,&mut NoHost).unwrap();assert_eq!(value.to_text(),match name{"hypot"=>"13","min"=>"5",_=>"12"});let actual=r.value_bytes;assert!(r.transient_registration_is_empty());r.limits.heap=heap;r.begin_job();r.execute("if(published.kept!==7)throw 'publication';",&mut NoHost).unwrap();
 let mut control=Runtime::for_test();control.execute(setup,&mut NoHost).unwrap();let argument=control.binding_value(control.global_environment,"argument").unwrap();let bytes=control.value_bytes;control.limits.heap.retained_values=bytes+16384-16;control.begin_job();assert_eq!(control.binary_number(&argument,&mut NoHost).unwrap(),5.0);assert_eq!(control.binary_number(&Value::Number(12.0),&mut NoHost).unwrap(),12.0);assert_eq!(actual,control.value_bytes);assert!(control.transient_registration_is_empty());}
}
#[test]
fn math_variadic_workspace_late_abrupt_refunds_scratch_but_keeps_effects(){
 let setup="var published,marker={},first={valueOf:function(){published={kept:9};return Infinity;}},last={valueOf:function(){throw marker;}};";
 for name in ["hypot","min","max"] {let mut r=Runtime::for_test();r.execute(setup,&mut NoHost).unwrap();let first=r.binding_value(r.global_environment,"first").unwrap();let last=r.binding_value(r.global_environment,"last").unwrap();r.begin_job();let fault=r.math_variadic_value(name,&[first,last],&mut NoHost).unwrap_err();assert!(fault.exception.is_some());let actual=r.value_bytes;assert!(r.transient_registration_is_empty());r.begin_job();r.execute("if(published.kept!==9||Math.hypot(3,4)!==5)throw 'recovery';",&mut NoHost).unwrap();
 let mut control=Runtime::for_test();control.execute(setup,&mut NoHost).unwrap();let first=control.binding_value(control.global_environment,"first").unwrap();let last=control.binding_value(control.global_environment,"last").unwrap();control.begin_job();assert!(control.binary_number(&first,&mut NoHost).unwrap().is_infinite());let other=control.binary_number(&last,&mut NoHost).unwrap_err();assert_eq!(fault.message,other.message);assert_eq!(actual,control.value_bytes);assert!(control.transient_registration_is_empty());}
}
#[test]
fn math_variadic_workspace_fatal_conversion_roots_fresh_job_and_microtasks(){
 let mut r=Runtime::for_test();r.execute("var published,argument={valueOf:function(){published={kept:9};while(true){}}};",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("Math.hypot(argument);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==9)throw 'publication';var output,tail=0;Promise.resolve().then(function(){output=Math.hypot({valueOf:function(){return 3;}},4);});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();r.execute("if(output!==5||tail!==1)throw 'queue';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn math_variadic_workspace_intrinsic_realm_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["Math","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute(r#"for(var name of ['hypot','min','max']){var f=ChildMath[name],d=Object.getOwnPropertyDescriptor(ChildMath,name);if(f.name!==name||f.length!==2||Object.hasOwn(f,'prototype')||d.enumerable||!d.writable||!d.configurable||Object.getPrototypeOf(f)!==Object.getPrototypeOf(ChildMath.hypot))throw 'metadata';for(var bad of [Symbol(),BigInt(1)]){var caught;try{f(Infinity,bad);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'realm';}}if(ChildMath.hypot(3,4)!==5)throw 'result';var caught;try{new ChildMath.hypot();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'not constructor';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
