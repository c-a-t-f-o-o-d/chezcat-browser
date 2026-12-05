//! Original legacy accessor definition ordering, merging and refusal witnesses.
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
fn object_define_accessor_metadata_flags_and_no_invocation() { check(r#"
var g=Object.prototype.__defineGetter__,s=Object.prototype.__defineSetter__,names=['__defineGetter__','__defineSetter__'];for(var i=0;i<2;i++){var f=Object.prototype[names[i]],d=Object.getOwnPropertyDescriptor(Object.prototype,names[i]);if(f.name!==names[i]||f.length!==2||f.hasOwnProperty('prototype')||d.value!==f||d.enumerable||!d.writable||!d.configurable)throw 'accessor metadata';}var calls=0,o={},get=function(){calls++;if(this!==o)throw 'getter receiver';return 7;},set=function(v){calls++;if(this!==o||v!==9)throw 'setter receiver';};if(g.call(o,'x',get)!==undefined||s.call(o,'x',set)!==undefined||calls)throw 'definition invoked';var d=Object.getOwnPropertyDescriptor(o,'x');if(d.get!==get||d.set!==set||!d.enumerable||!d.configurable||'value' in d||'writable' in d)throw 'descriptor fields';if(o.x!==7)throw 'getter result';o.x=9;if(calls!==2)throw 'call count';
"#); }
#[test]
fn object_define_accessor_raw_and_symbol_counterparts_keep_identity() { check(r#"
var g=Object.prototype.__defineGetter__,s=Object.prototype.__defineSetter__,raw=String.fromCharCode(0xD800),sym=Symbol(),o={},a=function(){return sym;},b=function(){throw 'not invoked';},c=function(){return raw;};g.call(o,raw,a);s.call(o,raw,b);g.call(o,raw,c);var d=Object.getOwnPropertyDescriptor(o,raw);if(d.get!==c||d.set!==b||o[raw]!==raw)throw 'raw pair';s.call(o,sym,b);g.call(o,sym,a);d=Object.getOwnPropertyDescriptor(o,sym);if(d.get!==a||d.set!==b||o[sym]!==sym)throw 'Symbol pair';if(Object.getOwnPropertyNames(o)[0]!==raw||Object.getOwnPropertySymbols(o)[0]!==sym)throw 'exact keys';
"#); }
#[test]
fn object_define_accessor_receiver_callback_and_key_conversion_order() { check(r#"
var g=Object.prototype.__defineGetter__,s=Object.prototype.__defineSetter__,count=0,key={toString:function(){count++;return 'x';}},fn=function(){throw 'definition invoked';};function rejects(f,receiver,callback){var caught=false;try{f.call(receiver,key,callback);}catch(e){if(!(e instanceof TypeError))throw e;caught=true;}if(!caught||count)throw 'validation order';}rejects(g,null,fn);rejects(s,undefined,fn);rejects(g,{},undefined);rejects(s,{},{});var o={},log='',k={};k[Symbol.toPrimitive]=function(hint){if(hint!=='string')throw 'hint';log+='k';o.before=true;return 'x';};if(g.call(o,k,fn)!==undefined||log!=='k'||!o.before||Object.getOwnPropertyDescriptor(o,'x').get!==fn)throw 'single key conversion';
"#); }
#[test]
fn object_define_accessor_closed_frozen_and_key_abrupt_keep_effects() { check(r#"
var g=Object.prototype.__defineGetter__,s=Object.prototype.__defineSetter__,fn=function(){throw 'not invoked';},closed=Object.preventExtensions({}),frozen={};Object.defineProperty(frozen,'x',{value:3,configurable:false});var effects=0,key={toString:function(){effects++;return 'x';}};function rejects(f,o){var caught=false;try{f.call(o,key,fn);}catch(e){if(!(e instanceof TypeError))throw e;caught=true;}if(!caught)throw 'definition refusal';}rejects(g,closed);rejects(s,frozen);if(effects!==2||Object.hasOwn(closed,'x')||frozen.x!==3)throw 'refusal effects';var marker={},o={},bad={toString:function(){effects++;throw marker;}},caught;try{g.call(o,bad,fn);}catch(e){caught=e;}if(caught!==marker||effects!==3||Object.getOwnPropertyNames(o).length)throw 'key abrupt';
"#); }
#[test]
fn object_define_accessor_proxy_forwarding_and_callable_trap_guard() {
    let mut r=Runtime::for_test();r.execute(r#"
var g=Object.prototype.__defineGetter__,s=Object.prototype.__defineSetter__,log='',target={},a=function(){return 7;},b=function(){throw 'setter not invoked';},h={get defineProperty(){log+='d';return null;}},p=new Proxy(target,h);g.call(p,'x',a);s.call(p,'x',b);var d=Object.getOwnPropertyDescriptor(target,'x');if(log!=='dd'||d.get!==a||d.set!==b)throw 'forwarded pair';var calls=0,blocked={},guarded=new Proxy(blocked, {defineProperty:function(){calls++;return true;}});
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    let error=r.execute("g.call(guarded,'y',a);",&mut NoHost).unwrap_err();assert!(error.contains("Proxy defineProperty trap is not implemented"),"{error}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(calls||Object.hasOwn(blocked,'y'))throw 'retained guard effects';g.call(p,'z',a);if(target.z!==7)throw 'forwarding recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn object_define_accessor_primitive_boxing_pollution_and_fresh_recovery() {
    let mut r=Runtime::for_test();r.execute("var g=Object.prototype.__defineGetter__,s=Object.prototype.__defineSetter__,fn=function(){return 8;};if(g.call(7,'x',fn)!==undefined||s.call(true,'x',fn)!==undefined||g.call(Symbol(),'x',fn)!==undefined||g.call(BigInt(7),'x',fn)!==undefined)throw 'primitive wrapper';var marker={},calls=0,key={toString:function(){calls++;throw marker;}},o={},caught;try{g.call(o,key,fn);}catch(e){caught=e;}if(caught!==marker||calls!==1||Object.hasOwn(o,'x'))throw 'abrupt definition';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("Object.defineProperty(Object.prototype,'value',{get:function(){throw 'inherited descriptor pollution';},configurable:true});if(g.call(o,'x',fn)!==undefined||o.x!==8)throw 'pollution or fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
