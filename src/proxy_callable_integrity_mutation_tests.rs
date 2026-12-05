//! Original callable ownKeys witnesses for Proxy sealing and freezing.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}
fn check(source: &str) {
    let mut r=Runtime::for_test();r.execute(source,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn proxy_callable_integrity_mutation_raw_symbol_accessor_flags_and_receiver() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),reads=0,calls=0,t={},getter=function(){reads++;throw 'target value';};t[raw]=1;t[s]=2;Object.defineProperty(t,'accessor',{get:getter,configurable:true,enumerable:true});var h={ownKeys:function(target){calls++;if(this!==h||target!==t||Object.isExtensible(t))throw 'ownKeys inputs';return [s,'accessor',raw];},get:function(){reads++;throw 'Proxy Get';}},p=new Proxy(t,h);if(Object.seal(p)!==p||!Object.isSealed(t)||Object.isFrozen(t)||reads||calls!==1)throw 'sealed flags';if(Object.freeze(p)!==p||!Object.isFrozen(t)||reads||calls!==2)throw 'frozen flags';var d=Object.getOwnPropertyDescriptor(t,'accessor');if(d.get!==getter||d.configurable||!d.enumerable||Object.hasOwn(d,'writable'))throw 'accessor flags';d=Object.getOwnPropertyDescriptor(t,s);if(d.writable||d.configurable||!d.enumerable)throw 'Symbol flags';
"#); }
#[test]
fn proxy_callable_integrity_mutation_seal_order_skips_descriptor_callbacks() { check(r#"
var s=Symbol(),log='',descs=0,t={a:1};t[s]=2;var h={preventExtensions:function(target){log+='p';Object.preventExtensions(target);return true;},ownKeys:function(){log+='k';return [s,'a'];},get getOwnPropertyDescriptor(){descs++;throw 'unexpected descriptor';},get defineProperty(){log+='d';return null;}},p=new Proxy(t,h);Object.seal(p);if(log!=='pkdd'||descs||!Object.isSealed(t)||Object.isFrozen(t))throw 'seal order';
"#); }
#[test]
fn proxy_callable_integrity_mutation_full_validation_precedes_definitions() { check(r#"
function run(list){var s=Symbol(),defs=0,t={a:1};t[s]=2;var h={ownKeys:function(){return list(s);},get defineProperty(){defs++;return null;}},p=new Proxy(t,h),caught;try{Object.freeze(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.isExtensible(t)||defs||!Object.getOwnPropertyDescriptor(t,'a').configurable||!Object.getOwnPropertyDescriptor(t,s).writable)throw 'validation effects';}run(function(s){return ['a',s,7];});run(function(s){return ['a',s,'a'];});run(function(s){return ['a'];});run(function(s){return ['a',s,'extra'];});
"#); }
#[test]
fn proxy_callable_integrity_mutation_freeze_live_queries_and_fixed_snapshot() { check(r#"
var s=Symbol(),descs=0,defs=0,t={a:1,b:2};t[s]=3;var h={ownKeys:function(){return [s,'a','b'];},get getOwnPropertyDescriptor(){descs++;if(descs===1){delete t.b;t.a=7;}return null;},get defineProperty(){defs++;return null;}},p=new Proxy(t,h);if(Object.freeze(p)!==p||descs!==3||defs!==2||Object.hasOwn(t,'b')||t.a!==7||!Object.isFrozen(t))throw 'live freeze snapshot';
"#); }
#[test]
fn proxy_callable_integrity_mutation_later_abrupt_preserves_ordered_commits() { check(r#"
function run(mutation,frozen){var s=Symbol(),marker={},defs=0,t={a:1,b:2};t[s]=3;var h={ownKeys:function(){return [s,'a','b'];},get defineProperty(){defs++;if(defs===2)throw marker;return null;}},p=new Proxy(t,h),caught;try{mutation(p);}catch(e){caught=e;}var first=Object.getOwnPropertyDescriptor(t,s),later=Object.getOwnPropertyDescriptor(t,'a');if(caught!==marker||defs!==2||Object.isExtensible(t)||first.configurable||first.writable===frozen||!later.configurable||!later.writable)throw 'partial effects';delete h.defineProperty;if(mutation(p)!==p||!Object.isSealed(t)||(frozen&&!Object.isFrozen(t)))throw 'recovery';}run(Object.seal,false);run(Object.freeze,true);
"#); }
#[test]
fn proxy_callable_integrity_mutation_guard_and_fresh_root_recovery() {
    let mut r=Runtime::for_test();r.execute("var calls=0,defs=0,t={a:1},h={ownKeys:function(){calls++;return ['a'];},defineProperty:function(){defs++;throw 'unexpected';}},p=new Proxy(t,h);",&mut NoHost).unwrap();
    let e=r.execute("Object.freeze(p);",&mut NoHost).unwrap_err();assert!(e.contains("Proxy defineProperty trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(calls!==1||defs||Object.isExtensible(t)||!Object.getOwnPropertyDescriptor(t,'a').writable)throw 'guard effects';delete h.defineProperty;if(Object.freeze(p)!==p||!Object.isFrozen(t)||calls!==2)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
