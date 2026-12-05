//! Original exact numeric-prefix, conversion and resource witnesses.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn parse_float_utf16_exact_raw_prefixes_whitespace_and_surrogate_terminators(){check(r#"
for(var text of ['12.5\ud800tail','12.5\udfff','12.5\ud83d\ude00','\ufeff\u2007\u2028+12.5\ud800','12.5e+\ud800','12.5e\udfff'])if(parseFloat(text)!==12.5)throw 'exact decimal prefix';
for(var text of ['\ud80012','\udfff12','\ud83d\ude0012','\u008512','\u180e12','\ud800',''])if(!Number.isNaN(parseFloat(text)))throw 'not a numeric prefix';
for(var text of ['Infinity\ud800','+Infinity\udfff','\u3000Infinity\ud83d\ude00'])if(parseFloat(text)!==Infinity)throw 'infinity prefix';if(parseFloat('-Infinity\ud800')!==-Infinity)throw 'negative infinity';
for(var text of ['Infinit\ud800','+Infini','infinity','NaN\ud800'])if(!Number.isNaN(parseFloat(text)))throw 'incomplete infinity';
"#);}
#[test]
fn parse_float_utf16_decimal_grammar_signed_zero_rounding_and_primitive_values(){check(r#"
for(var pair of [['1.e2\ud800',100],['.5e+2\udfff',50],['1e-2\ud800',.01],['1e+tail',1],['1e-tail',1],['1.25.9',1.25],['1_000',1],['0x20',0],['1n',1],['9007199254740993\ud800',9007199254740992],['1e309\ud800',Infinity],['4.9406564584124654e-324\ud800',Number.MIN_VALUE]])if(parseFloat(pair[0])!==pair[1])throw 'decimal grammar';
for(var text of ['-0\ud800','-0.0e999\udfff','-1e-99999\ud800'])if(1/parseFloat(text)!==-Infinity)throw 'negative zero';
for(var text of ['.\ud800','+.','-','+\udfff','e1','_1'])if(!Number.isNaN(parseFloat(text)))throw 'no digits';
if(parseFloat(12.5)!==12.5||parseFloat(BigInt(12))!==12||!Number.isNaN(parseFloat(undefined))||!Number.isNaN(parseFloat(null))||!Number.isNaN(parseFloat(true)))throw 'primitive conversion';
"#);}
#[test]
fn parse_float_utf16_conversion_once_string_hint_reentry_and_alias_capture(){check(r#"
if(Number.parseFloat!==parseFloat)throw 'alias identity';var f=parseFloat,trace='',receiver={[Symbol.toPrimitive]:function(h){trace+=h;if(h!=='string'||f('7\ud800')!==7)throw 'hint/reentry';parseFloat=function(){throw 'replacement';};return ' \t-12.5e1\ud800';}};
if(f(receiver)!==-125||trace!=='string'||Number.parseFloat!==f||Number.parseFloat('2\udfff')!==2)throw 'captured alias';
var order='',value={toString:function(){order+='s';return {};},valueOf:function(){order+='v';return '3\ud800';}};if(f(value)!==3||order!=='sv')throw 'ordinary conversion order';
"#);}
#[test]
fn parse_float_utf16_abrupt_symbol_and_native_conversion_denial(){
 check(r#"var marker={},calls=0,caught;try{parseFloat({toString:function(){calls++;throw marker;},valueOf:function(){throw 'late';}});}catch(e){caught=e;}if(caught!==marker||calls!==1)throw 'abrupt identity';caught=undefined;try{parseFloat(Symbol());}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'symbol error';"#);
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let fault=r.parse_float_value(&Value::Host(42),&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());
}
#[test]
fn parse_float_utf16_workspace_copy_steps_midbuffer_and_size_refund(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let cap=r.limits.capacity.string_bytes;
 let mut units=vec![0x31;128];units.push(0xd800);let value=Value::StringUnits(units);
 for mode in ["capture","buffer","copy","scan","midbuffer","size"]{
  r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();
  match mode{"capture"=>r.limits.heap.retained_values=bytes,"buffer"=>r.limits.heap.retained_values=bytes+258,"copy"=>r.copy_bytes=0,"scan"=>r.steps=0,"midbuffer"=>r.steps=132,_=>r.limits.capacity.string_bytes=100};
  let fault=r.parse_float_value(&value,&mut NoHost).unwrap_err();assert!(fault.exception.is_none(),"{mode}");assert_eq!(r.value_bytes,bytes,"{mode}: {}",fault.message);assert!(r.transient_registration_is_empty());
 }
 r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();assert!(matches!(r.parse_float_value(&Value::StringUnits(vec![0x32,0xd800]),&mut NoHost).unwrap(),Value::Number(2.0)));assert_eq!(r.value_bytes,bytes);
}
#[test]
fn parse_float_utf16_late_workspace_refusal_keeps_conversion_publications(){
 let mut r=Runtime::for_test();r.execute("var published='before',source='1'.repeat(4096)+'\\ud800',receiver={toString:function(){published='converted';return source;}};",&mut NoHost).unwrap();let receiver=r.binding_value(r.global_environment,"receiver").unwrap();let bytes=r.value_bytes;let heap=r.limits.heap;r.limits.heap.retained_values=bytes+1024;r.begin_job();
 let fault=r.parse_float_value(&receiver,&mut NoHost).unwrap_err();assert!(fault.message.contains("workspace limit"),"{}",fault.message);assert!(r.value_bytes<=bytes+1024);assert!(r.transient_registration_is_empty());r.limits.heap=heap;r.begin_job();assert_eq!(r.binding_value(r.global_environment,"published").unwrap().to_text(),"converted");r.execute("if(parseFloat('3\\ud800')!==3)throw 'recovery';",&mut NoHost).unwrap();
}
#[test]
fn parse_float_utf16_fatal_conversion_restores_roots_and_effects(){
 let mut r=Runtime::for_test();r.execute("var published,receiver={toString:function(){published={kept:9};while(true){}}};",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("parseFloat(receiver);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==9||parseFloat('7\\ud800')!==7)throw 'fresh job';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn parse_float_utf16_actual_intrinsic_alias_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
 for(name,binding)in[("parseFloat","childParseFloat"),("Number","ChildNumber"),("TypeError","ChildTypeError")]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(binding,value).unwrap();}
 r.execute(r#"var f=childParseFloat,d=Object.getOwnPropertyDescriptor(ChildNumber,'parseFloat');if(f!==ChildNumber.parseFloat||f===parseFloat||f.name!=='parseFloat'||f.length!==1||d.enumerable||!d.writable||!d.configurable||Object.hasOwn(f,'prototype')||f('2\ud800')!==2)throw 'intrinsic alias';var caught;try{f(Symbol());}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'caller restore';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
