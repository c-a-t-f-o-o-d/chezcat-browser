//! Original ordinary separator conversion, authority and recovery witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}

#[test]
fn string_split_conversion_order_and_live_separator(){check(r#"
var trace='',p={get [Symbol.split](){trace+='g';return undefined;},[Symbol.toPrimitive]:function(h){if(this!==p||h!=='string'||arguments.length!==1)throw 'conversion inputs';trace+='p';return ',';}},receiver={toString:function(){trace+='s';return 'a,b,c';}},limit={valueOf:function(){trace+='l';return 2;}};
if(String.prototype.split.call(receiver,p,limit).join('|')!=='a|b'||trace!=='gslp')throw 'ordered conversion';
var trace='',p={toString:function(){throw 'stale method';}},limit={valueOf:function(){trace+='l';p.toString=function(){trace+='p';return ',';};return 1;}};if('a,b'.split(p,limit)[0]!=='a'||trace!=='lp')throw 'live separator';
var p={toString:function(){return {};},valueOf:function(){return ',';}};if('a,b'.split(p).join('|')!=='a|b')throw 'ordinary fallback';
"#);}

#[test]
fn string_split_conversion_zero_limit_and_abrupt_order(){check(r#"
var marker={},trace='',p={get [Symbol.split](){trace+='g';return null;},toString:function(){trace+='p';throw marker;}},receiver={toString:function(){trace+='s';return 'a,b';}},limit={valueOf:function(){trace+='l';return 0;}},caught;
try{String.prototype.split.call(receiver,p,limit);}catch(e){caught=e;}if(caught!==marker||trace!=='gslp')throw 'zero still converts separator';
trace='';caught=undefined;limit.valueOf=function(){trace+='l';throw marker;};try{String.prototype.split.call(receiver,p,limit);}catch(e){caught=e;}if(caught!==marker||trace!=='gsl')throw 'limit abrupt wins';
trace='';caught=undefined;receiver.toString=function(){trace+='s';throw marker;};try{String.prototype.split.call(receiver,p,limit);}catch(e){caught=e;}if(caught!==marker||trace!=='gs')throw 'receiver abrupt wins';
var count=0,p={toString:function(){count++;return ',';}};if('a,b'.split(p,0).length!==0||count!==1)throw 'zero successful conversion';
"#);}

#[test]
fn string_split_conversion_proxy_and_exact_utf16(){check(r#"
var trace='',target={},p=new Proxy(target,{get:function(t,k,r){if(t!==target||r!==p)throw 'proxy receiver';if(k===Symbol.split){trace+='g';return undefined;}if(k===Symbol.toPrimitive){trace+='p';return function(h){if(this!==p||h!=='string')throw 'proxy conversion';trace+='c';return '\ud800';};}throw 'unexpected key';}});
var out='a\ud800b\ud800'.split(p);if(out.length!==3||out[0]!=='a'||out[1]!=='b'||out[2]!==''||trace!=='gpc')throw 'raw proxy separator';
if('a\ud800b'.split({toString:function(){return '\ud800';}}).join('|')!=='a|b')throw 'raw ordinary separator';
if('a,b'.split(new String(',')).join('|')!=='a|b'||'a12b'.split({toString:function(){return 12;}}).join('|')!=='a|b')throw 'boxed and numeric conversion';
"#);}

#[test]
fn string_split_conversion_invalid_primitive_and_reentry(){check(r#"
for(var value of [Symbol(),{},function(){}]){var caught=false,p={[Symbol.toPrimitive]:function(h){return value;}};try{'abc'.split(p);}catch(e){caught=e.name==='TypeError';}if(!caught)throw 'invalid conversion result';}
var p={toString:function(){if('x:y'.split({toString:function(){return ':';}}).join('|')!=='x|y')throw 'nested';return ',';}};if('a,b'.split(p).join('|')!=='a|b')throw 'reentry';
var trace='',p={get [Symbol.toPrimitive](){trace+='g';throw 7;}},caught;try{'abc'.split(p);}catch(e){caught=e;}if(caught!==7||trace!=='g')throw 'getter abrupt';
if('anullb'.split(null).join('|')!=='a|b'||'abc'.split(undefined)[0]!=='abc'||'a12b'.split(12n).join('|')!=='a|b')throw 'primitive neighbors';
"#);}

#[test]
fn string_split_conversion_foreign_method_and_error_realm(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
 for name in ["Object","String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 let foreign=r.with_intrinsic_realm(Some(realm),|r|r.execute("(function(h){if(h!=='string')throw 'hint';return ',';});",&mut NoHost).map_err(Fault::new)).unwrap();r.define_global("foreign",foreign).unwrap();
 r.execute("var out='a,b'.split({[Symbol.toPrimitive]:foreign});if(out.join('|')!=='a|b'||Object.getPrototypeOf(out)!==Array.prototype)throw 'caller result realm';var caught;try{ChildString.prototype.split.call('abc',{[Symbol.toPrimitive]:function(){return {};}});}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'error realm';if('a,b'.split({toString:function(){return ',';}}).length!==2)throw 'restore';",&mut NoHost).unwrap();assert_eq!(r.global_environment,0);assert_eq!(r.native_access_caller,None);clean(&r);
}

#[test]
fn string_split_conversion_native_owner_revoked_by_limit(){
 struct Native{allowed:bool}
 impl Host for Native {
  fn owns_property(&self,_:u32,_:&str)->bool{false}
  fn primitive_conversion(&self,_:u32)->bool{true}
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
  fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("split conversion owner revoked".into())}}
  fn get(&mut self,_:u32,name:&str)->Result<Value,String>{panic!("unexpected native get {name}")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native set")}
  fn call(&mut self,handle:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((handle,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
 }
 let mut r=Runtime::for_capacity_test();let mut h=Native{allowed:true};r.define_global("native",Value::Host(1234)).unwrap();r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();
 r.execute("var gets=0;Object.defineProperty(native,Symbol.toPrimitive,{get:function(){gets++;return function(){return ',';};}});var limit={valueOf:function(){revoke();return 0;}};",&mut h).unwrap();
 let error=r.execute("'a,b'.split(native,limit);",&mut h).unwrap_err();assert!(error.contains("split conversion owner revoked"),"{error}");clean(&r);
 h.allowed=true;r.begin_job();r.execute("if(gets!==0||'a,b'.split(native).join('|')!=='a|b'||gets!==1)throw 'authorized recovery';",&mut h).unwrap();clean(&r);
}

#[test]
fn string_split_conversion_fatal_effect_and_fresh_recovery(){
 let mut r=Runtime::for_capacity_test();r.execute("var published,p={toString:function(){published={kept:7};while(true){}}};",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();
 let error=r.execute("'abc'.split(p,0);",&mut NoHost).unwrap_err();assert!(error.contains("2048"),"{error}");clean(&r);r.limits.steps=steps;r.begin_job();
 r.execute("if(published.kept!==7||'a,b'.split({toString:function(){return ',';}}).length!==2)throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn string_split_conversion_bigint_size_and_workspace_refusal_recover(){
 fn setup()->(Runtime,Value){let mut r=Runtime::for_capacity_test();let p=r.execute("var p={toString:function(){return huge;}};var huge=BigInt('9'.repeat(128));p;",&mut NoHost).unwrap();(r,p)}
 fn converted(r:&mut Runtime,p:Value)->Result<Value,Fault>{let marker=r.inhibit_transient_collection();let result=r.primitive_with_hint(p,true,&mut NoHost);r.restore_transient_marker(marker);result}
 let (mut r,p)=setup();let (mut control,cp)=setup();let cap=r.limits.capacity.string_bytes;
 r.limits.capacity.string_bytes=127;control.limits.capacity.string_bytes=127;r.begin_job();control.begin_job();let expected=converted(&mut control,cp.clone()).unwrap_err();
 let fault=r.string_split_protocol_value(Value::String("a".into()),&[p.clone(),Value::Number(0.0)],&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("String limit"),"{}",fault.message);assert_eq!(fault.message,expected.message);assert_eq!(r.value_bytes,control.value_bytes,"Keep exactly the callback's own runtime bookkeeping, without split workspace");clean(&r);clean(&control);
 for runtime in [&mut r,&mut control]{runtime.limits.capacity.string_bytes=cap;runtime.begin_job();runtime.execute("p.toString=function(){return 'a';};",&mut NoHost).unwrap();runtime.begin_job();}
 assert!(matches!(converted(&mut control,cp).unwrap(),Value::String(s) if s=="a"));let limit=r.limits.heap.retained_values;r.limits.heap.retained_values=control.value_bytes;
 let fault=r.string_split_protocol_value(Value::String("a".into()),&[p,Value::Number(0.0)],&mut NoHost).unwrap_err();assert!(fault.message.contains("String split workspace limit"),"{}",fault.message);assert_eq!(r.value_bytes,control.value_bytes,"Refund only operation-owned backing; preserve callback bookkeeping");clean(&r);clean(&control);
 r.limits.heap.retained_values=limit;r.begin_job();r.execute("if('a'.split(p).length!==2)throw 'size and workspace recovery';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn string_split_conversion_borrowed_bigint_one_output_budget_and_preflight(){
 let mut r=Runtime::for_capacity_test();let separator=Value::BigInt("9".repeat(128).into());let args=[separator,Value::Number(0.0)];
 r.begin_job();r.copy_bytes=128;let out=r.string_split_value(&Value::String(String::new()),&args,&mut NoHost).unwrap();assert!(matches!(out,Value::Object(_)));assert_eq!(r.copy_bytes,0);clean(&r);
 r.begin_job();r.copy_bytes=127;let retained=r.value_bytes;let fault=r.string_split_value(&Value::String(String::new()),&args,&mut NoHost).unwrap_err();assert!(fault.message.contains("String/copy work limit"),"{}",fault.message);let report=r.work_attribution.failure_report().unwrap();assert!(report.contains("First rejected: category=conversion-output; requested=128;"),"{report}");assert_eq!(r.value_bytes,retained);clean(&r);
 r.begin_job();r.limits.capacity.string_bytes=127;let copy=r.copy_bytes;let fault=r.string_split_value(&Value::String(String::new()),&args,&mut NoHost).unwrap_err();assert!(fault.message.contains("String limit"),"{}",fault.message);assert_eq!(r.copy_bytes,copy);assert_eq!(r.value_bytes,retained);clean(&r);
 r.limits.capacity.string_bytes=Runtime::for_capacity_test().limits.capacity.string_bytes;r.begin_job();r.execute("if('a12b'.split(12n).join('|')!=='a|b')throw 'borrowed bigint recovery';",&mut NoHost).unwrap();clean(&r);
}
