//! Original witnesses for Proxy descriptor snapshots through nullish traps.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_descriptors_exact_raw_symbol_accessor_flags_without_value_getters() {
    let mut r=Runtime::for_test();r.execute(r#"
var raw=String.fromCharCode(0xD800),s=Symbol('s'),reads=0,marker={},get=function(){reads++;throw 'value';},set=function(v){throw 'setter';},target=Object.create({inherited:1});target[2]=2;Object.defineProperty(target,raw,{value:marker});Object.defineProperty(target,'accessor',{get:get,set:set,enumerable:true,configurable:true});target[s]=3;Object.preventExtensions(target);
var proxy=new Proxy(target,{ownKeys:null,getOwnPropertyDescriptor:null,get:function(){throw 'get trap';}}),all=Object.getOwnPropertyDescriptors(proxy),keys=Reflect.ownKeys(all);if(keys.length!==4||keys[0]!=='2'||keys[1]!==raw||keys[2]!=='accessor'||keys[3]!==s||reads||Object.hasOwn(all,'inherited'))throw 'keys or getter';var d=all[raw];if(d.value!==marker||d.writable||d.enumerable||d.configurable)throw 'data flags';d=all.accessor;if(d.get!==get||d.set!==set||!d.enumerable||!d.configurable||Object.hasOwn(d,'value')||all[s].value!==3)throw 'accessor or symbol';d=Object.getOwnPropertyDescriptor(all,raw);if(!d.writable||!d.enumerable||!d.configurable)throw 'result attributes';all[raw].value=7;if(Object.getOwnPropertyDescriptor(target,raw).value!==marker)throw 'independent descriptor';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_descriptors_live_lookup_mutates_later_keys_without_changing_snapshot() {
    let mut r=Runtime::for_test();r.execute(r#"
var log='',count=0,s=Symbol(),target={a:1,b:2,c:3};target[s]=4;var handler=Object.create({get ownKeys(){if(this!==handler)throw 'own receiver';log+='o';return undefined;},get getOwnPropertyDescriptor(){if(this!==handler)throw 'descriptor receiver';log+='d';count++;if(count===1){delete target.b;target.c=17;target.later=23;}if(count===3)delete target[s];return null;}}),proxy=new Proxy(target,handler),all=Object.getOwnPropertyDescriptors(proxy);
if(log!=='odddd'||all.a.value!==1||all.c.value!==17||Object.hasOwn(all,'b')||Object.hasOwn(all,'later')||Object.getOwnPropertySymbols(all).length||count!==4||target.later!==23)throw 'live snapshot';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_descriptors_abrupt_noncallable_and_callable_guard_before_callback_recover() {
    let mut r=Runtime::for_test();r.execute(r#"
var marker={},count=0,target={a:1,b:2},handler={ownKeys:null,get getOwnPropertyDescriptor(){count++;target.effect=marker;if(count===2)throw marker;return null;}},proxy=new Proxy(target,handler),caught;
try{Object.getOwnPropertyDescriptors(proxy);}catch(e){caught=e;}if(caught!==marker||count!==2||target.effect!==marker)throw 'later abrupt';Object.defineProperty(handler,'getOwnPropertyDescriptor',{configurable:true,writable:true,value:7});caught=undefined;try{Object.getOwnPropertyDescriptors(proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'noncallable';handler.getOwnPropertyDescriptor=function(){count++;return undefined;};
"#,&mut NoHost).unwrap();let e=r.execute("Object.getOwnPropertyDescriptors(proxy);",&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());r.begin_job();
    r.execute("if(count!==2)throw 'unsupported callback';handler.getOwnPropertyDescriptor=null;handler.ownKeys=7;var caught;try{Object.getOwnPropertyDescriptors(proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'noncallable keys';handler.ownKeys=null;if(Object.getOwnPropertyDescriptors(proxy).a.value!==1)throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_descriptors_own_result_ignores_inherited_string_and_symbol_setters() {
    let mut r=Runtime::for_test();r.execute(r#"
var count=0,s=Symbol(),target={x:1},proxy=new Proxy(target,{}),all;target[s]=2;Object.defineProperty(Object.prototype,'x',{set:function(){count++;throw 'string setter';},configurable:true});Object.defineProperty(Object.prototype,s,{set:function(){count++;throw 'symbol setter';},configurable:true});try{all=Object.getOwnPropertyDescriptors(proxy);if(!Object.hasOwn(all,'x')||!Object.hasOwn(all,s)||all.x.value!==1||all[s].value!==2||count)throw 'own result';}finally{delete Object.prototype.x;delete Object.prototype[s];}
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_descriptors_nested_depth_combined_quota_and_fresh_job_root_recovery() {
    let mut r=Runtime::for_test();let proxy=r.execute("var count=0,s=Symbol(),target={x:1},proxy=new Proxy(target,{ownKeys:null,get getOwnPropertyDescriptor(){count++;return null;}});target[s]=2;proxy;",&mut NoHost).unwrap();
    r.begin_job();r.call_depth=MAX_CALL_DEPTH-1;let e=r.object_static("getOwnPropertyDescriptors",&[proxy.clone()],&mut NoHost).unwrap_err();assert!(e.message.contains("Proxy operation call limit"),"{}",e.message);assert_eq!(r.call_depth,MAX_CALL_DEPTH-1);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.call_depth=0;
    r.begin_job();let limit=r.limits.heap.object_properties;r.limits.heap.object_properties=1;let e=r.object_static("getOwnPropertyDescriptors",&[proxy],&mut NoHost).unwrap_err();assert!(e.message.contains("Proxy descriptor snapshot exceeds"),"{}",e.message);assert!(e.exception.is_none());assert_eq!(r.call_depth,0);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.limits.heap.object_properties=limit;
    r.begin_job();r.execute("if(count)throw 'refusal callbacks';var all=Object.getOwnPropertyDescriptors(proxy);if(all.x.value!==1||all[s].value!==2||count!==2)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
