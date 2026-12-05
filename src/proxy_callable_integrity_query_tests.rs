//! Original callable ownKeys witnesses for Proxy integrity queries.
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
fn proxy_callable_integrity_query_extensibility_short_circuits_callable_key_work() { check(r#"
var calls=0,own=0,descs=0,target={},handler={isExtensible:function(t){calls++;if(t!==target||this!==handler)throw 'receiver';return true;},get ownKeys(){own++;return function(){throw 'call';};},get getOwnPropertyDescriptor(){descs++;throw 'descriptor';}},p=new Proxy(target,handler);if(Object.isSealed(p)!==false||Object.isFrozen(p)!==false||calls!==2||own||descs)throw 'extensible short circuit';
"#); }
#[test]
fn proxy_callable_integrity_query_raw_symbol_accessor_flags_without_value_gets() { check(r#"
var raw=String.fromCharCode(0xDFFF),s=Symbol(),reads=0,calls=0,target={};Object.defineProperty(target,raw,{value:1,writable:true});Object.defineProperty(target,s,{value:2});Object.defineProperty(target,'accessor',{get:function(){reads++;throw 'value getter';}});Object.preventExtensions(target);var handler={ownKeys:function(t){calls++;if(t!==target||this!==handler)throw 'trap inputs';return [s,'accessor',raw];},get:function(){reads++;throw 'Proxy Get';}},p=new Proxy(target,handler);if(!Object.isSealed(p)||Object.isFrozen(p)||reads||calls!==2)throw 'writable flags';Object.defineProperty(target,raw,{writable:false});if(!Object.isFrozen(p)||reads||calls!==3)throw 'frozen flags';
"#); }
#[test]
fn proxy_callable_integrity_query_validates_entire_list_before_early_false() { check(r#"
var s=Symbol(),queries=0,target={a:1};Object.defineProperty(target,s,{value:2});Object.preventExtensions(target);var list=['a',s],handler={ownKeys:function(){return list;},get getOwnPropertyDescriptor(){queries++;return null;}},p=new Proxy(target,handler),caught;list=['a',s,7];try{Object.isSealed(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||queries)throw 'invalid list before false';caught=undefined;list=['a',s,'a'];try{Object.isFrozen(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||queries)throw 'duplicate before false';caught=undefined;list=['a'];try{Object.isSealed(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||queries)throw 'closed Symbol';list=['a',s];if(Object.isSealed(p)!==false||queries!==1)throw 'valid early false';
"#); }
#[test]
fn proxy_callable_integrity_query_live_descriptor_mutation_keeps_trap_snapshot() { check(r#"
function run(query){var target={},s=Symbol(),queries=0,gets=0;Object.defineProperty(target,s,{value:1});Object.defineProperty(target,'b',{value:2,configurable:true});Object.defineProperty(target,'c',{value:3,writable:true,configurable:true});Object.preventExtensions(target);var handler={ownKeys:function(){return [s,'b','c'];},get getOwnPropertyDescriptor(){queries++;if(queries===1){delete target.b;Object.defineProperty(target,'c',{configurable:false,writable:false});}return null;},get:function(){gets++;throw 'value read';}},p=new Proxy(target,handler);if(!query(p)||queries!==3||gets||Object.hasOwn(target,'b'))throw 'live fixed snapshot';}run(Object.isSealed);run(Object.isFrozen);
"#); }
#[test]
fn proxy_callable_integrity_query_ordered_early_false_and_later_abrupt_identity() { check(r#"
var marker={},queries=0,target={};Object.defineProperty(target,'a',{value:1,writable:true});Object.defineProperty(target,'b',{value:2});Object.preventExtensions(target);var handler={ownKeys:function(){return ['a','b'];},get getOwnPropertyDescriptor(){queries++;if(queries===2)throw marker;return null;}},p=new Proxy(target,handler),caught;if(Object.isFrozen(p)!==false||queries!==1)throw 'early false';queries=0;try{Object.isSealed(p);}catch(e){caught=e;}if(caught!==marker||queries!==2||Object.getOwnPropertyDescriptor(target,'a').writable!==true)throw 'later abrupt';
"#); }
#[test]
fn proxy_callable_integrity_query_descriptor_guard_and_fresh_root_recovery() {
    let mut r=Runtime::for_test();r.execute("var calls=0,descs=0,target={};Object.defineProperty(target,'a',{value:1});Object.preventExtensions(target);var handler={ownKeys:function(){calls++;return ['a'];},getOwnPropertyDescriptor:function(){descs++;throw 'unexpected';}},p=new Proxy(target,handler);",&mut NoHost).unwrap();
    for expression in ["Object.isSealed(p);","Object.isFrozen(p);"] {r.begin_job();let e=r.execute(expression,&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());}
    r.begin_job();r.execute("if(calls!==2||descs)throw 'guard callbacks';delete handler.getOwnPropertyDescriptor;if(!Object.isSealed(p)||!Object.isFrozen(p)||calls!==4)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
