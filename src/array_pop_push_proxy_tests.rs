//! Original ordinary-Proxy pop/push ordering, partial mutation and recovery witnesses.
use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}
fn check(source: &str) {
    let mut runtime = Runtime::for_test();
    let strict = runtime.strict;
    runtime.execute(source, &mut NoHost).unwrap();
    assert_eq!(runtime.strict, strict);
    assert!(runtime.transient_registration_is_empty());
}

#[test]
fn array_pop_push_proxy_exact_get_delete_set_order_and_receivers() {
    check(r#"
var order=[],raw={},symbol=Symbol('tail'),target={0:'head',length:{valueOf:function(){order.push('N');return 1.9;}}};
var handler={get:function(t,k,receiver){if(this!==handler||receiver!==p)throw 'Get receiver';order.push('G'+k);return t[k];},has:function(){throw 'Has';},set:function(t,k,v,receiver){if(this!==handler||receiver!==p)throw 'Set receiver';order.push('S'+k);t[k]=v;return true;},deleteProperty:function(t,k){if(this!==handler)throw 'Delete receiver';order.push('D'+k);return delete t[k];}};
var p=new Proxy(target,handler);
if(Array.prototype.push.call(p,raw,symbol)!==3||target[1]!==raw||target[2]!==symbol||target.length!==3||order.join(',')!=='Glength,N,S1,S2,Slength')throw 'push order';
order=[];if(Array.prototype.pop.call(p)!==symbol||target.length!==2||Object.hasOwn(target,'2')||order.join(',')!=='Glength,G2,D2,Slength')throw 'pop order';
if(Array.prototype.pop.name!=='pop'||Array.prototype.pop.length!==0||Array.prototype.push.name!=='push'||Array.prototype.push.length!==1)throw 'metadata';
"#);
}

#[test]
fn array_pop_push_proxy_empty_holes_inheritance_and_captured_length() {
    check(r#"
var writes=0,reads=0,target={length:0},p=new Proxy(target,{get:function(t,k){if(k!=='length')throw 'unexpected index';reads++;return t[k];},set:function(t,k,v){if(k!=='length'||v!==0)throw 'empty Set';writes++;t[k]=v;return true;}});
if(Array.prototype.pop.call(p)!==undefined||Array.prototype.push.call(p)!==0||reads!==2||writes!==2)throw 'empty Set required';
var raw='\ud800',proto={1:raw};target=Object.create(proto);target.length=2;p=new Proxy(target,{});
if(Array.prototype.pop.call(p)!==raw||target.length!==1||Object.hasOwn(target,'1')||proto[1]!==raw||Array.prototype.pop.call(p)!==undefined||target.length!==0)throw 'inherited/hole';
var lengthReads=0,coercions=0;target={0:'old'};p=new Proxy(target,{get:function(t,k){if(k==='length'){lengthReads++;return {valueOf:function(){coercions++;target.length=99;return 1;}};}return t[k];}});
if(Array.prototype.push.call(p,'next')!==2||target[1]!=='next'||target.length!==2||lengthReads!==1||coercions!==1)throw 'captured push length';
target={0:'first',1:'tail',length:2};p=new Proxy(target,{get:function(t,k){var value=t[k];if(k==='1'){t.length=99;t[0]='live';}return value;}});
if(Array.prototype.pop.call(p)!=='tail'||target.length!==1||target[0]!=='live'||Object.hasOwn(target,'1'))throw 'captured pop length';
"#);
}

#[test]
fn array_pop_push_proxy_refusals_preserve_partial_mutations() {
    check(r#"
for(var failed of ['D0','Slength']){var target={0:'tail',length:1},order=[],p=new Proxy(target,{deleteProperty:function(t,k){order.push('D'+k);if('D'+k===failed)return false;return delete t[k];},set:function(t,k,v){order.push('S'+k);if('S'+k===failed)return false;t[k]=v;return true;}}),caught=undefined;
try{Array.prototype.pop.call(p);}catch(e){caught=e;}
if(!(caught instanceof TypeError)||target.length!==1||(failed==='D0'?(order.join(',')!=='D0'||!Object.hasOwn(target,'0')):(order.join(',')!=='D0,Slength'||Object.hasOwn(target,'0'))))throw 'pop refusal';}
for(var failed of ['S1','Slength']){var target={length:0},order=[],p=new Proxy(target,{set:function(t,k,v){order.push('S'+k);if('S'+k===failed)return false;t[k]=v;return true;}}),caught=undefined;
try{Array.prototype.push.call(p,'first','second');}catch(e){caught=e;}
if(!(caught instanceof TypeError)||target[0]!=='first'||target.length!==0||(failed==='S1'?(order.join(',')!=='S0,S1'||Object.hasOwn(target,'1')):(order.join(',')!=='S0,S1,Slength'||target[1]!=='second')))throw 'push refusal';}
var locked={length:0};Object.preventExtensions(locked);var caught=undefined;try{Array.prototype.push.call(new Proxy(locked,{}),'x');}catch(e){caught=e;}if(!(caught instanceof TypeError)||locked.length!==0||Object.hasOwn(locked,'0'))throw 'nonextensible';
"#);
}

#[test]
fn array_pop_push_proxy_abrupt_identity_and_revocation_stop_later_effects() {
    check(r#"
var marker={};for(var method of ['pop','push']){var target={0:'tail',length:1},seen=[],p=new Proxy(target,{get:function(t,k){seen.push('G'+k);if(k==='length')throw marker;return t[k];},set:function(){throw 'later Set';},deleteProperty:function(){throw 'later Delete';}}),caught=undefined;
try{Array.prototype[method].call(p,'new');}catch(e){caught=e;}if(caught!==marker||seen.join(',')!=='Glength'||target.length!==1)throw 'length abrupt';
var rev=Proxy.revocable(target,{get:function(t,k){if(k==='length')rev.revoke();return t[k];}});caught=undefined;
try{Array.prototype[method].call(rev.proxy,'new');}catch(e){caught=e;}if(!(caught instanceof TypeError)||target[0]!=='tail'||target.length!==1||Object.hasOwn(target,'1'))throw 'revocation';}
var target={0:'tail',length:1},p=new Proxy(target,{deleteProperty:function(t,k){delete t[k];return true;},set:function(){target.kept=7;throw marker;}}),caught=undefined;
try{Array.prototype.pop.call(p);}catch(e){caught=e;}if(caught!==marker||target.kept!==7||Object.hasOwn(target,'0')||target.length!==1)throw 'abrupt partial Delete';
"#);
}

#[test]
fn array_pop_push_proxy_same_source_reentry_keeps_captured_coordinates() {
    check(r#"
var raw={},target={0:raw,length:1},busy=false,inner,p=new Proxy(target,{get:function(t,k){var saved=t[k];if(k==='0'&&!busy){busy=true;inner=Array.prototype.pop.call(p);busy=false;}return saved;}});
if(Array.prototype.pop.call(p)!==raw||inner!==raw||target.length!==0||Object.hasOwn(target,'0'))throw 'pop reentry';
target={length:0};busy=false;p=new Proxy(target,{set:function(t,k,v){if(k==='0'&&!busy){busy=true;inner=Array.prototype.push.call(p,'inner');busy=false;}t[k]=v;return true;}});
if(Array.prototype.push.call(p,'outer','tail')!==2||inner!==1||target[0]!=='outer'||target[1]!=='tail'||target.length!==2)throw 'push reentry';
"#);
}

#[test]
fn array_pop_push_proxy_capacity_fatal_roots_and_fresh_jobs() {
    for method in ["pop", "push"] {
        let mut r=Runtime::for_test();
        r.execute("var target={0:'head',1:'tail',length:2},calls=0,bad=true,published,p=new Proxy(target,{get:function(t,k,receiver){if(k==='1'&&bad){calls++;published=receiver;t.kept=9;while(true){}}return t[k];},set:function(t,k,v,receiver){if(k==='2'&&bad){calls++;published=receiver;t[k]=v;t.kept=9;while(true){}}t[k]=v;return true;}});",&mut NoHost).unwrap();
        let source=format!("Array.prototype.{method}.call(p,'new');");
        let length=r.limits.heap.array_length;r.limits.heap.array_length=1;r.begin_job();
        let error=r.execute(&source,&mut NoHost).unwrap_err();assert!(error.contains("Array-like length limit"),"{error}");assert!(r.transient_registration_is_empty());
        r.limits.heap.array_length=length;r.begin_job();r.execute("if(calls||published!==undefined)throw 'guard';",&mut NoHost).unwrap();
        let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let error=r.execute(&source,&mut NoHost).unwrap_err();assert!(error.contains("2048"),"{error}");assert!(r.transient_registration_is_empty());
        r.limits.steps=steps;r.begin_job();r.execute("if(calls!==1||published!==p||target.kept!==9||target.length!==2)throw 'fatal publication';bad=false;var answer,tail=0;",&mut NoHost).unwrap();
        r.execute(&format!("Promise.resolve().then(function(){{answer=Array.prototype.{method}.call(p,'fresh');}});Promise.resolve().then(function(){{tail++;}});"),&mut NoHost).unwrap();
        assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();
        r.execute(if method=="pop" {"if(answer!=='tail'||target.length!==1||Object.hasOwn(target,'1')||tail!==1)throw 'fresh pop';"} else {"if(answer!==3||target.length!==3||target[2]!=='fresh'||tail!==1)throw 'fresh push';"},&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    }
}

#[test]
fn array_pop_push_proxy_callee_errors_caller_traps_and_restore() {
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
    for (name,key) in [("ChildPop","pop"),("ChildPush","push")] {
        let method=r.with_intrinsic_realm(Some(realm),|r|{let a=r.binding_value(r.global_environment,"Array")?;let p=r.read_property(&a,"prototype",&mut NoHost)?;r.read_property(&p,key,&mut NoHost)}).unwrap();r.define_global(name,method).unwrap();
    }
    let error=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"TypeError")).unwrap();r.define_global("ChildTypeError",error).unwrap();
    r.execute(r#"
for(var method of [ChildPop,ChildPush]){var target=method===ChildPop?{0:'tail',length:1}:{length:0},refuse=true,handler={get:function(t,k,receiver){if(this!==handler||receiver!==p||Object.getPrototypeOf([])!==Array.prototype)throw 'caller Get';return t[k];},set:function(t,k,v,receiver){if(this!==handler||receiver!==p||Object.getPrototypeOf([])!==Array.prototype)throw 'caller Set';if(refuse)return false;t[k]=v;return true;},deleteProperty:function(t,k){if(this!==handler||Object.getPrototypeOf([])!==Array.prototype)throw 'caller Delete';if(refuse)return false;return delete t[k];}},p=new Proxy(target,handler),caught=undefined;
try{method.call(p,'new');}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'callee TypeError';
refuse=false;var answer=method.call(p,'new');if(answer!==(method===ChildPop?'tail':1)||Object.getPrototypeOf([])!==Array.prototype)throw 'restore';}
"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert!(r.transient_registration_is_empty());
}
