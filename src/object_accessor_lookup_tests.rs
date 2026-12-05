//! Original legacy accessor lookup identity, stopping and ordering witnesses.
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
fn object_accessor_lookup_metadata_identity_and_data_shadow() { check(r#"
var g=Object.prototype.__lookupGetter__,s=Object.prototype.__lookupSetter__,names=['__lookupGetter__','__lookupSetter__'];for(var i=0;i<2;i++){var f=Object.prototype[names[i]],d=Object.getOwnPropertyDescriptor(Object.prototype,names[i]);if(f.name!==names[i]||f.length!==1||f.hasOwnProperty('prototype')||d.value!==f||d.enumerable||!d.writable||!d.configurable)throw 'lookup metadata';}var a=function(){throw 'getter invoked';},b=function(){throw 'setter invoked';},parent={},o=Object.create(parent);Object.defineProperty(parent,'x',{get:a,set:b});if(g.call(o,'x')!==a||s.call(o,'x')!==b)throw 'inherited identity';Object.defineProperty(o,'x',{value:undefined});if(g.call(o,'x')!==undefined||s.call(o,'x')!==undefined||g.call(o,'missing')!==undefined)throw 'data shadow or absent';
"#); }
#[test]
fn object_accessor_lookup_raw_symbol_and_single_author_key_conversion() { check(r#"
var g=Object.prototype.__lookupGetter__,s=Object.prototype.__lookupSetter__,raw=String.fromCharCode(0xD800),sym=Symbol(),a=function(){throw 'invoked';},b=function(){throw 'invoked';},parent={},o=Object.create(Object.create(parent)),count=0,key={};Object.defineProperty(parent,raw,{get:a,set:b});Object.defineProperty(parent,sym,{get:b,set:a});key[Symbol.toPrimitive]=function(hint){if(hint!=='string')throw 'key hint';count++;return raw;};if(g.call(o,key)!==a||count!==1||s.call(o,raw)!==b||g.call(o,sym)!==b||s.call(o,sym)!==a)throw 'raw Symbol conversion';
"#); }
#[test]
fn object_accessor_lookup_primitive_boxing_and_nullish_key_order() { check(r#"
var g=Object.prototype.__lookupGetter__,s=Object.prototype.__lookupSetter__,a=function(){throw 'not invoked';},b=function(){throw 'not invoked';};Object.defineProperty(Number.prototype,'x',{get:a,set:b});Object.defineProperty(String.prototype,'x',{get:b,set:a});if(g.call(7,'x')!==a||s.call(7,'x')!==b||g.call('abc','x')!==b||g.call('abc','0')!==undefined||s.call('abc','length')!==undefined)throw 'boxed lookup';var calls=0,key={toString:function(){calls++;throw 'key should not run';}},caught;try{g.call(null,key);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'null before key';caught=undefined;try{s.call(undefined,key);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'undefined before key';
"#); }
#[test]
fn object_accessor_lookup_proxy_descriptor_then_prototype_and_stop() { check(r#"
var g=Object.prototype.__lookupGetter__,s=Object.prototype.__lookupSetter__,log='',a=function(){throw 'not invoked';},b=function(){throw 'not invoked';},parent={};Object.defineProperty(parent,'x',{get:a,set:b});var target={},h={get getOwnPropertyDescriptor(){log+='d';return null;},getPrototypeOf:function(t){if(this!==h||t!==target)throw 'prototype trap receiver';log+='p';return parent;},get get(){throw 'ordinary Get';},get has(){throw 'HasProperty';}},p=new Proxy(target,h);if(g.call(p,'x')!==a||log!=='dp')throw 'ordered getter';log='';if(s.call(p,'x')!==b||log!=='dp')throw 'ordered setter';Object.defineProperty(target,'x',{get:a});log='';if(g.call(p,'x')!==a||log!=='d')throw 'own accessor stop';
"#); }
#[test]
fn object_accessor_lookup_accessor_undefined_and_data_stop_before_traps() { check(r#"
var g=Object.prototype.__lookupGetter__,s=Object.prototype.__lookupSetter__,a=function(){throw 'not invoked';},parent={};Object.defineProperty(parent,'x',{get:a,set:a});var o=Object.create(parent);Object.defineProperty(o,'x',{get:undefined,set:a});if(g.call(o,'x')!==undefined||s.call(o,'x')!==a)throw 'missing accessor half stops';var target={x:3},p=new Proxy(target,{getOwnPropertyDescriptor:null,get getPrototypeOf(){throw 'prototype must not run';}});if(g.call(p,'x')!==undefined||s.call(p,'x')!==undefined)throw 'data stop';var marker={},effects=0,q=new Proxy({}, {getOwnPropertyDescriptor:null,getPrototypeOf:function(){effects++;throw marker;}}),caught;try{g.call(q,'x');}catch(e){caught=e;}if(caught!==marker||effects!==1)throw 'prototype abrupt identity';
"#); }
#[test]
fn object_accessor_lookup_refusal_abrupt_and_fresh_pollution_recovery() {
    let mut r=Runtime::for_test();r.execute("var g=Object.prototype.__lookupGetter__,s=Object.prototype.__lookupSetter__,marker={},calls=0,key={toString:function(){calls++;throw marker;}},o={},caught;try{g.call(o,key);}catch(e){caught=e;}if(caught!==marker||calls!==1)throw 'key abrupt';var trapCalls=0,p=new Proxy({}, {getOwnPropertyDescriptor:function(){trapCalls++;return undefined;}});",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    let error=r.execute("g.call(p,'x');",&mut NoHost).unwrap_err();assert!(error.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{error}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(trapCalls)throw 'retained descriptor guard';Object.defineProperty(Object.prototype,'get',{get:function(){throw 'inherited descriptor get';},configurable:true});o.x=3;if(g.call(o,'x')!==undefined||s.call(o,'x')!==undefined)throw 'fresh data descriptor pollution';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
