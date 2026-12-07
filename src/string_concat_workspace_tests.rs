//! Original exact concat boundaries and retained workspace witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self, _:u32, _:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}

#[test]
fn string_concat_workspace_primitive_conversion_exact_fit_and_recovery(){
 for needle in [Value::String("x".repeat(128)),Value::StringUnits(vec![0xd800;64]),Value::BigInt("9".repeat(128).into()),Value::Bool(false)] {
  let mut r=Runtime::for_capacity_test();let n=if matches!(needle,Value::Bool(_)){5}else{needle.bytes()};let budget=if matches!(needle,Value::Bool(_)){7*n}else{8*n};let before=r.value_bytes;
  r.begin_job();r.copy_bytes=budget;
  let result=r.string_primitive_concat(Value::String(String::new()),&[needle],&mut NoHost).unwrap();
  assert_eq!(result.bytes(),n);assert_eq!(r.copy_bytes,0);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
  r.begin_job();assert_eq!(r.string_primitive_concat(Value::String("a".into()),&[Value::String("b".into())],&mut NoHost).unwrap().to_text(),"ab");assert_eq!(r.value_bytes,before);
 }
}
#[test]
fn string_concat_workspace_all_literal_surrogates_preserved_on_both_sides(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;
 for unit in 0xd800..=0xdfff { for before in [false,true] {r.begin_job();let (left,right,expected)=if before {(Value::String("x".into()),Value::StringUnits(vec![unit]),vec![120,unit])} else {(Value::StringUnits(vec![unit]),Value::String("x".into()),vec![unit,120])};let result=r.string_primitive_concat(left,&[right],&mut NoHost).unwrap();assert!(matches!(result,Value::StringUnits(ref s) if s==&expected),"{unit:#06x}/{before}");assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}}
}
#[test]
fn string_concat_workspace_pair_boundaries_varargs_order_mutation_and_reentry(){
 check(r#"if('\ud83d'.concat('\ude00')!=='😀'||'\ude00'.concat('\ud83d')!=='\ude00\ud83d'||'a\ud800'.concat('','x','\udfff')!=='a\ud800x\udfff'||'é'.concat('😀','\u0000')!=='é😀\u0000')throw 'boundaries';var order='',b={toString:function(){throw 'old hook';}},a={[Symbol.toPrimitive]:function(h){order+='a:'+h+';';b.toString=function(){order+='b;';return '\udfff';};if('x'.concat('y')!=='xy')throw 'reentry';return '\ud800';}},receiver={toString:function(){order+='receiver;';return 'R';}};if(String.prototype.concat.call(receiver,a,b)!=='R\ud800\udfff'||order!=='receiver;a:string;b;')throw 'ordered captures';if('x'.concat(1,true,null,undefined,BigInt(3))!=='x1truenullundefined3')throw 'primitives';"#);
}
#[test]
fn string_concat_workspace_abrupt_identity_symbol_and_native_denial_skip_later_hooks(){
 check(r#"var marker={},later=0,arg={toString:function(){throw marker;}},tail={toString:function(){later++;return 'tail';}},caught;try{'\ud800'.concat(arg,tail);}catch(e){caught=e;}if(caught!==marker||later!==0)throw 'identity';caught=undefined;try{'x'.concat(Symbol(),tail);}catch(e){caught=e;}if(!(caught instanceof TypeError)||later!==0)throw 'symbol';"#);
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let fault=r.string_primitive_concat(Value::String("prefix".into()),&[Value::Host(42)],&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());
}
#[test]
fn string_concat_workspace_exact_bytes_copy_steps_midoutput_refund_and_recovery(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let cap=r.limits.capacity.string_bytes;
 for mode in ["size","workspace","copy","scan","midoutput"] {r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();match mode{"size"=>r.limits.capacity.string_bytes=257,"workspace"=>r.limits.heap.retained_values=bytes+256,"copy"=>r.copy_bytes=0,"scan"=>r.steps=0,_=>r.steps=140};let fault=r.string_primitive_concat(Value::StringUnits(vec![0xd800;128]),&[Value::String("x".into())],&mut NoHost).unwrap_err();assert!(fault.exception.is_none(),"{mode}");assert_eq!(r.value_bytes,bytes,"{mode}: {}",fault.message);assert!(r.transient_registration_is_empty());}
 r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();assert_eq!(r.string_primitive_concat(Value::StringUnits(vec![0xd83d]),&[Value::StringUnits(vec![0xde00])],&mut NoHost).unwrap().to_text(),"😀");assert_eq!(r.value_bytes,bytes);
}
#[test]
fn string_concat_workspace_captured_prefix_remains_charged_during_author_callback(){
 fn setup()->(Runtime,Value){let mut r=Runtime::for_test();r.execute("var entered=0,published,argument={toString:function(){entered++;published='B'.repeat(2048);return 'x';}};",&mut NoHost).unwrap();let argument=r.binding_value(r.global_environment,"argument").unwrap();let bytes=r.value_bytes;r.limits.heap.retained_values=bytes+5000;r.begin_job();(r,argument)}
 let (mut r,argument)=setup();let (mut refusal,control_argument)=setup();assert_eq!(r.value_bytes,refusal.value_bytes);
 // A standalone conversion with the prefix's 4096 bytes removed from available
 // headroom must hit the same callback refusal and retain the same bookkeeping.
 refusal.limits.heap.retained_values-=4096;
 let control_fault=refusal.primitive_with_hint(control_argument,true,&mut NoHost).unwrap_err();
 let fault=r.string_primitive_concat(Value::String("A".repeat(4096)),&[argument],&mut NoHost).unwrap_err();assert!(fault.exception.is_none());assert!(fault.message.contains("workspace limit"),"{}",fault.message);assert_eq!(fault.message,format!("String repeat workspace limit reached ({} bytes).",r.limits.heap.retained_values));assert_eq!(control_fault.message,format!("String repeat workspace limit reached ({} bytes).",refusal.limits.heap.retained_values));assert_eq!(r.value_bytes,refusal.value_bytes);assert!(r.transient_registration_is_empty());r.begin_job();assert_eq!(r.binding_value(r.global_environment,"entered").unwrap().to_text(),"1");assert!(matches!(r.binding_value(r.global_environment,"published").unwrap(),Value::Undefined));
 // Fresh identical callbacks and the same original heap limit succeed without
 // the prefix. Compare retained publications/bookkeeping to direct conversion,
 // rather than incorrectly refunding author-created runtime storage.
 let (mut empty,argument)=setup();let (mut direct,control_argument)=setup();assert_eq!(empty.limits.heap.retained_values,direct.limits.heap.retained_values);let expected=direct.primitive_with_hint(control_argument,true,&mut NoHost).unwrap();assert_eq!(empty.string_primitive_concat(Value::String(String::new()),&[argument],&mut NoHost).unwrap().to_text(),expected.to_text());assert_eq!(empty.value_bytes,direct.value_bytes);assert!(empty.transient_registration_is_empty());empty.limits.heap.retained_values=Runtime::for_test().limits.heap.retained_values;empty.begin_job();empty.execute("if(entered!==1||published.length!==2048)throw 'capture recovery';",&mut NoHost).unwrap();
}
#[test]
fn string_concat_workspace_output_refusal_keeps_argument_publication_and_skips_tail(){
 fn setup()->(Runtime,Value,Value){let mut r=Runtime::for_test();r.execute("var published='before',tail=0,a={toString:function(){published='converted';return '\\ud800';}},b={toString:function(){tail++;return 'later';}};",&mut NoHost).unwrap();let a=r.binding_value(r.global_environment,"a").unwrap();let b=r.binding_value(r.global_environment,"b").unwrap();r.limits.heap.retained_values=r.value_bytes+6000;r.begin_job();(r,a,b)}
 let (mut r,a,b)=setup();let (mut control,control_a,_)=setup();let converted=control.primitive_with_hint(control_a,true,&mut NoHost).unwrap();assert!(matches!(converted,Value::StringUnits(ref units) if units==&[0xd800]));let fault=r.string_primitive_concat(Value::String("A".repeat(4096)),&[a,b],&mut NoHost).unwrap_err();assert!(fault.message.contains("workspace limit"),"{}",fault.message);assert_eq!(r.value_bytes,control.value_bytes,"Only callback publications and its runtime bookkeeping remain");assert!(r.transient_registration_is_empty());r.limits.heap.retained_values=Runtime::for_test().limits.heap.retained_values;r.begin_job();r.execute("if(published!=='converted'||tail!==0||'ok'.concat('!')!=='ok!')throw 'publication';",&mut NoHost).unwrap();
}
#[test]
fn string_concat_workspace_fatal_argument_conversion_restores_roots_and_effects(){
 let mut r=Runtime::for_test();r.execute("var published,argument={toString:function(){published={kept:9};while(true){}}};",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("'prefix'.concat(argument);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==9||'ß'.concat('\\ud800')!=='ß\\ud800')throw 'fresh job';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn string_concat_workspace_actual_intrinsic_realm_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute(r#"var f=ChildString.prototype.concat,d=Object.getOwnPropertyDescriptor(ChildString.prototype,'concat');if(f.name!=='concat'||f.length!==1||Object.hasOwn(f,'prototype')||d.enumerable||!d.writable||!d.configurable||f.call('\ud800','x')!=='\ud800x')throw 'metadata';for(var bad of [null,undefined]){var caught;try{f.call(bad);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'receiver realm';}var caught;try{f.call('x',Symbol());}catch(e){caught=e;}if(!(caught instanceof ChildTypeError))throw 'argument realm';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
