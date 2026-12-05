use crate::javascript::{Host, Runtime, Value};

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}

#[test]
fn proxy_integrity_is_extensible_fallback_dynamic_inherited_trap_and_exact_inputs(){
    let mut runtime=Runtime::for_test();runtime.execute(r#"
var target={},parent={},handler=Object.create(parent),p=new Proxy(target,handler),lookups=0,calls=0;
Object.defineProperty(parent,'isExtensible',{configurable:true,get:function(){if(this!==handler)throw 'getter receiver';lookups++;return null;}});
if(!Object.isExtensible(p)||lookups!==1)throw 'null trap fallback';
Object.defineProperty(parent,'isExtensible',{configurable:true,get:function(){lookups++;return function(t){'use strict';if(this!==handler||t!==target||arguments.length!==1)throw 'trap inputs';calls++;return 1;};}});
if(!Object.isExtensible(p)||lookups!==2||calls!==1)throw 'dynamic inherited trap';
delete parent.isExtensible;Object.preventExtensions(target);if(Object.isExtensible(p)!==false)throw 'live fallback';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_is_extensible_boolean_and_live_target_invariants(){
    Runtime::for_test().execute(r#"
var target={},handler={isExtensible:function(t){Object.preventExtensions(t);return 0;}},p=new Proxy(target,handler);
if(Object.isExtensible(p)!==false||Object.isExtensible(target)!==false)throw 'post trap live state';
handler.isExtensible=function(){return {};};var caught;try{Object.isExtensible(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'truthy invariant';
var open={},q=new Proxy(open,{isExtensible:function(){return false;}});caught=undefined;try{Object.isExtensible(q);}catch(e){caught=e;}if(!(caught instanceof TypeError)||!Object.isExtensible(open))throw 'false invariant';
"#,&mut NoHost).unwrap();
}

#[test]
fn proxy_integrity_is_extensible_abrupt_lookup_callability_and_callback_identity(){
    Runtime::for_test().execute(r#"
var target={},marker={},handler={},p=new Proxy(target,handler),calls=0,caught;
Object.defineProperty(handler,'isExtensible',{configurable:true,get:function(){calls++;throw marker;}});
try{Object.isExtensible(p);}catch(e){caught=e;}if(caught!==marker||calls!==1)throw 'getter abrupt identity';
Object.defineProperty(handler,'isExtensible',{configurable:true,writable:true,value:7});caught=undefined;try{Object.isExtensible(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'trap callability';
handler.isExtensible=function(){throw marker;};caught=undefined;try{Object.isExtensible(p);}catch(e){caught=e;}if(caught!==marker)throw 'callback abrupt identity';
handler.isExtensible=undefined;if(!Object.isExtensible(p)||!Object.isExtensible(target))throw 'fresh trap recovery';
"#,&mut NoHost).unwrap();
}

#[test]
fn proxy_integrity_is_extensible_depth_refusal_restores_roots_and_recovers(){
    let mut runtime=Runtime::for_test();
    let proxy=match runtime.execute("var target={},calls=0,p=new Proxy(target,{get isExtensible(){calls++;return undefined;}});p;",&mut NoHost).unwrap(){Value::Object(id)=>id,_=>panic!("genuine proxy")};
    runtime.begin_job();runtime.call_depth=crate::javascript::MAX_CALL_DEPTH;
    let error=runtime.proxy_is_extensible(proxy,&Value::Object(proxy),&mut NoHost).unwrap_err();
    assert!(error.message.contains("Proxy operation call limit"),"{}",error.message);
    assert_eq!(runtime.call_depth,crate::javascript::MAX_CALL_DEPTH);
    assert_eq!(runtime.transient_roots.owned_call_depth,0);
    assert!(runtime.transient_registration_is_empty());
    runtime.call_depth=0;runtime.begin_job();
    runtime.execute("if(calls!==0||!Object.isExtensible(p)||calls!==1)throw 'fresh depth recovery';",&mut NoHost).unwrap();
    assert!(runtime.transient_registration_is_empty());
}
