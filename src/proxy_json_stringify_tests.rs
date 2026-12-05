//! Original Proxy key-snapshot witnesses for JSON serialization.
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
fn proxy_json_stringify_nullish_keys_raw_utf16_symbols_and_original_receiver() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),reads=0,t={a:1};t[raw]=2;Object.defineProperty(t,'hidden',{get:function(){throw 'hidden';}});Object.defineProperty(t,s,{enumerable:true,get:function(){throw 'Symbol value';}});Object.defineProperty(t,'receiver',{enumerable:true,get:function(){reads++;return this===p;}});var p=new Proxy(t,{ownKeys:null,getOwnPropertyDescriptor:null}),text=JSON.stringify(p);if(text!=='{"a":1,"\\ud800":2,"receiver":true}'||reads!==1||JSON.parse(text)[raw]!==2)throw 'nullish JSON snapshot';
"#); }
#[test]
fn proxy_json_stringify_callable_trap_order_and_descriptor_snapshot_precedes_get() { check(r#"
var raw=String.fromCharCode(0xDFFF),s=Symbol(),log='',t={b:1,2:2};t[raw]=3;Object.defineProperty(t,s,{enumerable:true,get:function(){throw 'Symbol Get';}});var h={ownKeys:function(target){log+='k';if(target!==t||this!==h)throw 'trap receiver';return ['b',s,raw,'2'];},get getOwnPropertyDescriptor(){log+='d';return null;},get:function(target,key,receiver){if(receiver!==p||this!==h)throw 'Get receiver';if(key==='toJSON'){log+='t';return undefined;}log+='g';return Reflect.get(target,key,receiver);}},p=new Proxy(t,h);if(JSON.stringify(p)!=='{"b":1,"\\udfff":3,"2":2}'||log!=='tkdddggg')throw 'callable order';
"#); }
#[test]
fn proxy_json_stringify_live_filtering_then_fixed_value_snapshot() { check(r#"
var queries=0,t={a:1,b:2,c:3,d:4},h={ownKeys:function(){return ['a','b','c','d'];},get getOwnPropertyDescriptor(){queries++;if(queries===1){delete t.b;Object.defineProperty(t,'c',{enumerable:false});}return null;},get:function(target,key,receiver){if(key==='a'){if(queries!==4)throw 'value before snapshot';t.d=7;t.later=8;Object.defineProperty(t,'d',{enumerable:false});}return Reflect.get(target,key,receiver);}},p=new Proxy(t,h);if(JSON.stringify(p)!=='{"a":1,"d":7}'||queries!==4||t.later!==8)throw 'fixed filtered keys/live Get';
"#); }
#[test]
fn proxy_json_stringify_full_validation_abrupt_identity_and_side_effects() { check(r#"
var s=Symbol(),queries=0,gets=0,t={a:1},list=['a',s],h={ownKeys:function(){return list;},get getOwnPropertyDescriptor(){queries++;return null;},get:function(target,key,receiver){if(key!=='toJSON')gets++;return Reflect.get(target,key,receiver);}},p=new Proxy(t,h),caught,marker={};Object.defineProperty(t,s,{value:2});list=['a',7];try{JSON.stringify(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||queries||gets)throw 'invalid list';caught=undefined;list=['a','a',s];try{JSON.stringify(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||queries||gets)throw 'duplicates';caught=undefined;list=['a'];try{JSON.stringify(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||queries||gets)throw 'protected Symbol';list=[s,'a'];h.get=function(target,key,receiver){if(key==='a'){gets++;t.effect=9;throw marker;}return Reflect.get(target,key,receiver);};caught=undefined;var output='unpublished';try{output=JSON.stringify(p);}catch(e){caught=e;}if(caught!==marker||output!=='unpublished'||gets!==1||t.effect!==9)throw 'value abrupt';
"#); }
#[test]
fn proxy_json_stringify_listed_bypass_hooks_replacer_and_cycles() { check(r#"
var own=0,desc=0,t={x:3},p=new Proxy(t,{get ownKeys(){own++;throw 'ownKeys';},get getOwnPropertyDescriptor(){desc++;throw 'descriptor';}});if(JSON.stringify(p,['x','x'])!=='{"x":3}'||own||desc)throw 'listed bypass';var log='',value={toJSON:function(key){log+='j';if(key!=='a'||this!==value)throw 'hook receiver';return 5;}},source={a:value},h={ownKeys:function(){log+='k';return ['a'];}},q=new Proxy(source,h);var text=JSON.stringify(q,function(key,v){if(key===''){log+='r';return v;}log+='v';if(this!==q||key!=='a'||v!==5)throw 'replacer inputs';return 7;});if(text!=='{"a":7}'||log!=='rkjv')throw 'hook order';source.a=q;var caught;try{JSON.stringify(q);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'cycle';source.a=1;if(JSON.stringify({left:q,right:q})!=='{"left":{"a":1},"right":{"a":1}}')throw 'reused object';
"#); }
#[test]
fn proxy_json_stringify_descriptor_guard_and_fresh_root_recovery() {
    let mut r=Runtime::for_test();r.execute("var keys=0,descs=0,gets=0,t={a:1},h={ownKeys:function(){keys++;return ['a'];},getOwnPropertyDescriptor:function(){descs++;throw 'unexpected';},get:function(target,key,receiver){if(key!=='toJSON')gets++;return Reflect.get(target,key,receiver);}},p=new Proxy(t,h);",&mut NoHost).unwrap();
    let e=r.execute("JSON.stringify(p);",&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(keys!==1||descs||gets)throw 'guard callbacks';delete h.getOwnPropertyDescriptor;if(JSON.stringify(p)!=='{\"a\":1}'||keys!==2||gets!==1)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
