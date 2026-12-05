//! Original live Proxy descriptor-map collection and application witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_descriptor_map_raw_symbol_accessor_and_original_receiver() {
    let mut r=Runtime::for_test();r.execute(r#"
var raw=String.fromCharCode(0xDFFF),s=Symbol(),marker={},reads=0,source={},getter=function(){return this===out;};source[raw]={value:marker,writable:true,enumerable:true};source[s]={get:getter,configurable:true};Object.defineProperty(source,'accessor',{enumerable:true,get:function(){reads++;if(this!==proxy)throw 'map receiver';return {value:s};}});Object.defineProperty(source,'hidden',{get:function(){throw 'hidden';}});var proxy=new Proxy(source,{ownKeys:null,getOwnPropertyDescriptor:null}),out={};if(Object.defineProperties(out,proxy)!==out||out[raw]!==marker||out[s]!==true||out.accessor!==s||reads!==1||Object.hasOwn(out,'hidden'))throw 'map identities';var keys=Reflect.ownKeys(out),d=Object.getOwnPropertyDescriptor(out,s);if(keys.length!==3||keys[0]!==raw||keys[1]!=='accessor'||keys[2]!==s||d.get!==getter||!d.configurable||d.enumerable)throw 'flags and order';var parent={},created=Object.create(parent,proxy);if(Object.getPrototypeOf(created)!==parent||created[raw]!==marker||created.accessor!==s||reads!==2)throw 'create map';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_descriptor_map_collects_live_snapshot_before_any_write() {
    let mut r=Runtime::for_test();r.execute(r#"
var s=Symbol(),added=Symbol(),own=0,desc=0,gets=0,out={},first={value:1},source={a:first,b:{value:2},c:{value:3}};source[s]={value:4};var handler={get ownKeys(){own++;return null;},get getOwnPropertyDescriptor(){desc++;return undefined;},get:function(t,k,r){gets++;if(r!==proxy||t!==source||this!==handler||Object.hasOwn(out,'a'))throw 'collection order';if(k==='a'){delete source.b;source.c={value:17};source[s]={value:19};source.later={value:23};source[added]={value:29};}if(k==='c')first.value=31;return Reflect.get(t,k,r);}},proxy=new Proxy(source,handler);Object.defineProperties(out,proxy);if(own!==1||desc!==4||gets!==3||out.a!==1||out.c!==17||out[s]!==19||Object.hasOwn(out,'b')||Object.hasOwn(out,'later')||Object.hasOwn(out,added))throw 'live map snapshot';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_descriptor_map_collection_failure_keeps_target_unmodified() {
    let mut r=Runtime::for_test();r.execute(r#"
var marker={},out={},source={a:{value:1},b:{get value(){throw marker;}}},proxy=new Proxy(source,{}),caught;try{Object.defineProperties(out,proxy);}catch(e){caught=e;}if(caught!==marker||Object.hasOwn(out,'a')||Object.hasOwn(out,'b'))throw 'collection abrupt';source.b=3;try{Object.defineProperties(out,proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.hasOwn(out,'a'))throw 'descriptor type';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_descriptor_map_apply_failure_preserves_prior_definitions_and_skips_setters() {
    let mut r=Runtime::for_test();r.execute(r#"
var count=0,parent={set a(v){count++;throw 'setter';}},out=Object.create(parent),caught;Object.defineProperty(out,'b',{value:8});try{Object.defineProperties(out,new Proxy({a:{value:1},b:{value:2}},{}));}catch(e){caught=e;}if(!(caught instanceof TypeError)||out.a!==1||out.b!==8||count||!Object.hasOwn(out,'a'))throw 'partial apply';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_descriptor_map_target_validation_and_callable_guards_precede_callbacks() {
    let mut r=Runtime::for_test();r.execute("var calls=0,gets=0,source={x:{value:7}},handler={get ownKeys(){gets++;return function(){calls++;};}},proxy=new Proxy(source,handler),caught;try{Object.defineProperties(3,proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||gets||calls)throw 'target first';",&mut NoHost).unwrap();
    for expression in ["Object.defineProperties({},proxy);","Object.create(null,proxy);"] {r.begin_job();let e=r.execute(expression,&mut NoHost).unwrap_err();assert!(e.contains("Proxy ownKeys trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());}
    r.begin_job();r.execute("if(calls||gets!==2)throw 'guard callback';delete handler.ownKeys;handler.getOwnPropertyDescriptor=7;try{Object.defineProperties({},proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'noncallable';handler.getOwnPropertyDescriptor=null;if(Object.create(null,proxy).x!==7)throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_descriptor_map_depth_retained_quota_and_root_recovery() {
    let mut r=Runtime::for_test();let proxy=r.execute("var desc=0,source={a:{value:'retain'}},proxy=new Proxy(source,{ownKeys:null,get getOwnPropertyDescriptor(){desc++;return null;}});proxy;",&mut NoHost).unwrap();let out=Value::Object(r.new_object(None).unwrap());
    r.begin_job();r.call_depth=MAX_CALL_DEPTH-1;let e=r.object_static("defineProperties",&[out.clone(),proxy.clone()],&mut NoHost).unwrap_err();assert!(e.message.contains("Proxy operation call limit"),"{}",e.message);assert_eq!(r.call_depth,MAX_CALL_DEPTH-1);assert!(r.transient_registration_is_empty());r.call_depth=0;
    r.begin_job();let limit=r.limits.heap.retained_values;r.limits.heap.retained_values=1;let e=r.object_static("defineProperties",&[out,proxy],&mut NoHost).unwrap_err();assert!(e.exception.is_none(),"{}",e.message);assert_eq!(r.call_depth,0);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.limits.heap.retained_values=limit;
    r.begin_job();r.execute("if(Object.create(null,proxy).a!=='retain')throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
