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
function D(){}var instance=new D(),chain=D;for(var i=0;i<2000;i++)chain=chain.bind(null);if(!(instance instanceof chain)||(7 instanceof chain))throw 'iterative ordinary chain';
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
