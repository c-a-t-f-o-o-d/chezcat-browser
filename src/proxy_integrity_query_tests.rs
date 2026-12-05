//! Original live Proxy integrity-query composition witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_integrity_query_extensible_short_circuit_skips_all_property_work() {
    let mut r=Runtime::for_test();r.execute(r#"
var calls=0,own=0,desc=0,target={x:1},handler={isExtensible:function(t){calls++;if(this!==handler||t!==target)throw 'extensible inputs';return Reflect.isExtensible(t);},get ownKeys(){own++;throw 'keys';},get getOwnPropertyDescriptor(){desc++;throw 'descriptor';}},proxy=new Proxy(target,handler);if(Object.isSealed(proxy)!==false||Object.isFrozen(proxy)!==false||calls!==2||own||desc)throw 'early extensible';var empty={};Object.preventExtensions(empty);var p=new Proxy(empty,{});if(!Object.isSealed(p)||!Object.isFrozen(p))throw 'empty fixed';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_query_exact_raw_symbol_accessor_flags_without_value_reads() {
    let mut r=Runtime::for_test();r.execute(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),reads=0,t={};Object.defineProperty(t,raw,{value:1,writable:true});Object.defineProperty(t,s,{value:2});Object.defineProperty(t,'accessor',{get:function(){reads++;throw 'value getter';}});Object.preventExtensions(t);var p=new Proxy(t,{});if(!Object.isSealed(p)||Object.isFrozen(p)||reads)throw 'sealed writable';Object.defineProperty(t,raw,{writable:false});if(!Object.isFrozen(p)||reads)throw 'frozen flags';var configurable={};Object.defineProperty(configurable,s,{value:1,configurable:true});Object.preventExtensions(configurable);if(Object.isSealed(new Proxy(configurable,{}))||Object.isFrozen(new Proxy(configurable,{})))throw 'configurable symbol';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_query_live_descriptor_mutations_use_fixed_snapshot() {
    let mut r=Runtime::for_test();r.execute(r#"
function run(query){var own=0,desc=0,target={};Object.defineProperty(target,'a',{value:1});Object.defineProperty(target,'b',{value:2,configurable:true});Object.defineProperty(target,'c',{value:3,writable:true,configurable:true});Object.preventExtensions(target);var handler={get ownKeys(){own++;if(this!==handler)throw 'own receiver';return null;},get getOwnPropertyDescriptor(){desc++;if(this!==handler)throw 'desc receiver';if(desc===1){delete target.b;Object.defineProperty(target,'c',{configurable:false,writable:false});}return undefined;}},proxy=new Proxy(target,handler);if(!query(proxy)||own!==1||desc!==3||Object.hasOwn(target,'b'))throw 'live descriptors';}run(Object.isSealed);run(Object.isFrozen);
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_query_accessor_descriptor_ignores_inherited_writable_getter() {
    let mut r=Runtime::for_test();r.execute(r#"
var calls=0,target={};Object.defineProperty(target,'a',{get:function(){throw 'target value';}});Object.preventExtensions(target);var proxy=new Proxy(target,{});Object.defineProperty(Object.prototype,'writable',{get:function(){calls++;throw 'inherited writable';},configurable:true});try{if(!Object.isFrozen(proxy)||calls)throw 'accessor flags';}finally{delete Object.prototype.writable;}
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_query_abrupt_identity_early_false_and_guard_recovery() {
    let mut r=Runtime::for_test();r.execute(r#"
var marker={},desc=0,target={};Object.defineProperty(target,'a',{value:1,writable:true});Object.defineProperty(target,'b',{value:2});Object.preventExtensions(target);var handler={get getOwnPropertyDescriptor(){desc++;if(desc===2)throw marker;return null;}},proxy=new Proxy(target,handler),caught;if(Object.isFrozen(proxy)!==false||desc!==1)throw 'early false';desc=0;try{Object.isSealed(proxy);}catch(e){caught=e;}if(caught!==marker||desc!==2)throw 'later abrupt';delete handler.getOwnPropertyDescriptor;handler.ownKeys=7;try{Object.isSealed(proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'noncallable';handler.ownKeys=null;if(!Object.isSealed(proxy)||Object.isFrozen(proxy))throw 'fresh flags';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("var calls=0;handler.ownKeys=function(){calls++;return [];};",&mut NoHost).unwrap();let e=r.execute("Object.isSealed(proxy);",&mut NoHost).unwrap_err();assert!(e.contains("Proxy ownKeys trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());r.begin_job();r.execute("if(calls)throw 'guard callback';",&mut NoHost).unwrap();
}

#[test]
fn proxy_integrity_query_combined_quota_depth_and_root_recovery() {
    let mut r=Runtime::for_test();let proxy=r.execute("var s=Symbol(),desc=0,target={};Object.defineProperty(target,'x',{value:1});Object.defineProperty(target,s,{value:2});Object.preventExtensions(target);var proxy=new Proxy(target,{get getOwnPropertyDescriptor(){desc++;return null;}});proxy;",&mut NoHost).unwrap();
    for method in ["isSealed","isFrozen"] {r.begin_job();r.call_depth=MAX_CALL_DEPTH-1;let e=r.object_static(method,&[proxy.clone()],&mut NoHost).unwrap_err();assert!(e.message.contains("Proxy operation call limit"),"{}",e.message);assert_eq!(r.call_depth,MAX_CALL_DEPTH-1);assert!(r.transient_registration_is_empty());r.call_depth=0;r.begin_job();let limit=r.limits.heap.object_properties;r.limits.heap.object_properties=1;let e=r.object_static(method,&[proxy.clone()],&mut NoHost).unwrap_err();assert!(e.exception.is_none(),"{}",e.message);assert_eq!(r.call_depth,0);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.limits.heap.object_properties=limit;}
    r.begin_job();r.execute("if(desc)throw 'refusal descriptors';if(!Object.isSealed(proxy)||!Object.isFrozen(proxy)||desc!==4)throw 'fresh integrity';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
