//! Prototype setting retains ordinary refusal, actual target identity and live Proxy invariants.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}

#[test]
fn proxy_prototype_set_dynamic_inherited_trap_inputs_and_nullish_fallback(){
 let mut runtime=Runtime::for_test();runtime.execute(r#"
var target={},parent={},handler=Object.create(parent),p=new Proxy(target,handler),next={},lookups=0,calls=0,expected=next;
Object.defineProperty(parent,'setPrototypeOf',{configurable:true,get:function(){if(this!==handler)throw 'getter receiver';lookups++;return function(t,proto){'use strict';if(this!==handler||t!==target||proto!==expected||arguments.length!==2)throw 'trap inputs';calls++;return {};};}});
if(Object.setPrototypeOf(p,next)!==p||Object.getPrototypeOf(target)!==Object.prototype||calls!==1||lookups!==1)throw 'truthy need not mutate open target';
expected=null;if(Object.setPrototypeOf(p,null)!==p||calls!==2||lookups!==2)throw 'null exact argument';expected=function(){};if(Object.setPrototypeOf(p,expected)!==p||calls!==3)throw 'function prototype identity';
delete parent.setPrototypeOf;handler.setPrototypeOf=null;if(Object.setPrototypeOf(p,next)!==p||Object.getPrototypeOf(target)!==next||Object.getPrototypeOf(p)!==next)throw 'null fallback';handler.setPrototypeOf=undefined;if(Object.setPrototypeOf(p,null)!==p||Object.getPrototypeOf(target)!==null)throw 'undefined fallback';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
 let wrapper=runtime.objects.iter().find(|object|object.proxy.is_some()).unwrap();assert!(wrapper.properties.is_empty()&&wrapper.symbol_properties.is_empty()&&wrapper.prototype.is_none());
}

#[test]
fn proxy_prototype_set_false_refusal_legacy_setter_and_validation_order(){
 Runtime::for_test().execute(r#"
var target={},handler={setPrototypeOf:function(){return 0;}},p=new Proxy(target,handler),next={},caught;
try{Object.setPrototypeOf(p,next);}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.getPrototypeOf(target)!==Object.prototype)throw 'false Object refusal';caught=undefined;try{p.__proto__=next;}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'false legacy refusal';
var calls=0;handler.setPrototypeOf=function(t,proto){calls++;Object.setPrototypeOf(t,proto);return true;};p.__proto__=next;if(Object.getPrototypeOf(target)!==next||calls!==1)throw 'legacy dispatch';
for(var invalid of [undefined,0,true,'text']){caught=undefined;try{Object.setPrototypeOf(p,invalid);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'invalid prototype';}if(calls!==1)throw 'validation after trap';
"#,&mut NoHost).unwrap();
}

#[test]
fn proxy_prototype_set_truthy_checks_live_closed_target_and_false_retains_effects(){
 Runtime::for_test().execute(r#"
var target={},next={},handler={setPrototypeOf:function(t,proto){Object.setPrototypeOf(t,proto);Object.preventExtensions(t);return {}; }},p=new Proxy(target,handler);
if(Object.setPrototypeOf(p,next)!==p||Object.getPrototypeOf(target)!==next||Object.isExtensible(target))throw 'live matching closed target';
var other={},caught;try{Object.setPrototypeOf(p,other);}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.getPrototypeOf(target)!==next)throw 'closed mismatch';
handler.setPrototypeOf=function(){return true;};caught=undefined;try{Object.setPrototypeOf(p,other);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'lying closed trap';if(Object.setPrototypeOf(p,next)!==p)throw 'truthful closed trap';
var effects={},q=new Proxy(effects,{setPrototypeOf:function(t){t.mark=7;Object.preventExtensions(t);return false;}});caught=undefined;try{Object.setPrototypeOf(q,next);}catch(e){caught=e;}if(!(caught instanceof TypeError)||effects.mark!==7||Object.isExtensible(effects))throw 'false keeps effects';
"#,&mut NoHost).unwrap();
}

#[test]
fn proxy_prototype_set_abrupt_lookup_callability_callback_and_recovery(){
 let mut runtime=Runtime::for_test();runtime.execute(r#"
var target={},handler={},p=new Proxy(target,handler),next={},marker={},caught;
Object.defineProperty(handler,'setPrototypeOf',{configurable:true,get:function(){throw marker;}});try{Object.setPrototypeOf(p,next);}catch(e){caught=e;}if(caught!==marker)throw 'getter identity';
Object.defineProperty(handler,'setPrototypeOf',{configurable:true,writable:true,value:7});caught=undefined;try{Object.setPrototypeOf(p,next);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'callability';
handler.setPrototypeOf=function(t,proto){Object.setPrototypeOf(t,proto);throw marker;};caught=undefined;try{Object.setPrototypeOf(p,next);}catch(e){caught=e;}if(caught!==marker||Object.getPrototypeOf(target)!==next)throw 'callback effects and identity';
handler.setPrototypeOf=null;if(Object.setPrototypeOf(p,null)!==p||Object.getPrototypeOf(target)!==null)throw 'fresh fallback recovery';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn proxy_prototype_set_fallback_preserves_same_closed_immutable_and_cycle_rules(){
 Runtime::for_test().execute(r#"
var target={},base=Object.getPrototypeOf(target),p=new Proxy(target,{}),caught;Object.preventExtensions(target);if(Object.setPrototypeOf(p,base)!==p)throw 'same closed prototype';try{Object.setPrototypeOf(p,null);}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.getPrototypeOf(target)!==base)throw 'closed fallback refusal';
var immutable=new Proxy(Object.prototype,{});if(Object.setPrototypeOf(immutable,null)!==immutable)throw 'same immutable prototype';caught=undefined;try{Object.setPrototypeOf(immutable,{});}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.getPrototypeOf(Object.prototype)!==null)throw 'immutable fallback';
var ancestor={},child=Object.create(ancestor),q=new Proxy(ancestor,{});caught=undefined;try{Object.setPrototypeOf(q,child);}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.getPrototypeOf(ancestor)!==Object.prototype)throw 'ordinary cycle fallback';
"#,&mut NoHost).unwrap();
}

#[test]
fn proxy_prototype_set_depth_refusal_preserves_inputs_and_fresh_job_recovers(){
 let mut runtime=Runtime::for_test();let proxy=runtime.execute("var target={},calls=0,p=new Proxy(target,{get setPrototypeOf(){calls++;return undefined;}});p;",&mut NoHost).unwrap();
 runtime.begin_job();runtime.call_depth=crate::javascript::MAX_CALL_DEPTH;
 let error=runtime.object_static("setPrototypeOf",&[proxy,Value::Null],&mut NoHost).unwrap_err();assert!(error.message.contains("Proxy operation call limit"),"{}",error.message);assert_eq!(runtime.call_depth,crate::javascript::MAX_CALL_DEPTH);assert_eq!(runtime.transient_roots.owned_call_depth,0);assert!(runtime.transient_registration_is_empty());
 runtime.call_depth=0;runtime.begin_job();runtime.execute("if(calls||Object.getPrototypeOf(target)!==Object.prototype||Object.setPrototypeOf(p,null)!==p||calls!==1||Object.getPrototypeOf(target)!==null)throw 'fresh prototype recovery';",&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}
