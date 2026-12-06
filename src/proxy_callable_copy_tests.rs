//! Original callable ownKeys witnesses for object spread and rest.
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
fn proxy_callable_copy_spread_mixed_order_raw_symbols_identity_and_data_flags() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),marker={},log='',source={a:3},handler={ownKeys:function(t){if(this!==handler||t!==source)throw 'trap receiver';return [s,raw,'a'];},get:function(t,k,r){if(r!==p)throw 'get receiver';log+=k===s?'s':k===raw?'r':'a';return Reflect.get(t,k,r);}},p=new Proxy(source,handler);source[s]=marker;Object.defineProperty(source,raw,{enumerable:true,configurable:true,get:function(){if(this!==p)throw 'accessor receiver';return s;}});
var out={before:1,...p,after:2},d=Object.getOwnPropertyDescriptor(out,raw);if(log!=='sra'||out[s]!==marker||out[raw]!==s||out.a!==3||out.before!==1||out.after!==2||!d.writable||!d.enumerable||!d.configurable||Object.hasOwn(d,'get'))throw 'spread data';
"#); }
#[test]
fn proxy_callable_copy_rest_exclusions_precede_descriptor_and_value_callbacks() { check(r#"
var raw=String.fromCharCode(0xDFFF),s=Symbol(),kept=Symbol(),keys=0,descs=0,gets=0,source={a:1,b:2};source[raw]=3;source[s]=4;source[kept]=5;var handler={ownKeys:function(){keys++;return [kept,s,'b',raw,'a'];},get getOwnPropertyDescriptor(){descs++;return null;},get:function(t,k,r){gets++;return Reflect.get(t,k,r);}},p=new Proxy(source,handler);
let {a,[raw]:ignoredRaw,[s]:ignoredSymbol,...rest}=p;if(a!==1||ignoredRaw!==3||ignoredSymbol!==4||keys!==1||descs!==2||gets!==5||rest.b!==2||rest[kept]!==5||Reflect.ownKeys(rest).length!==2||Object.hasOwn(rest,'a')||Object.hasOwn(rest,raw)||Object.hasOwn(rest,s))throw 'rest exclusions';
"#); }
#[test]
fn proxy_callable_copy_validates_complete_list_even_for_excluded_keys() { check(r#"
var s=Symbol(),source={a:1},list,descs=0,gets=0,p=new Proxy(source,{ownKeys:function(){return list;},get getOwnPropertyDescriptor(){descs++;return null;},get:function(t,k,r){gets++;return Reflect.get(t,k,r);}});Object.defineProperty(source,s,{value:2});
for(var invalid of [[s,s],['a',false],['a']]){list=invalid;var caught=undefined;try{var copy={...p};}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'spread validation';}if(descs||gets)throw 'early copy callbacks';
list=['a'];var caught=undefined;try{let {[s]:ignored,...rest}=p;}catch(e){caught=e;}if(!(caught instanceof TypeError)||gets!==1||descs)throw 'excluded invariant';
"#); }
#[test]
fn proxy_callable_copy_live_mutation_and_later_abrupt_keep_source_effects() { check(r#"
var marker={},source={a:1,b:2},p=new Proxy(source,{ownKeys:function(){return ['c','b','a','virtual'];}});Object.defineProperty(source,'c',{enumerable:true,configurable:true,get:function(){Object.defineProperty(source,'b',{enumerable:false});delete source.a;source.virtual=4;source.later=5;return 3;}});var out={...p};if(out.c!==3||out.virtual!==4||Object.hasOwn(out,'b')||Object.hasOwn(out,'a')||Object.hasOwn(out,'later'))throw 'live copy';
var target={x:1,y:2},q=new Proxy(target,{ownKeys:function(){return ['y','x'];},get:function(t,k){t.effect=marker;if(k==='x')throw marker;return t[k];}}),result='old',caught;try{result={...q};}catch(e){caught=e;}if(caught!==marker||target.effect!==marker||result!=='old')throw 'unpublished partial result';
"#); }
#[test]
fn proxy_callable_copy_own_writes_ignore_inherited_raw_symbol_and_proto_setters() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),marker={},sets=0,source={x:1};source[raw]=2;source[s]=3;Object.defineProperty(source,'__proto__',{value:marker,enumerable:true,configurable:true});var p=new Proxy(source,{ownKeys:function(){return [s,raw,'__proto__','x'];}});
Object.defineProperty(Object.prototype,raw,{configurable:true,set:function(){sets++;throw 'raw setter';}});Object.defineProperty(Object.prototype,s,{configurable:true,set:function(){sets++;throw 'symbol setter';}});
try{var out={...p};if(out.x!==1||out[raw]!==2||out[s]!==3||out.__proto__!==marker||Object.getPrototypeOf(out)!==Object.prototype||!Object.hasOwn(out,'__proto__')||sets)throw 'own writes';}finally{delete Object.prototype[raw];delete Object.prototype[s];}
"#); }
#[test]
fn proxy_callable_copy_descriptor_guard_and_fresh_job_recovery() {
    let mut r=Runtime::for_test();r.execute("var keys=0,descs=0,gets=0,h={ownKeys:function(){keys++;return ['x'];},getOwnPropertyDescriptor:function(){descs++;return {};},get:function(){gets++;return 7;}},p=new Proxy({x:1},h);",&mut NoHost).unwrap();
    for source in ["var spread={...p};","var {...rest}=p;"]{r.begin_job();let e=r.execute(source,&mut NoHost).unwrap_err();assert!(e.contains("Proxy getOwnPropertyDescriptor trap violates the target descriptor"),"{e}");assert!(r.transient_registration_is_empty());}
    r.begin_job();r.execute("if(keys!==2||descs!==2||gets)throw 'guard';h.getOwnPropertyDescriptor=null;if(({...p}).x!==7||keys!==3||gets!==1)throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
