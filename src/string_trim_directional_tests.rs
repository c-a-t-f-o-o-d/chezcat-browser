//! Original exact directional whitespace trimming witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(source:&str){Runtime::for_test().execute(source,&mut NoHost).unwrap();}

#[test]
fn string_trim_directional_metadata_generic_and_rejected_receivers(){
 succeeds(r#"
for(var name of ['trimStart','trimEnd']){var f=String.prototype[name],d=Object.getOwnPropertyDescriptor(String.prototype,name);if(f.name!==name||f.length!==0||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';for(var value of [true,false,0,NaN,BigInt(17)])if(f.call(value)!==String(value))throw 'generic';for(var value of [null,undefined,Symbol()]){var caught;try{f.call(value);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'TypeError';}var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nonconstructor';}
"#);
}

#[test]
fn string_trim_directional_whitespace_edges_and_exact_surrogate_units(){
 succeeds(r#"
var spaces='\u0009\u000b\u000c\u0020\u00a0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200a\u202f\u205f\u3000\ufeff\u000a\u000d\u2028\u2029';
for(var value of ['A','😀','\ud800','\udfff','\udc00\ud800','A\ud800B','\ud800\u0000\udfff']){var source=spaces+value+spaces;if(source.trimStart()!==value+spaces||source.trimEnd()!==spaces+value||source.trimStart().trimEnd()!==value||new String(source).trimStart()!==value+spaces)throw 'exact directional trim';}
for(var value of ['\u0085','\u180e','\u200b','\u0000'])if((' '+value+' ').trimStart()!==value+' '||(' '+value+' ').trimEnd()!==' '+value)throw 'nonwhitespace';
if(spaces.trimStart()!==''||spaces.trimEnd()!==''||''.trimStart()!==''||''.trimEnd()!==''||' a b '.trimStart()!=='a b '||' a b '.trimEnd()!==' a b')throw 'empty and opposite edge';
"#);
}

#[test]
fn string_trim_directional_once_conversion_captured_methods_and_abrupt_identity(){
 succeeds(r#"
for(var name of ['trimStart','trimEnd']){var native=String.prototype[name],log='',receiver={[Symbol.toPrimitive]:function(h){log+=h;String.prototype[name]=function(){return 'replacement';};if(native.call(' x ')!==(name==='trimStart'?'x ':' x'))throw 'nested';return ' \ud800 ';}},unused={toString:function(){throw 'unused';}};
if(native.call(receiver,unused)!==(name==='trimStart'?'\ud800 ':' \ud800')||log!=='string'||'x'[name]()!=='replacement')throw 'captured';String.prototype[name]=native;var marker=new TypeError('author'),caught;try{native.call({toString:function(){receiver.effect=7;throw marker;}});}catch(e){caught=e;}if(caught!==marker||receiver.effect!==7)throw 'abrupt';}
"#);
}

#[test]
fn string_trim_directional_exact_key_json_and_boxed_conversion(){
 succeeds(r#"
var start=' \ud800 field\udfff '.trimStart(),end=' \ud800 field\udfff '.trimEnd(),record={};record[start]=1;record[end]=2;var parsed=JSON.parse(JSON.stringify(record)),keys=Reflect.ownKeys(parsed);if(keys[0]!=='\ud800 field\udfff '||keys[1]!==' \ud800 field\udfff'||parsed[keys[0]]!==1||parsed[keys[1]]!==2)throw 'exact keys';var boxed=new String('wrong'),calls=0;boxed.toString=function(){calls++;return ' \udfff ';};if(String.prototype.trimStart.call(boxed)!=='\udfff '||String.prototype.trimEnd.call(boxed)!==' \udfff'||calls!==2)throw 'boxed override';
"#);
}

#[test]
fn string_trim_directional_workspace_admission_and_fresh_recovery(){
 let mut r=Runtime::for_test();let before=r.value_bytes;let cap=r.limits.heap.retained_values;
 for start in [false,true]{let input=Value::StringUnits(vec![32,0xd800,32]);for headroom in 0..4{r.limits.heap.retained_values=before+headroom;r.begin_job();let error=r.string_trim_edges(&input,start,!start).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("workspace limit"));assert_eq!(r.value_bytes,before);}r.limits.heap.retained_values=before+4;r.begin_job();let actual=r.string_trim_edges(&input,start,!start).unwrap();assert!(matches!(actual,Value::StringUnits(units) if units==if start{vec![0xd800,32]}else{vec![32,0xd800]}));assert_eq!(r.value_bytes,before);}r.limits.heap.retained_values=cap;
}

#[test]
fn string_trim_directional_work_step_deadline_refusals_and_recovery(){
 for start in [false,true]{for mode in 0..3{let mut r=Runtime::for_test();let before=r.value_bytes;let input=Value::StringUnits(vec![32,0xd800,32]);r.begin_job();if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else{r.steps=256;r.job_deadline=Instant::now();}let error=r.string_trim_edges(&input,start,!start).unwrap_err();assert!(error.exception.is_none()&&(error.message.contains("work")||error.message.contains("step")||error.message.contains("time")));assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());r.begin_job();assert!(r.string_trim_edges(&input,start,!start).is_ok());assert_eq!(r.value_bytes,before);}}
}

#[test]
fn string_trim_directional_single_code_units_match_edition_whitespace(){
 let spaces=[0x0009,0x000a,0x000b,0x000c,0x000d,0x0020,0x00a0,0x1680,0x2000,0x2001,0x2002,0x2003,0x2004,0x2005,0x2006,0x2007,0x2008,0x2009,0x200a,0x2028,0x2029,0x202f,0x205f,0x3000,0xfeff];
 let mut r=Runtime::for_test();for unit in 0u16..=u16::MAX{for start in [false,true]{r.begin_job();let input=Value::StringUnits(vec![unit]);let actual=r.string_trim_edges(&input,start,!start).unwrap();let actual:Vec<u16>=match actual{Value::String(s)=>s.encode_utf16().collect(),Value::StringUnits(units)=>units,_=>panic!("String result required")};let expected=if spaces.contains(&unit){vec![]}else{vec![unit]};assert_eq!(actual,expected,"unit={unit:#06x}, start={start}");}}
}
