//! Original nullish Proxy witnesses for filtered Object key snapshots.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_object_keys_filtered_exact_order_hidden_raw_symbols_without_reads() {
    let mut r=Runtime::for_test();
    r.execute(r#"
var raw=String.fromCharCode(0xD800),s=Symbol('s'),t=Symbol('t'),reads=0,target=Object.create({inherited:1});target.z=1;target[7]=7;target[2]=2;target[raw]=3;Object.defineProperty(target,'hidden',{value:4});Object.defineProperty(target,'accessor',{get:function(){reads++;throw 'getter';}});target[t]=5;target[s]=6;Object.preventExtensions(target);
var proxy=new Proxy(target,{ownKeys:null,getOwnPropertyDescriptor:function(){throw 'descriptor read';}}),names=Object.getOwnPropertyNames(proxy),symbols=Object.getOwnPropertySymbols(proxy);if(names.length!==6||names[0]!=='2'||names[1]!=='7'||names[2]!=='z'||names[3]!==raw||names[4]!=='hidden'||names[5]!=='accessor'||symbols.length!==2||symbols[0]!==t||symbols[1]!==s||reads)throw 'filtered keys';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_object_keys_inherited_live_lookup_once_before_each_snapshot() {
    let mut r=Runtime::for_test();
    r.execute(r#"
var calls=0,s=Symbol(),target={old:1},handler=Object.create({get ownKeys(){calls++;if(this!==handler)throw 'receiver';delete target.old;target.newKey=2;target[s]=3;return undefined;}}),proxy=new Proxy(target,handler),names=Object.getOwnPropertyNames(proxy);if(calls!==1||names.length!==1||names[0]!=='newKey')throw 'names lookup';
Object.defineProperty(handler,'ownKeys',{configurable:true,get:function(){calls++;delete target[s];return null;}});if(Object.getOwnPropertySymbols(proxy).length||calls!==2)throw 'symbols live lookup';target.later=4;delete target.newKey;if(names.length!==1||names[0]!=='newKey')throw 'snapshot';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_object_keys_abrupt_noncallable_and_callable_guards_keep_effects_and_recover() {
    let mut r=Runtime::for_test();
    r.execute(r#"
var marker={},calls=0,target={x:1},handler={get ownKeys(){target.effect=marker;throw marker;}},proxy=new Proxy(target,handler),caught;
for(var query of [Object.getOwnPropertyNames,Object.getOwnPropertySymbols]){caught=undefined;try{query(proxy);}catch(e){caught=e;}if(caught!==marker||target.effect!==marker)throw 'lookup abrupt';}
Object.defineProperty(handler,'ownKeys',{configurable:true,writable:true,value:7});for(var query of [Object.getOwnPropertyNames,Object.getOwnPropertySymbols]){caught=undefined;try{query(proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'noncallable';}handler.ownKeys=function(){calls++;return [];};
"#,&mut NoHost).unwrap();
    for expression in ["Object.getOwnPropertyNames(proxy);","Object.getOwnPropertySymbols(proxy);"] {
        r.begin_job();let e=r.execute(expression,&mut NoHost).unwrap_err();assert!(e.contains("Proxy ownKeys trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());
    }
    r.begin_job();r.execute("if(calls)throw 'guard callback';handler.ownKeys=undefined;if(Object.getOwnPropertyNames(proxy)[0]!=='x'||Object.getOwnPropertySymbols(proxy).length)throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_object_keys_own_result_setter_free_empty_filters_and_independent_arrays() {
    let mut r=Runtime::for_test();
    r.execute(r#"
var calls=0,s=Symbol(),target={x:1},proxy=new Proxy(target,{}),names,symbols;target[s]=2;Object.defineProperty(Array.prototype,'0',{set:function(){calls++;throw 'setter';},configurable:true});try{names=Object.getOwnPropertyNames(proxy);symbols=Object.getOwnPropertySymbols(proxy);if(names[0]!=='x'||symbols[0]!==s||calls||!Object.hasOwn(names,'0')||!Object.hasOwn(symbols,'0'))throw 'own output';}finally{delete Array.prototype[0];}names[0]='changed';symbols[0]=null;if(Object.getOwnPropertyNames(proxy)[0]!=='x'||Object.getOwnPropertySymbols(proxy)[0]!==s)throw 'independent';if(Object.getOwnPropertyNames(new Proxy({[s]:1},{})).length||Object.getOwnPropertySymbols(new Proxy({x:1},{})).length)throw 'empty filter';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_object_keys_depth_and_filtered_quota_refusals_restore_roots() {
    let mut r=Runtime::for_test();let proxy=r.execute("var calls=0,a=Symbol(),b=Symbol(),target={x:1,y:2},proxy=new Proxy(target,{get ownKeys(){calls++;return null;}});target[a]=1;target[b]=2;proxy;",&mut NoHost).unwrap();
    for method in ["getOwnPropertyNames","getOwnPropertySymbols"] {
        r.begin_job();r.call_depth=MAX_CALL_DEPTH;let e=r.object_static(method,&[proxy.clone()],&mut NoHost).unwrap_err();assert!(e.message.contains("Proxy operation call limit"),"{}",e.message);assert_eq!(r.call_depth,MAX_CALL_DEPTH);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.call_depth=0;
        r.begin_job();let limit=r.limits.heap.object_properties;r.limits.heap.object_properties=1;let e=r.object_static(method,&[proxy.clone()],&mut NoHost).unwrap_err();assert!(e.exception.is_none(),"{}",e.message);assert_eq!(r.call_depth,0);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.limits.heap.object_properties=limit;
    }
    r.begin_job();r.execute("if(calls!==2||Object.getOwnPropertyNames(proxy).length!==2||Object.getOwnPropertySymbols(proxy).length!==2||calls!==4)throw 'quota recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
