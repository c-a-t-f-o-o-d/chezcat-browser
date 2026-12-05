//! Original exact URI encoding, abrupt completion and resource witnesses.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn uri_encode_utf16_all_single_surrogates_are_uri_errors_without_output(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;
 for unit in 0xd800..=0xdfff{for component in [false,true]{r.begin_job();let fault=r.encode_uri_value(&Value::StringUnits(vec![unit]),component).unwrap_err();assert!(matches!(fault.exception.as_deref(),Some(Exception::Error("URIError"))),"{unit:#06x}/{component}");assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}}
}
#[test]
fn uri_encode_utf16_pairs_scalar_equivalence_reserved_sets_and_primitives(){
 check(r#"if(encodeURIComponent('A\u00e9\ud83d\ude00 /?#')!=='A%C3%A9%F0%9F%98%80%20%2F%3F%23'||encodeURI('A\u00e9\ud83d\ude00 /?#')!=='A%C3%A9%F0%9F%98%80%20/?#')throw 'utf8';var reserved=';/?:@&=+$,#';if(encodeURI(reserved)!==reserved||encodeURIComponent(reserved)!=='%3B%2F%3F%3A%40%26%3D%2B%24%2C%23')throw 'reserved sets';var safe="AZaz09-_.!~*'()";if(encodeURI(safe)!==safe||encodeURIComponent(safe)!==safe||encodeURIComponent('%')!=='%25')throw 'unescaped';if(encodeURI(undefined)!=='undefined'||encodeURI(null)!=='null'||encodeURIComponent(BigInt(12))!=='12'||encodeURI(true)!=='true'||encodeURIComponent('')!=='')throw 'primitive';"#);
 let mut r=Runtime::for_test();for component in [false,true]{r.begin_job();let v=Value::StringUnits(vec![0x61,0xd83d,0xde00,0x2f]);assert_eq!(r.encode_uri_value(&v,component).unwrap().to_text(),if component{"a%F0%9F%98%80%2F"}else{"a%F0%9F%98%80/"});}
}
#[test]
fn uri_encode_utf16_conversion_once_abrupt_identity_late_surrogate_and_native_denial(){
 check(r#"for(var f of [encodeURI,encodeURIComponent]){var calls=0,receiver={[Symbol.toPrimitive]:function(h){calls++;if(h!=='string'||encodeURIComponent('a b')!=='a%20b')throw 'hint/reentry';return 'a\ud800';}},caught;try{f(receiver);}catch(e){caught=e;}if(!(caught instanceof URIError)||calls!==1)throw 'ordered URI error';var marker={};caught=undefined;try{f({toString:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'conversion identity';caught=undefined;try{f(Symbol());}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'symbol';var out='unchanged';caught=undefined;try{out=f('a'.repeat(4096)+'\udfff');}catch(e){caught=e;}if(out!=='unchanged'||!(caught instanceof URIError))throw 'no partial result';}"#);
 let mut r=Runtime::for_test();let fault=r.builtin(Builtin::EncodeUri(true),&[Value::Host(42)],&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());assert!(r.transient_registration_is_empty());
}
#[test]
fn uri_encode_utf16_output_size_workspace_copy_steps_and_midoutput_refund(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let cap=r.limits.capacity.string_bytes;let value=Value::StringUnits(vec![0x20;128]);
 for mode in ["size","workspace","copy","scan","midoutput"]{r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();match mode{"size"=>r.limits.capacity.string_bytes=383,"workspace"=>r.limits.heap.retained_values=bytes,"copy"=>r.copy_bytes=0,"scan"=>r.steps=0,_=>r.steps=516};let fault=r.encode_uri_value(&value,true).unwrap_err();assert!(fault.exception.is_none(),"{mode}");assert_eq!(r.value_bytes,bytes,"{mode}: {}",fault.message);assert!(r.transient_registration_is_empty());}
 r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();assert_eq!(r.encode_uri_value(&value,true).unwrap().to_text(),"%20".repeat(128));assert_eq!(r.value_bytes,bytes);
}
#[test]
fn uri_encode_utf16_late_output_refusal_keeps_conversion_publication(){
 let mut r=Runtime::for_test();r.execute("var published='before',source=' '.repeat(4096),receiver={toString:function(){published='converted';return source;}};",&mut NoHost).unwrap();let receiver=r.binding_value(r.global_environment,"receiver").unwrap();let bytes=r.value_bytes;let heap=r.limits.heap;r.limits.heap.retained_values=bytes+1024;r.begin_job();let fault=r.builtin(Builtin::EncodeUri(true),&[receiver],&mut NoHost).unwrap_err();assert!(fault.message.contains("workspace limit"),"{}",fault.message);assert!(r.value_bytes<=bytes+1024);assert!(r.transient_registration_is_empty());r.limits.heap=heap;r.begin_job();assert_eq!(r.binding_value(r.global_environment,"published").unwrap().to_text(),"converted");r.execute("if(encodeURIComponent('a b')!=='a%20b')throw 'recovery';",&mut NoHost).unwrap();
}
#[test]
fn uri_encode_utf16_caught_uri_error_keeps_microtask_queue_and_rejection_identity(){
 let mut r=Runtime::for_test();r.execute("var caught=0,tail=0,rejected=0;Promise.resolve().then(function(){try{encodeURI('a\\ud800');}catch(e){if(!(e instanceof URIError))throw e;caught++;}finally{caught+=10;}});Promise.resolve().then(function(){tail++;});Promise.resolve().then(function(){return encodeURIComponent('\\udfff');}).catch(function(e){if(!(e instanceof URIError))throw e;rejected++;});",&mut NoHost).unwrap();let messages=r.microtask_checkpoint(&mut NoHost).unwrap();assert!(messages.is_empty(),"{messages:?}");assert!(!r.has_microtasks());r.begin_job();r.execute("if(caught!==11||tail!==1||rejected!==1)throw 'queue continuation';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn uri_encode_utf16_fatal_conversion_restores_roots_and_effects(){
 let mut r=Runtime::for_test();r.execute("var published,receiver={toString:function(){published={kept:9};while(true){}}};",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("encodeURI(receiver);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==9||encodeURIComponent('a b')!=='a%20b')throw 'fresh job';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn uri_encode_utf16_actual_intrinsic_error_realm_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["encodeURI","encodeURIComponent","URIError","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute(r#"for(var pair of [[ChildencodeURI,'encodeURI'],[ChildencodeURIComponent,'encodeURIComponent']]){var f=pair[0];if(f.name!==pair[1]||f.length!==1||Object.hasOwn(f,'prototype')||f('a b')!=='a%20b')throw 'metadata';var caught;try{f('\ud800');}catch(e){caught=e;}if(!(caught instanceof ChildURIError)||Object.getPrototypeOf([])!==Array.prototype)throw 'URI realm';caught=undefined;try{f(Symbol());}catch(e){caught=e;}if(!(caught instanceof ChildTypeError))throw 'conversion realm';}"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
