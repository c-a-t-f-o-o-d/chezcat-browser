//! Original witnesses for nullish Proxy definition forwarding.
use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_define_forward_keys_descriptors_and_target_identity() {
    let mut r = Runtime::for_test();
    r.execute(r#"
var setterCalls=0,parent={set x(v){setterCalls++;}},target=Object.create(parent),proxy=new Proxy(target,{}),raw=String.fromCharCode(0xD800),symbol=Symbol('key'),marker={};
if(Object.defineProperty(proxy,'x',{value:marker,writable:true,enumerable:true,configurable:true})!==proxy||target.x!==marker||proxy.x!==marker||setterCalls)throw 'target or return';
Object.defineProperty(proxy,raw,{value:23});Object.defineProperty(proxy,symbol,{value:31,enumerable:true});
var d=Object.getOwnPropertyDescriptor(target,raw);if(d.value!==23||d.writable||d.enumerable||d.configurable||proxy[raw]!==23||target[symbol]!==31)throw 'keys or defaults';
var get=function(){return this===target?41:43;},set=function(v){this.saved=v;};Object.defineProperty(proxy,'accessor',{get:get,set:set,configurable:true});d=Object.getOwnPropertyDescriptor(target,'accessor');if(d.get!==get||d.set!==set||d.enumerable||Object.hasOwn(d,'value')||target.accessor!==41||proxy.accessor!==43)throw 'accessor';
"#, &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_define_forward_conversion_before_live_inherited_trap_and_target_checks() {
    let mut r = Runtime::for_test();
    r.execute(r#"
var log='',marker={},target={},handler=Object.create({get defineProperty(){log+='t';if(this!==handler)throw 'receiver';target.effect=marker;return null;}}),proxy=new Proxy(target,handler),key={toString:function(){log+='k';return 'x';}},descriptor={get enumerable(){log+='e';return true;},get configurable(){log+='c';return true;},get value(){log+='v';return marker;},get writable(){log+='w';return true;}};
Object.defineProperty(proxy,key,descriptor);if(log!=='kecvwt'||target.x!==marker||target.effect!==marker)throw 'conversion order';
Object.defineProperty(handler,'defineProperty',{configurable:true,get:function(){Object.preventExtensions(target);return undefined;}});var caught;try{Object.defineProperty(proxy,'new',{value:1});}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.hasOwn(target,'new'))throw 'live closed target';
"#, &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_define_forward_abrupt_identity_noncallable_and_callable_guard_recovery() {
    let mut r = Runtime::for_test();
    r.execute(r#"
var marker={},target={},calls=0,handler={get defineProperty(){calls++;target.effect=marker;throw marker;}},proxy=new Proxy(target,handler),caught;
try{Object.defineProperty(proxy,'x',{get value(){throw marker;}});}catch(e){caught=e;}if(caught!==marker||calls||Object.hasOwn(target,'x'))throw 'descriptor abrupt';
caught=undefined;try{Object.defineProperty(proxy,'x',{value:1});}catch(e){caught=e;}if(caught!==marker||calls!==1||target.effect!==marker||Object.hasOwn(target,'x'))throw 'trap getter abrupt';
Object.defineProperty(handler,'defineProperty',{configurable:true,writable:true,value:7});caught=undefined;try{Object.defineProperty(proxy,'x',{value:1});}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.hasOwn(target,'x'))throw 'noncallable';
handler.defineProperty=function(){calls++;return true;};
"#, &mut NoHost).unwrap();
    let error = r.execute("Object.defineProperty(proxy,'x',{value:1});", &mut NoHost).unwrap_err();
    assert!(error.contains("Proxy defineProperty trap is not implemented"), "{error}");
    assert!(r.transient_registration_is_empty());
    r.begin_job();
    r.execute("if(calls!==1||Object.hasOwn(target,'x'))throw 'guard effects';handler.defineProperty=null;Object.defineProperty(proxy,'x',{value:17});if(target.x!==17)throw 'recovery';", &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_define_forward_multiple_descriptors_snapshot_and_partial_application() {
    let mut r = Runtime::for_test();
    r.execute(r#"
var log='',calls=0,target={},handler={get defineProperty(){log+='t';calls++;if(calls===2)Object.preventExtensions(target);return undefined;}},proxy=new Proxy(target,handler),descriptors={get a(){log+='a';return {value:17};},get b(){log+='b';return {value:23};}},caught;
try{Object.defineProperties(proxy,descriptors);}catch(e){caught=e;}if(!(caught instanceof TypeError)||log!=='abtt'||target.a!==17||Object.hasOwn(target,'b'))throw 'snapshot partial effects';
var raw=String.fromCharCode(0xDFFF),s=Symbol('multi'),source={},t={},p=new Proxy(t,{});source[raw]={value:31};source[s]={value:41};source.x={value:43};if(Object.defineProperties(p,source)!==p||t[raw]!==31||t[s]!==41||t.x!==43)throw 'multiple key identities';
"#, &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_define_forward_fixed_descriptors_same_value_and_extensibility() {
    let mut r = Runtime::for_test();
    r.execute(r#"
var target={},proxy=new Proxy(target,{defineProperty:null}),get=function(){return 3;};Object.defineProperty(target,'n',{value:NaN});Object.defineProperty(target,'z',{value:0});Object.defineProperty(target,'a',{get:get});Object.preventExtensions(target);
Object.defineProperty(proxy,'n',{value:NaN});Object.defineProperty(proxy,'a',{get:get});Object.defineProperty(proxy,'z',{});
var caught;try{Object.defineProperty(proxy,'z',{value:-0});}catch(e){caught=e;}if(!(caught instanceof TypeError)||1/target.z!==Infinity)throw 'signed zero';caught=undefined;try{Object.defineProperty(proxy,'a',{get:function(){return 3;}});}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.getOwnPropertyDescriptor(target,'a').get!==get)throw 'accessor identity';caught=undefined;try{Object.defineProperty(proxy,'new',{value:1});}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.hasOwn(target,'new'))throw 'closed target';
"#, &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_define_forward_depth_refusal_and_fresh_job_recovery() {
    let mut r = Runtime::for_test();
    let proxy = r.execute("var calls=0,target={},proxy=new Proxy(target,{get defineProperty(){calls++;return null;}});proxy;", &mut NoHost).unwrap();
    let descriptor = r.execute("({value:17});", &mut NoHost).unwrap();
    r.begin_job();
    r.call_depth = MAX_CALL_DEPTH;
    let error = r.object_static("defineProperty", &[proxy, Value::String("x".into()), descriptor], &mut NoHost).unwrap_err();
    assert!(error.message.contains("Proxy operation call limit"), "{}", error.message);
    assert_eq!(r.call_depth, MAX_CALL_DEPTH);
    assert_eq!(r.transient_roots.owned_call_depth, 0);
    assert!(r.transient_registration_is_empty());
    r.call_depth = 0;
    r.begin_job();
    r.execute("if(calls||Object.hasOwn(target,'x'))throw 'depth effects';Object.defineProperty(proxy,'x',{value:17});if(target.x!==17||calls!==1)throw 'depth recovery';", &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}
