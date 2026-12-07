//! Original checked split limit conversion and primitive separator order witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self, _:u32, _:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn string_split_limit_uint32_matrix_boxed_values_and_exact_raw_fragments(){
 check(r#"var cases=[[undefined,3],[null,0],[false,0],[true,1],[0,0],[-0,0],[-1,3],[2.9,2],[-1.9,3],[4294967296,0],[4294967297,1],[NaN,0],[Infinity,0],[-Infinity,0]];for(var pair of cases){if('a|b|c'.split('|',pair[0]).length!==pair[1])throw 'uint32';var n=0,limit={valueOf:function(){n++;return pair[0];}};var expected=pair[0]===undefined?0:pair[1];if('a|b|c'.split('|',limit).length!==expected||n!==1)throw 'object uint32';}if('a|b|c'.split('|',new Number(2)).join(',')!=='a,b')throw 'boxed';var parts='a\ud800|b\udfff|c'.split('|',{valueOf:function(){return 2;}});if(parts.length!==2||parts[0]!=='a\ud800'||parts[1]!=='b\udfff')throw 'raw';if('😀'.split('',{valueOf:function(){return 1;}})[0]!=='\ud83d')throw 'single unit';"#);
}
#[test]
fn string_split_limit_receiver_capture_number_hint_fallback_and_reentry(){
 check(r#"var source='a\ud800|b|c',order='',calls=0,receiver={toString:function(){order+='receiver;';return source;}},limit={[Symbol.toPrimitive]:function(h){order+='limit:'+h+';';calls++;source='changed';if('u/v'.split('/',1)[0]!=='u')throw 'reentry';return 2;}};var parts=String.prototype.split.call(receiver,'|',limit);if(parts.join(',')!=='a\ud800,b'||order!=='receiver;limit:number;'||calls!==1)throw 'captured receiver';order='';limit={valueOf:function(){order+='valueOf;';return {};},toString:function(){order+='toString;';return '1';}};if('x|y'.split('|',limit)[0]!=='x'||order!=='valueOf;toString;')throw 'fallback';"#);
}
#[test]
fn string_split_limit_abrupt_identity_precedes_symbol_separator_and_zero_still_throws(){
 check(r#"var marker={},calls=0,caught,separator=Symbol('separator'),limit={valueOf:function(){calls++;throw marker;}};try{'x'.split(separator,limit);}catch(e){caught=e;}if(caught!==marker||calls!==1)throw 'limit before separator';calls=0;for(var result of [0,1]){caught=undefined;try{'x'.split(separator,{valueOf:function(){calls++;return result;}});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'separator conversion';}if(calls!==2)throw 'once even zero';for(var bad of [Symbol(),BigInt(1)]){caught=undefined;try{'x|y'.split('|',bad);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'limit TypeError';}calls=0;var parts='x'.split(undefined,{valueOf:function(){calls++;return 0;}});if(parts.length!==0||calls!==1)throw 'undefined separator limit';"#);
}
#[test]
fn string_split_limit_native_authority_and_ordered_separator_denial_remain(){
 let mut r=Runtime::for_test();let fault=r.string_split_value(&Value::String("x".into()),&[Value::String("|".into()),Value::Host(42)],&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());assert!(r.transient_registration_is_empty());r.begin_job();r.execute("var calls=0,limit={valueOf:function(){calls++;return 1;}};",&mut NoHost).unwrap();let limit=r.binding_value(r.global_environment,"limit").unwrap();let fault=r.string_split_value(&Value::String("x".into()),&[Value::Host(42),limit],&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());r.begin_job();r.execute("if(calls!==1||'x|y'.split('|',1)[0]!=='x')throw 'guard recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn string_split_limit_callback_publication_survives_later_output_refusal(){
 fn setup()->(Runtime,Value){let mut r=Runtime::for_test();r.execute("var published='before',limit={valueOf:function(){published='converted';return 2;}};",&mut NoHost).unwrap();let limit=r.binding_value(r.global_environment,"limit").unwrap();r.limits.heap.retained_values=r.value_bytes+2000;r.begin_job();(r,limit)}
 let (mut r,limit)=setup();let (mut control,control_limit)=setup();assert_eq!(control.binary_number(&control_limit,&mut NoHost).unwrap(),2.0);let fault=r.string_split_value(&Value::StringUnits(vec![0xd800;2048]),&[Value::String("|".into()),limit],&mut NoHost).unwrap_err();assert!(fault.message.contains("String split workspace limit"),"{}",fault.message);assert_eq!(r.value_bytes,control.value_bytes,"Only callback publication and its own runtime bookkeeping remain");assert!(r.transient_registration_is_empty());r.limits.heap.retained_values=Runtime::for_test().limits.heap.retained_values;r.begin_job();r.execute("if(published!=='converted'||'a|b'.split('|',1)[0]!=='a')throw 'publication recovery';",&mut NoHost).unwrap();
}
#[test]
fn string_split_limit_converted_primitive_separator_backing_is_checked_even_for_zero(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let cap=r.limits.capacity.string_bytes;
 for headroom in [0,3]{r.begin_job();r.limits.heap.retained_values=bytes+headroom;let fault=r.string_split_value(&Value::String("abc".into()),&[Value::Bool(true),Value::Number(0.0)],&mut NoHost).unwrap_err();assert!(fault.message.contains("String split workspace limit"),"{}",fault.message);assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}
 r.limits.heap=heap;r.limits.capacity.string_bytes=3;r.begin_job();let fault=r.string_split_value(&Value::String("abc".into()),&[Value::Bool(true),Value::Number(0.0)],&mut NoHost).unwrap_err();assert!(fault.message.contains("String limit"),"{}",fault.message);assert_eq!(r.value_bytes,bytes);r.limits.capacity.string_bytes=cap;r.begin_job();r.execute("if('atrueb'.split(true,0).length!==0||'atrueb'.split(true).join('|')!=='a|b')throw 'separator recovery';",&mut NoHost).unwrap();
}
#[test]
fn string_split_limit_fatal_conversion_restores_roots_and_native_regexp_keeps_snapshot(){
 check(r#"var re=/(a)/g;re.lastIndex=7;var calls=0,parts='xay'.split(re,{valueOf:function(){calls++;re.lastIndex=97;return 2;}});if(parts.join('|')!=='x|a'||calls!==1||re.lastIndex!==97)throw 'native capture snapshot';if('😀A'.split(/(?:)/u,{valueOf:function(){return 1;}})[0]!=='😀')throw 'native progress';"#);
 let mut r=Runtime::for_test();r.execute("var published,limit={valueOf:function(){published={kept:9};while(true){}}};",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("'a|b'.split('|',limit);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute("if(published.kept!==9||'a|b'.split('|',1)[0]!=='a')throw 'fresh job';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn string_split_limit_actual_intrinsic_realm_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["String","TypeError","Array"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute(r#"var f=ChildString.prototype.split,d=Object.getOwnPropertyDescriptor(ChildString.prototype,'split');if(f.name!=='split'||f.length!==2||Object.hasOwn(f,'prototype')||d.enumerable||!d.writable||!d.configurable)throw 'metadata';var result=f.call('a\ud800|b','|',{valueOf:function(){return 1;}});if(result[0]!=='a\ud800'||Object.getPrototypeOf(result)!==ChildArray.prototype)throw 'array realm';for(var pair of [['|',Symbol()],[Symbol(),{valueOf:function(){return 0;}}]]){var caught;try{f.call('x',pair[0],pair[1]);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'realm restore';}"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
