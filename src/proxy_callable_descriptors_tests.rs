//! Original callable ownKeys witnesses for Object.getOwnPropertyDescriptors.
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
fn proxy_callable_descriptors_raw_symbols_flags_and_accessor_identity_without_get() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),marker={},reads=0,getter=function(){reads++;throw 'accessor';},setter=function(){},target={hidden:1},handler={ownKeys:function(t){if(t!==target||this!==handler)throw 'receiver';return [s,raw,'hidden'];},get:function(){reads++;throw 'Proxy Get';}},p=new Proxy(target,handler);Object.defineProperty(target,s,{value:marker,configurable:true,enumerable:false,writable:false});Object.defineProperty(target,raw,{get:getter,set:setter,enumerable:true,configurable:true});Object.defineProperty(target,'hidden',{enumerable:false});
var out=Object.getOwnPropertyDescriptors(p);if(out[s].value!==marker||out[s].writable||out[s].enumerable||!out[s].configurable||out[raw].get!==getter||out[raw].set!==setter||!out[raw].enumerable||!out[raw].configurable||Object.hasOwn(out[raw],'value')||out.hidden.value!==1||out.hidden.enumerable||reads)throw 'exact descriptors';
"#); }
#[test]
fn proxy_callable_descriptors_live_queries_in_trap_order_and_fixed_snapshot() { check(r#"
var raw=String.fromCharCode(0xDFFF),s=Symbol(),count=0,target={x:1},handler={ownKeys:function(){return [s,'x',raw,'virtual'];},get getOwnPropertyDescriptor(){count++;if(count===1){target[s]=5;delete target.x;target[raw]=3;target.later=7;}if(count===2)target[s]=6;return null;}},p=new Proxy(target,handler);target[s]=4;target[raw]=2;
var out=Object.getOwnPropertyDescriptors(p);if(count!==4||out[s].value!==5||target[s]!==6||out[raw].value!==3||Object.hasOwn(out,'x')||Object.hasOwn(out,'virtual')||Object.hasOwn(out,'later')||Reflect.ownKeys(out).length!==2)throw 'live trap order';
"#); }
#[test]
fn proxy_callable_descriptors_full_validation_before_descriptor_callbacks() { check(r#"
var s=Symbol(),list,descs=0,target={x:1};Object.defineProperty(target,s,{value:2});var p=new Proxy(target,{ownKeys:function(){return list;},get getOwnPropertyDescriptor(){descs++;return null;}});
for(var invalid of [[s,s],[false],['x']]){list=invalid;var caught=undefined;try{Object.getOwnPropertyDescriptors(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'validation';}if(descs)throw 'early descriptor';
list=[s,'x'];if(Object.getOwnPropertyDescriptors(p)[s].value!==2||descs!==2)throw 'recovery';
"#); }
#[test]
fn proxy_callable_descriptors_later_abrupt_identity_does_not_publish_partial_result() { check(r#"
var marker={},count=0,target={a:1,b:2},p=new Proxy(target,{ownKeys:function(){return ['a','b'];},get getOwnPropertyDescriptor(){count++;target.effect=marker;if(count===2)throw marker;return null;}}),out='old',caught;
try{out=Object.getOwnPropertyDescriptors(p);}catch(e){caught=e;}if(caught!==marker||count!==2||target.effect!==marker||out!=='old')throw 'later abrupt';
"#); }
#[test]
fn proxy_callable_descriptors_own_results_ignore_inherited_setters_and_proto() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),marker={},sets=0,target={x:1};target[raw]=2;target[s]=3;Object.defineProperty(target,'__proto__',{value:marker,enumerable:true,configurable:true});var p=new Proxy(target,{ownKeys:function(){return [s,raw,'__proto__','x'];}});
Object.defineProperty(Object.prototype,raw,{configurable:true,set:function(){sets++;throw 'raw';}});Object.defineProperty(Object.prototype,s,{configurable:true,set:function(){sets++;throw 'symbol';}});
try{var out=Object.getOwnPropertyDescriptors(p);if(out[raw].value!==2||out[s].value!==3||out.x.value!==1||out.__proto__.value!==marker||Object.getPrototypeOf(out)!==Object.prototype||!Object.hasOwn(out,'__proto__')||sets)throw 'own result';}finally{delete Object.prototype[raw];delete Object.prototype[s];}
"#); }
#[test]
fn proxy_callable_descriptors_descriptor_guard_without_get_and_fresh_recovery() {
    let mut r=Runtime::for_test();r.execute("var keys=0,descs=0,gets=0,h={ownKeys:function(){keys++;return ['x'];},getOwnPropertyDescriptor:function(){descs++;return {};},get:function(){gets++;return 7;}},p=new Proxy({x:1},h);",&mut NoHost).unwrap();
    let e=r.execute("Object.getOwnPropertyDescriptors(p);",&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap violates the target descriptor"),"{e}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(keys!==1||descs!==1||gets)throw 'guard';h.getOwnPropertyDescriptor=null;if(Object.getOwnPropertyDescriptors(p).x.value!==1||keys!==2||gets)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
