//! Original ordered match/search hook, authority and recovery witnesses.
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
fn string_match_search_protocol_order_original_argument_and_arbitrary_result(){check(r#"
for(var method of ['match','search']){var key=Symbol[method],trace='',receiver={toString:function(){throw 'early coercion';}},result={},pattern={get [key](){trace+='g';return function(v){trace+='h';if(this!==pattern||arguments.length!==1||v!==receiver)throw 'hook inputs';return result;};}};
if(String.prototype[method].call(receiver,pattern,7)!==result||trace!=='gh')throw 'hook order';
for(var value of [undefined,null,false,0,'raw\ud800',Symbol(),7n]){var p={[key]:function(){return value;}};if(String.prototype[method].call(receiver,p)!==value)throw 'arbitrary result';}
var raw='A\ud800';var p={[key]:function(v){if(v!==raw)throw 'raw argument';return v;}};if(raw[method](p)!==raw)throw 'raw direct route';}
"#);}
#[test]
fn string_match_search_protocol_coercibility_getmethod_and_fallback(){check(r#"
for(var method of ['match','search']){var key=Symbol[method],trace='',pattern={get [key](){trace+='g';return 7;}};
for(var receiver of [null,undefined]){var caught=false;try{String.prototype[method].call(receiver,pattern);}catch(e){caught=e.name==='TypeError';}if(!caught||trace!=='')throw 'coercibility first';}
var receiver={toString:function(){trace+='s';return 'abc';}},caught=false;try{String.prototype[method].call(receiver,pattern);}catch(e){caught=e.name==='TypeError';}if(!caught||trace!=='g')throw 'noncallable ordering';
trace='';String.prototype[method].call(receiver,undefined);if(trace!=='s')throw 'undefined fallback';
trace='';String.prototype[method].call(receiver,null);if(trace!=='s')throw 'null fallback';
var rx=/b/,value='abc'[method](rx);if(method==='search'?value!==1:value[0]!=='b')throw 'existing regexp fallback';}
var r=/b/g;r.lastIndex=2;if('abc'.search(r)!==1||r.lastIndex!==2)throw 'search lastIndex';if('bxb'.match(r).join(',')!=='b,b'||r.lastIndex!==0)throw 'global match';
"#);}
#[test]
fn string_match_search_protocol_proxy_and_primitive_vs_boxed_lookup(){check(r#"
for(var method of ['match','search']){var key=Symbol[method],trace='',target={},p=new Proxy(target,{get:function(t,k,r){if(t!==target||k!==key||r!==p)throw 'proxy get';trace+='g';return function(v){if(this!==p||v!=='abc')throw 'proxy call';trace+='h';return 7;};}});if('abc'[method](p)!==7||trace!=='gh')throw 'proxy order';
var reads=0,boxed=new String('b');Object.defineProperty(String.prototype,key,{get:function(){reads++;return function(v){if(this!==boxed||v!=='abc')throw 'boxed inputs';return 42;};},configurable:true});var nativeResult='abc'[method]('b');if(reads!==0||(method==='search'?nativeResult!==1:nativeResult[0]!=='b'))throw 'primitive skips symbol lookup';if('abc'[method](boxed)!==42||reads!==1)throw 'boxed inherited hook';delete String.prototype[key];
var pair=Proxy.revocable({},{});pair.revoke();var caught=false;try{'abc'[method](pair.proxy);}catch(e){caught=e.name==='TypeError';}if(!caught)throw 'revoked hook';}
"#);}
#[test]
fn string_match_search_protocol_abrupt_identity_capture_and_reentry(){check(r#"
for(var method of ['match','search']){var key=Symbol[method];for(var stage of ['get','call']){var trace='',marker={},p={get [key](){trace+='g';if(stage==='get')throw marker;return function(){trace+='h';throw marker;};}},caught;try{'abc'[method](p);}catch(e){caught=e;}if(caught!==marker||trace!==(stage==='get'?'g':'gh'))throw 'abrupt identity';}
var calls=0,p={get [key](){Object.defineProperty(p,key,{value:function(){throw 'reread';}});return function(){calls++;if('nested'[method]({[key]:function(v){return v;}})!=='nested')throw 'reentry';return 7;};}};if('abc'[method](p)!==7||calls!==1)throw 'captured method';}
"#);}
#[test]
fn string_match_search_protocol_foreign_hooks_and_borrowed_method_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
 for name in ["Object","String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 let foreign=r.with_intrinsic_realm(Some(realm),|r|r.execute("(function(v){return {value:v};});",&mut NoHost).map_err(Fault::new)).unwrap();r.define_global("foreignHook",foreign).unwrap();
 r.execute(r#"
for(var method of ['match','search']){var key=Symbol[method],receiver={},p={[key]:foreignHook},out=String.prototype[method].call(receiver,p);if(out.value!==receiver||Object.getPrototypeOf(out)!==ChildObject.prototype)throw 'foreign hook realm';
var touched=0,p={get [key](){touched++;throw 'early lookup';}},caught=undefined;try{ChildString.prototype[method].call(null,p);}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype||touched!==0)throw 'native error realm';
if(ChildString.prototype[method].call(receiver,{[key]:function(v){return v;}})!==receiver||Object.getPrototypeOf([])!==Array.prototype)throw 'borrowed restore';}
"#,&mut NoHost).unwrap();assert_eq!(r.global_environment,0);assert_eq!(r.native_access_caller,None);clean(&r);
}
#[test]
fn string_match_search_protocol_fatal_hook_effect_and_fresh_recovery(){
 for method in ["match","search"]{for stage in ["get","call"]{
  let mut r=Runtime::for_capacity_test();let body="published={kept:7};while(true){}";
  let source=if stage=="get"{format!("var published,p={{get [Symbol.{method}](){{{body}}}}};")}else{format!("var published,p={{[Symbol.{method}]:function(){{{body}}}}};")};
  r.execute(&source,&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let error=r.execute(&format!("'abc'.{method}(p);"),&mut NoHost).unwrap_err();assert!(error.contains("2048"),"{error}");clean(&r);
  r.limits.steps=steps;r.begin_job();r.execute(&format!("if(published.kept!==7||'abc'.{method}({{[Symbol.{method}]:function(v){{return v;}}}})!=='abc')throw 'fresh recovery';"),&mut NoHost).unwrap();clean(&r);
 }}
}

#[test]
fn string_match_search_protocol_native_pattern_denied_after_coercibility(){
 struct Denied{calls:std::cell::Cell<usize>}
 impl Host for Denied {
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
  fn validate_window_access(&self,_:Option<u32>,_:u32)->Result<(),String>{self.calls.set(self.calls.get()+1);Err("pattern owner denied".into())}
  fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("denied native read")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("denied native write")}
  fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("denied native call")}
 }
 for method in ["match","search"]{
  let mut r=Runtime::for_capacity_test();let mut host=Denied{calls:std::cell::Cell::new(0)};
  let fault=r.string_match_search_value(Value::Null,method,&[Value::Host(42)],&mut host).unwrap_err();assert!(fault.exception.is_some());assert_eq!(host.calls.get(),0);clean(&r);
  let fault=r.string_match_search_value(Value::Number(7.0),method,&[Value::Host(42)],&mut host).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("owner denied"),"{}",fault.message);assert_eq!(host.calls.get(),1);clean(&r);
  r.begin_job();r.execute("if('abc'.search({[Symbol.search]:function(v){return v;}})!=='abc')throw 'native refusal recovery';",&mut NoHost).unwrap();clean(&r);
 }
}

#[test]
fn string_match_search_protocol_hook_call_guards_and_recovery(){
 for method in ["match","search"]{
  let mut r=Runtime::for_capacity_test();let pattern=r.execute(&format!("var calls=0,p={{[Symbol.{method}]:function(){{calls++;return 7;}}}};p;"),&mut NoHost).unwrap();let cap=r.limits.capacity;
  for mode in ["arguments","string"]{
   r.begin_job();if mode=="arguments"{r.limits.capacity.arguments=0;}else{r.limits.capacity.string_bytes=1;}
   let fault=r.string_match_search_value(Value::String("long".into()),method,std::slice::from_ref(&pattern),&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&(fault.message.contains("argument")||fault.message.contains("Argument")||fault.message.contains("String limit")),"{}",fault.message);clean(&r);
   r.limits.capacity=cap;r.begin_job();r.execute("if(calls!==0)throw 'hook ran before refusal';",&mut NoHost).unwrap();
   assert!(matches!(r.string_match_search_value(Value::Number(7.0),method,std::slice::from_ref(&pattern),&mut NoHost).unwrap(),Value::Number(7.0)));r.execute("calls=0;",&mut NoHost).unwrap();clean(&r);
  }
 }
}

#[test]
fn string_match_search_protocol_owned_fallback_exact_work_and_recovery(){
 for method in ["match","search"]{for receiver in [Value::String("a".repeat(2048)),Value::StringUnits(vec![0xd800;2048])]{
  let args=[Value::String("Z".into())];let mut control=Runtime::for_capacity_test();control.begin_job();let allowance=control.copy_bytes;
  let expected=match &receiver {Value::String(text)=>control.regexp_string_method(text,method,&args,&mut NoHost),Value::StringUnits(units)=>control.regexp_string_method_units(units,method,&args,&mut NoHost),_=>unreachable!()}.unwrap();
  let used=allowance-control.copy_bytes;assert!(used>0);clean(&control);
  let mut r=Runtime::for_capacity_test();r.begin_job();r.copy_bytes=used;
  let actual=r.string_match_search_value(receiver.clone(),method,&args,&mut NoHost).unwrap();assert!(strict_equal(&actual,&expected));assert_eq!(r.copy_bytes,0);assert_eq!(r.value_bytes,control.value_bytes);clean(&r);
  let mut refused=Runtime::for_capacity_test();refused.begin_job();refused.copy_bytes=used-1;
  let fault=refused.string_match_search_value(receiver,method,&args,&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("String/copy work limit"),"{}",fault.message);clean(&refused);
  refused.begin_job();refused.execute("if('abc'.search({[Symbol.search]:function(v){return v;}})!=='abc')throw 'fresh recovery';",&mut NoHost).unwrap();clean(&refused);
 }}
}

#[test]
fn string_match_search_protocol_owned_fallback_keeps_string_limit_before_work(){
 for method in ["match","search"]{for receiver in [Value::String("a".repeat(2048)),Value::StringUnits(vec![0xd800;2048])]{
  let mut r=Runtime::for_capacity_test();let cap=r.limits.capacity.string_bytes;let bytes=receiver.bytes();let args=[Value::String("Z".into())];r.begin_job();r.limits.capacity.string_bytes=bytes-1;
  let copy=r.copy_bytes;let regexp=r.regexp_work;let objects=r.objects.len();let retained=r.value_bytes;
  let fault=r.string_match_search_value(receiver.clone(),method,&args,&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("String limit"),"{}",fault.message);assert_eq!(r.copy_bytes,copy);assert_eq!(r.regexp_work,regexp);assert_eq!(r.objects.len(),objects);assert_eq!(r.value_bytes,retained);clean(&r);
  r.limits.capacity.string_bytes=bytes;r.begin_job();let out=r.string_match_search_value(receiver,method,&args,&mut NoHost).unwrap();assert!(if method=="match"{matches!(out,Value::Null)}else{matches!(out,Value::Number(n) if n == -1.0)});clean(&r);
  r.limits.capacity.string_bytes=cap;r.begin_job();r.execute("if('abc'.search({[Symbol.search]:function(v){return v;}})!=='abc')throw 'fresh size recovery';",&mut NoHost).unwrap();clean(&r);
 }}
}
