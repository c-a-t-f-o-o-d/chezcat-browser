//! Original exact UTF-16 lowercase, final-sigma and checked output witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self, _:u32, _:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn string_lowercase_utf16_all_literal_surrogates_and_pinned_unicode_properties(){
 assert_eq!(std::char::UNICODE_VERSION,(17,0,0),"Reconcile Unicode mapping evidence before updating the toolchain.");
 let properties=super::regexp::CaseProperties::get().unwrap();
 assert!(properties.cased('\u{345}')&&properties.ignorable('\u{345}'));assert!(!properties.ignorable('\u{180e}'));assert!(properties.ignorable('\u{200c}'));assert!(properties.cased('\u{10400}'));
 let mut r=Runtime::for_test();let bytes=r.value_bytes;
 for unit in 0xd800..=0xdfff {r.begin_job();let result=r.string_lowercase_value(&Value::StringUnits(vec![unit])).unwrap();assert!(matches!(result,Value::StringUnits(ref s) if s==&[unit]),"{unit:#06x}");assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}
}
#[test]
fn string_lowercase_utf16_expansion_pairs_final_sigma_and_possessive_context(){
 check(r#"if('İI Σ ΟΣ ΟΣΑ'.toLowerCase()!=='i\u0307i σ ος οσα')throw 'default mapping';if('A\ud800İ\udfff\ud801\udc00'.toLowerCase()!=='a\ud800i\u0307\udfff\ud801\udc28')throw 'raw mapping';if('\u0345Σ'.toLowerCase()!=='\u0345σ'||'A\u0345Σ'.toLowerCase()!=='a\u0345ς'||'AΣ\u0345'.toLowerCase()!=='aς\u0345'||'AΣ\u0345A'.toLowerCase()!=='aσ\u0345a')throw 'possessive context';if('A\u180eΣ'.toLowerCase()!=='a\u180eσ'||'AΣ\u180eA'.toLowerCase()!=='aς\u180ea'||'A\u200cΣ'.toLowerCase()!=='a\u200cς'||'AΣ\u200cA'.toLowerCase()!=='aσ\u200ca')throw 'property boundaries';if('A\ud800Σ'.toLowerCase()!=='a\ud800σ'||'AΣ\ud800A'.toLowerCase()!=='aς\ud800a'||'AΣΣ'.toLowerCase()!=='aσς'||'\ud801\udc00Σ'.toLowerCase()!=='\ud801\udc28ς')throw 'context boundaries';if('I'.toLowerCase({toString:function(){throw 'ignored locale';}})!=='i'||'😀'.toLowerCase()!=='😀'||''.toLowerCase()!=='')throw 'defaults';"#);
 let mut r=Runtime::for_test();for text in ["AΣ\u{345}","\u{345}Σ","AΣ\u{345}A","\u{10400}Σ","İI ΟΣ ΟΣΑ"] {r.begin_job();let value=Value::StringUnits(text.encode_utf16().collect());assert_eq!(r.string_lowercase_value(&value).unwrap().to_text(),text.to_lowercase());}
}
#[test]
fn string_lowercase_utf16_receiver_once_hint_reentry_abrupt_and_native_denial(){
 check(r#"var f=String.prototype.toLowerCase,calls=0,receiver={[Symbol.toPrimitive]:function(h){calls++;if(h!=='string'||'AΣ'.toLowerCase()!=='aς')throw 'hint';return 'A\ud800İ';}};if(f.call(receiver)!=='a\ud800i\u0307'||calls!==1)throw 'once';var marker={},caught;try{f.call({toString:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'identity';for(var bad of [null,undefined,Symbol()]){caught=undefined;try{f.call(bad);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'receiver error';}if(f.call(12)!=='12'||f.call(true)!=='true'||f.call(BigInt(12))!=='12'||f.call(new String('A\ud800'))!=='a\ud800')throw 'generic';"#);
 let mut r=Runtime::for_test();let fault=r.prototype_builtin(Builtin::StringMethod("toLowerCase"),&[],Value::Host(42),&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());assert!(r.transient_registration_is_empty());
}
#[test]
fn string_lowercase_utf16_size_workspace_copy_steps_midoutput_refund_and_recovery(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let cap=r.limits.capacity.string_bytes;let value=Value::StringUnits(vec![0xd800;128]);
 for mode in ["size","workspace","copy","scan","midoutput"] {r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();match mode{"size"=>r.limits.capacity.string_bytes=255,"workspace"=>r.limits.heap.retained_values=bytes,"copy"=>r.copy_bytes=0,"scan"=>r.steps=0,_=>r.steps=387};let fault=r.string_lowercase_value(&value).unwrap_err();assert!(fault.exception.is_none(),"{mode}");assert_eq!(r.value_bytes,bytes,"{mode}: {}",fault.message);assert!(r.transient_registration_is_empty());}
 r.limits.heap=heap;r.limits.capacity.string_bytes=383;r.begin_job();let fault=r.string_lowercase_value(&Value::String("İ".repeat(128))).unwrap_err();assert!(fault.message.contains("String limit"),"{}",fault.message);assert_eq!(r.value_bytes,bytes);r.limits.capacity.string_bytes=cap;r.begin_job();assert_eq!(r.string_lowercase_value(&Value::String("İ".repeat(128))).unwrap().to_text(),"i\u{307}".repeat(128));assert_eq!(r.value_bytes,bytes);
 // Long ignorable contexts remain linear and spend the real work allowance.
 let text=format!("AΣ{}A","\u{345}".repeat(4096));r.begin_job();assert_eq!(r.string_lowercase_value(&Value::String(text.clone())).unwrap().to_text(),text.to_lowercase());
}
#[test]
fn string_lowercase_utf16_output_refusal_preserves_conversion_publication(){
 let mut r=Runtime::for_test();r.execute("var published='before',source='İ'.repeat(4096)+'\\ud800',receiver={toString:function(){published='converted';return source;}};",&mut NoHost).unwrap();let receiver=r.binding_value(r.global_environment,"receiver").unwrap();let bytes=r.value_bytes;let heap=r.limits.heap;r.limits.heap.retained_values=bytes+1024;r.begin_job();let fault=r.prototype_builtin(Builtin::StringMethod("toLowerCase"),&[],receiver,&mut NoHost).unwrap_err();assert!(fault.message.contains("workspace limit"),"{}",fault.message);assert!(r.value_bytes<=bytes+1024);assert!(r.transient_registration_is_empty());r.limits.heap=heap;r.begin_job();assert_eq!(r.binding_value(r.global_environment,"published").unwrap().to_text(),"converted");r.execute("if('AΣ'.toLowerCase()!=='aς')throw 'recovery';",&mut NoHost).unwrap();
}
#[test]
fn string_lowercase_utf16_works_in_microtasks_without_repairing_raw_units(){
 let mut r=Runtime::for_test();r.execute("var result,tail=0;Promise.resolve().then(function(){result='AΣ\\ud800'.toLowerCase();});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());assert!(!r.has_microtasks());r.begin_job();r.execute("if(result!=='aς\\ud800'||tail!==1)throw 'queue';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn string_lowercase_utf16_fatal_receiver_conversion_restores_roots_and_effects(){
 let mut r=Runtime::for_test();r.execute("var published,receiver={toString:function(){published={kept:9};while(true){}}};",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("String.prototype.toLowerCase.call(receiver);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==9||'AΣ'.toLowerCase()!=='aς')throw 'fresh job';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn string_lowercase_utf16_actual_intrinsic_realm_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute(r#"var f=ChildString.prototype.toLowerCase,d=Object.getOwnPropertyDescriptor(ChildString.prototype,'toLowerCase');if(f.name!=='toLowerCase'||f.length!==0||Object.hasOwn(f,'prototype')||d.enumerable||!d.writable||!d.configurable||f.call('AΣ\ud800')!=='aς\ud800')throw 'metadata';for(var bad of [null,undefined,Symbol()]){var caught;try{f.call(bad);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'realm';}"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
