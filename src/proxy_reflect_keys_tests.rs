//! Original witnesses for Reflect.ownKeys nullish Proxy forwarding.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_reflect_keys_exact_order_hidden_raw_symbols_and_closed_target() {
    let mut r = Runtime::for_test();
    r.execute(r#"
var raw=String.fromCharCode(0xD800),a=Symbol('a'),b=Symbol('b'),reads=0,target=Object.create({inherited:1});target.z=1;target[9]=9;target[2]=2;target[raw]=3;Object.defineProperty(target,'hidden',{value:4});Object.defineProperty(target,'accessor',{get:function(){reads++;throw 'read';}});target[b]=5;target[a]=6;Object.preventExtensions(target);
var proxy=new Proxy(target,{ownKeys:null}),keys=Reflect.ownKeys(proxy);if(keys.length!==8||keys[0]!=='2'||keys[1]!=='9'||keys[2]!=='z'||keys[3]!==raw||keys[4]!=='hidden'||keys[5]!=='accessor'||keys[6]!==b||keys[7]!==a||reads)throw 'exact target keys';
keys[0]='changed';if(Reflect.ownKeys(proxy)[0]!=='2'||Object.getOwnPropertyDescriptor(target,'hidden').value!==4)throw 'independent result';
"#, &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_reflect_keys_live_inherited_trap_once_before_combined_snapshot() {
    let mut r = Runtime::for_test();
    r.execute(r#"
var calls=0,s=Symbol('s'),target={old:1},handler=Object.create({get ownKeys(){if(this!==handler)throw 'receiver';calls++;delete target.old;target.newKey=2;target[s]=3;return undefined;}}),proxy=new Proxy(target,handler),keys=Reflect.ownKeys(proxy);
if(calls!==1||keys.length!==2||keys[0]!=='newKey'||keys[1]!==s)throw 'single live snapshot';delete target.newKey;target.later=4;if(keys[0]!=='newKey'||keys[1]!==s)throw 'snapshot changed';
Object.defineProperty(handler,'ownKeys',{configurable:true,get:function(){calls++;delete target[s];return null;}});keys=Reflect.ownKeys(proxy);if(calls!==2||keys.length!==1||keys[0]!=='later')throw 'dynamic lookup';
"#, &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_reflect_keys_abrupt_identity_noncallable_and_callable_refusal_recover() {
    let mut r = Runtime::for_test();
    r.execute(r#"
var marker={},calls=0,target={x:1},handler={get ownKeys(){target.effect=marker;throw marker;}},proxy=new Proxy(target,handler),caught;
try{Reflect.ownKeys(proxy);}catch(e){caught=e;}if(caught!==marker||target.effect!==marker)throw 'getter abrupt';Object.defineProperty(handler,'ownKeys',{configurable:true,writable:true,value:7});caught=undefined;try{Reflect.ownKeys(proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'noncallable';handler.ownKeys=function(){calls++;return ['x'];};
"#, &mut NoHost).unwrap();
    let e = r.execute("Reflect.ownKeys(proxy);", &mut NoHost).unwrap_err();
    assert!(e.contains("Proxy ownKeys trap is not implemented"), "{e}");
    assert!(r.transient_registration_is_empty());
    r.begin_job();
    r.execute("if(calls)throw 'unsupported callback';handler.ownKeys=null;if(Reflect.ownKeys(proxy)[0]!=='x')throw 'recovery';", &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_reflect_keys_own_result_ignores_inherited_index_setters() {
    let mut r = Runtime::for_test();
    r.execute(r#"
var calls=0,s=Symbol(),target={x:1},proxy=new Proxy(target,{}),keys;target[s]=2;Object.defineProperty(Array.prototype,'0',{set:function(){calls++;throw 'setter';},configurable:true});
try{keys=Reflect.ownKeys(proxy);if(keys[0]!=='x'||keys[1]!==s||calls||!Object.hasOwn(keys,'0'))throw 'own result';}finally{delete Array.prototype[0];}
"#, &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_reflect_keys_depth_and_combined_quota_refusals_restore_roots() {
    let mut r = Runtime::for_test();
    let proxy = r.execute("var calls=0,s=Symbol(),target={x:1},handler={get ownKeys(){calls++;return null;}},proxy=new Proxy(target,handler);target[s]=2;proxy;", &mut NoHost).unwrap();
    r.begin_job();r.call_depth=MAX_CALL_DEPTH;
    let error=r.reflect_own_keys(&[proxy.clone()],&mut NoHost).unwrap_err();
    assert!(error.message.contains("Proxy operation call limit"),"{}",error.message);
    assert_eq!(r.call_depth,MAX_CALL_DEPTH);
    assert_eq!(r.transient_roots.owned_call_depth,0);
    assert!(r.transient_registration_is_empty());
    r.call_depth=0;r.begin_job();let limit=r.limits.heap.object_properties;r.limits.heap.object_properties=1;
    let error=r.reflect_own_keys(&[proxy.clone()],&mut NoHost).unwrap_err();
    assert!(error.message.contains("Own-key reflection exceeds"),"{}",error.message);
    assert!(error.exception.is_none());assert_eq!(r.call_depth,0);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());
    r.limits.heap.object_properties=limit;r.begin_job();
    r.execute("if(calls!==1)throw 'depth callback';var keys=Reflect.ownKeys(proxy);if(keys.length!==2||keys[0]!=='x'||keys[1]!==s||calls!==2)throw 'quota recovery';",&mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}
