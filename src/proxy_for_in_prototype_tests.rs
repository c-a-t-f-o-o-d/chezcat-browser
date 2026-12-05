//! Original witnesses for ordinary prefixes before Proxy enumeration.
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
fn proxy_for_in_prototype_prefix_order_raw_shadow_and_no_value_get() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),t={x:1,a:2},h={ownKeys:function(){return ['x',raw,s,'a'];},get:function(){throw 'value Get';}},p=new Proxy(t,h),o=Object.create(p);t[raw]=3;t[s]=4;o.a=5;Object.defineProperty(o,raw,{value:6,enumerable:false});var seen=[];for(var key in o)seen.push(key);if(seen.length!==2||seen[0]!=='a'||seen[1]!=='x')throw 'prefix shadow';
"#); }
#[test]
fn proxy_for_in_prototype_early_break_return_and_throw_skip_traps() { check(r#"
var calls=0,p=new Proxy({x:1},{get ownKeys(){calls++;throw 'late ownKeys';}}),o=Object.create(p);o.a=1;for(var key in o){if(key!=='a')throw 'prefix key';break;}var result=(function(){for(var key in o)return key;})();var marker={},caught;try{for(var key in o)throw marker;}catch(e){caught=e;}if(calls||result!=='a'||caught!==marker)throw 'premature Proxy trap';
"#); }
#[test]
fn proxy_for_in_prototype_reached_after_prefix_mutation_and_continue() { check(r#"
var calls=0,t={x:1},h={ownKeys:function(){calls++;return ['x','later'];}},p=new Proxy(t,h),o=Object.create(p);o.a=2;var seen='';for(var key in o){seen+=key;if(key==='a'){if(calls)throw 'early keys';delete t.x;t.later=3;continue;}}if(seen!=='alater'||calls!==1)throw 'late key snapshot';
"#); }
#[test]
fn proxy_for_in_prototype_function_and_array_virtual_shadow() { check(r#"
var t={length:7,name:8,x:9},p=new Proxy(t,{});function f(a){}Object.setPrototypeOf(f,p);var seen='';for(var key in f)seen+=key;if(seen!=='x')throw 'function nonenum shadow';var a=[];Object.setPrototypeOf(a,p);seen='';for(var key in a)seen+=key;if(seen!=='namex')throw 'array length shadow';
"#); }
#[test]
fn proxy_for_in_prototype_invalid_keys_retain_prior_body_effects() { check(r#"
var marker={},t={x:1},calls=0,p=new Proxy(t,{ownKeys:function(){calls++;return ['x','x'];}}),o=Object.create(p);o.a=2;var seen='',caught;try{for(var key in o){seen+=key;o.effect=7;}}catch(e){caught=e;}if(!(caught instanceof TypeError)||seen!=='a'||o.effect!==7||calls!==1)throw 'invalid late list';Object.defineProperty(t,'locked',{value:4});var q=new Proxy(t,{ownKeys:function(){return ['x'];}}),v=Object.create(q);v.a=2;seen='';caught=undefined;try{for(var key in v)seen+=key;}catch(e){caught=e;}if(!(caught instanceof TypeError)||seen!=='a')throw 'protected omitted key';
"#); }
#[test]
fn proxy_for_in_prototype_late_descriptor_guard_and_fresh_recovery() {
    let mut r=Runtime::for_test();r.execute("var calls=0,h={getOwnPropertyDescriptor:function(){calls++;}},p=new Proxy({x:1},h),o=Object.create(p),seen='';o.a=2;",&mut NoHost).unwrap();
    let e=r.execute("for(var key in o)seen+=key;",&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(calls||seen!=='a')throw 'guard prefix effects';delete h.getOwnPropertyDescriptor;seen='';for(var key in o)seen+=key;if(seen!=='ax')throw 'fresh prefix recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
