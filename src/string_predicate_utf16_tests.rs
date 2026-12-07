//! Original primitive-needle UTF-16 predicate and checked-position witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}

#[test]
fn string_predicate_utf16_raw_scalar_midpair_empty_and_missing_needles(){check(r#"
var s='a\ud800b😀c\udfff';
if(!s.includes('\ud800b')||!s.includes('\ude00',4)||s.includes('\ud800',2)||!s.startsWith('\ud800b',1)||!s.startsWith('\ude00',4)||!s.endsWith('c\udfff')||!s.endsWith('\ud83d',4)||s.endsWith('\ud800',3))throw 'exact units';
for(var method of ['includes','startsWith','endsWith']){if(!s[method]('',Infinity)||!s[method]('',-Infinity)||s[method]('missing'))throw 'empty/missing';}
if(!'😀'.includes('\ud83d')||!'😀'.endsWith('\ude00')||!'😀'.startsWith('\ud83d')||!'x\ud800'.endsWith('\ud800'))throw 'scalar/raw';
"#);}

#[test]
fn string_predicate_utf16_primitive_needles_positions_and_numeric_errors(){check(r#"
for(var pair of [[undefined,'undefined'],[null,'null'],[true,'true'],[BigInt(12),'12'],[12,'12']])for(var method of ['includes','startsWith','endsWith'])if(!String.prototype[method].call(pair[1],pair[0]))throw 'primitive needle';
if(!'abcabc'.startsWith('a',NaN)||!'abcabc'.startsWith('b',1.9)||!'abcabc'.startsWith('a',-2)||'abcabc'.startsWith('a',Infinity)||!'abcabc'.endsWith('c',undefined)||!'abcabc'.endsWith('c',Infinity)||!'abcabc'.endsWith('b',2.9)||'abcabc'.endsWith('c',-1)||!'abcabc'.includes('a',NaN)||'abcabc'.includes('a',Infinity))throw 'positions';
for(var method of ['includes','startsWith','endsWith'])for(var value of [Symbol('position'),BigInt(0)]){var caught;try{'abc'[method]('a',value);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'numeric error';}
"#);}

#[test]
fn string_predicate_utf16_generic_receiver_order_reentry_and_captured_values(){check(r#"
for(var method of ['includes','startsWith','endsWith']){var trace='',receiver={toString:function(){trace+='r';return 'a\ud800a';}},position={valueOf:function(){trace+='p';receiver.toString=function(){throw 'reread';};if(!'z\ud800'.endsWith('\ud800'))throw 'reentry';return method==='endsWith'?2:1;}};if(!String.prototype[method].call(receiver,'\ud800',position)||trace!=='rp')throw 'conversion order';}
var reads=0,position={valueOf:function(){reads++;return 0;}};if(!String.prototype.includes.call({[Symbol.toPrimitive]:function(h){if(h!=='string')throw 'hint';return '\ud800';}},'\ud800',position)||reads!==1)throw 'string hint';
"#);}

#[test]
fn string_predicate_utf16_abrupt_conversion_identity_and_skip_order(){check(r#"
for(var method of ['includes','startsWith','endsWith']){var calls=0,position={valueOf:function(){calls++;return 0;}},caught;try{'abc'[method](Symbol(),position);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'needle before position';var marker={},receiver={toString:function(){throw marker;}};caught=undefined;try{String.prototype[method].call(receiver,'a',position);}catch(e){caught=e;}if(caught!==marker||calls)throw 'receiver first';position.valueOf=function(){calls++;throw marker;};caught=undefined;try{'abc'[method]('a',position);}catch(e){caught=e;}if(caught!==marker||calls!==1)throw 'position identity';caught=undefined;try{String.prototype[method].call(null,'a',position);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls!==1)throw 'null receiver';}
"#);}

#[test]
fn string_predicate_utf16_native_position_and_needle_authority_denial(){
 struct Denied;
 impl Host for Denied {
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(88)}
  fn validate_window_access(&self,_:Option<u32>,_:u32)->Result<(),String>{Err("predicate position owner denied".into())}
  fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("denied getter")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("denied setter")}
  fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("denied call")}
 }
 for method in ["includes","startsWith","endsWith"] {
  let mut r=Runtime::for_test();let before=r.value_bytes;
  let error=r.string_predicate_value(&Value::StringUnits(vec![0xd800]),method,&[Value::StringUnits(vec![0xd800]),Value::Host(42)],&mut Denied).unwrap_err();
  assert!(error.message.contains("No conversion permission or hook read was granted"),"{}",error.message);assert!(error.exception.is_none());assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
  r.begin_job();r.execute("var probe={},called=false,position={valueOf:function(){called=true;return 0;}};",&mut NoHost).unwrap();let probe=Value::Host(42);let position=r.binding_value(r.global_environment,"position").unwrap();
  let error=r.string_predicate_value(&Value::String("abc".into()),method,&[probe,position],&mut Denied).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("denied"),"{}",error.message);assert!(matches!(r.binding_value(r.global_environment,"called").unwrap(),Value::Bool(false)));assert!(r.transient_registration_is_empty());
 }
}

#[test]
fn string_predicate_utf16_workspace_copy_steps_and_repeated_prefix_work_refund(){
 for method in ["includes","startsWith","endsWith"] {
  let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let receiver=Value::StringUnits(vec![0xd800;128]);let needle=Value::StringUnits(vec![0xd800]);
  for mode in ["capture","units","copy","steps"] {r.limits.heap=heap;r.begin_job();match mode{"capture"=>r.limits.heap.retained_values=bytes,"units"=>r.limits.heap.retained_values=bytes+8,"copy"=>r.copy_bytes=0,_=>r.steps=0};let fault=r.string_predicate_value(&receiver,method,&[needle.clone()],&mut NoHost).unwrap_err();assert!(fault.exception.is_none(),"{method}/{mode}");assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}
  r.limits.heap=heap;r.begin_job();assert!(matches!(r.string_predicate_value(&receiver,method,&[needle],&mut NoHost).unwrap(),Value::Bool(true)));assert_eq!(r.value_bytes,bytes);
  r.limits.heap.retained_values=bytes;r.begin_job();assert!(matches!(r.string_predicate_value(&receiver,method,&[Value::String(String::new())],&mut NoHost).unwrap(),Value::Bool(true)));assert_eq!(r.value_bytes,bytes);
 }
 let mut r=Runtime::for_test();let before=r.value_bytes;r.begin_job();r.copy_bytes=5000;let fault=r.string_predicate_value(&Value::String("a".repeat(512)),"includes",&[Value::String(format!("{}b","a".repeat(255)))],&mut NoHost).unwrap_err();assert!(fault.message.contains("String/copy work limit"),"{}",fault.message);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
}

#[test]
fn string_predicate_utf16_late_workspace_refusal_preserves_position_publication(){
 for method in ["includes","startsWith","endsWith"] {
  let mut r=Runtime::for_test();r.execute("var published='before',position={valueOf:function(){published='position';return 2048;}};",&mut NoHost).unwrap();let position=r.binding_value(r.global_environment,"position").unwrap();let bytes=r.value_bytes;let heap=r.limits.heap;
  r.limits.heap.retained_values=bytes+1024;r.begin_job();let fault=r.string_predicate_value(&Value::StringUnits(vec![0xd800;4096]),method,&[Value::StringUnits(vec![0xd800]),position],&mut NoHost).unwrap_err();assert!(fault.message.contains("workspace limit"),"{}",fault.message);assert!(r.value_bytes<=bytes+1024);assert!(r.transient_registration_is_empty());
  r.limits.heap=heap;r.begin_job();assert_eq!(r.binding_value(r.global_environment,"published").unwrap().to_text(),"position");r.execute("if(!'x\\ud800'.endsWith('\\ud800'))throw 'fresh recovery';",&mut NoHost).unwrap();
 }
}

#[test]
fn string_predicate_utf16_fatal_position_callback_restores_roots_and_effects(){
 let mut r=Runtime::for_test();r.execute("var published,position={valueOf:function(){published={kept:7};while(true){}}};",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("'x\\ud800'.includes('\\ud800',position);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute("if(published.kept!==7||!'x\\ud800'.includes('\\ud800'))throw 'fatal recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn string_predicate_utf16_actual_intrinsic_realm_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
 for name in ["String","TypeError"] {let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute(r#"for(var method of ['includes','startsWith','endsWith']){var f=ChildString.prototype[method],d=Object.getOwnPropertyDescriptor(ChildString.prototype,method);if(f.name!==method||f.length!==1||d.enumerable||!d.writable||!d.configurable||Object.hasOwn(f,'prototype')||!f.call('\ud800','\ud800'))throw 'foreign metadata';var caught;try{f.call('x','x',Symbol());}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'realm restore';}"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
