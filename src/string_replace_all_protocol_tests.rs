//! Original replaceAll hook ordering, authority and recovery witnesses.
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
fn string_replace_all_protocol_original_arguments_order_and_arbitrary_result(){check(r#"
var trace='',receiver={toString:function(){throw 'early receiver';}},replacement={toString:function(){throw 'early replacement';}},result={},p={get [Symbol.replace](){trace+='g';return function(v,l){trace+='h';if(this!==p||arguments.length!==2||v!==receiver||l!==replacement)throw 'inputs';return result;};}};
if(String.prototype.replaceAll.call(receiver,p,replacement,99)!==result||trace!=='gh')throw 'dispatch';
for(var value of [undefined,null,false,0,'raw\ud800',Symbol(),7n]){var p={[Symbol.replace]:function(){if(arguments.length!==2||arguments[1]!==undefined)throw 'missing replacement';return value;}};if('abc'.replaceAll(p)!==value)throw 'arbitrary result';}
var branded=/a/g;branded.lastIndex=9;var replacementCalls=0,replacementFunction=function(){replacementCalls++;throw 'replacement called';};branded[Symbol.replace]=function(v,r){if(this!==branded||v!==receiver||r!==replacementFunction||arguments.length!==2)throw 'branded inputs';return result;};if(String.prototype.replaceAll.call(receiver,branded,replacementFunction)!==result||branded.lastIndex!==9||replacementCalls!==0)throw 'custom wins brand';
var raw='A\ud800';if(raw.replaceAll({[Symbol.replace]:function(v,l){if(v!==raw||l!==0||arguments.length!==2)throw 'raw';return v;}},0)!==raw)throw 'raw route';
"#);}
#[test]
fn string_replace_all_protocol_coercibility_and_noncallable_order(){check(r#"
var reads=0,p={get [Symbol.replace](){reads++;return 7;}};
for(var receiver of [null,undefined]){var caught=false;try{String.prototype.replaceAll.call(receiver,p);}catch(e){caught=e.name==='TypeError';}if(!caught||reads!==0)throw 'coercibility first';}
var receiver={toString:function(){throw 'early conversion';}},caught=false;try{String.prototype.replaceAll.call(receiver,p);}catch(e){caught=e.name==='TypeError';}if(!caught||reads!==1)throw 'noncallable ordering';
var trace='',receiver={toString:function(){trace+='s';return 'a,b';}},replacement={toString:function(){trace+='r';return '|';}};if(String.prototype.replaceAll.call(receiver,',',replacement)!=='a|b'||trace!=='sr')throw 'fallback order';
if('a,b'.replaceAll(',','|')!=='a|b'||'abc'.replaceAll(undefined)!=='abc'||'a1b2'.replaceAll(/\d/g,'')!=='ab')throw 'existing fallback';
"#);}
#[test]
fn string_replace_all_protocol_proxy_boxed_and_primitive_lookup(){check(r#"
var trace='',target={},p=new Proxy(target,{get:function(t,k,r){if(t!==target||r!==p)throw 'get';if(k===Symbol.match){trace+='m';return undefined;}if(k!==Symbol.replace)throw 'key';trace+='g';return function(v,l){if(this!==p||v!=='abc'||l!==4)throw 'call';trace+='h';return 7;};}});if('abc'.replaceAll(p,4)!==7||trace!=='mgh')throw 'proxy';
var reads=0,boxed=new String(',');Object.defineProperty(String.prototype,Symbol.replace,{get:function(){reads++;return function(v){if(this!==boxed||v!=='a,b')throw 'boxed';return 42;};},configurable:true});if('a,b'.replaceAll(',','|')!=='a|b'||reads!==0)throw 'primitive skips get';if('a,b'.replaceAll(boxed)!==42||reads!==1)throw 'boxed inherits';delete String.prototype[Symbol.replace];
var pair=Proxy.revocable({},{});pair.revoke();var caught=false;try{'abc'.replaceAll(pair.proxy);}catch(e){caught=e.name==='TypeError';}if(!caught)throw 'revoked';
"#);}
#[test]
fn string_replace_all_protocol_abrupt_capture_and_reentry(){check(r#"
for(var stage of ['get','call']){var trace='',marker={},p={get [Symbol.replace](){trace+='g';if(stage==='get')throw marker;return function(){trace+='h';throw marker;};}},caught=undefined;try{'abc'.replaceAll(p);}catch(e){caught=e;}if(caught!==marker||trace!==(stage==='get'?'g':'gh'))throw 'abrupt';}
var calls=0,p={get [Symbol.replace](){Object.defineProperty(p,Symbol.replace,{value:function(){throw 'reread';}});return function(){calls++;if('nested'.replaceAll({[Symbol.replace]:function(v){return v;}})!=='nested')throw 'reentry';return 7;};}};if('abc'.replaceAll(p)!==7||calls!==1)throw 'captured';
"#);}
#[test]
fn string_replace_all_protocol_foreign_hook_and_borrowed_method_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
 for name in ["Object","String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 let foreign=r.with_intrinsic_realm(Some(realm),|r|r.execute("(function(v,l){return {value:v,replacement:l};});",&mut NoHost).map_err(Fault::new)).unwrap();r.define_global("foreignHook",foreign).unwrap();
 r.execute(r#"
var receiver={},replacement={},out=String.prototype.replaceAll.call(receiver,{[Symbol.replace]:foreignHook},replacement);if(out.value!==receiver||out.replacement!==replacement||Object.getPrototypeOf(out)!==ChildObject.prototype)throw 'foreign realm';
var reads=0,caught;try{ChildString.prototype.replaceAll.call(null,{get [Symbol.replace](){reads++;throw 'early';}});}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype||reads!==0)throw 'error realm';
if(ChildString.prototype.replaceAll.call(receiver,{[Symbol.replace]:function(v){return v;}})!==receiver||Object.getPrototypeOf([])!==Array.prototype)throw 'borrowed restore';
"#,&mut NoHost).unwrap();assert_eq!(r.global_environment,0);assert_eq!(r.native_access_caller,None);clean(&r);
}
#[test]
fn string_replace_all_protocol_fatal_hook_effect_and_fresh_recovery(){
 for stage in ["get","call"]{
  let mut r=Runtime::for_capacity_test();let body="published={kept:7};while(true){}";
  let source=if stage=="get"{format!("var published,p={{get [Symbol.replace](){{{body}}}}};")}else{format!("var published,p={{[Symbol.replace]:function(){{{body}}}}};")};
  r.execute(&source,&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let error=r.execute("'abc'.replaceAll(p);",&mut NoHost).unwrap_err();assert!(error.contains("2048"),"{error}");clean(&r);
  r.limits.steps=steps;r.begin_job();r.execute("if(published.kept!==7||'abc'.replaceAll({[Symbol.replace]:function(v){return v;}})!=='abc')throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn string_replace_all_protocol_native_separator_denied_after_coercibility(){
 struct Denied{calls:std::cell::Cell<usize>}
 impl Host for Denied {
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
  fn validate_window_access(&self,_:Option<u32>,_:u32)->Result<(),String>{self.calls.set(self.calls.get()+1);Err("separator owner denied".into())}
  fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("denied read")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("denied write")}
  fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("denied call")}
 }
 let mut r=Runtime::for_capacity_test();let mut host=Denied{calls:std::cell::Cell::new(0)};
 let fault=r.string_replace_all_protocol_value(Value::Null,&[Value::Host(42)],&mut host).unwrap_err();assert!(fault.exception.is_some());assert_eq!(host.calls.get(),0);clean(&r);
 let fault=r.string_replace_all_protocol_value(Value::Number(7.0),&[Value::Host(42)],&mut host).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("owner denied"));assert_eq!(host.calls.get(),1);clean(&r);
 r.begin_job();r.execute("if('abc'.replaceAll({[Symbol.replace]:function(v){return v;}})!=='abc')throw 'recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn string_replace_all_protocol_call_guards_and_recovery(){
 let mut r=Runtime::for_capacity_test();let pattern=r.execute("var calls=0,p={[Symbol.replace]:function(v){calls++;return v;}};p;",&mut NoHost).unwrap();let cap=r.limits.capacity;
 for mode in ["arguments","string"]{
  r.begin_job();if mode=="arguments"{r.limits.capacity.arguments=1;}else{r.limits.capacity.string_bytes=1;}
  let fault=r.string_replace_all_protocol_value(Value::String("long".into()),std::slice::from_ref(&pattern),&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&(fault.message.contains("argument")||fault.message.contains("Argument")||fault.message.contains("String limit")),"{}",fault.message);clean(&r);
  r.limits.capacity=cap;r.begin_job();r.execute("if(calls!==0)throw 'premature hook';",&mut NoHost).unwrap();assert!(matches!(r.string_replace_all_protocol_value(Value::Number(7.0),std::slice::from_ref(&pattern),&mut NoHost).unwrap(),Value::Number(7.0)));r.execute("calls=0;",&mut NoHost).unwrap();clean(&r);
 }
}

#[test]
fn string_replace_all_protocol_replacement_refused_before_copy_and_hook(){
 let mut r=Runtime::for_capacity_test();let p=r.execute("var calls=0,p={[Symbol.replace]:function(){calls++;return 7;}};p;",&mut NoHost).unwrap();let cap=r.limits.capacity;
 for mode in ["arguments","string"]{
  r.begin_job();r.copy_bytes=0;r.limits.capacity=cap;
  if mode=="arguments"{r.limits.capacity.arguments=1;}else{r.limits.capacity.string_bytes=1;}
  let args=[p.clone(),Value::StringUnits(vec![0xd800;8192])];
  let fault=r.string_replace_all_protocol_value(Value::Number(7.0),&args,&mut NoHost).unwrap_err();
  assert!(fault.exception.is_none());assert!(if mode=="arguments"{fault.message.contains("argument limit")}else{fault.message.contains("String limit")},"{}",fault.message);assert_eq!(r.copy_bytes,0);clean(&r);
 }
 r.limits.capacity=cap;r.begin_job();r.execute("if(calls!==0||'abc'.replaceAll(p)!==7)throw 'guard recovery';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn string_replace_all_protocol_fallback_keeps_existing_work_accounting(){
 for receiver in [Value::String("a".repeat(8192)),Value::StringUnits(vec![0xd800;8192])]{
  let mut routed=Runtime::for_capacity_test();let mut direct=Runtime::for_capacity_test();routed.begin_job();direct.begin_job();
  let args=[Value::String("missing".into()),Value::String("x".into())];
  let expected=direct.string_replace_value(receiver.clone(),&args,true,&mut NoHost).unwrap();
  let actual=routed.string_replace_all_protocol_value(receiver,&args,&mut NoHost).unwrap();
  assert!(strict_equal(&actual,&expected));assert_eq!(routed.copy_bytes,direct.copy_bytes);assert_eq!(routed.value_bytes,direct.value_bytes);clean(&routed);clean(&direct);
 }
}

#[test]
fn string_replace_all_protocol_flags_order_original_inputs_and_raw_flags(){check(r#"
var trace='',receiver={toString:function(){throw 'early receiver';}},replacement={toString:function(){throw 'early replacement';}},result={};
var p={get [Symbol.match](){trace+='m';return true;},get flags(){trace+='f';return {toString:function(){trace+='t';return 'g';}};},get [Symbol.replace](){trace+='r';return function(v,x){trace+='c';if(this!==p||v!==receiver||x!==replacement||arguments.length!==2)throw 'inputs';return result;};}};
if(String.prototype.replaceAll.call(receiver,p,replacement)!==result||trace!=='mftrc')throw 'ordered flags';
var p={[Symbol.match]:true,flags:'\ud800g',[Symbol.replace]:function(){return 7;}};if('abc'.replaceAll(p)!==7)throw 'raw flags';
var r=/a/;Object.defineProperty(r,'flags',{get:function(){throw 'flags skipped';}});r[Symbol.match]=false;r[Symbol.replace]=function(v){if(this!==r||v!==receiver)throw 'override inputs';return result;};if(String.prototype.replaceAll.call(receiver,r)!==result)throw 'false match bypass flags';
"#);}

#[test]
fn string_replace_all_protocol_flags_refusal_and_abrupt_skip_replace_lookup(){check(r#"
var receiver={toString:function(){throw 'early receiver';}};
for(var flags of [undefined,null,'','i',Symbol()]){var reads=0,p={[Symbol.match]:true,get flags(){return flags;},get [Symbol.replace](){reads++;throw 'early replace lookup';}},caught=false;try{String.prototype.replaceAll.call(receiver,p);}catch(e){caught=e.name==='TypeError';}if(!caught||reads!==0)throw 'flags refusal order';}
for(var stage of ['match','flags','convert']){var trace='',marker={},reads=0,p={get [Symbol.match](){trace+='m';if(stage==='match')throw marker;return true;},get flags(){trace+='f';if(stage==='flags')throw marker;return {toString:function(){trace+='t';throw marker;}};},get [Symbol.replace](){reads++;throw 'early replace';}},caught=undefined;try{String.prototype.replaceAll.call(receiver,p);}catch(e){caught=e;}if(caught!==marker||reads!==0||trace!==(stage==='match'?'m':stage==='flags'?'mf':'mft'))throw 'abrupt identity';}
"#);}

#[test]
fn string_replace_all_protocol_native_fallback_flags_read_once(){check(r#"
var trace='',reads=0,r=/a/g;Object.defineProperty(r,'flags',{get:function(){reads++;trace+='f';return 'g';}});
var receiver={toString:function(){trace+='s';return 'aa';}},replacement={toString:function(){trace+='p';return 'x';}};
if(String.prototype.replaceAll.call(receiver,r,replacement)!=='xx'||reads!==1||trace!=='fsp')throw 'one admitted flags read';
if('aba'.replaceAll('a','x')!=='xbx'||'aba'.replace('a','x')!=='xba')throw 'neighbor methods';
"#);}

#[test]
fn string_replace_all_protocol_native_match_getter_revokes_before_flags(){
 struct Native{allowed:bool}
 impl Host for Native {
  fn owns_property(&self,_:u32,_:&str)->bool{false}
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
  fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("replaceAll native owner revoked".into())}}
  fn get(&mut self,_:u32,name:&str)->Result<Value,String>{panic!("unexpected native get {name}")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native set")}
  fn call(&mut self,handle:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((handle,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
 }
 let mut r=Runtime::for_capacity_test();let mut h=Native{allowed:true};r.define_global("native",Value::Host(1234)).unwrap();r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();
 r.execute("var matches=0,flagsReads=0,replaceReads=0;Object.defineProperty(native,Symbol.match,{configurable:true,get:function(){matches++;revoke();return true;}});Object.defineProperty(native,'flags',{configurable:true,get:function(){flagsReads++;return 'g';}});Object.defineProperty(native,Symbol.replace,{configurable:true,get:function(){replaceReads++;return function(v,x){if(this!==native||x!==9)throw 'native inputs';return v;};}});",&mut h).unwrap();
 let error=r.execute("String.prototype.replaceAll.call(7,native,9);",&mut h).unwrap_err();assert!(error.contains("replaceAll native owner revoked"),"{error}");clean(&r);
 h.allowed=true;r.begin_job();r.execute("if(matches!==1||flagsReads!==0||replaceReads!==0)throw 'crossed revoked flags read';Object.defineProperty(native,Symbol.match,{configurable:true,get:function(){matches++;return true;}});if(String.prototype.replaceAll.call(7,native,9)!==7||matches!==2||flagsReads!==1||replaceReads!==1)throw 'authorized native recovery';",&mut h).unwrap();clean(&r);
}

#[test]
fn string_replace_all_protocol_bigint_flags_admitted_before_text_allocation(){
 let mut r=Runtime::for_capacity_test();let p=r.execute("var replaceReads=0,p={[Symbol.match]:true,flags:BigInt('9'.repeat(128)),get [Symbol.replace](){replaceReads++;return function(){return 7;};}};p;",&mut NoHost).unwrap();let cap=r.limits.capacity.string_bytes;r.limits.capacity.string_bytes=127;r.begin_job();let copy=r.copy_bytes;let objects=r.objects.len();let retained=r.value_bytes;
 let fault=r.string_replace_all_protocol_value(Value::Number(7.0),std::slice::from_ref(&p),&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("String limit"),"{}",fault.message);
 // Ordinary named lookup admits the five-byte property name before copying
 // its 128-byte value. The legacy input charge is another 128 bytes; no
 // decimal output conversion is admitted after the string-size refusal.
 assert_eq!(copy-r.copy_bytes,128*2+"flags".len(),"Only named lookup, flags property copy and legacy input charge");assert_eq!(r.objects.len(),objects);assert_eq!(r.value_bytes,retained);clean(&r);
 r.limits.capacity.string_bytes=cap;r.begin_job();r.execute("if(replaceReads!==0)throw 'hook after oversized flags';p.flags='g';if('abc'.replaceAll(p)!==7||replaceReads!==1)throw 'flags recovery';",&mut NoHost).unwrap();clean(&r);
}
