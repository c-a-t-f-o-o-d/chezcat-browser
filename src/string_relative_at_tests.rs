//! Original relative String code-unit access witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}
#[test]
fn string_relative_at_metadata_generic_and_rejected_receivers(){succeeds(r#"
var f=String.prototype.at,d=Object.getOwnPropertyDescriptor(String.prototype,'at');if(f.name!=='at'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';for(var v of [true,false,123,BigInt(17)])if(f.call(v,0)!==String(v).charAt(0))throw 'generic';for(var v of [null,undefined,Symbol()]){var caught;try{f.call(v,0);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'receiver TypeError';}var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nonconstructor';
"#);}
#[test]
fn string_relative_at_fractional_infinite_empty_and_exact_utf16_boundaries(){succeeds(r#"
for(var s of ['','abc','😀','A😀B','\ud800','\udfff','A\ud800B\udfff']){for(var i=-s.length-2;i<=s.length+2;i++){var k=i<0?s.length+i:i,expected=k<0||k>=s.length?undefined:s.charAt(k);if(s.at(i)!==expected||new String(s).at(i)!==expected)throw 'relative boundary';}if(s.at(Infinity)!==undefined||s.at(-Infinity)!==undefined||s.at(NaN)!==s.at(0)||s.at()!==s.at(0)||s.at(-0)!==s.at(0))throw 'special position';}
if('abc'.at(-1.9)!=='c'||'abc'.at(1.9)!=='b'||'abc'.at(-0.9)!=='a'||'😀'.at(-1)!=='\ude00'||'😀'.at(-2)!=='\ud83d'||'\ud800'.at(-1)!=='\ud800')throw 'exact unit';for(var index of [Symbol(),BigInt(1)]){var caught;try{''.at(index);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'index TypeError';}
"#);}
#[test]
fn string_relative_at_receiver_then_index_once_capture_and_empty_conversion(){succeeds(r#"
var f=String.prototype.at,log='',receiver={[Symbol.toPrimitive]:function(h){log+='R'+h;return 'A\ud800B';}},index={[Symbol.toPrimitive]:function(h){log+='I'+h;String.prototype.at=function(){return 'replacement';};return -2;}},unused={valueOf:function(){throw 'unused';}};
if(f.call(receiver,index,unused)!=='\ud800'||log!=='RstringInumber'||'x'.at()!=='replacement')throw 'conversion order';String.prototype.at=f;var count=0;if(f.call('',{valueOf:function(){count++;return 0;}})!==undefined||count!==1)throw 'empty conversion';var boxed=new String('wrong');boxed.toString=function(){return 'A😀B';};if(f.call(boxed,-2)!=='\ude00')throw 'boxed conversion';
"#);}
#[test]
fn string_relative_at_abrupt_identity_prior_effects_and_numeric_fallback(){succeeds(r#"
var f=String.prototype.at,marker=new TypeError('author'),log='',caught;try{f.call({toString:function(){log+='R';throw marker;}},{valueOf:function(){log+='I';return 0;}});}catch(e){caught=e;}if(caught!==marker||log!=='R')throw 'receiver abrupt';log='';try{f.call({toString:function(){log+='R';return 'abc';}},{valueOf:function(){log+='I';throw marker;}});}catch(e){caught=e;}if(caught!==marker||log!=='RI')throw 'index abrupt';log='';if(f.call('abc',{valueOf:function(){log+='v';return {};},toString:function(){log+='t';return '-1';}})!=='c'||log!=='vt')throw 'numeric fallback';
"#);}
#[test]
fn string_relative_at_all_single_code_units_and_negative_index(){let mut r=Runtime::for_test();for unit in 0u16..=u16::MAX{for index in [0.0,-1.0]{r.begin_job();let input=Value::StringUnits(vec![unit]);let actual=r.string_relative_at(&input,&[Value::Number(index)],&mut NoHost).unwrap();let actual:Vec<u16>=match actual{Value::String(s)=>s.encode_utf16().collect(),Value::StringUnits(units)=>units,_=>panic!("String result required")};assert_eq!(actual,vec![unit],"{unit:#06x}/{index}");}}}
#[test]
fn string_relative_at_workspace_work_steps_deadline_and_recovery(){
 for mode in 0..4{let mut r=Runtime::for_test();let before=r.value_bytes;let cap=r.limits.heap.retained_values;let input=Value::StringUnits(vec![0xd800]);r.begin_job();if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=Instant::now();}else{r.limits.heap.retained_values=before+1;}let error=r.string_relative_at(&input,&[Value::Number(-1.0)],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&(error.message.contains("work")||error.message.contains("step")||error.message.contains("time")||error.message.contains("workspace")),"{}",error.message);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());r.limits.heap.retained_values=cap;r.begin_job();assert!(strict_equal(&r.string_relative_at(&input,&[Value::Number(-1.0)],&mut NoHost).unwrap(),&input));assert_eq!(r.value_bytes,before);}
}
