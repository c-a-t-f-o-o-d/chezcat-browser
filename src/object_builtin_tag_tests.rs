//! Selected builtin fallback tags do not infer a brand from arbitrary storage.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}
fn check(source: &str) {
    let mut r=Runtime::for_test();r.execute(source,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn object_builtin_tag_bigint_symbol_absent_nonstring_and_boxed_fallbacks() { check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag,token=Symbol('x');
if(f.call(token)!=='[object Symbol]'||f.call(BigInt(3))!=='[object BigInt]')throw 'default tags';
delete Symbol.prototype[s];delete BigInt.prototype[s];
for(var value of [token,Object(token),BigInt(3),Object(BigInt(3)),Symbol.prototype,BigInt.prototype]){if(f.call(value)!=='[object Object]')throw 'absent fallback';}
Object.defineProperty(Symbol.prototype,s,{value:false,configurable:true});Object.defineProperty(BigInt.prototype,s,{value:{toString:function(){throw 'coercion';}},configurable:true});
if(f.call(token)!=='[object Object]'||f.call(Object(token))!=='[object Object]'||f.call(BigInt(3))!=='[object Object]'||f.call(Object(BigInt(3)))!=='[object Object]')throw 'nonstring fallback';
"#); }

#[test]
fn object_builtin_tag_binary_slots_do_not_supply_nonstring_fallback_brands() { check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag,buffer=new ArrayBuffer(8),view=new DataView(buffer),typed=new Uint8Array(buffer);
if(f.call(buffer)!=='[object ArrayBuffer]'||f.call(view)!=='[object DataView]'||f.call(typed)!=='[object Uint8Array]')throw 'default binary tags';
for(var value of [buffer,view,typed]){Object.defineProperty(value,s,{value:undefined,configurable:true});if(f.call(value)!=='[object Object]')throw 'binary fallback';Object.defineProperty(value,s,{value:0});if(f.call(value)!=='[object Object]')throw 'nonstring binary fallback';}
"#); }

#[test]
fn object_builtin_tag_collections_promise_and_iterator_slots_use_object_fallback() { check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag,map=new Map(),set=new Set(),promise=Promise.resolve(1),arrayIterator=[1].values(),mapIterator=map.entries(),setIterator=set.values();
for(var value of [map,set,promise,arrayIterator,mapIterator,setIterator]){Object.defineProperty(value,s,{value:null,configurable:true});if(f.call(value)!=='[object Object]')throw 'slot fallback';Object.defineProperty(value,s,{value:'Chosen'});if(f.call(value)!=='[object Chosen]')throw 'string override';}
"#); }

#[test]
fn object_builtin_tag_url_and_encoding_slots_use_object_fallback() { check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag,values=[new URL('https://example.test/path'),new URLSearchParams('a=b'),new TextEncoder(),new TextDecoder()];
for(var value of values){Object.defineProperty(value,s,{value:undefined,configurable:true});if(f.call(value)!=='[object Object]')throw 'URL or encoding fallback';Object.defineProperty(value,s,{value:'Chosen'});if(f.call(value)!=='[object Chosen]')throw 'URL or encoding string override';}
"#); }

#[test]
fn object_builtin_tag_legacy_brands_remain_real_slots_and_reject_prototype_forgery() { check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag,values=[[],Object(true),Object(3),Object('ab'),new Date(0),/x/,new TypeError('x'),function(){}],names=['Array','Boolean','Number','String','Date','RegExp','Error','Function'];
for(var i=0;i<values.length;i++){Object.defineProperty(values[i],s,{value:false});if(f.call(values[i])!=='[object '+names[i]+']')throw 'legacy brand';}
var argumentsValue=(function(){return arguments;})(1);Object.defineProperty(argumentsValue,s,{value:undefined});if(f.call(argumentsValue)!=='[object Arguments]')throw 'arguments';
for(var prototype of [Array.prototype,Number.prototype,Boolean.prototype,String.prototype,Date.prototype,RegExp.prototype]){var fake=Object.create(prototype);Object.defineProperty(fake,s,{value:false});if(f.call(fake)!=='[object Object]')throw 'prototype brand forgery';}
"#); }

#[test]
fn object_builtin_tag_nonstring_get_once_and_raw_override_keep_original_receiver() { check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag,map=new Map(),calls=0,raw=String.fromCharCode(0xD800),result={toString:function(){throw 'must not coerce';}};
Object.defineProperty(map,s,{get:function(){calls++;if(this!==map)throw 'receiver';return result;},configurable:true});if(f.call(map)!=='[object Object]'||calls!==1)throw 'single nonstring lookup';
Object.defineProperty(map,s,{get:function(){calls++;if(this!==map)throw 'receiver';return raw;}});if(f.call(map)!=='[object '+raw+']'||calls!==2)throw 'raw override';
var handler={get:function(t,key,r){calls++;if(this!==handler||key!==s||r!==proxy)throw 'Proxy receiver';return 7;},get ownKeys(){throw 'unrelated';}},proxy=new Proxy({},handler);if(f.call(proxy)!=='[object Object]'||calls!==3)throw 'Proxy fallback';
"#); }

#[test]
fn object_builtin_tag_abrupt_getter_identity_and_fresh_job_recovery() {
    let mut r=Runtime::for_test();r.execute(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag,map=new Map(),marker={},calls=0,out='unpublished';Object.defineProperty(map,s,{get:function(){calls++;map.effect=17;throw marker;},configurable:true});var caught;try{out=f.call(map);}catch(e){caught=e;}if(caught!==marker||out!=='unpublished'||map.effect!==17||calls!==1)throw 'abrupt';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());r.begin_job();r.execute("Object.defineProperty(map,s,{value:undefined});out=f.call(map);if(out!=='[object Object]'||calls!==1)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
