//! Original callable ownKeys witnesses for descriptor-bag collection and application.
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
fn proxy_callable_descriptor_map_raw_symbol_flags_receivers_and_create() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),marker={},source={},calls=0,reads=0,accessor=function(){return this===out;},handler={ownKeys:function(t){calls++;if(t!==source||this!==handler)throw 'trap receiver';return [s,raw,'accessor'];},get:function(t,k,r){reads++;if(r!==proxy||this!==handler)throw 'Get receiver';return Reflect.get(t,k,r);}},proxy=new Proxy(source,handler);source[s]={value:marker,writable:true};source[raw]={value:s,enumerable:true,configurable:true};source.accessor={get:accessor,enumerable:true};var out={};if(Object.defineProperties(out,proxy)!==out||out[s]!==marker||out[raw]!==s||out.accessor!==true||calls!==1||reads!==3)throw 'descriptor values';var d=Object.getOwnPropertyDescriptor(out,s);if(!d.writable||d.enumerable||d.configurable||Object.getOwnPropertyDescriptor(out,'accessor').get!==accessor)throw 'flags';var parent={},created=Object.create(parent,proxy);if(Object.getPrototypeOf(created)!==parent||created[s]!==marker||created[raw]!==s||calls!==2||reads!==6)throw 'create';
"#); }
#[test]
fn proxy_callable_descriptor_map_live_ordered_collection_precedes_writes() { check(r#"
var s=Symbol(),extra=Symbol(),first={value:1},source={a:first,b:{value:2},c:{value:3}},out={},queries=0,gets=0;source[s]={value:4};var handler={ownKeys:function(){return [s,'a','b','c'];},get getOwnPropertyDescriptor(){queries++;if(queries===1){delete source.b;source.c={value:8};source.later={value:9};source[extra]={value:10};}return null;},get:function(t,k,r){gets++;if(Object.hasOwn(out,s)||Object.hasOwn(out,'a'))throw 'early destination write';if(k===s){source[s]={value:5};return {value:4};}if(k==='c')first.value=11;return Reflect.get(t,k,r);}},proxy=new Proxy(source,handler);Object.defineProperties(out,proxy);if(queries!==4||gets!==3||out[s]!==4||out.a!==1||out.c!==8||Object.hasOwn(out,'b')||Object.hasOwn(out,'later')||Object.hasOwn(out,extra))throw 'live ordered snapshot';
"#); }
#[test]
fn proxy_callable_descriptor_map_validates_complete_list_before_descriptor_reads() { check(r#"
var s=Symbol(),queries=0,gets=0,out={},source={a:{value:1}},list=['a',s],handler={ownKeys:function(){return list;},get getOwnPropertyDescriptor(){queries++;return null;},get:function(t,k,r){gets++;return Reflect.get(t,k,r);}},proxy=new Proxy(source,handler),caught;Object.defineProperty(source,s,{value:{value:2},configurable:false});list=['a',7];try{Object.defineProperties(out,proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||queries||gets||Object.hasOwn(out,'a'))throw 'invalid list';caught=undefined;list=['a','a',s];try{Object.create(null,proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||queries||gets)throw 'duplicate list';caught=undefined;list=['a'];try{Object.defineProperties(out,proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||queries||gets)throw 'protected Symbol';list=[s,'a'];Object.defineProperties(out,proxy);if(out.a!==1||Object.hasOwn(out,s)||queries!==2||gets!==1)throw 'recovery';
"#); }
#[test]
fn proxy_callable_descriptor_map_collection_abrupt_keeps_target_and_side_effects() { check(r#"
var marker={},out={},effects=0,source={a:{value:1},b:{get value(){effects++;throw marker;}}},proxy=new Proxy(source,{ownKeys:function(){return ['a','b'];}}),caught;try{Object.defineProperties(out,proxy);}catch(e){caught=e;}if(caught!==marker||effects!==1||Object.hasOwn(out,'a')||Object.hasOwn(out,'b'))throw 'collection abrupt';source.b=3;caught=undefined;try{Object.defineProperties(out,proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||effects!==1||Object.hasOwn(out,'a'))throw 'descriptor conversion';
"#); }
#[test]
fn proxy_callable_descriptor_map_application_partial_commit_and_own_definitions() { check(r#"
var raw=String.fromCharCode(0xDFFF),s=Symbol(),setters=0,parent={},source={},proxy,handler={ownKeys:function(){return [s,raw,'__proto__','blocked'];}};Object.defineProperty(parent,s,{set:function(){setters++;throw 'Symbol setter';}});Object.defineProperty(parent,raw,{set:function(){setters++;throw 'raw setter';}});source[s]={value:3};source[raw]={value:5};Object.defineProperty(source,'__proto__',{value:{value:7},enumerable:true});source.blocked={value:11};proxy=new Proxy(source,handler);var out=Object.create(parent),caught;Object.defineProperty(out,'blocked',{value:13});try{Object.defineProperties(out,proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||setters||out[s]!==3||out[raw]!==5||out.__proto__!==7||out.blocked!==13||Object.getPrototypeOf(out)!==parent||!Object.hasOwn(out,s)||!Object.hasOwn(out,raw))throw 'ordered application';
"#); }
#[test]
fn proxy_callable_descriptor_map_descriptor_guard_and_fresh_root_recovery() {
    let mut r=Runtime::for_test();r.execute("var own=0,desc=0,gets=0,source={a:{value:1}},handler={ownKeys:function(){own++;return ['a'];},getOwnPropertyDescriptor:function(){desc++;throw 'unexpected';},get:function(){gets++;throw 'unexpected';}},proxy=new Proxy(source,handler);",&mut NoHost).unwrap();
    for expression in ["Object.defineProperties({},proxy);","Object.create(null,proxy);"] {r.begin_job();let e=r.execute(expression,&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());}
    r.begin_job();r.execute("if(own!==2||desc||gets)throw 'guard order';delete handler.getOwnPropertyDescriptor;delete handler.get;var out=Object.create(null,proxy);if(out.a!==1||own!==3)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
