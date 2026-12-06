//! Original Object.keys witnesses for callable ownKeys and forwarded descriptors.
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
fn proxy_callable_enumerable_trap_order_raw_keys_without_value_reads() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),target={a:1},calls=0,descs=0,handler={ownKeys:function(t){calls++;if(t!==target||this!==handler)throw 'receiver';return [s,'9',raw,'a','hidden','missing'];},get getOwnPropertyDescriptor(){descs++;return null;},get:function(){throw 'value read';}};target[9]=9;target[raw]=2;Object.defineProperty(target,'hidden',{value:3,configurable:true});var k=Object.keys(new Proxy(target,handler));
if(k.length!==3||k[0]!=='9'||k[1]!==raw||k[2]!=='a'||calls!==1||descs!==5)throw 'ordered enumerable';
"#); }
#[test]
fn proxy_callable_enumerable_fixed_snapshot_live_descriptors_and_virtual_keys() { check(r#"
var log='',n=0,target={a:1,b:2,c:3},handler={get ownKeys(){log+='o';return function(){log+='k';return ['c','b','virtual','a'];};},get getOwnPropertyDescriptor(){log+='d';n++;if(n===1){Object.defineProperty(target,'b',{enumerable:false});target.virtual=4;target.later=5;}if(n===2)delete target.a;return undefined;}},p=new Proxy(target,handler),k=Object.keys(p);
if(log!=='okdddd'||k.length!==2||k[0]!=='c'||k[1]!=='virtual'||target.later!==5||Object.hasOwn(target,'a'))throw 'live snapshot';
"#); }
#[test]
fn proxy_callable_enumerable_complete_validation_before_descriptor_callbacks() { check(r#"
var s=Symbol(),list,descs=0,handler={ownKeys:function(){return list;},get getOwnPropertyDescriptor(){descs++;return null;}},p=new Proxy({x:1},handler);
function rejects(){var caught;try{Object.keys(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'validation';}
list=[s,s];rejects();list=[false];rejects();
var target={};Object.defineProperty(target,s,{value:1});p=new Proxy(target,handler);list=['virtual'];rejects();if(descs)throw 'descriptor before validation';
list=[s];if(Object.keys(p).length||descs)throw 'Symbol-only';
"#); }
#[test]
fn proxy_callable_enumerable_later_abrupt_identity_and_setter_free_recovery() { check(r#"
var marker={},calls=0,sets=0,target={a:1,b:2},handler={ownKeys:function(){return ['b','a'];},get getOwnPropertyDescriptor(){calls++;target.effect=marker;if(calls===2)throw marker;return null;}},p=new Proxy(target,handler),caught;
try{Object.keys(p);}catch(e){caught=e;}if(caught!==marker||calls!==2||target.effect!==marker)throw 'later abrupt';delete handler.getOwnPropertyDescriptor;
Object.defineProperty(Array.prototype,'0',{configurable:true,set:function(){sets++;throw 'setter';}});try{var k=Object.keys(p);if(k.length!==2||k[0]!=='b'||k[1]!=='a'||sets||!Object.hasOwn(k,'0'))throw 'own output';}finally{delete Array.prototype[0];}
"#); }
#[test]
fn proxy_callable_enumerable_descriptor_guard_and_fresh_job_roots() {
    let mut r=Runtime::for_test();r.execute("var keys=0,descs=0,p=new Proxy({x:1},{ownKeys:function(){keys++;return ['x'];},getOwnPropertyDescriptor:function(){descs++;return {};}});",&mut NoHost).unwrap();
    let error=r.execute("Object.keys(p);",&mut NoHost).unwrap_err();assert!(error.contains("Proxy getOwnPropertyDescriptor trap violates the target descriptor"),"{error}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(keys!==1||descs!==1)throw 'guard';if(Reflect.ownKeys(p)[0]!=='x'||keys!==2)throw 'fresh job';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn proxy_callable_enumerable_quota_depth_and_root_recovery() {
    let mut r=Runtime::for_test();
    let p=r.execute("var calls=0,list=['b','a'],p=new Proxy({a:1,b:2},{ownKeys:function(){calls++;return list;}});p;",&mut NoHost).unwrap();
    r.begin_job();let limit=r.limits.heap.object_properties;r.limits.heap.object_properties=1;
    let error=r.object_static("keys",&[p.clone()],&mut NoHost).unwrap_err();
    assert!(error.exception.is_none()&&error.message.contains("enumeration allowance"),"{}",error.message);
    assert!(r.transient_registration_is_empty());r.limits.heap.object_properties=limit;
    r.begin_job();r.call_depth=super::super::MAX_CALL_DEPTH;
    let error=r.object_static("keys",&[p],&mut NoHost).unwrap_err();assert!(error.message.contains("Proxy operation call limit"),"{}",error.message);
    assert_eq!(r.call_depth,super::super::MAX_CALL_DEPTH);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());
    r.call_depth=0;r.begin_job();r.execute("if(calls!==1)throw 'refusal callbacks';var k=Object.keys(p);if(calls!==2||k.length!==2||k[0]!=='b'||k[1]!=='a')throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
