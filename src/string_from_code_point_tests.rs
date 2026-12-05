//! Original String code-point producer witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}
#[test]
fn string_from_code_point_metadata_generic_call_and_nonconstructor(){succeeds(r#"
var f=String.fromCodePoint,d=Object.getOwnPropertyDescriptor(String,'fromCodePoint');if(f.name!=='fromCodePoint'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';if(f()!==''||f.call(null,65)!=='A'||f.call(undefined,66)!=='B'||f.apply({},[67,68])!=='CD')throw 'generic call';var caught;try{new f(65);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nonconstructor';
"#);}
#[test]
fn string_from_code_point_exact_boundaries_surrogates_and_numeric_conversion(){succeeds(r#"
var f=String.fromCodePoint;for(var point of [0,1,0xd7ff,0xd800,0xdbff,0xdc00,0xdfff,0xe000,0xffff,0x10000,0x10ffff]){var s=f(point);if(s.codePointAt(0)!==point||s.length!==(point>0xffff?2:1))throw 'point boundary';}if(f(0xd83d,0xde00)!=='😀'||f(0x1f600)!=='😀'||f(-0,false,null,true,'65',66)!=='\u0000\u0000\u0000\u0001AB')throw 'exact conversion';if(f(0xd800,65,0xdfff)!=='\ud800A\udfff')throw 'lone surrogate';
"#);}
#[test]
fn string_from_code_point_range_and_type_errors_stop_later_conversion(){succeeds(r#"
var f=String.fromCodePoint;for(var point of [-1,-0.1,0.1,1.5,NaN,Infinity,-Infinity,0x110000,undefined,'bad']){var count=0,caught;try{f(point,{valueOf:function(){count++;return 65;}});}catch(e){caught=e;}if(!(caught instanceof RangeError)||count!==0)throw 'RangeError and ordering';}for(var point of [Symbol(),BigInt(1)]){var count=0,caught;try{f(point,{valueOf:function(){count++;return 65;}});}catch(e){caught=e;}if(!(caught instanceof TypeError)||count!==0)throw 'TypeError and ordering';}
"#);}
#[test]
fn string_from_code_point_argument_order_reentrancy_abrupt_identity_and_effects(){succeeds(r#"
var f=String.fromCodePoint,log='';function argument(letter,value){log+=letter;return value;}var first={[Symbol.toPrimitive]:function(h){log+='P'+h;String.fromCodePoint=function(){return 'replacement';};if(f(0x1f600)!=='😀')throw 'nested';return 65;}},second={valueOf:function(){log+='v';return {};},toString:function(){log+='s';return '66';}};
if(f(argument('a',first),argument('b',second))!=='AB'||log!=='abPnumbervs'||String.fromCodePoint()!=='replacement')throw 'captured producer';String.fromCodePoint=f;var marker=new TypeError('author'),record={},caught;log='';try{f({valueOf:function(){record.effect=7;log+='x';throw marker;}},{valueOf:function(){log+='y';return 65;}});}catch(e){caught=e;}if(caught!==marker||log!=='x'||record.effect!==7||f(67)!=='C')throw 'abrupt identity';
"#);}
#[test]
fn string_from_code_point_all_bmp_units_and_supplementary_endpoints(){
 let mut r=Runtime::for_test();for unit in 0u16..=u16::MAX{r.begin_job();let actual=r.string_from_codes(&[Value::Number(f64::from(unit))],&mut NoHost,true).unwrap();let units:Vec<u16>=match actual{Value::String(s)=>s.encode_utf16().collect(),Value::StringUnits(units)=>units,_=>panic!("String result required")};assert_eq!(units,vec![unit],"{unit:#06x}");}
 for (point,expected) in [(0x10000,"𐀀"),(0x1f600,"😀"),(0x10ffff,"\u{10ffff}")]{r.begin_job();assert!(matches!(r.string_from_codes(&[Value::Number(f64::from(point))],&mut NoHost,true).unwrap(),Value::String(s) if s==expected));}
}
#[test]
fn string_from_code_point_workspace_refund_work_step_deadline_and_recovery(){
 let mut r=Runtime::for_test();let before=r.value_bytes;let cap=r.limits.heap.retained_values;for headroom in 0..5{r.limits.heap.retained_values=before+headroom;r.begin_job();let error=r.string_from_codes(&[Value::Number(65.0)],&mut NoHost,true).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("workspace"));assert_eq!(r.value_bytes,before);}r.limits.heap.retained_values=before+5;r.begin_job();assert!(matches!(r.string_from_codes(&[Value::Number(65.0)],&mut NoHost,true).unwrap(),Value::String(s) if s=="A"));assert_eq!(r.value_bytes,before);r.limits.heap.retained_values=cap;
 for mode in 0..3{r.begin_job();if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else{r.steps=256;r.job_deadline=Instant::now();}let error=r.string_from_codes(&[Value::Number(0x1f600 as f64)],&mut NoHost,true).unwrap_err();assert!(error.exception.is_none()&&(error.message.contains("work")||error.message.contains("step")||error.message.contains("time")));assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());r.begin_job();assert!(matches!(r.string_from_codes(&[Value::Number(65.0)],&mut NoHost,true).unwrap(),Value::String(s) if s=="A"));}
}
