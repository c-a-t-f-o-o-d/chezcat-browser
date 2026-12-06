//! Original live Proxy sealing and freezing composition witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_integrity_mutation_raw_symbol_accessor_flags_and_identity() {
    let mut r=Runtime::for_test();r.execute(r#"
var raw=String.fromCharCode(0xDFFF),s=Symbol(),reads=0,t={},get=function(){reads++;throw 'value getter';};t[raw]=1;t[s]=2;Object.defineProperty(t,'accessor',{get:get,configurable:true,enumerable:true});var p=new Proxy(t,{});if(Object.seal(p)!==p||Object.isExtensible(t)||!Object.isSealed(t)||Object.isFrozen(t)||reads)throw 'sealed flags';var d=Object.getOwnPropertyDescriptor(t,raw);if(d.configurable||!d.writable||!d.enumerable)throw 'sealed data';if(Object.freeze(p)!==p||!Object.isFrozen(t)||reads)throw 'frozen flags';d=Object.getOwnPropertyDescriptor(t,'accessor');if(d.get!==get||d.configurable||!d.enumerable||Object.hasOwn(d,'writable')||Object.getOwnPropertyDescriptor(t,s).writable)throw 'accessor symbol flags';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_mutation_seal_orders_live_traps_without_descriptor_reads() {
    let mut r=Runtime::for_test();r.execute(r#"
var s=Symbol(),order='',desc=0,t={a:1,b:2};t[s]=3;var h={preventExtensions:function(target){if(this!==h||target!==t)throw 'prevent inputs';order+='p';Object.preventExtensions(target);return true;},get ownKeys(){if(this!==h)throw 'own receiver';order+='k';return null;},get getOwnPropertyDescriptor(){desc++;throw 'descriptor getter';},get defineProperty(){if(this!==h)throw 'define receiver';order+='d';return undefined;}},p=new Proxy(t,h);Object.seal(p);if(order!=='pkddd'||desc||!Object.isSealed(t)||Object.isFrozen(t))throw 'seal order';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_mutation_freeze_live_descriptors_skip_deleted_snapshot_keys() {
    let mut r=Runtime::for_test();r.execute(r#"
var desc=0,defs=0,t={a:1,b:2,c:3},h={get getOwnPropertyDescriptor(){desc++;if(desc===1){delete t.b;t.c=17;}return null;},get defineProperty(){defs++;return null;}},p=new Proxy(t,h);Object.freeze(p);if(desc!==3||defs!==2||Object.hasOwn(t,'b')||t.c!==17||!Object.isFrozen(t))throw 'freeze live';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_mutation_prevent_refusal_invariant_and_later_keys_failure_effects() {
    let mut r=Runtime::for_test();r.execute(r#"
var own=0,t={x:1},h={preventExtensions:function(){return false;},get ownKeys(){own++;return 7;}},p=new Proxy(t,h),caught;try{Object.seal(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||!Object.isExtensible(t)||own)throw 'prevent false';h.preventExtensions=function(){return true;};try{Object.freeze(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||!Object.isExtensible(t)||own)throw 'prevent invariant';h.preventExtensions=null;try{Object.freeze(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.isExtensible(t)||own!==1||!Object.getOwnPropertyDescriptor(t,'x').configurable)throw 'later keys effects';delete h.ownKeys;Object.freeze(p);if(!Object.isFrozen(t))throw 'fresh recovery';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_mutation_later_define_refusal_keeps_prior_definitions() {
    let mut r=Runtime::for_test();r.execute("var calls=0,defs=0,t={a:1,b:2},h={get defineProperty(){defs++;return defs===1?null:function(){calls++;};}},p=new Proxy(t,h);",&mut NoHost).unwrap();
    let e=r.execute("Object.freeze(p);",&mut NoHost).unwrap_err();assert!(e.contains("Proxy defineProperty trap returned false."),"{e}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(calls!==1||defs!==2||Object.isExtensible(t)||Object.getOwnPropertyDescriptor(t,'a').configurable||Object.getOwnPropertyDescriptor(t,'a').writable||!Object.getOwnPropertyDescriptor(t,'b').configurable)throw 'partial define';delete h.defineProperty;Object.freeze(p);if(!Object.isFrozen(t))throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_mutation_later_trap_getter_abrupt_preserves_identity_and_effects() {
    let mut r=Runtime::for_test();r.execute(r#"
function run(query,frozen){var marker={},defs=0,t={a:1,b:2},h={get defineProperty(){defs++;if(defs===2)throw marker;return null;}},p=new Proxy(t,h),caught;try{query(p);}catch(e){caught=e;}var a=Object.getOwnPropertyDescriptor(t,'a'),b=Object.getOwnPropertyDescriptor(t,'b');if(caught!==marker||defs!==2||Object.isExtensible(t)||a.configurable||a.writable===frozen||!b.configurable)throw 'later trap abrupt';delete h.defineProperty;if(query(p)!==p||!Object.isSealed(t)||(frozen&&!Object.isFrozen(t)))throw 'fresh mutation';}run(Object.seal,false);run(Object.freeze,true);
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_integrity_mutation_depth_combined_quota_effects_and_root_recovery() {
    let mut r=Runtime::for_test();let proxy=r.execute("var s=Symbol(),defs=0,t={x:1};t[s]=2;var p=new Proxy(t,{get defineProperty(){defs++;return null;}});p;",&mut NoHost).unwrap();
    for method in ["seal","freeze"] {r.begin_job();r.call_depth=MAX_CALL_DEPTH-1;let e=r.object_static(method,&[proxy.clone()],&mut NoHost).unwrap_err();assert!(e.message.contains("Proxy operation call limit"),"{}",e.message);assert_eq!(r.call_depth,MAX_CALL_DEPTH-1);assert!(r.transient_registration_is_empty());r.call_depth=0;r.begin_job();let limit=r.limits.heap.object_properties;r.limits.heap.object_properties=1;let e=r.object_static(method,&[proxy.clone()],&mut NoHost).unwrap_err();assert!(e.exception.is_none(),"{}",e.message);assert_eq!(r.call_depth,0);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.limits.heap.object_properties=limit;}
    r.begin_job();r.execute("if(defs||Object.isExtensible(t)||!Object.getOwnPropertyDescriptor(t,'x').configurable)throw 'quota effects';Object.freeze(p);if(!Object.isFrozen(t)||defs!==2)throw 'fresh integrity';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
