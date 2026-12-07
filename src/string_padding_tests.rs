//! Original directional String padding witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn string_padding_fixed_primitive_conversion_preflight_and_recovery(){
 for start in [true,false] {
  for (filler,n,expected) in [(Value::Bool(false),5,"f"),(Value::Bool(true),4,"t"),(Value::Null,4,"n"),(Value::Number(12.0),2,"1")] {
   let mut r=Runtime::for_capacity_test();let before=r.value_bytes;r.begin_job();r.copy_bytes=0;
   let fault=r.string_padding_value(&Value::String(String::new()),&[Value::Number(1.0),filler.clone()],start,&mut NoHost).unwrap_err();
   assert!(fault.exception.is_none());let report=r.work_attribution.failure_report().unwrap();
   assert!(report.contains(&format!("First rejected: category=conversion-output; requested={n}; remaining-before=0.")),"{report}");assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
   r.begin_job();let result=r.string_padding_value(&Value::String(String::new()),&[Value::Number(1.0),filler],start,&mut NoHost).unwrap();
   assert_eq!(result.to_text(),expected);
   assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
  }
 }
}

#[test]
fn string_padding_bigint_output_capacity_preflight_and_unused_filler(){
 for start in [true,false] {
  let mut r=Runtime::for_capacity_test();let cap=r.limits.capacity.string_bytes;let before=r.value_bytes;let filler=Value::BigInt("9".repeat(128).into());r.limits.capacity.string_bytes=64;
  r.begin_job();let work=r.copy_bytes;
  let fault=r.string_padding_value(&Value::String(String::new()),&[Value::Number(1.0),filler.clone()],start,&mut NoHost).unwrap_err();
  assert!(fault.exception.is_none()&&fault.message.contains("String limit"),"{}",fault.message);assert_eq!(r.copy_bytes,work-128);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
  r.begin_job();assert_eq!(r.string_padding_value(&Value::String("a".into()),&[Value::Number(1.0),filler.clone()],start,&mut NoHost).unwrap().to_text(),"a");
  r.limits.capacity.string_bytes=cap;r.begin_job();assert_eq!(r.string_padding_value(&Value::String(String::new()),&[Value::Number(1.0),filler],start,&mut NoHost).unwrap().to_text(),"9");assert_eq!(r.value_bytes,before);
 }
}

#[test]
fn string_padding_captured_filler_shares_output_workspace_and_refunds(){
 for start in [true,false] {
  for filler in [Value::BigInt("9".repeat(128).into()),Value::StringUnits(vec![0xd800;64])] {
   let mut r=Runtime::for_capacity_test();let before=r.value_bytes;let cap=r.limits.heap.retained_values;
   for headroom in [1,128] {
    r.limits.heap.retained_values=before+headroom;r.begin_job();
    let fault=r.string_padding_value(&Value::String(String::new()),&[Value::Number(1.0),filler.clone()],start,&mut NoHost).unwrap_err();
    assert!(fault.exception.is_none()&&fault.message.contains("workspace"),"{}",fault.message);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
   }
   let output_bytes=if matches!(filler,Value::BigInt(_)){1}else{2};
   r.limits.heap.retained_values=before+128+output_bytes;r.begin_job();
   let result=r.string_padding_value(&Value::String(String::new()),&[Value::Number(1.0),filler],start,&mut NoHost).unwrap();
   assert!(matches!(result,Value::String(ref s) if s=="9")||matches!(result,Value::StringUnits(ref u) if u==&[0xd800]));assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
   r.limits.heap.retained_values=cap;r.begin_job();assert_eq!(r.string_padding_value(&Value::String("A".into()),&[Value::Number(2.0),Value::String("x".into())],start,&mut NoHost).unwrap().to_text(),if start{"xA"}else{"Ax"});
  }
 }
}
#[test]
fn string_padding_metadata_generic_and_receivers(){succeeds(r#"
for(var name of ['padStart','padEnd']){var f=String.prototype[name],d=Object.getOwnPropertyDescriptor(String.prototype,name);if(f.name!==name||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';for(var v of [true,false,123,BigInt(17)]){var s=String(v);if(f.call(v,s.length+2,'x')!==(name==='padStart'?'xx'+s:s+'xx'))throw 'generic';}for(var v of [null,undefined,Symbol()]){var caught;try{f.call(v,3);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'receiver';}var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nonconstructor';}
"#);}
#[test]
fn string_padding_lengths_defaults_truncation_and_pair_boundaries(){succeeds(r#"
if('A'.padStart(4)!=='   A'||'A'.padEnd(4)!=='A   '||'A'.padStart(4,'xy')!=='xyxA'||'A'.padEnd(4,'xy')!=='Axyx'||''.padStart(3,'😀')!=='😀\ud83d'||''.padEnd(3,'😀')!=='😀\ud83d')throw 'defaults and truncation';if('\udc00'.padStart(2,'\ud800')!=='\ud800\udc00'||'\ud800'.padEnd(2,'\udc00')!=='\ud800\udc00')throw 'pair composition';for(var name of ['padStart','padEnd']){var f=String.prototype[name];for(var n of [undefined,null,NaN,-1,-Infinity,0,1,1.9])if(f.call('A',n,Symbol())!=='A')throw 'unused filler';if(f.call('A',Infinity,'')!=='A'||f.call('A',1e100,'')!=='A'||f.call('A',3.9,'x')!==(name==='padStart'?'xxA':'Axx'))throw 'length conversion';for(var v of [Symbol(),BigInt(2)]){var caught;try{f.call('',v,'');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'length TypeError';}var caught;try{f.call('A',2,Symbol());}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'filler TypeError';}
"#);}
#[test]
fn string_padding_order_capture_and_reentrant_filler(){succeeds(r#"
for(var name of ['padStart','padEnd']){var f=String.prototype[name],log='',receiver={[Symbol.toPrimitive]:function(h){log+='R'+h;return 'A';}},length={[Symbol.toPrimitive]:function(h){log+='L'+h;return 3;}},fill={[Symbol.toPrimitive]:function(h){log+='F'+h;String.prototype[name]=function(){return 'changed';};if(f.call('x',2,'y')!==(name==='padStart'?'yx':'xy'))throw 'nested';return '\ud800';}};if(f.call(receiver,length,fill)!==(name==='padStart'?'\ud800\ud800A':'A\ud800\ud800')||log!=='RstringLnumberFstring'||'x'[name](2)!=='changed')throw 'order and capture';String.prototype[name]=f;}
"#);}
#[test]
fn string_padding_abrupt_identity_and_completed_author_effects(){succeeds(r#"
for(var name of ['padStart','padEnd']){var f=String.prototype[name],marker=new TypeError('author'),log='',caught;try{f.call({toString:function(){log+='R';throw marker;}},{valueOf:function(){log+='L';return 3;}},{toString:function(){log+='F';return 'x';}});}catch(e){caught=e;}if(caught!==marker||log!=='R')throw 'receiver abrupt';log='';try{f.call({toString:function(){log+='R';return 'A';}},{valueOf:function(){log+='L';throw marker;}},{toString:function(){log+='F';return 'x';}});}catch(e){caught=e;}if(caught!==marker||log!=='RL')throw 'length abrupt';log='';try{f.call({toString:function(){log+='R';return 'A';}},{valueOf:function(){log+='L';return 3;}},{toString:function(){log+='F';throw marker;}});}catch(e){caught=e;}if(caught!==marker||log!=='RLF')throw 'filler abrupt';}
"#);}
#[test]
fn string_padding_all_single_code_units_exact(){let mut r=Runtime::for_test();for unit in 0u16..=u16::MAX{for start in [true,false]{r.begin_job();let actual=r.string_padding_value(&Value::String("A".into()),&[Value::Number(3.0),Value::StringUnits(vec![unit])],start,&mut NoHost).unwrap();let units:Vec<u16>=match actual{Value::String(s)=>s.encode_utf16().collect(),Value::StringUnits(u)=>u,_=>panic!("String required")};let expected=if start{vec![unit,unit,65]}else{vec![65,unit,unit]};assert_eq!(units,expected,"{unit:#06x} start={start}");}}}
#[test]
fn string_padding_resource_refusal_workspace_refund_and_recovery(){
for start in [true,false]{for mode in 0..5{let mut r=Runtime::for_test();let before=r.value_bytes;let cap=r.limits.heap.retained_values;let string_cap=r.limits.capacity.string_bytes;r.begin_job();if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=Instant::now();}else if mode==3{r.limits.heap.retained_values=before+3;}else{r.limits.capacity.string_bytes=3;}let error=r.string_padding_value(&Value::String("A".into()),&[Value::Number(3.0),Value::StringUnits(vec![0xd800])],start,&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&(error.message.contains("work")||error.message.contains("step")||error.message.contains("time")||error.message.contains("workspace")||error.message.contains("String limit")),"{}",error.message);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());r.limits.heap.retained_values=cap;r.limits.capacity.string_bytes=string_cap;r.begin_job();assert!(r.string_padding_value(&Value::String("A".into()),&[Value::Number(3.0),Value::StringUnits(vec![0xd800])],start,&mut NoHost).is_ok());assert_eq!(r.value_bytes,before);}}
}
