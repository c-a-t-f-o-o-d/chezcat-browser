//! Original generic Object.prototype.toLocaleString lookup and call witnesses.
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
fn object_locale_string_metadata_and_default_lookup() { check(r#"
var f=Object.prototype.toLocaleString,d=Object.getOwnPropertyDescriptor(Object.prototype,'toLocaleString');if(typeof f!=='function'||f.name!=='toLocaleString'||f.length!==0||d.value!==f||d.enumerable||!d.writable||!d.configurable||f.hasOwnProperty('prototype'))throw 'locale metadata';var fn=function(){};if(({}).toLocaleString()!=='[object Object]'||f.call([1,2])!=='1,2'||f.call(fn)!==Function.prototype.toString.call(fn))throw 'default lookup';
"#); }
#[test]
fn object_locale_string_inherited_getter_and_exact_result_without_arguments() { check(r#"
var f=Object.prototype.toLocaleString,result={},calls=0,gets=0,o=Object.create({get toString(){gets++;if(this!==o)throw 'getter receiver';return function(){'use strict';calls++;if(this!==o||arguments.length)throw 'call receiver or args';return result;};}}),unused={toString:function(){throw 'reserved coercion';},valueOf:function(){throw 'reserved value';}};if(f.call(o,unused,unused)!==result||gets!==1||calls!==1)throw 'locale result';result=Symbol();if(f.call(o)!==result||gets!==2||calls!==2)throw 'Symbol result';
"#); }
#[test]
fn object_locale_string_primitive_get_and_call_keep_original_receiver() { check(r#"
var f=Object.prototype.toLocaleString,raw=String.fromCharCode(0xD800),calls=0,gets=0;Object.defineProperty(Number.prototype,'toString',{get:function(){'use strict';gets++;if(typeof this!=='number'||this!==7)throw 'primitive getter receiver';return function(){'use strict';calls++;if(typeof this!=='number'||this!==7||arguments.length)throw 'primitive call receiver';return raw;};},configurable:true});if(f.call(7,{},[])!==raw||gets!==1||calls!==1)throw 'primitive raw result';if(f.call(raw)!==raw||f.call(true)!=='true'||f.call(BigInt(7))!=='7')throw 'other primitives';
"#); }
#[test]
fn object_locale_string_proxy_get_order_and_live_method() { check(r#"
var f=Object.prototype.toLocaleString,log='',target={},result={},h={get:function(t,k,r){log+='g';if(this!==h||t!==target||k!=='toString'||r!==p)throw 'Proxy Get';return function(){'use strict';log+='c';if(this!==p||arguments.length)throw 'Proxy call';return result;};},get ownKeys(){throw 'unrelated trap';}},p=new Proxy(target,h);if(f.call(p,{},[])!==result||log!=='gc')throw 'Proxy locale';result=String.fromCharCode(0xDFFF);if(f.call(p)!==result||log!=='gcgc')throw 'live method';
"#); }
#[test]
fn object_locale_string_nullish_noncallable_and_abrupt_lookup() { check(r#"
var f=Object.prototype.toLocaleString,gets=0,marker={};function rejects(v){var caught=false;try{f.call(v);}catch(e){if(!(e instanceof TypeError))throw e;caught=true;}if(!caught)throw 'missing TypeError';}rejects(undefined);rejects(null);rejects({toString:undefined});rejects({toString:null});rejects({toString:7});rejects({toString:{valueOf:function(){throw 'coercion';}}});var o={get toString(){gets++;throw marker;}},caught;try{f.call(o);}catch(e){caught=e;}if(caught!==marker||gets!==1)throw 'lookup abrupt identity';
"#); }
#[test]
fn object_locale_string_abrupt_call_identity_and_fresh_root_recovery() {
    let mut r=Runtime::for_test();r.execute("var f=Object.prototype.toLocaleString,marker={},calls=0,out='unpublished',o={toString:function(){calls++;throw marker;}},caught;try{out=f.call(o);}catch(e){caught=e;}if(caught!==marker||out!=='unpublished'||calls!==1)throw 'call abrupt';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("var result=Symbol();o.toString=function(){'use strict';calls++;if(this!==o||arguments.length)throw 'fresh receiver';return result;};out=f.call(o,{},{});if(out!==result||calls!==2)throw 'fresh locale recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
