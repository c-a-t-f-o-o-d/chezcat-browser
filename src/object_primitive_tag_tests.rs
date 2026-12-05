//! Original boxed primitive receivers for Object.prototype.toString.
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
fn object_primitive_tag_number_getter_receives_fresh_real_wrapper() { check(r#"
var s=Symbol.toStringTag,calls=0,previous,raw=String.fromCharCode(0xD800);Object.defineProperty(Number.prototype,s,{get:function(){'use strict';calls++;if(typeof this!=='object'||!(this instanceof Number)||Number.prototype.valueOf.call(this)!==7||this===previous)throw 'number wrapper';previous=this;return raw;}});var f=Object.prototype.toString;if(f.call(7)!=='[object '+raw+']'||f.call(7)!=='[object '+raw+']'||calls!==2)throw 'number tags';
"#); }
#[test]
fn object_primitive_tag_boolean_bigint_symbol_slots_and_raw_tags() { check(r#"
var s=Symbol.toStringTag,raw=String.fromCharCode(0xDFFF),token=Symbol(),calls=0;Object.defineProperty(Boolean.prototype,s,{get:function(){'use strict';calls++;if(typeof this!=='object'||Boolean.prototype.valueOf.call(this)!==true)throw 'Boolean slot';return raw;}});Object.defineProperty(BigInt.prototype,s,{get:function(){'use strict';calls++;if(typeof this!=='object'||BigInt.prototype.valueOf.call(this)!==BigInt(7))throw 'BigInt slot';return raw;}});Object.defineProperty(Symbol.prototype,s,{get:function(){'use strict';calls++;if(typeof this!=='object'||Symbol.prototype.valueOf.call(this)!==token)throw 'Symbol slot';return raw;}});var f=Object.prototype.toString;if(f.call(true)!=='[object '+raw+']'||f.call(BigInt(7))!=='[object '+raw+']'||f.call(token)!=='[object '+raw+']'||calls!==3)throw 'primitive tags';
"#); }
#[test]
fn object_primitive_tag_raw_string_wrapper_preserves_payload_and_indices() { check(r#"
var s=Symbol.toStringTag,raw=String.fromCharCode(0xD800),calls=0;Object.defineProperty(String.prototype,s,{get:function(){'use strict';calls++;if(typeof this!=='object'||String.prototype.valueOf.call(this)!==raw||this.length!==1||this[0]!==raw)throw 'raw String wrapper';return raw;}});if(Object.prototype.toString.call(raw)!=='[object '+raw+']'||calls!==1)throw 'raw primitive tag';
"#); }
#[test]
fn object_primitive_tag_nullish_bypass_and_nonstring_fallback() { check(r#"
var s=Symbol.toStringTag,calls=0;Object.defineProperty(Object.prototype,s,{get:function(){calls++;throw 'nullish tag lookup';}});var f=Object.prototype.toString;if(f.call(undefined)!=='[object Undefined]'||f.call(null)!=='[object Null]'||calls)throw 'nullish early return';Object.defineProperty(Number.prototype,s,{value:{toString:function(){throw 'nonstring coercion';}}});if(f.call(2)!=='[object Number]'||calls)throw 'nonstring primitive fallback';
"#); }
#[test]
fn object_primitive_tag_proxy_in_prototype_sees_boxed_receiver() { check(r#"
var s=Symbol.toStringTag,raw=String.fromCharCode(0xD800),calls=0,h={get:function(target,key,receiver){calls++;if(this!==h||key!==s||typeof receiver!=='object'||Number.prototype.valueOf.call(receiver)!==5)throw 'boxed Proxy receiver';return raw;},get ownKeys(){throw 'unrelated keys';}},p=new Proxy({},h);Object.setPrototypeOf(Number.prototype,p);if(Object.prototype.toString.call(5)!=='[object '+raw+']'||calls!==1)throw 'inherited Proxy primitive tag';
"#); }
#[test]
fn object_primitive_tag_abrupt_identity_and_fresh_root_recovery() {
    let mut r=Runtime::for_test();r.execute("var s=Symbol.toStringTag,raw=String.fromCharCode(0xDFFF),marker={},calls=0,out='unpublished';Object.defineProperty(Number.prototype,s,{get:function(){'use strict';calls++;if(typeof this!=='object')throw 'not boxed';throw marker;},configurable:true});var caught;try{out=Object.prototype.toString.call(3);}catch(e){caught=e;}if(caught!==marker||out!=='unpublished'||calls!==1)throw 'primitive tag abrupt';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("Object.defineProperty(Number.prototype,s,{get:function(){'use strict';calls++;if(Number.prototype.valueOf.call(this)!==3)throw 'recovery slot';return raw;}});out=Object.prototype.toString.call(3);if(out!=='[object '+raw+']'||calls!==2)throw 'fresh primitive recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
