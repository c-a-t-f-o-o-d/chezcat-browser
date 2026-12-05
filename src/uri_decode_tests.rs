//! Original exact URI decoding, strict percent UTF-8 and resource witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self, _:u32, _:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn uri_decode_utf16_all_literal_single_surrogates_are_preserved(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;
 for unit in 0xd800..=0xdfff { for component in [false,true] {r.begin_job();let result=r.decode_uri_value(&Value::StringUnits(vec![unit]),component).unwrap();assert!(matches!(result,Value::StringUnits(ref s) if s==&[unit]),"{unit:#06x}/{component}");assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}}
}
#[test]
fn uri_decode_utf16_literals_utf8_reserved_spelling_nonrecursive_and_primitives(){
 check(r#"for(var f of [decodeURI,decodeURIComponent]){var raw='a\ud800%20\udfff%C3%A9%F0%9F%98%80%00';if(f(raw)!=='a\ud800 \udfffé😀\u0000'||f('%252F')!=='%2F'||f('\ud83d\ude00')!=='😀')throw 'exact units';if(f(undefined)!=='undefined'||f(null)!=='null'||f(BigInt(12))!=='12'||f(true)!=='true'||f('')!=='')throw 'primitive';}var escaped='%3b%2f%3F%3a%40%26%3d%2B%24%2c%23';if(decodeURI(escaped)!==escaped||decodeURIComponent(escaped)!==';/?:@&=+$,#'||decodeURI('%41%25')!=='A%')throw 'reserved spelling';"#);
}
#[test]
fn uri_decode_utf16_malformed_percent_utf8_never_publishes_partial_output(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;
 for text in ["%","%1","%GG","%u0041","%80","%C0%AF","%C1%BF","%C2","%C2A0","%C2%20","%E0%80%AF","%ED%A0%80","%ED%BF%BF","%EF%BF","%F0%80%80%AF","%F4%90%80%80","%F5%80%80%80","%FF","%E2%82x"] {for component in [false,true]{r.begin_job();let mut units=vec![0xd800,0x61];units.extend(text.encode_utf16());let fault=r.decode_uri_value(&Value::StringUnits(units),component).unwrap_err();assert!(matches!(fault.exception.as_deref(),Some(Exception::Error("URIError"))),"{text}/{component}: {}",fault.message);assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}}
 check(r#"for(var f of [decodeURI,decodeURIComponent]){var output='unchanged',caught;try{output=f('good%20'.repeat(512)+'%ED%A0%80');}catch(e){caught=e;}if(output!=='unchanged'||!(caught instanceof URIError))throw 'partial output';}"#);
}
#[test]
fn uri_decode_utf16_conversion_once_hint_reentry_abrupt_identity_and_native_denial(){
 check(r#"for(var f of [decodeURI,decodeURIComponent]){var calls=0,receiver={[Symbol.toPrimitive]:function(h){calls++;if(h!=='string'||decodeURIComponent('%41')!=='A')throw 'hint/reentry';return 'a\ud800%20';}};if(f(receiver)!=='a\ud800 '||calls!==1)throw 'conversion';var marker={},caught;try{f({toString:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'identity';caught=undefined;try{f(Symbol());}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'symbol';}"#);
 let mut r=Runtime::for_test();let fault=r.builtin(Builtin::DecodeUri(true),&[Value::Host(42)],&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());assert!(r.transient_registration_is_empty());
}
#[test]
fn uri_decode_utf16_size_workspace_copy_steps_midoutput_refund_and_recovery(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let cap=r.limits.capacity.string_bytes;let value=Value::StringUnits(vec![0xd800;128]);
 for mode in ["size","workspace","copy","scan","midoutput"] {r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();match mode{"size"=>r.limits.capacity.string_bytes=255,"workspace"=>r.limits.heap.retained_values=bytes,"copy"=>r.copy_bytes=0,"scan"=>r.steps=0,_=>r.steps=131};let fault=r.decode_uri_value(&value,true).unwrap_err();assert!(fault.exception.is_none(),"{mode}");assert_eq!(r.value_bytes,bytes,"{mode}: {}",fault.message);assert!(r.transient_registration_is_empty());}
 r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();let result=r.decode_uri_value(&value,true).unwrap();assert!(matches!(result,Value::StringUnits(ref s) if s==&vec![0xd800;128]));assert_eq!(r.value_bytes,bytes);
}
#[test]
fn uri_decode_utf16_output_refusal_preserves_conversion_publication(){
 let mut r=Runtime::for_test();r.execute("var published='before',source='A'.repeat(4096)+'\\ud800',receiver={toString:function(){published='converted';return source;}};",&mut NoHost).unwrap();let receiver=r.binding_value(r.global_environment,"receiver").unwrap();let bytes=r.value_bytes;let heap=r.limits.heap;r.limits.heap.retained_values=bytes+1024;r.begin_job();let fault=r.builtin(Builtin::DecodeUri(true),&[receiver],&mut NoHost).unwrap_err();assert!(fault.message.contains("workspace limit"),"{}",fault.message);assert!(r.value_bytes<=bytes+1024);assert!(r.transient_registration_is_empty());r.limits.heap=heap;r.begin_job();assert_eq!(r.binding_value(r.global_environment,"published").unwrap().to_text(),"converted");r.execute("if(decodeURIComponent('%41')!=='A')throw 'recovery';",&mut NoHost).unwrap();
}
#[test]
fn uri_decode_utf16_uri_errors_continue_microtasks_but_fatal_conversion_restores_roots(){
 let mut r=Runtime::for_test();r.execute("var caught=0,tail=0;Promise.resolve().then(function(){try{decodeURI('%ED%A0%80');}catch(e){if(!(e instanceof URIError))throw e;caught++;}finally{caught+=10;}});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());assert!(!r.has_microtasks());r.begin_job();r.execute("if(caught!==11||tail!==1)throw 'queue';var published,receiver={toString:function(){published={kept:9};while(true){}}};",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("decodeURI(receiver);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==9||decodeURIComponent('%41')!=='A')throw 'fresh job';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn uri_decode_utf16_actual_intrinsic_realm_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["decodeURI","decodeURIComponent","URIError","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute(r#"for(var pair of [[ChilddecodeURI,'decodeURI'],[ChilddecodeURIComponent,'decodeURIComponent']]){var f=pair[0];if(f.name!==pair[1]||f.length!==1||Object.hasOwn(f,'prototype')||f('%41')!=='A')throw 'metadata';var caught;try{f('%ED%A0%80');}catch(e){caught=e;}if(!(caught instanceof ChildURIError)||Object.getPrototypeOf([])!==Array.prototype)throw 'URI realm';caught=undefined;try{f(Symbol());}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||f('\ud800')!=='\ud800')throw 'conversion realm';}"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
