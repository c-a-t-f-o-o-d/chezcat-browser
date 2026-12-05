//! Original browser legacy code-unit escape/unescape witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self, _:u32, _:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn legacy_escape_utf16_allowlist_uppercase_hex_pairs_and_distinct_uri_encoding(){
 check(r##"if(escape('AZaz09_@*+-./')!=='AZaz09_@*+-./'||escape(' !"#$%&\'():;<=>?[\\]^`{|}~')!=='%20%21%22%23%24%25%26%27%28%29%3A%3B%3C%3D%3E%3F%5B%5C%5D%5E%60%7B%7C%7D%7E')throw 'allowlist';if(escape('\u0000\u000f\u007f\u00ff\u0100\uffff')!=='%00%0F%7F%FF%u0100%uFFFF'||escape('é😀\ud800')!=='%E9%uD83D%uDE00%uD800')throw 'units';if(encodeURIComponent('é😀')!=='%C3%A9%F0%9F%98%80'||unescape('%C3%A9')!=='\u00c3\u00a9'||unescape('%F0%9F%98%80')!=='\u00f0\u009f\u0098\u0080')throw 'not utf8';if(escape()!=='undefined'||unescape()!=='undefined'||escape(null)!=='null'||escape(BigInt(12))!=='12'||unescape(true)!=='true')throw 'global coercion';"##);
}
#[test]
fn legacy_escape_utf16_tolerant_malformed_nonrecursive_and_literal_identity(){
 check(r#"var values=['%','%0','%GG','%u','%u0','%u00','%u000','%uZZZZ','%U0041','%u12GG','%😀'];for(var value of values){if(unescape(value)!==value)throw 'malformed';}if(unescape('%u0041%4a%4B')!=='AJK'||unescape('%uD800%udfff')!=='\ud800\udfff'||unescape('%uD83D%uDE00')!=='😀'||unescape('%C0%AF')!=='\u00c0\u00af')throw 'decode';if(unescape('%25u0041%2541')!=='%u0041%41'||unescape('%u00%41')!=='%u00A'||unescape('A\ud800%41\udfff')!=='A\ud800A\udfff')throw 'one pass';var caught;try{decodeURIComponent('%C0%AF');}catch(e){caught=e;}if(!(caught instanceof URIError))throw 'URI remains strict';"#);
}
#[test]
fn legacy_escape_utf16_all_65536_code_units_roundtrip_without_repair(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;
 for unit in 0u16..=u16::MAX {r.begin_job();let encoded=r.legacy_escape_value(&Value::StringUnits(vec![unit]),true).unwrap();assert!(matches!(encoded,Value::String(ref s) if s.is_ascii()));let decoded=r.legacy_escape_value(&encoded,false).unwrap();let exact=match decoded{Value::String(s)=>s.encode_utf16().eq([unit]),Value::StringUnits(s)=>s==[unit],_=>false};assert!(exact,"{unit:#06x}");assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}
}
#[test]
fn legacy_escape_utf16_once_hint_reentry_abrupt_symbol_native_and_unused_extra(){
 check(r#"for(var f of [escape,unescape]){var calls=0,input={[Symbol.toPrimitive]:function(h){calls++;if(h!=='string'||escape(' ')!=='%20')throw 'hint';return 'A\ud800';}},result=f.call({toString:function(){throw 'unused this';}},input,Symbol());if(calls!==1||(f===escape?result!=='A%uD800':result!=='A\ud800'))throw 'once';var marker={},caught;try{f({toString:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'identity';caught=undefined;try{f(Symbol());}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'symbol';}if(escape(new String('A\ud800'))!=='A%uD800'||unescape(new String('%uD800'))!=='\ud800')throw 'wrapper';"#);
 let mut r=Runtime::for_test();for encode in [true,false]{r.begin_job();let fault=r.builtin(Builtin::LegacyEscape(encode),&[Value::Host(42)],&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());assert!(r.transient_registration_is_empty());}
}
#[test]
fn legacy_escape_utf16_output_size_workspace_copy_steps_refund_and_recovery(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let cap=r.limits.capacity.string_bytes;
 for encode in [true,false] {let source=if encode{Value::StringUnits(vec![0xd800;128])}else{Value::String("%uD800".repeat(128))};for mode in ["size","workspace","copy","scan","midoutput"]{r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();match mode{"size"=>r.limits.capacity.string_bytes=if encode{767}else{255},"workspace"=>r.limits.heap.retained_values=bytes,"copy"=>r.copy_bytes=0,"scan"=>r.steps=0,_=>r.steps=if encode{1540}else{132}};let fault=r.legacy_escape_value(&source,encode).expect_err(mode);assert!(fault.exception.is_none(),"{encode} {mode}");assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}}
 r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();assert_eq!(r.legacy_escape_value(&Value::StringUnits(vec![0xd800]),true).unwrap().to_text(),"%uD800");assert_eq!(r.value_bytes,bytes);
}
#[test]
fn legacy_escape_utf16_output_refusal_keeps_conversion_publication(){
 let mut r=Runtime::for_test();r.execute("var published,source='\\ud800'.repeat(4096),input={toString:function(){published={kept:7};return source;}};",&mut NoHost).unwrap();let input=r.binding_value(r.global_environment,"input").unwrap();let bytes=r.value_bytes;let heap=r.limits.heap;r.limits.heap.retained_values=bytes+2048;r.begin_job();let fault=r.builtin(Builtin::LegacyEscape(true),&[input],&mut NoHost).unwrap_err();assert!(fault.message.contains("workspace limit"),"{}",fault.message);assert!(r.value_bytes<=bytes+2048);assert!(r.transient_registration_is_empty());r.limits.heap=heap;r.begin_job();r.execute("if(published.kept!==7||unescape('%uD800')!=='\\ud800')throw 'publication';",&mut NoHost).unwrap();
}
#[test]
fn legacy_escape_utf16_fatal_conversion_roots_fresh_job_and_microtasks(){
 let mut r=Runtime::for_test();r.execute("var published,input={toString:function(){published={kept:9};while(true){}}};",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("escape(input);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==9)throw 'publication';var output,tail=0;Promise.resolve().then(function(){output=unescape(escape('A\\ud800'));});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();r.execute("if(output!=='A\\ud800'||tail!==1)throw 'queue';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn legacy_escape_utf16_intrinsic_realm_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["escape","unescape","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute(r#"for(var entry of [[Childescape,'escape'],[Childunescape,'unescape']]){var f=entry[0];if(f.name!==entry[1]||f.length!==1||Object.hasOwn(f,'prototype'))throw 'metadata';var caught;try{f(Symbol());}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'realm';caught=undefined;try{new f('x');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'not constructor';}if(Childescape('A\ud800')!=='A%uD800'||Childunescape('%uD800')!=='\ud800')throw 'result';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
