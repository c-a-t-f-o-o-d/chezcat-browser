//! Original String repetition witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}
#[test]
fn string_repeat_metadata_generic_and_rejected_receivers(){succeeds(r#"
var f=String.prototype.repeat,d=Object.getOwnPropertyDescriptor(String.prototype,'repeat');if(f.name!=='repeat'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';for(var v of [true,false,123,BigInt(17)])if(f.call(v,2)!==String(v)+String(v))throw 'generic';for(var v of [null,undefined,Symbol()]){var caught;try{f.call(v,2);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'receiver TypeError';}var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nonconstructor';
"#);}
#[test]
fn string_repeat_count_boundaries_empty_and_exact_utf16_composition(){succeeds(r#"
for(var s of ['','abc','😀','\ud800','\udfff','\udc00\ud800','A\ud800B']){if(s.repeat(3)!==s+s+s||s.repeat(1)!==s||s.repeat(0)!==''||s.repeat(-0.9)!==''||s.repeat(NaN)!==''||s.repeat()!==''||s.repeat(null)!==''||s.repeat(true)!==s||s.repeat('2.9')!==s+s||new String(s).repeat(2)!==s+s)throw 'exact repeated units';}
if(''.repeat(1e100)!==''||'\udc00\ud800'.repeat(2)!=='\udc00\ud800\udc00\ud800'||'😀'.repeat(2).length!==4)throw 'empty huge and boundary pairs';
for(var count of [-1,-Infinity,Infinity]){for(var s of ['','A']){var caught;try{s.repeat(count);}catch(e){caught=e;}if(!(caught instanceof RangeError))throw 'invalid count RangeError';}}for(var count of [Symbol(),BigInt(1)]){var caught;try{''.repeat(count);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'count TypeError';}
"#);}
#[test]
fn string_repeat_receiver_count_once_capture_and_reentrancy(){succeeds(r#"
var f=String.prototype.repeat,log='',receiver={[Symbol.toPrimitive]:function(h){log+='R'+h;return 'A\ud800';}},count={[Symbol.toPrimitive]:function(h){log+='C'+h;String.prototype.repeat=function(){return 'replacement';};if(f.call('x',2)!=='xx')throw 'nested';return 2;}},unused={valueOf:function(){throw 'unused';}};
if(f.call(receiver,count,unused)!=='A\ud800A\ud800'||log!=='RstringCnumber'||'x'.repeat(2)!=='replacement')throw 'captured conversion';String.prototype.repeat=f;var calls=0;if(f.call('',{valueOf:function(){calls++;return 2;}})!==''||calls!==1)throw 'empty count conversion';
"#);}
#[test]
fn string_repeat_abrupt_identity_prior_effects_and_numeric_fallback(){succeeds(r#"
var f=String.prototype.repeat,marker=new TypeError('author'),log='',caught;try{f.call({toString:function(){log+='R';throw marker;}},{valueOf:function(){log+='C';return 2;}});}catch(e){caught=e;}if(caught!==marker||log!=='R')throw 'receiver abrupt';log='';try{f.call({toString:function(){log+='R';return 'abc';}},{valueOf:function(){log+='C';throw marker;}});}catch(e){caught=e;}if(caught!==marker||log!=='RC')throw 'count abrupt';log='';if(f.call('\ud800',{valueOf:function(){log+='v';return {};},toString:function(){log+='t';return '2';}})!=='\ud800\ud800'||log!=='vt')throw 'numeric fallback';
"#);}
#[test]
fn string_repeat_all_single_code_units_twice(){let mut r=Runtime::for_test();for unit in 0u16..=u16::MAX{r.begin_job();let actual=r.string_repeat_value(&Value::StringUnits(vec![unit]),&[Value::Number(2.0)],&mut NoHost).unwrap();let units:Vec<u16>=match actual{Value::String(s)=>s.encode_utf16().collect(),Value::StringUnits(units)=>units,_=>panic!("String result required")};assert_eq!(units,vec![unit,unit],"{unit:#06x}");}}
#[test]
fn string_repeat_workspace_work_steps_deadline_size_and_recovery(){
 for mode in 0..5{let mut r=Runtime::for_test();let before=r.value_bytes;let cap=r.limits.heap.retained_values;let string_cap=r.limits.capacity.string_bytes;let input=Value::StringUnits(vec![0xd800]);r.begin_job();if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=Instant::now();}else if mode==3{r.limits.heap.retained_values=before+3;}else{r.limits.capacity.string_bytes=3;}let error=r.string_repeat_value(&input,&[Value::Number(2.0)],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&(error.message.contains("work")||error.message.contains("step")||error.message.contains("time")||error.message.contains("workspace")||error.message.contains("String limit")),"{}",error.message);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());r.limits.heap.retained_values=cap;r.limits.capacity.string_bytes=string_cap;r.begin_job();assert!(r.string_repeat_value(&input,&[Value::Number(2.0)],&mut NoHost).is_ok());assert_eq!(r.value_bytes,before);}
}
