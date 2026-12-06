//! Original Proxy object spread/rest composition witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_copy_data_literal_raw_symbol_accessor_identity_and_flags() {
    let mut r=Runtime::for_test();r.execute(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),marker={},reads=0,source={};source[raw]=s;source[s]=marker;Object.defineProperty(source,'accessor',{enumerable:true,get:function(){reads++;return this===proxy;}});Object.defineProperty(source,'hidden',{get:function(){throw 'hidden';}});var proxy=new Proxy(source,{}),out={before:1,...proxy,after:2};if(out[raw]!==s||out[s]!==marker||out.accessor!==true||out.before!==1||out.after!==2||reads!==1||Object.hasOwn(out,'hidden'))throw 'spread identities';var d=Object.getOwnPropertyDescriptor(out,'accessor');if(d.value!==true||!d.writable||!d.enumerable||!d.configurable||Object.hasOwn(d,'get'))throw 'own data flags';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_copy_data_rest_excludes_raw_string_and_symbol_before_descriptor_queries() {
    let mut r=Runtime::for_test();r.execute(r#"
var raw=String.fromCharCode(0xDFFF),s=Symbol(),kept=Symbol(),own=0,desc=0,gets=0,source={a:1,b:2};source[raw]=3;source[s]=4;source[kept]=5;var handler={get ownKeys(){own++;return null;},get getOwnPropertyDescriptor(){desc++;return null;},get:function(t,k,r){gets++;if(this!==handler||t!==source||r!==proxy)throw 'get inputs';return Reflect.get(t,k,r);}},proxy=new Proxy(source,handler);let {a,[raw]:ignoredRaw,[s]:ignoredSymbol,...rest}=proxy;if(a!==1||ignoredRaw!==3||ignoredSymbol!==4||own!==1||desc!==2||gets!==5||rest.b!==2||rest[kept]!==5||Reflect.ownKeys(rest).length!==2||Object.hasOwn(rest,'a')||Object.hasOwn(rest,raw)||Object.hasOwn(rest,s))throw 'rest exclusions';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_copy_data_live_descriptor_get_mutations_use_fixed_key_snapshot() {
    let mut r=Runtime::for_test();r.execute(r#"
function spread(p){return {...p};}function rest(p){let {...out}=p;return out;}function run(copy){var s=Symbol(),own=0,desc=0,gets=0,source={a:1,b:2,c:3};source[s]=4;var handler={get ownKeys(){own++;return undefined;},get getOwnPropertyDescriptor(){desc++;return null;},get:function(t,k,r){gets++;if(r!==proxy||this!==handler)throw 'receiver';if(k==='a'){delete source.b;source.c=17;source[s]=19;source.later=23;}return Reflect.get(t,k,r);}},proxy=new Proxy(source,handler),out=copy(proxy);if(own!==1||desc!==4||gets!==3||out.a!==1||out.c!==17||out[s]!==19||Object.hasOwn(out,'b')||Object.hasOwn(out,'later'))throw 'live copy snapshot';}run(spread);run(rest);
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_copy_data_abrupt_identity_keeps_effects_without_publishing_partial_result() {
    let mut r=Runtime::for_test();r.execute(r#"
function spread(p){return {...p};}function rest(p){let {...out}=p;return out;}function run(copy){var marker={},gets=0,source={a:1,b:2},proxy=new Proxy(source,{get:function(t,k,r){gets++;if(k==='a'){source.effect=marker;return 17;}throw marker;}}),out='unchanged',caught;try{out=copy(proxy);}catch(e){caught=e;}if(caught!==marker||gets!==2||source.effect!==marker||out!=='unchanged')throw 'abrupt copy';}run(spread);run(rest);
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_copy_data_own_writes_ignore_inherited_string_symbol_and_proto_setters() {
    let mut r=Runtime::for_test();r.execute(r#"
var s=Symbol(),marker={},count=0,source={x:1};source[s]=2;Object.defineProperty(source,'__proto__',{value:marker,enumerable:true});var proxy=new Proxy(source,{}),out;Object.defineProperty(Object.prototype,'x',{set:function(){count++;throw 'string setter';},configurable:true});Object.defineProperty(Object.prototype,s,{set:function(){count++;throw 'symbol setter';},configurable:true});try{out={...proxy};if(count||out.x!==1||out[s]!==2||out.__proto__!==marker||!Object.hasOwn(out,'x')||!Object.hasOwn(out,s)||!Object.hasOwn(out,'__proto__')||Object.getPrototypeOf(out)!==Object.prototype)throw 'own writes';}finally{delete Object.prototype.x;delete Object.prototype[s];}
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_copy_data_callable_enumeration_guards_and_noncallable_recovery() {
    let mut r=Runtime::for_test();r.execute("var calls=0,gets=0,source={x:1},handler={ownKeys:function(){calls++;return [];},get:function(t,k,r){gets++;return Reflect.get(t,k,r);}},proxy=new Proxy(source,handler);",&mut NoHost).unwrap();
    r.execute("var empty={...proxy};if(calls!==1||gets||Object.keys(empty).length)throw 'empty callable snapshot';calls=0;",&mut NoHost).unwrap();
    for (setup,guard) in [("handler.ownKeys=null;handler.getOwnPropertyDescriptor=function(){calls++;throw 'descriptor callback marker';};","Uncaught exception: descriptor callback marker")] {r.begin_job();r.execute(setup,&mut NoHost).unwrap();let e=r.execute("var out={...proxy};",&mut NoHost).unwrap_err();assert!(e.contains(guard),"{e}");assert!(r.transient_registration_is_empty());}
    r.begin_job();r.execute("if(calls!==1||gets)throw 'guard callbacks';handler.getOwnPropertyDescriptor=7;var caught;try{var out={...proxy};}catch(e){caught=e;}if(!(caught instanceof TypeError)||gets)throw 'noncallable';handler.getOwnPropertyDescriptor=null;if(({...proxy}).x!==1||gets!==1)throw 'fresh copy';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_copy_data_combined_quota_depth_and_root_recovery() {
    let mut r=Runtime::for_test();let proxy=r.execute("var s=Symbol(),desc=0,source={x:1};source[s]=2;var proxy=new Proxy(source,{get getOwnPropertyDescriptor(){desc++;return null;}});proxy;",&mut NoHost).unwrap();let out=r.new_object(None).unwrap();let excluded=std::collections::HashSet::new();
    r.begin_job();r.call_depth=MAX_CALL_DEPTH-1;let e=r.copy_data_properties(out,&proxy,&excluded,&mut NoHost).unwrap_err();assert!(e.message.contains("Proxy operation call limit"),"{}",e.message);assert_eq!(r.call_depth,MAX_CALL_DEPTH-1);assert!(r.transient_registration_is_empty());r.call_depth=0;
    r.begin_job();let limit=r.limits.heap.object_properties;r.limits.heap.object_properties=1;let e=r.copy_data_properties(out,&proxy,&excluded,&mut NoHost).unwrap_err();assert!(e.exception.is_none(),"{}",e.message);assert_eq!(r.call_depth,0);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.limits.heap.object_properties=limit;
    r.begin_job();r.execute("if(desc)throw 'refusal descriptors';var out={...proxy};if(out.x!==1||out[s]!==2||desc!==2)throw 'fresh copy';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
