//! Original exact integer-prefix and ordered radix-conversion witnesses.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn parse_int_utf16_raw_prefixes_whitespace_hex_and_all_radices(){check(r#"
for(var radix=2;radix<=36;radix++)for(var tail of ['\ud800','\udfff','\ud83d\ude00'])if(parseInt('10'+tail,radix)!==radix)throw 'radix raw prefix';
for(var pair of [[' \ufeff\u2007-0xFf\ud800',undefined,-255],['0Xff\udfff',16,255],['0xff\ud800',10,0],['0b11\udfff',undefined,0],['0o11\ud800',0,0],['zZ\udfff',36,1295],['10102\ud800',2,10],['12.5\udfff',10,12],['1_000\ud800',10,1]])if(parseInt(pair[0],pair[1])!==pair[2])throw 'prefix/sign/hex';
for(var text of ['\ud80012','\udfff12','\ud83d\ude0012','\u008512','\u180e12','+\ud800','-','0x\udfff',''])if(!Number.isNaN(parseInt(text)))throw 'no digits';
"#);}
#[test]
fn parse_int_utf16_radix_to_int32_primitive_inputs_and_signed_zero(){check(r#"
for(var radix of [undefined,null,false,NaN,Infinity,-Infinity,0,-0,4294967296])if(parseInt('12\ud800',radix)!==12)throw 'inferred decimal';
for(var radix of [16.9,4294967312,-4294967280,'16'])if(parseInt('ff\ud800',radix)!==255)throw 'wrapped radix';
for(var radix of [1,-1,37,2147483648])if(!Number.isNaN(parseInt('12\udfff',radix)))throw 'invalid radix';
for(var text of ['-0\ud800','-000\udfff','-0x0\ud800'])if(1/parseInt(text)!==-Infinity)throw 'negative zero';if(parseInt(12.5)!==12||parseInt(BigInt(123))!==123||!Number.isNaN(parseInt(undefined))||!Number.isNaN(parseInt(true)))throw 'primitive conversion';
"#);}
#[test]
fn parse_int_utf16_string_then_radix_once_captured_reentry_and_empty_order(){check(r#"
var f=parseInt;if(Number.parseInt!==f)throw 'alias';var trace='',text=' -0xff\ud800',receiver={toString:function(){trace+='s';return text;}},radix={valueOf:function(){trace+='r';text='changed';receiver.toString=function(){throw 'reread';};parseInt=function(){throw 'replacement';};if(f('10\ud800',2)!==2)throw 'reentry';return 16;}};if(f(receiver,radix)!==-255||trace!=='sr'||Number.parseInt!==f)throw 'captured conversion';
for(var input of ['', '\ud800', '+\udfff', 'not numeric']){var calls=0;if(!Number.isNaN(f(input,{valueOf:function(){calls++;return 10;}}))||calls!==1)throw 'mandatory radix';}
var hints='';if(f({[Symbol.toPrimitive]:function(h){hints+=h;return '10\ud800';}},{[Symbol.toPrimitive]:function(h){hints+=':'+h;return 2;}})!==2||hints!=='string:number')throw 'conversion hints';
"#);}
#[test]
fn parse_int_utf16_abrupt_identity_skip_order_and_native_denials(){
 check(r#"var marker={},calls=0,radix={valueOf:function(){calls++;throw marker;}},caught;try{parseInt(Symbol(),radix);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'string first';for(var text of ['', '\ud800', '12']){caught=undefined;try{parseInt(text,radix);}catch(e){caught=e;}if(caught!==marker)throw 'radix identity';}if(calls!==3)throw 'radix count';for(var r of [Symbol(),BigInt(10)]){caught=undefined;try{parseInt('12\ud800',r);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'radix numeric error';}"#);
 for(input,radix)in[(Value::Host(42),None),(Value::StringUnits(vec![0x31,0xd800]),Some(Value::Host(42))) ]{let mut r=Runtime::for_test();let bytes=r.value_bytes;let fault=r.parse_int_value(&input,radix.as_ref(),&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}
}
#[test]
fn parse_int_utf16_capture_copy_steps_size_and_fresh_recovery(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let cap=r.limits.capacity.string_bytes;let mut units=vec![0x31;128];units.push(0xd800);let value=Value::StringUnits(units);
 for mode in ["capture","copy","scan","midscan","size"]{r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();match mode{"capture"=>r.limits.heap.retained_values=bytes,"copy"=>r.copy_bytes=0,"scan"=>r.steps=0,"midscan"=>r.steps=4,_=>r.limits.capacity.string_bytes=100};let fault=r.parse_int_value(&value,Some(&Value::Number(2.0)),&mut NoHost).unwrap_err();assert!(fault.exception.is_none(),"{mode}");assert_eq!(r.value_bytes,bytes,"{mode}: {}",fault.message);assert!(r.transient_registration_is_empty());}
 r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();assert!(matches!(r.parse_int_value(&Value::StringUnits(vec![0x31,0x30,0xd800]),Some(&Value::Number(2.0)),&mut NoHost).unwrap(),Value::Number(2.0)));assert_eq!(r.value_bytes,bytes);
}
#[test]
fn parse_int_utf16_late_scan_refusal_keeps_radix_publication(){
 let mut r=Runtime::for_test();r.execute("var published='before',radix={valueOf:function(){published='converted';return 2;}};",&mut NoHost).unwrap();let radix=r.binding_value(r.global_environment,"radix").unwrap();let limit=r.limits.steps;let bytes=r.value_bytes;r.limits.steps=256;r.begin_job();let mut units=vec![0x31;4096];units.push(0xd800);let fault=r.parse_int_value(&Value::StringUnits(units),Some(&radix),&mut NoHost).unwrap_err();assert!(fault.message.contains("step limit"),"{}",fault.message);assert!(r.transient_registration_is_empty());assert!(r.value_bytes<bytes+1024);r.limits.steps=limit;r.begin_job();assert_eq!(r.binding_value(r.global_environment,"published").unwrap().to_text(),"converted");r.execute("if(parseInt('10\\ud800',2)!==2)throw 'fresh recovery';",&mut NoHost).unwrap();
}
#[test]
fn parse_int_utf16_fatal_radix_restores_roots_and_effects(){
 let mut r=Runtime::for_test();r.execute("var published,radix={valueOf:function(){published={kept:9};while(true){}}};",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("parseInt('10\\ud800',radix);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==9||parseInt('10\\ud800',2)!==2)throw 'fresh job';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn parse_int_utf16_actual_intrinsic_alias_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for(name,binding)in[("parseInt","childParseInt"),("Number","ChildNumber"),("TypeError","ChildTypeError")]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(binding,value).unwrap();}
 r.execute(r#"var f=childParseInt,d=Object.getOwnPropertyDescriptor(ChildNumber,'parseInt');if(f!==ChildNumber.parseInt||f===parseInt||f.name!=='parseInt'||f.length!==2||d.enumerable||!d.writable||!d.configurable||Object.hasOwn(f,'prototype')||f('10\ud800',2)!==2)throw 'intrinsic alias';var caught;try{f('12',Symbol());}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'caller restore';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
