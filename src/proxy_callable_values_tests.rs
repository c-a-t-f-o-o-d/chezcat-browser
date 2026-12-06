//! Original callable ownKeys witnesses for Object.values and Object.entries.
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
fn proxy_callable_values_exact_order_raw_keys_identity_and_original_receiver() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),marker={},reads=0,target={z:3},handler={ownKeys:function(t){if(t!==target||this!==handler)throw 'trap receiver';return [s,raw,'accessor','z'];},get:function(t,k,r){if(r!==p)throw 'get receiver';return Reflect.get(t,k,r);}},p=new Proxy(target,handler);target[raw]=marker;target[s]=9;Object.defineProperty(target,'accessor',{configurable:true,enumerable:true,get:function(){if(this!==p)throw 'accessor receiver';reads++;return 17;}});
var v=Object.values(p),e=Object.entries(p);if(v.length!==3||v[0]!==marker||v[1]!==17||v[2]!==3||e.length!==3||e[0][0]!==raw||e[0][1]!==marker||e[1][0]!=='accessor'||e[2][0]!=='z'||reads!==2)throw 'values order';
"#); }
#[test]
fn proxy_callable_values_live_getters_change_later_snapshot_descriptors() { check(r#"
for(var query of [Object.values,Object.entries]){
var log='',target={a:1,b:2},handler={get ownKeys(){log+='o';return function(){log+='k';return ['c','b','a','virtual'];};},get getOwnPropertyDescriptor(){log+='d';return null;},get:function(t,k,r){log+='g';return Reflect.get(t,k,r);}},p=new Proxy(target,handler);
Object.defineProperty(target,'c',{enumerable:true,configurable:true,get:function(){Object.defineProperty(target,'b',{enumerable:false});delete target.a;target.virtual=4;target.later=5;return 3;}});
var out=query(p);if(out.length!==2||log!=='okdgdddg'||target.later!==5)throw 'live sequence';if(query===Object.values){if(out[0]!==3||out[1]!==4)throw 'live values';}else if(out[0][0]!=='c'||out[0][1]!==3||out[1][0]!=='virtual'||out[1][1]!==4)throw 'live entries';
}
"#); }
#[test]
fn proxy_callable_values_validate_filtered_symbols_before_descriptor_or_get() { check(r#"
var s=Symbol(),list,descs=0,gets=0,target={},handler={ownKeys:function(){return list;},get getOwnPropertyDescriptor(){descs++;return null;},get:function(){gets++;throw 'value';}},p=new Proxy(target,handler);Object.defineProperty(target,s,{value:1});
for(var query of [Object.values,Object.entries]){for(var invalid of [[s,s],[false],['missing']]){list=invalid;var caught;try{query(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'validation';}list=[s];if(query(p).length)throw 'Symbol-only';}if(descs||gets)throw 'early callback';
"#); }
#[test]
fn proxy_callable_values_later_get_abrupt_identity_preserves_effects_without_result() { check(r#"
for(var query of [Object.values,Object.entries]){var marker={},target={a:1,b:2},gets=0,p=new Proxy(target,{ownKeys:function(){return ['b','a'];},get:function(t,k){gets++;t.effect=marker;if(k==='a')throw marker;return t[k];}}),out='old',caught;try{out=query(p);}catch(e){caught=e;}if(caught!==marker||target.effect!==marker||gets!==2||out!=='old')throw 'later abrupt';}
"#); }
#[test]
fn proxy_callable_values_outer_and_pair_results_ignore_inherited_setters() { check(r#"
var sets=0,marker={},p=new Proxy({x:marker},{ownKeys:function(){return ['x'];}}),v,e;
Object.defineProperty(Array.prototype,'0',{configurable:true,set:function(){sets++;throw 'zero';}});Object.defineProperty(Array.prototype,'1',{configurable:true,set:function(){sets++;throw 'one';}});
try{v=Object.values(p);e=Object.entries(p);if(v[0]!==marker||e[0][0]!=='x'||e[0][1]!==marker||sets||!Object.hasOwn(v,'0')||!Object.hasOwn(e,'0')||!Object.hasOwn(e[0],'0')||!Object.hasOwn(e[0],'1'))throw 'own results';}finally{delete Array.prototype[0];delete Array.prototype[1];}
"#); }
#[test]
fn proxy_callable_values_descriptor_guard_precedes_get_and_recovers() {
    let mut r=Runtime::for_test();r.execute("var keys=0,descs=0,gets=0,h={ownKeys:function(){keys++;return ['x'];},getOwnPropertyDescriptor:function(){descs++;return {};},get:function(){gets++;return 7;}},p=new Proxy({x:1},h);",&mut NoHost).unwrap();
    for source in ["Object.values(p);","Object.entries(p);"] {r.begin_job();let e=r.execute(source,&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap violates the target descriptor"),"{e}");assert!(r.transient_registration_is_empty());}
    r.begin_job();r.execute("if(keys!==2||descs!==2||gets)throw 'guard';h.getOwnPropertyDescriptor=null;if(Object.values(p)[0]!==7||Object.entries(p)[0][1]!==7||keys!==4||gets!==2)throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
