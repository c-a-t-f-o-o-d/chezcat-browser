//! Original callable ownKeys witnesses for Object.assign sources.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}
fn check(source: &str) {
    let mut r=Runtime::for_test();r.execute(source,&mut NoHost).unwrap();assert!(!r.strict);assert!(r.transient_registration_is_empty());
}
#[test]
fn proxy_callable_assign_mixed_order_raw_symbols_receivers_and_setters() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),marker={},source={x:3},log='',handler={ownKeys:function(t){if(this!==handler||t!==source)throw 'trap receiver';return [s,raw,'x'];},get:function(t,k,r){if(r!==p)throw 'get receiver';return Reflect.get(t,k,r);}},p=new Proxy(source,handler),out={};source[s]=1;source[raw]=marker;
Object.defineProperty(out,s,{set:function(v){if(this!==out||v!==1)throw 'symbol setter';log+='s';}});Object.defineProperty(out,raw,{set:function(v){if(this!==out||v!==marker)throw 'raw setter';log+='r';}});Object.defineProperty(out,'x',{set:function(v){if(this!==out||v!==3)throw 'string setter';log+='x';}});
if(Object.assign(out,p)!==out||log!=='srx')throw 'trap order';
"#); }
#[test]
fn proxy_callable_assign_fixed_snapshot_live_descriptor_and_get_changes() { check(r#"
var source={a:1,b:2},p=new Proxy(source,{ownKeys:function(){return ['c','b','a','virtual'];}});Object.defineProperty(source,'c',{enumerable:true,configurable:true,get:function(){if(this!==p)throw 'receiver';Object.defineProperty(source,'b',{enumerable:false});delete source.a;source.virtual=4;source.later=5;return 3;}});
var out=Object.assign({},p);if(out.c!==3||out.virtual!==4||Object.hasOwn(out,'a')||Object.hasOwn(out,'b')||Object.hasOwn(out,'later')||Object.keys(out).length!==2)throw 'live snapshot';
"#); }
#[test]
fn proxy_callable_assign_validation_precedes_descriptors_gets_and_writes() { check(r#"
var s=Symbol(),list,descs=0,gets=0,writes=0,source={x:1},out={};Object.defineProperty(source,s,{value:2});Object.defineProperty(out,'x',{set:function(){writes++;}});var p=new Proxy(source,{ownKeys:function(){return list;},get getOwnPropertyDescriptor(){descs++;return null;},get:function(){gets++;return 1;}});
for(var invalid of [['x',s,s],['x',7],['x']]){list=invalid;var caught;try{Object.assign(out,p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'validation';}if(descs||gets||writes)throw 'early effect';
"#); }
#[test]
fn proxy_callable_assign_later_get_abrupt_keeps_prior_copy_and_source_effects() { check(r#"
var marker={},source={a:1,b:2},out={},p=new Proxy(source,{ownKeys:function(){return ['b','a'];},get:function(t,k){t.effect=marker;if(k==='a')throw marker;return t[k];}}),caught;
try{Object.assign(out,p);}catch(e){caught=e;}if(caught!==marker||out.b!==2||Object.hasOwn(out,'a')||source.effect!==marker)throw 'partial copy';var fixed={};Object.defineProperty(fixed,'x',{value:1});fixed.x=3;if(fixed.x!==1)throw 'strict restored';
"#); }
#[test]
fn proxy_callable_assign_throwing_set_symbol_abrupt_and_strict_restoration() { check(r#"
var s=Symbol(),marker={},source={x:1},gets=0;source[s]=2;var p=new Proxy(source,{ownKeys:function(){return [s,'x'];},get:function(t,k){gets++;return t[k];}}),out={};Object.defineProperty(out,s,{value:0});var caught;try{Object.assign(out,p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||gets!==1||Object.hasOwn(out,'x'))throw 'throwing Set';
var out2={};Object.defineProperty(out2,'x',{set:function(v){if(this!==out2||v!==1)throw 'setter receiver';throw marker;}});caught=undefined;try{Object.assign(out2,p);}catch(e){caught=e;}if(caught!==marker||out2[s]!==2)throw 'setter partial';var fixed={};Object.defineProperty(fixed,'x',{value:7});fixed.x=9;if(fixed.x!==7)throw 'strict recovery';
"#); }
#[test]
fn proxy_callable_assign_descriptor_guard_precedes_get_and_recovers() {
    let mut r=Runtime::for_test();r.execute("var keys=0,descs=0,gets=0,h={ownKeys:function(){keys++;return ['x'];},getOwnPropertyDescriptor:function(){descs++;return {};},get:function(){gets++;return 7;}},p=new Proxy({x:1},h),out={};",&mut NoHost).unwrap();
    let e=r.execute("Object.assign(out,p);",&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap violates the target descriptor"),"{e}");assert!(!r.strict);assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(keys!==1||descs!==1||gets||Object.hasOwn(out,'x'))throw 'guard';h.getOwnPropertyDescriptor=null;if(Object.assign(out,p)!==out||out.x!==7||gets!==1||keys!==2)throw 'recovery';",&mut NoHost).unwrap();assert!(!r.strict);assert!(r.transient_registration_is_empty());
}
