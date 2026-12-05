//! Original callable ownKeys witnesses through Reflect.ownKeys.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}
fn check(source: &str) {
    let mut r=Runtime::for_test();r.execute(source,&mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}
#[test]
fn proxy_callable_keys_order_raw_symbols_receiver_and_setter_immunity() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),target={x:1},gets=0,calls=0,sets=0,handler={get ownKeys(){gets++;return function(t){calls++;if(this!==handler||t!==target||arguments.length!==1)throw 'call';return [s,'9',raw,'2','virtual'];};}},p=new Proxy(target,handler),k;
Object.defineProperty(Array.prototype,'0',{configurable:true,set:function(){sets++;throw 'setter';}});
try{k=Reflect.ownKeys(p);}finally{delete Array.prototype[0];}
if(k.length!==5||k[0]!==s||k[1]!=='9'||k[2]!==raw||k[3]!=='2'||k[4]!=='virtual'||gets!==1||calls!==1||sets||!Object.hasOwn(k,'0'))throw 'order';
"#); }
#[test]
fn proxy_callable_keys_immediate_types_but_deferred_duplicates() { check(r#"
var later=0,coercions=0,raw=String.fromCharCode(0xD800),s=Symbol(),list,handler={ownKeys:function(){return list;}},p=new Proxy({},handler);
function rejects(){var caught;try{Reflect.ownKeys(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'expected TypeError';}
list={length:2,0:{toString:function(){coercions++;return 'x';}},get 1(){later++;return 'z';}};rejects();if(later||coercions)throw 'immediate type';
list={length:3,0:raw,1:raw,get 2(){later++;return 'z';}};rejects();if(later!==1)throw 'duplicate order';
list=[s,s];rejects();list='x';rejects();list=null;rejects();list={length:-1};if(Reflect.ownKeys(p).length)throw 'negative';
"#); }
#[test]
fn proxy_callable_keys_live_target_invariants_without_value_getters() { check(r#"
var reads=0,target={configurable:1},s=Symbol();Object.defineProperty(target,'fixed',{get:function(){reads++;throw 'value';}});Object.defineProperty(target,s,{value:3});
var keys=['fixed',s,'virtual'],p=new Proxy(target,{ownKeys:function(){return keys;}});
if(Reflect.ownKeys(p)[2]!=='virtual'||reads)throw 'extensible';
function rejects(){var caught;try{Reflect.ownKeys(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'invariant';}
keys=[s];rejects();keys=['fixed'];rejects();Object.preventExtensions(target);keys=['fixed',s];rejects();keys=['fixed',s,'configurable','extra'];rejects();keys=[s,'configurable','fixed'];if(Reflect.ownKeys(p)[0]!==s||reads)throw 'closed';
var live={old:1},list={length:1,get 0(){delete live.old;Object.defineProperty(live,'newKey',{value:2});Object.preventExtensions(live);return 'newKey';}},q=new Proxy(live,{ownKeys:function(){return list;}});if(Reflect.ownKeys(q)[0]!=='newKey')throw 'live';
"#); }
#[test]
fn proxy_callable_keys_abrupt_length_indices_and_fresh_recovery() { check(r#"
var marker={},lengths=0,indices=0,list={get length(){lengths++;return {valueOf:function(){return 2.9;}};},get 0(){indices++;return 'a';},get 1(){indices++;throw marker;}},handler={ownKeys:function(){return list;}},p=new Proxy({},handler),caught;
try{Reflect.ownKeys(p);}catch(e){caught=e;}if(caught!==marker||lengths!==1||indices!==2)throw 'abrupt';list={length:1,0:'ok'};if(Reflect.ownKeys(p)[0]!=='ok')throw 'recovery';
"#); }
#[test]
fn proxy_callable_keys_quota_and_root_recovery() {
    let mut r=Runtime::for_test();
    let p=r.execute("var list={length:3,0:'a',1:'b',2:'c'},p=new Proxy({},{ownKeys:function(){return list;}});p;",&mut NoHost).unwrap();
    let limit=r.limits.heap.object_properties;r.begin_job();r.limits.heap.object_properties=2;
    let e=r.reflect_own_keys(&[p.clone()],&mut NoHost).unwrap_err();assert!(e.message.contains("enumeration allowance"),"{}",e.message);
    assert!(r.transient_registration_is_empty());r.limits.heap.object_properties=limit;r.begin_job();
    r.execute("if(Reflect.ownKeys(p).length!==3)throw 'quota recovery';",&mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}
