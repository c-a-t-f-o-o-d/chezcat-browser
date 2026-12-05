//! Original Proxy input witnesses for ToPropertyDescriptor.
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
fn proxy_descriptor_input_has_get_order_receiver_and_exact_value() { check(r#"
var value={},t={enumerable:true,configurable:true,value:value,writable:true},seen=[],h={has:function(target,key){if(this!==h||target!==t)throw 'has inputs';seen.push('h:'+key);return Reflect.has(target,key);},get:function(target,key,receiver){if(this!==h||target!==t||receiver!==p)throw 'Get inputs';seen.push('g:'+key);return Reflect.get(target,key,receiver);}},p=new Proxy(t,h),o={};Object.defineProperty(o,'x',p);var d=Object.getOwnPropertyDescriptor(o,'x');if(d.value!==value||!d.enumerable||!d.configurable||!d.writable||seen.join(',')!=='h:enumerable,g:enumerable,h:configurable,g:configurable,h:value,g:value,h:writable,g:writable,h:get,h:set')throw 'descriptor field order';
"#); }
#[test]
fn proxy_descriptor_input_false_has_skips_get_and_preserves_absence() { check(r#"
var has=0,gets='',p=new Proxy({enumerable:true,configurable:true,value:1,writable:true},{has:function(target,key){has++;return key==='value';},get:function(target,key){gets+=key;if(key!=='value')throw 'Get absent field';return 7;}}),o={};Object.defineProperty(o,'x',p);var d=Object.getOwnPropertyDescriptor(o,'x');if(has!==6||gets!=='value'||d.value!==7||d.enumerable||d.configurable||d.writable)throw 'absent fields';
"#); }
#[test]
fn proxy_descriptor_input_inherited_proxy_fields_keep_original_receiver() { check(r#"
var raw=String.fromCharCode(0xD800),value={},reads=0,proto={get value(){reads++;if(this!==descriptor)throw 'inherited receiver';return value;},enumerable:true,writable:true,configurable:true},t=Object.create(proto),h={has:null,get:function(target,key,receiver){if(receiver!==descriptor)throw 'Proxy receiver';return Reflect.get(target,key,receiver);}},p=new Proxy(t,h),descriptor=Object.create(p),o={};Object.defineProperty(o,raw,descriptor);if(o[raw]!==value||reads!==1||!Object.getOwnPropertyDescriptor(o,raw).enumerable)throw 'inherited Proxy fields';
"#); }
#[test]
fn proxy_descriptor_input_mixed_and_noncallable_fields_reject_without_apply() { check(r#"
var o={},seen=[],h={has:function(target,key){seen.push(key);return Reflect.has(target,key);}},p=new Proxy({value:1,get:undefined},h),caught;try{Object.defineProperty(o,'mixed',p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.hasOwn(o,'mixed')||seen.join(',')!=='enumerable,configurable,value,writable,get,set')throw 'mixed fields';seen=[];p=new Proxy({get:0},h);caught=undefined;try{Object.defineProperty(o,'bad',p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.hasOwn(o,'bad')||seen.join(',')!=='enumerable,configurable,value,writable,get')throw 'noncallable early error';
"#); }
#[test]
fn proxy_descriptor_input_has_and_get_abrupt_identity_preserve_effects() { check(r#"
var marker={},effect=0,o={x:5},h={has:function(target,key){effect++;if(key==='configurable')throw marker;return true;},get:function(){effect+=10;return true;}},p=new Proxy({},h),caught;try{Object.defineProperty(o,'x',p);}catch(e){caught=e;}if(caught!==marker||effect!==12||o.x!==5)throw 'Has abrupt';h.has=function(target,key){return Reflect.has(target,key);};h.get=function(target,key){effect++;if(key==='value'){o.side=9;throw marker;}return target[key];};p=new Proxy({enumerable:true,value:7},h);caught=undefined;try{Object.defineProperty(o,'x',p);}catch(e){caught=e;}if(caught!==marker||effect!==14||o.x!==5||o.side!==9)throw 'Get abrupt';
"#); }
#[test]
fn proxy_descriptor_input_define_properties_collects_before_apply_and_recovers() {
    let mut r=Runtime::for_test();r.execute("var raw=String.fromCharCode(0xDFFF),s=Symbol(),marker={},first={value:3,configurable:true},second={value:4,configurable:true},fail=true,h={has:function(t,k){return Reflect.has(t,k);},get:function(t,k,receiver){if(t===second&&k==='value'&&fail){first.effect=7;throw marker;}return Reflect.get(t,k,receiver);}},a=new Proxy(first,h),b=new Proxy(second,h),bag={},o={};bag[raw]=a;bag[s]=b;var caught;try{Object.defineProperties(o,bag);}catch(e){caught=e;}if(caught!==marker||Object.hasOwn(o,raw)||Object.hasOwn(o,s)||first.effect!==7)throw 'conversion before application';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("fail=false;Object.defineProperties(o,bag);if(o[raw]!==3||o[s]!==4||!Object.getOwnPropertyDescriptor(o,s).configurable)throw 'fresh descriptor recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
