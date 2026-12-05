//! Original Proxy enumerable key snapshot and live descriptor witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_enumerable_keys_exact_order_raw_hidden_symbols_and_no_value_reads() {
    let mut r=Runtime::for_test();r.execute(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),reads=0,target=Object.create({inherited:1});target.z=1;target[9]=9;target[2]=2;target[raw]=3;Object.defineProperty(target,'hidden',{value:4});Object.defineProperty(target,'accessor',{get:function(){reads++;throw 'value';},enumerable:true});target[s]=5;Object.preventExtensions(target);
var proxy=new Proxy(target,{ownKeys:null,getOwnPropertyDescriptor:undefined,get:function(){throw 'get trap';}}),keys=Object.keys(proxy);if(keys.length!==5||keys[0]!=='2'||keys[1]!=='9'||keys[2]!=='z'||keys[3]!==raw||keys[4]!=='accessor'||reads)throw 'enumerable snapshot';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_enumerable_keys_live_descriptor_mutations_follow_fixed_key_snapshot() {
    let mut r=Runtime::for_test();r.execute(r#"
var log='',count=0,target={a:1,b:2,c:3},handler=Object.create({get ownKeys(){if(this!==handler)throw 'own receiver';log+='o';return null;},get getOwnPropertyDescriptor(){if(this!==handler)throw 'descriptor receiver';log+='d';count++;if(count===1){Object.defineProperty(target,'b',{enumerable:false});target.later=4;}if(count===2){delete target.c;Object.defineProperty(target,'a',{enumerable:false});}return undefined;}}),proxy=new Proxy(target,handler),keys=Object.keys(proxy);
if(log!=='oddd'||keys.length!==1||keys[0]!=='a'||Object.prototype.propertyIsEnumerable.call(target,'a')||target.later!==4||Object.hasOwn(target,'c'))throw 'live descriptor sequence';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_enumerable_keys_later_descriptor_abrupt_keeps_effects_and_guarded_callbacks() {
    let mut r=Runtime::for_test();r.execute(r#"
var marker={},calls=0,target={a:1,b:2},handler={ownKeys:null,get getOwnPropertyDescriptor(){calls++;target.effect=marker;if(calls===2)throw marker;return null;}},proxy=new Proxy(target,handler),caught;
try{Object.keys(proxy);}catch(e){caught=e;}if(caught!==marker||calls!==2||target.effect!==marker)throw 'later abrupt';Object.defineProperty(handler,'getOwnPropertyDescriptor',{configurable:true,writable:true,value:7});caught=undefined;try{Object.keys(proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'noncallable descriptor';handler.getOwnPropertyDescriptor=function(){calls++;return {enumerable:true,configurable:true};};
"#,&mut NoHost).unwrap();
    let e=r.execute("Object.keys(proxy);",&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());r.begin_job();
    r.execute("if(calls!==2)throw 'unsupported callback';handler.getOwnPropertyDescriptor=null;handler.ownKeys=7;var caught;try{Object.keys(proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'noncallable keys';handler.ownKeys=null;if(Object.keys(proxy).length!==3)throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_enumerable_keys_result_ignores_inherited_setters_and_stays_independent() {
    let mut r=Runtime::for_test();r.execute(r#"
var calls=0,target={a:1,b:2},proxy=new Proxy(target,{}),keys;Object.defineProperty(Array.prototype,'0',{set:function(){calls++;throw 'setter';},configurable:true});try{keys=Object.keys(proxy);if(keys[0]!=='a'||keys[1]!=='b'||calls||!Object.hasOwn(keys,'0'))throw 'result own data';}finally{delete Array.prototype[0];}delete target.a;target.c=3;if(keys.length!==2||keys[0]!=='a'||Object.keys(proxy)[0]!=='b')throw 'stable output';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_enumerable_keys_nested_descriptor_depth_refusal_and_quota_recovery() {
    let mut r=Runtime::for_test();let proxy=r.execute("var descCalls=0,target={a:1,b:2},proxy=new Proxy(target,{ownKeys:null,get getOwnPropertyDescriptor(){descCalls++;return null;}});proxy;",&mut NoHost).unwrap();
    r.begin_job();r.call_depth=MAX_CALL_DEPTH-1;let e=r.object_static("keys",&[proxy.clone()],&mut NoHost).unwrap_err();assert!(e.message.contains("Proxy operation call limit"),"{}",e.message);assert_eq!(r.call_depth,MAX_CALL_DEPTH-1);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.call_depth=0;
    r.begin_job();let limit=r.limits.heap.object_properties;r.limits.heap.object_properties=1;let e=r.object_static("keys",&[proxy],&mut NoHost).unwrap_err();assert!(e.exception.is_none(),"{}",e.message);assert_eq!(r.call_depth,0);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.limits.heap.object_properties=limit;
    r.begin_job();r.execute("if(descCalls)throw 'refusal callbacks';var keys=Object.keys(proxy);if(keys.length!==2||keys[0]!=='a'||keys[1]!=='b'||descCalls!==2)throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
