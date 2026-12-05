//! Original witnesses for lazy Proxy-started for-in enumeration.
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
fn proxy_for_in_callable_order_raw_symbol_and_no_value_get() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),t={a:1},seen=[],log='',h={ownKeys:function(target){log+='k';if(this!==h||target!==t)throw 'own inputs';return [raw,s,'a'];},getOwnPropertyDescriptor:null,get:function(){throw 'value Get';},getPrototypeOf:function(target){log+='p';if(this!==h||target!==t)throw 'prototype inputs';return null;}};t[raw]=2;Object.defineProperty(t,s,{enumerable:true,get:function(){throw 'Symbol';}});Object.defineProperty(h,'getOwnPropertyDescriptor',{get:function(){log+='d';return null;}});var p=new Proxy(t,h);for(var key in p){seen.push(key);log+='b';}if(seen.length!==2||seen[0]!==raw||seen[1]!=='a'||log!=='kdbdbp')throw 'lazy key order';
"#); }
#[test]
fn proxy_for_in_nullish_forwarding_and_non_enumerable_shadow() { check(r#"
var raw=String.fromCharCode(0xDFFF),proto={a:1,b:2,z:3},t=Object.create(proto);Object.defineProperty(t,'a',{value:4,enumerable:false});t.b=5;t[raw]=6;proto[raw]=7;var p=new Proxy(t,{ownKeys:null,getOwnPropertyDescriptor:undefined,getPrototypeOf:null}),seen=[];for(var key in p)seen.push(key);if(seen.length!==3||seen[0]!=='b'||seen[1]!==raw||seen[2]!=='z')throw 'forwarded shadow';
"#); }
#[test]
fn proxy_for_in_live_deleted_hidden_keys_and_fixed_own_snapshot() { check(r#"
var proto={b:8,c:9,z:10},t=Object.create(proto);t.a=1;t.b=2;t.c=3;var queries=0,p=new Proxy(t,{ownKeys:function(){return ['a','b','c'];},get getOwnPropertyDescriptor(){queries++;return null;}}),seen='';for(var key in p){seen+=key;if(key==='a'){delete t.b;Object.defineProperty(t,'c',{enumerable:false});t.later=4;}}if(seen!=='abz'||queries!==3)throw 'live descriptor shadow';
"#); }
#[test]
fn proxy_for_in_late_prototype_lookup_and_break_avoidance() { check(r#"
var t={a:1},proto={b:2},calls=0,h={getPrototypeOf:function(){calls++;return proto;}},p=new Proxy(t,h),seen='';for(var key in p){seen+=key;if(key==='a')proto={c:3};}if(seen!=='ac'||calls!==1)throw 'late prototype';for(var key in p){break;}if(calls!==1)throw 'prototype after break';var returned=(function(){for(var key in p)return key;})();if(returned!=='a'||calls!==1)throw 'prototype after return';
"#); }
#[test]
fn proxy_for_in_full_validation_and_later_abrupt_preserve_prior_effects() { check(r#"
var body=0,queries=0,t={a:1,b:2},h={ownKeys:function(){return ['a','a'];},get getOwnPropertyDescriptor(){queries++;return null;}},p=new Proxy(t,h),caught;try{for(var key in p)body++;}catch(e){caught=e;}if(!(caught instanceof TypeError)||body||queries)throw 'duplicate before descriptor';h.ownKeys=function(){return ['a',1];};caught=undefined;try{for(var key in p)body++;}catch(e){caught=e;}if(!(caught instanceof TypeError)||body||queries)throw 'invalid before descriptor';var marker={};h.ownKeys=function(){return ['a','b'];};Object.defineProperty(h,'getOwnPropertyDescriptor',{get:function(){queries++;if(queries===2){t.effect=7;throw marker;}return null;}});caught=undefined;try{for(var key in p){body++;if(key!=='a')throw 'wrong prior key';}}catch(e){caught=e;}if(caught!==marker||body!==1||queries!==2||t.effect!==7)throw 'partial abrupt';
"#); }
#[test]
fn proxy_for_in_descriptor_guard_and_fresh_recovery() {
    let mut r=Runtime::for_test();r.execute("var calls=0,h={getOwnPropertyDescriptor:function(){calls++;}},p=new Proxy({a:1},h),seen='';",&mut NoHost).unwrap();
    let e=r.execute("for(var key in p)seen+=key;",&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(calls||seen)throw 'guard effects';delete h.getOwnPropertyDescriptor;for(var key in p)seen+=key;if(seen!=='a')throw 'fresh recovery';var array=[],tail={length:7,z:8};Object.setPrototypeOf(array,tail);var target=Object.create(array),q=new Proxy(target,{}),keys='';for(var key in q)keys+=key;if(keys!=='z')throw 'implicit length must shadow';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
