//! Boolean prototype reflection composes the existing internal methods.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
#[test]
fn reflect_set_prototype_metadata_capture_and_strict_validation(){
 Runtime::for_test().execute(r#"
var f=Reflect.setPrototypeOf,d=Object.getOwnPropertyDescriptor(Reflect,'setPrototypeOf');if(typeof f!=='function'||f.name!=='setPrototypeOf'||f.length!==2||f.prototype!==undefined||f.toString().indexOf('[native code]')<0||d.value!==f||!d.writable||!d.configurable||d.enumerable)throw 'metadata';
var caught;try{new f({},null);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';var calls=0,p=new Proxy({},{get setPrototypeOf(){calls++;throw 'trap';}});
for(var bad of [undefined,null,0,true,'text',BigInt('0'),Symbol('x')]){caught=undefined;try{f(bad,{});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'target object';}
for(var badProto of [undefined,0,true,'text',BigInt('0'),Symbol('x')]){caught=undefined;try{f(p,badProto);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'prototype validation';}if(calls)throw 'trap before validation';
var target={},next={};Reflect.setPrototypeOf=7;delete Reflect.setPrototypeOf;if(f.call(17,target,next)!==true||Object.getPrototypeOf(target)!==next)throw 'captured entry';Object.defineProperty(Reflect,'setPrototypeOf',d);
"#,&mut NoHost).unwrap();
}
#[test]
fn reflect_set_prototype_ordinary_same_closed_immutable_cycle_and_function(){
 Runtime::for_test().execute(r#"
var target={},next={},base=Object.getPrototypeOf(target);if(Reflect.setPrototypeOf(target,next)!==true||Object.getPrototypeOf(target)!==next||Reflect.setPrototypeOf(target,null)!==true||Object.getPrototypeOf(target)!==null)throw 'ordinary';
Object.preventExtensions(target);if(Reflect.setPrototypeOf(target,null)!==true||Reflect.setPrototypeOf(target,base)!==false||Object.getPrototypeOf(target)!==null)throw 'closed';var caught;try{Object.setPrototypeOf(target,base);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'Object still throws';
if(Reflect.setPrototypeOf(Object.prototype,null)!==true||Reflect.setPrototypeOf(Object.prototype,{})!==false)throw 'immutable';var ancestor={},child=Object.create(ancestor);if(Reflect.setPrototypeOf(ancestor,child)!==false||Object.getPrototypeOf(ancestor)!==Object.prototype)throw 'cycle';
function fn(){return 17;}if(Reflect.setPrototypeOf(fn,next)!==true||Object.getPrototypeOf(fn)!==next||fn()!==17)throw 'callable target';
"#,&mut NoHost).unwrap();
}
#[test]
fn reflect_set_prototype_proxy_boolean_callbacks_live_invariants_and_fallback(){
 Runtime::for_test().execute(r#"
var target={},next={},base=Object.getPrototypeOf(target),calls=0,parent={get setPrototypeOf(){calls++;if(this!==handler)throw 'lookup this';return function(t,p){calls++;if(this!==handler||t!==target||p!==next)throw 'trap identity';return 0;};}},handler=Object.create(parent),proxy=new Proxy(target,handler);
if(Reflect.setPrototypeOf(proxy,next)!==false||calls!==2||Object.getPrototypeOf(target)!==base)throw 'false Boolean';
Object.defineProperty(handler,'setPrototypeOf',{configurable:true,writable:true,value:function(t,p){Object.setPrototypeOf(t,p);Object.preventExtensions(t);return 'yes';}});if(Reflect.setPrototypeOf(proxy,next)!==true||Object.getPrototypeOf(target)!==next)throw 'live truthy invariant';
handler.setPrototypeOf=function(){return true;};var caught;try{Reflect.setPrototypeOf(proxy,null);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'closed invariant';handler.setPrototypeOf=function(){return false;};if(Reflect.setPrototypeOf(proxy,null)!==false)throw 'false skips invariant';
handler.setPrototypeOf=null;if(Reflect.setPrototypeOf(proxy,next)!==true||Reflect.setPrototypeOf(proxy,null)!==false)throw 'closed fallback';var a={},b=Object.create(a);if(Reflect.setPrototypeOf(new Proxy(a,{}),b)!==false)throw 'cycle fallback';
"#,&mut NoHost).unwrap();
}
#[test]
fn reflect_set_prototype_proxy_abrupt_identity_preserves_effects_and_recovers(){
 let mut r=Runtime::for_test();r.execute(r#"
var target={},next={},marker={},handler={},proxy=new Proxy(target,handler),caught;Object.defineProperty(handler,'setPrototypeOf',{configurable:true,get:function(){throw marker;}});try{Reflect.setPrototypeOf(proxy,next);}catch(e){caught=e;}if(caught!==marker)throw 'getter identity';
Object.defineProperty(handler,'setPrototypeOf',{configurable:true,writable:true,value:7});caught=undefined;try{Reflect.setPrototypeOf(proxy,next);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'noncallable';
handler.setPrototypeOf=function(t,p){Object.setPrototypeOf(t,p);throw marker;};caught=undefined;try{Reflect.setPrototypeOf(proxy,next);}catch(e){caught=e;}if(caught!==marker||Object.getPrototypeOf(target)!==next)throw 'callback effects';handler.setPrototypeOf=undefined;if(Reflect.setPrototypeOf(proxy,null)!==true||Object.getPrototypeOf(target)!==null)throw 'recovery';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn reflect_set_prototype_proxy_depth_refusal_restores_roots_and_fresh_job(){
 let mut r=Runtime::for_test();let proxy=r.execute("var calls=0,target={},proxy=new Proxy(target,{get setPrototypeOf(){calls++;return undefined;}});proxy;",&mut NoHost).unwrap();
 r.begin_job();r.call_depth=crate::javascript::MAX_CALL_DEPTH;let error=r.reflect_set_prototype_of(&[proxy,Value::Null],&mut NoHost).unwrap_err();assert!(error.message.contains("Proxy operation call limit"),"{}",error.message);assert_eq!(r.call_depth,crate::javascript::MAX_CALL_DEPTH);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());
 r.call_depth=0;r.begin_job();r.execute("if(calls||Reflect.setPrototypeOf(proxy,null)!==true||calls!==1||Object.getPrototypeOf(target)!==null)throw 'depth recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
