//! Original raw UTF-16 Symbol.toStringTag witnesses.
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
fn proxy_object_tag_own_raw_code_units_are_preserved() { check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag;for(var tag of [String.fromCharCode(0xD800),String.fromCharCode(0xDFFF),'a'+String.fromCharCode(0xD800,0,0xDFFF)+'z']){var o={};o[s]=tag;var out=f.call(o);if(out!=='[object '+tag+']'||out.length!==tag.length+9)throw 'raw tag units';for(var i=0;i<tag.length;i++)if(out.charCodeAt(i+8)!==tag.charCodeAt(i))throw 'changed tag unit';}
"#); }
#[test]
fn proxy_object_tag_inherited_array_getter_is_live_and_once() { check(r#"
var s=Symbol.toStringTag,raw=String.fromCharCode(0xD800),calls=0,proto=Object.create(Array.prototype),a=[];Object.defineProperty(proto,s,{get:function(){calls++;if(this!==a)throw 'tag getter receiver';return calls===1?raw:'Next';}});Object.setPrototypeOf(a,proto);var f=Object.prototype.toString;if(f.call(a)!=='[object '+raw+']'||calls!==1||f.call(a)!=='[object Next]'||calls!==2)throw 'live inherited tag';
"#); }
#[test]
fn proxy_object_tag_symbol_get_uses_proxy_receiver_without_other_traps() { check(r#"
var s=Symbol.toStringTag,raw=String.fromCharCode(0xDFFF),calls=0,t={},h={get:function(target,key,receiver){calls++;if(this!==h||target!==t||key!==s||receiver!==p)throw 'tag trap inputs';return raw;},get ownKeys(){throw 'unrelated ownKeys';},get getOwnPropertyDescriptor(){throw 'unrelated descriptor';},get getPrototypeOf(){throw 'unrelated prototype';}},p=new Proxy(t,h);if(Object.prototype.toString.call(p)!=='[object '+raw+']'||calls!==1)throw 'Proxy raw tag';
"#); }
#[test]
fn proxy_object_tag_nullish_forwarding_and_function_raw_tag() { check(r#"
var s=Symbol.toStringTag,raw=String.fromCharCode(0xD800),calls=0,proto={};Object.defineProperty(proto,s,{get:function(){calls++;if(this!==p)throw 'forwarded receiver';return raw;}});var t=Object.create(proto),p=new Proxy(t,{get:null});if(Object.prototype.toString.call(p)!=='[object '+raw+']'||calls!==1)throw 'forwarded raw tag';function fn(){}fn[s]=raw;if(Object.prototype.toString.call(fn)!=='[object '+raw+']')throw 'function raw tag';
"#); }
#[test]
fn proxy_object_tag_non_string_is_not_coerced_and_nullish_unchanged() { check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag,calls=0,tag={toString:function(){throw 'tag coercion';}},o={};Object.defineProperty(o,s,{get:function(){calls++;return tag;},configurable:true});if(f.call(o)!=='[object Object]'||calls!==1)throw 'nonstring fallback';o=[];o[s]=tag;if(f.call(o)!=='[object Array]')throw 'array fallback';o={};o[s]='';if(f.call(o)!=='[object ]')throw 'empty tag';o[s]='Scalar';if(f.call(o)!=='[object Scalar]'||f.call(undefined)!=='[object Undefined]'||f.call(null)!=='[object Null]')throw 'existing tags';
"#); }
#[test]
fn proxy_object_tag_abrupt_identity_effects_and_fresh_root_recovery() {
    let mut r=Runtime::for_test();r.execute("var s=Symbol.toStringTag,raw=String.fromCharCode(0xDFFF),marker={},effects=0,out='unpublished',h={get:function(){effects++;throw marker;}},p=new Proxy({},h),caught;try{out=Object.prototype.toString.call(p);}catch(e){caught=e;}if(caught!==marker||out!=='unpublished'||effects!==1)throw 'tag abrupt effects';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("h.get=function(target,key,receiver){effects++;if(key!==s||receiver!==p)throw 'recovery receiver';return raw;};out=Object.prototype.toString.call(p);if(out!=='[object '+raw+']'||effects!==2)throw 'fresh tag recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
