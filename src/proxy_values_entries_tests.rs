//! Original live Proxy values and entries composition witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_values_entries_exact_keys_values_and_original_accessor_receiver() {
    let mut r=Runtime::for_test();r.execute(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),marker={},reads=0,target={};target[2]=marker;target[raw]=s;Object.defineProperty(target,'hidden',{get:function(){throw 'hidden';}});Object.defineProperty(target,'accessor',{enumerable:true,get:function(){reads++;return this===proxy;}});target[s]='skip';var proxy=new Proxy(target,{ownKeys:null,getOwnPropertyDescriptor:null}),values=Object.values(proxy),entries=Object.entries(proxy);
if(values.length!==3||values[0]!==marker||values[1]!==s||values[2]!==true||entries.length!==3||entries[0][0]!=='2'||entries[0][1]!==marker||entries[1][0]!==raw||entries[1][1]!==s||entries[2][0]!=='accessor'||entries[2][1]!==true||reads!==2)throw 'identities or receiver';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_values_entries_live_descriptor_then_get_mutates_later_snapshot_keys() {
    let mut r=Runtime::for_test();r.execute(r#"
function run(query,entries){var own=0,desc=0,gets=0,target={a:1,b:2,c:3},handler={get ownKeys(){own++;if(this!==handler)throw 'own receiver';return null;},get getOwnPropertyDescriptor(){desc++;if(this!==handler)throw 'descriptor receiver';return undefined;},get:function(t,k,receiver){gets++;if(this!==handler||t!==target||receiver!==proxy)throw 'get inputs';if(k==='a'){delete target.b;target.c=17;target.later=23;}return Reflect.get(t,k,receiver);}},proxy=new Proxy(target,handler),out=query(proxy);if(own!==1||desc!==3||gets!==2||out.length!==2||target.later!==23)throw 'live counts';if(entries){if(out[0][0]!=='a'||out[0][1]!==1||out[1][0]!=='c'||out[1][1]!==17)throw 'live entries';}else if(out[0]!==1||out[1]!==17)throw 'live values';}run(Object.values,false);run(Object.entries,true);
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_values_entries_later_getter_abrupt_identity_keeps_prior_effects() {
    let mut r=Runtime::for_test();r.execute(r#"
function run(query){var marker={},count=0,target={a:1,b:2},proxy=new Proxy(target,{get:function(t,k,r){count++;if(k==='a'){target.effect=marker;return 17;}throw marker;}}),caught;try{query(proxy);}catch(e){caught=e;}if(caught!==marker||count!==2||target.effect!==marker)throw 'later getter abrupt';}run(Object.values);run(Object.entries);
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_values_entries_callable_descriptor_guard_precedes_value_get_and_recovers() {
    let mut r=Runtime::for_test();r.execute("var calls=0,gets=0,target={x:1},handler={getOwnPropertyDescriptor:function(){calls++;return undefined;},get:function(){gets++;return 7;}},proxy=new Proxy(target,handler);",&mut NoHost).unwrap();
    for expression in ["Object.values(proxy);","Object.entries(proxy);"] {r.begin_job();let e=r.execute(expression,&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());}
    r.begin_job();r.execute("if(calls||gets)throw 'guard callbacks';handler.getOwnPropertyDescriptor=7;var caught;try{Object.values(proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||gets)throw 'noncallable';handler.getOwnPropertyDescriptor=null;if(Object.values(proxy)[0]!==7||Object.entries(proxy)[0][1]!==7||gets!==2)throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_values_entries_outer_and_pair_arrays_ignore_inherited_setters() {
    let mut r=Runtime::for_test();r.execute(r#"
var count=0,target={x:17},proxy=new Proxy(target,{}),values,entries;Object.defineProperty(Array.prototype,'0',{set:function(){count++;throw 'setter';},configurable:true});try{values=Object.values(proxy);entries=Object.entries(proxy);if(values[0]!==17||entries[0][0]!=='x'||entries[0][1]!==17||count||!Object.hasOwn(values,'0')||!Object.hasOwn(entries,'0')||!Object.hasOwn(entries[0],'0'))throw 'own output';}finally{delete Array.prototype[0];}target.x=23;if(values[0]!==17||entries[0][1]!==17)throw 'stable output';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_values_entries_depth_quota_refusals_and_fresh_job_root_recovery() {
    let mut r=Runtime::for_test();let proxy=r.execute("var desc=0,gets=0,target={a:1,b:2},proxy=new Proxy(target,{ownKeys:null,get getOwnPropertyDescriptor(){desc++;return null;},get:function(t,k,r){gets++;return Reflect.get(t,k,r);}});proxy;",&mut NoHost).unwrap();
    for method in ["values","entries"] {r.begin_job();r.call_depth=MAX_CALL_DEPTH-1;let e=r.object_static(method,&[proxy.clone()],&mut NoHost).unwrap_err();assert!(e.message.contains("Proxy operation call limit"),"{}",e.message);assert_eq!(r.call_depth,MAX_CALL_DEPTH-1);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.call_depth=0;r.begin_job();let limit=r.limits.heap.object_properties;r.limits.heap.object_properties=1;let e=r.object_static(method,&[proxy.clone()],&mut NoHost).unwrap_err();assert!(e.exception.is_none(),"{}",e.message);assert_eq!(r.call_depth,0);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.limits.heap.object_properties=limit;}
    r.begin_job();r.execute("if(desc||gets)throw 'refusal callbacks';if(Object.values(proxy)[0]!==1||Object.entries(proxy)[1][1]!==2||desc!==4||gets!==4)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
