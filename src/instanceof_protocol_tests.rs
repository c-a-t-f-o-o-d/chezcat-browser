//! Original custom HasInstance, bound delegation and authority witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("instanceof native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("instanceof native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("instanceof native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}

#[test]
fn instanceof_protocol_symbol_descriptor_and_agent_identity(){
 let mut r=Runtime::for_capacity_test();
 r.execute("var key=Symbol.hasInstance,d=Object.getOwnPropertyDescriptor(Symbol,'hasInstance');if(typeof key!=='symbol'||key.description!=='Symbol.hasInstance'||d.value!==key||d.writable||d.enumerable||d.configurable||Symbol.keyFor(key)!==undefined||Symbol.for('Symbol.hasInstance')===key)throw 'identity';",&mut NoHost).unwrap();
 let realm=r.allocate_intrinsic_realm().unwrap();let child=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"Symbol")).unwrap();r.define_global("ChildSymbol",child).unwrap();
 r.execute("if(ChildSymbol.hasInstance!==key)throw 'agent identity';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn instanceof_protocol_order_receiver_arity_and_boolean_results(){check(r#"
var trace='',value={toString:function(){throw 'left conversion';}},rhs={get [Symbol.hasInstance](){trace+='g';return function(v){trace+='h';if(this!==rhs||arguments.length!==1||v!==value)throw 'call';return {valueOf:function(){throw 'boolean conversion';}};};}};
function left(){trace+='l';return value;}function right(){trace+='r';return rhs;}
if(!(left() instanceof right())||trace!=='lrgh')throw 'order';
for(var result of [false,0,NaN,'',null,undefined]){var rhs={[Symbol.hasInstance]:function(){return result;}};if(7 instanceof rhs)throw 'false result';}
for(var result of [true,1,'yes',{},Symbol(),BigInt(1)]){var rhs={[Symbol.hasInstance]:function(){return result;}};if(!(7 instanceof rhs))throw 'true result';}
"#);}

#[test]
fn instanceof_protocol_type_errors_and_ordinary_fallback(){check(r#"
for(var rhs of [undefined,null,true,1,'x',Symbol(),BigInt(1)]){var caught=undefined;try{7 instanceof rhs;}catch(e){caught=e;}if(!caught||caught.name!=='TypeError')throw 'primitive RHS';}
for(var method of [false,0,'x',{},Symbol()]){var calls=0,rhs={get [Symbol.hasInstance](){calls++;return method;}},caught=undefined;try{7 instanceof rhs;}catch(e){caught=e;}if(!caught||caught.name!=='TypeError'||calls!==1)throw 'noncallable method';}
function C(){}var instance=new C();
for(var method of [undefined,null]){Object.defineProperty(C,Symbol.hasInstance,{value:method,configurable:true});if(!(instance instanceof C)||(7 instanceof C))throw 'ordinary fallback';}
Object.defineProperty(C,Symbol.hasInstance,{value:function(v){return v===7;},configurable:true});if(!(7 instanceof C)||(instance instanceof C))throw 'function override';
for(var method of [undefined,null]){var rhs={[Symbol.hasInstance]:method},caught=undefined;try{7 instanceof rhs;}catch(e){caught=e;}if(!caught||caught.name!=='TypeError')throw 'noncallable fallback';}
"#);}

#[test]
fn instanceof_protocol_proxy_get_and_revocation(){check(r#"
var trace='',target={},p=new Proxy(target,{get:function(t,k,r){if(t!==target||r!==p||k!==Symbol.hasInstance)throw 'lookup';trace+='g';return function(v){if(this!==p||v!==7)throw 'proxy call';trace+='h';return true;};}});
if(!(7 instanceof p)||trace!=='gh')throw 'proxy hook';
var trace='',p=new Proxy({},{get:function(t,k){if(k!==Symbol.hasInstance)throw 'prototype read';trace+='g';return undefined;}}),caught=undefined;try{7 instanceof p;}catch(e){caught=e;}if(!caught||caught.name!=='TypeError'||trace!=='g')throw 'proxy fallback';
var pair=Proxy.revocable({},{});pair.revoke();var caught=undefined;try{7 instanceof pair.proxy;}catch(e){caught=e;}if(!caught||caught.name!=='TypeError')throw 'revoked';
"#);}

#[test]
fn instanceof_protocol_bound_target_hooks_and_long_iterative_chain(){
 std::thread::Builder::new().stack_size(1024*1024).spawn(||check(r#"
var trace='';function C(){}var bound=C.bind(null);
Object.defineProperty(bound,Symbol.hasInstance,{get:function(){trace+='b';return undefined;},configurable:true});
Object.defineProperty(C,Symbol.hasInstance,{get:function(){trace+='t';return function(v){if(this!==C||v!==7)throw 'target call';trace+='h';return true;};},configurable:true});
if(!(7 instanceof bound)||trace!=='bth')throw 'bound target hook';
Object.defineProperty(bound,Symbol.hasInstance,{value:function(v){trace+='o';return false;},configurable:true});trace='';if((7 instanceof bound)||trace!=='o')throw 'bound own override';
function D(){}var instance=new D(),chain=D;for(var i=0;i<512;i++)chain=chain.bind(null);if(!(instance instanceof chain)||(7 instanceof chain))throw 'iterative ordinary chain';
Object.defineProperty(D,Symbol.hasInstance,{value:function(v){return v===7;}});if(!(7 instanceof chain))throw 'iterative custom target';
"#)).unwrap().join().unwrap();
}

#[test]
fn instanceof_protocol_abrupt_identity_reentry_and_captured_hook(){check(r#"
for(var stage of ['get','call']){var trace='',marker={},rhs={get [Symbol.hasInstance](){trace+='g';if(stage==='get')throw marker;return function(){trace+='h';throw marker;};}},caught=undefined;try{7 instanceof rhs;}catch(e){caught=e;}if(caught!==marker||trace!==(stage==='get'?'g':'gh'))throw 'abrupt identity';}
var calls=0,rhs={get [Symbol.hasInstance](){Object.defineProperty(rhs,Symbol.hasInstance,{value:function(){throw 'reread';}});return function(v){calls++;if(!(v instanceof {[Symbol.hasInstance]:function(){return true;}}))throw 'nested';return true;};}};
if(!(7 instanceof rhs)||calls!==1)throw 'captured hook';
"#);}

#[test]
fn instanceof_protocol_fatal_hook_preserves_effect_and_fresh_recovery(){
 for stage in ["get","call"] {
  let mut r=Runtime::for_capacity_test();let source=format!("var published,rhs={{get [Symbol.hasInstance](){{if('{stage}'==='get'){{published={{kept:7}};while(true){{}}}}return function(){{published={{kept:7}};while(true){{}}}};}}}};");r.execute(&source,&mut NoHost).unwrap();
  let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let error=r.execute("7 instanceof rhs;",&mut NoHost).unwrap_err();assert!(error.contains("2048"),"{error}");clean(&r);
  r.limits.steps=steps;r.begin_job();r.execute("if(published.kept!==7||!(7 instanceof {[Symbol.hasInstance]:function(){return true;}}))throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
 }
}

#[test]
fn instanceof_protocol_native_rhs_authority_before_symbol_read(){
 struct Denied;
 impl Host for Denied {
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(88)}
  fn validate_window_access(&self,_:Option<u32>,_:u32)->Result<(),String>{Err("instanceof owner denied".into())}
  fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("denied read")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("denied write")}
  fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("denied call")}
 }
 let mut r=Runtime::for_capacity_test();let fault=r.instance_of(Value::Number(7.0),Value::Host(42),&mut Denied).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("denied"),"{}",fault.message);clean(&r);
 r.begin_job();r.execute("if(!(7 instanceof {[Symbol.hasInstance]:function(){return true;}}))throw 'native refusal recovery';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn instanceof_protocol_default_metadata_immutable_inheritance_and_identity(){check(r#"
var key=Symbol.hasInstance,d=Object.getOwnPropertyDescriptor(Function.prototype,key),f=d.value;
if(typeof f!=='function'||f.name!=='[Symbol.hasInstance]'||f.length!==1||d.writable||d.enumerable||d.configurable||Object.hasOwn(f,'prototype'))throw 'default metadata';
function C(){}C[key]=function(){return true;};if(Object.hasOwn(C,key)||(7 instanceof C))throw 'inherited immutable default';
var caught=undefined;try{(function(){'use strict';C[key]=function(){};})();}catch(e){caught=e;}if(!caught||caught.name!=='TypeError')throw 'strict inherited write';
for(var receiver of [undefined,null,7,{},Symbol()])if(f.call(receiver,{})!==false)throw 'noncallable default receiver';
var calls=0;Object.defineProperty(Object.prototype,key,{get:function(){calls++;return function(){return true;};},configurable:true});
if((7 instanceof C)||!(7 instanceof {})||calls!==1)throw 'function default shadows Object hook';delete Object.prototype[key];
var spoof=function(){calls++;return true;};Object.defineProperty(spoof,'name',{value:'[Symbol.hasInstance]'});var rhs={[key]:spoof};calls=0;if(!(7 instanceof rhs)||calls!==1)throw 'name spoof';
Object.defineProperty(f,'name',{value:'renamed default'});if((7 instanceof C)||!((new C()) instanceof C))throw 'native identity survives rename';
"#);}

#[test]
fn instanceof_protocol_borrowed_default_bound_target_error_realm_and_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
 for name in ["Function","TypeError"] {let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute(r#"
if(ChildFunction.prototype[Symbol.hasInstance]===Function.prototype[Symbol.hasInstance])throw 'default function realm identity';
function C(){}C.prototype=1;Object.defineProperty(C,Symbol.hasInstance,{value:null});var bound=C.bind(null);
Object.defineProperty(bound,Symbol.hasInstance,{value:ChildFunction.prototype[Symbol.hasInstance]});
var caught=undefined;try{({}) instanceof bound;}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'bound target error realm';
if(ChildFunction.prototype[Symbol.hasInstance].call({},7)!==false||Object.getPrototypeOf([])!==Array.prototype)throw 'borrowed restore';
"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert_eq!(r.native_access_caller,None);clean(&r);
}

#[test]
fn instanceof_protocol_default_false_paths_borrow_supplied_payload(){
 let mut r=Runtime::for_capacity_test();
 let default=r.execute("Function.prototype[Symbol.hasInstance];",&mut NoHost).unwrap();
 let ctor=r.execute("function C(){};C;",&mut NoHost).unwrap();
 for raw in [Value::String("x".repeat(8192)),Value::StringUnits(vec![0xd800;8192])] {
  for receiver in [Value::Null,ctor.clone()] {
   r.begin_job();r.copy_bytes=0;
   let result=r.call_value(default.clone(),std::slice::from_ref(&raw),receiver,&mut NoHost).unwrap();
   assert!(matches!(result,Value::Bool(false)));assert_eq!(r.copy_bytes,0);clean(&r);
  }
 }
}

#[test]
fn instanceof_protocol_default_call_entry_guards_and_fresh_recovery(){
 let mut r=Runtime::for_capacity_test();let ctor=r.execute("function C(){};C;",&mut NoHost).unwrap();let cap=r.limits.capacity;
 for mode in ["arguments","string"] {
  r.begin_job();if mode=="arguments"{r.limits.capacity.arguments=0;}else{r.limits.capacity.string_bytes=1;}
  let fault=r.instance_of(Value::String("long".into()),ctor.clone(),&mut NoHost).unwrap_err();
  assert!(fault.exception.is_none()&&(fault.message.contains("argument")||fault.message.contains("Argument")||fault.message.contains("String limit")),"{}",fault.message);assert_eq!(r.native_access_caller,None);clean(&r);
  r.limits.capacity=cap;r.begin_job();assert!(matches!(r.instance_of(Value::Number(7.0),ctor.clone(),&mut NoHost).unwrap(),Value::Bool(false)));clean(&r);
 }
}

#[test]
fn instanceof_protocol_borrowed_default_native_caller_denial_and_restore(){
 struct Denied{seen:std::cell::RefCell<Vec<(Option<u32>,u32)>>}
 impl Host for Denied {
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
  fn validate_window_access(&self,caller:Option<u32>,owner:u32)->Result<(),String>{self.seen.borrow_mut().push((caller,owner));Err("borrowed default owner denied".into())}
  fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("denied native read")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("denied native write")}
  fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("denied native call")}
 }
 let mut r=Runtime::for_capacity_test();r.bind_browser_global(11).unwrap();let realm=r.allocate_intrinsic_realm().unwrap();
 let default=r.with_intrinsic_realm(Some(realm),|r|{r.bind_browser_global(77).map_err(Fault::new)?;r.execute("Function.prototype[Symbol.hasInstance];",&mut NoHost).map_err(Fault::new)}).unwrap();
 let ctor=r.execute("function C(){};C;",&mut NoHost).unwrap();let Value::Function(id)=ctor else{panic!("constructor")};let properties=r.ordinary_id(Ordinary::Function(id)).unwrap();r.store_symbol_property(properties,r.symbol_has_instance.unwrap(),default,Some((false,false,false))).unwrap();
 for previous in [None,Some(Some(123))] {
  r.native_access_caller=previous;r.begin_job();let mut host=Denied{seen:std::cell::RefCell::new(Vec::new())};
  let fault=r.instance_of(Value::Host(77),Value::Function(id),&mut host).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("owner denied"),"{}",fault.message);
  assert_eq!(*host.seen.borrow(),vec![(previous.unwrap_or(Some(11)),77)]);assert_eq!(r.native_access_caller,previous);assert_eq!(r.active_realm,None);assert_eq!(r.browser_global.map(|(w,_)|w),Some(11));clean(&r);
 }
}
