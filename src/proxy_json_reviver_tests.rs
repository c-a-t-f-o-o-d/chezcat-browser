//! Original Proxy traversal and definition witnesses for JSON revivers.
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
fn proxy_json_reviver_raw_symbol_postorder_holder_and_context() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),t={x:1},seen=[],own=0,reads=0;t[raw]=2;Object.defineProperty(t,s,{enumerable:true,get:function(){throw 'Symbol value';}});var h={ownKeys:function(target){own++;if(this!==h||target!==t)throw 'own receiver';return ['x',s,raw];},get:function(target,key,receiver){reads++;if(receiver!==p)throw 'Get receiver';return Reflect.get(target,key,receiver);}},p=new Proxy(t,h),out=JSON.parse('{"first":0,"branch":null}',function(key,value,context){seen.push(key);if(key==='first')this.branch=p;if(this===p){if(Object.hasOwn(context,'source'))throw 'invented source';return value+10;}if(key==='branch'&&(value!==p||t.x!==11||t[raw]!==12))throw 'parent before children';return value;});if(out.branch!==p||own!==1||reads!==2||seen.length!==5||seen[0]!=='first'||seen[1]!=='x'||seen[2]!==raw||seen[3]!=='branch'||seen[4]!=='')throw 'postorder';
"#); }
#[test]
fn proxy_json_reviver_live_enumerable_filter_then_fixed_get_snapshot() { check(r#"
var queries=0,visited='',t={a:1,b:2,c:3,d:4},h={ownKeys:function(){return ['a','b','c','d'];},get getOwnPropertyDescriptor(){queries++;if(queries===1){delete t.b;Object.defineProperty(t,'c',{enumerable:false});}return null;}},p=new Proxy(t,h);JSON.parse('{"first":0,"branch":null}',function(key,value){if(key==='first')this.branch=p;if(this===p){visited+=key;if(key==='a'){if(queries!==4)throw 'early Get';t.d=7;t.later=9;Object.defineProperty(t,'d',{enumerable:false});}return value+1;}return value;});if(visited!=='ad'||t.a!==2||t.d!==8||t.later!==9||queries!==4)throw 'live filtered snapshot';
"#); }
#[test]
fn proxy_json_reviver_undefined_deletes_and_ignores_false_delete() { check(r#"
var deletes=0,t={drop:1,keep:2};Object.defineProperty(t,'locked',{value:3,enumerable:true});var h={ownKeys:function(){return ['drop','locked','keep'];},deleteProperty:function(target,key){deletes++;if(this!==h||target!==t)throw 'delete inputs';return Reflect.deleteProperty(target,key);}},p=new Proxy(t,h);var out=JSON.parse('{"first":0,"branch":null}',function(key,value){if(key==='first')this.branch=p;if(this===p){if(key==='drop'||key==='locked')return undefined;return value+2;}return value;});if(out.branch!==p||Object.hasOwn(t,'drop')||t.locked!==3||t.keep!==4||deletes!==2)throw 'delete semantics';
"#); }
#[test]
fn proxy_json_reviver_ignores_false_definitions_on_live_protected_closed_target() { check(r#"
var defs=0,visited='',t={gone:2};Object.defineProperty(t,'locked',{value:1,writable:true,enumerable:true});Object.preventExtensions(t);var h={ownKeys:function(){return ['locked','gone'];},get defineProperty(){defs++;return null;}},p=new Proxy(t,h);var out=JSON.parse('{"first":0,"branch":null}',function(key,value){if(key==='first')this.branch=p;if(this===p){visited+=key;if(key==='locked')delete t.gone;return 9;}return value;});if(out.branch!==p||t.locked!==1||Object.hasOwn(t,'gone')||visited!=='lockedgone'||defs!==2||Object.isExtensible(t))throw 'false definition ignored';
"#); }
#[test]
fn proxy_json_reviver_later_abrupt_keeps_prior_commits_and_marker_identity() { check(r#"
var marker={},t={a:1,b:2},p=new Proxy(t,{ownKeys:function(){return ['a','b'];}}),caught,out='unpublished';try{out=JSON.parse('{"first":0,"branch":null}',function(key,value){if(key==='first')this.branch=p;if(this===p){if(key==='a')return 7;t.effect=11;throw marker;}return value;});}catch(e){caught=e;}if(caught!==marker||out!=='unpublished'||t.a!==7||t.b!==2||t.effect!==11)throw 'partial reviver effects';
"#); }
#[test]
fn proxy_json_reviver_define_guard_and_fresh_root_recovery() {
    let mut r=Runtime::for_test();r.execute("var own=0,defs=0,t={a:1},h={ownKeys:function(){own++;return ['a'];},defineProperty:function(){defs++;throw 'unexpected';}},p=new Proxy(t,h);function revive(key,value){if(key==='first')this.branch=p;return value;}",&mut NoHost).unwrap();
    let e=r.execute("JSON.parse('{\"first\":0,\"branch\":null}',revive);",&mut NoHost).unwrap_err();assert!(e.contains("Proxy defineProperty trap is not implemented"),"{e}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(own!==1||defs||t.a!==1)throw 'guard effects';delete h.defineProperty;var out=JSON.parse('{\"first\":0,\"branch\":null}',revive);if(out.branch!==p||own!==2||t.a!==1)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
