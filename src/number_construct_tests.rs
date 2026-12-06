//! Original Number construction, conversion order and native-slot witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}
fn succeeds(source: &str) {
    let mut runtime=Runtime::for_test();
    runtime.execute(source,&mut NoHost).unwrap();
    assert!(runtime.transient_registration_is_empty());
}
#[test]
fn number_construct_derived_custom_and_bound_targets_keep_real_number_data() {
    succeeds(r#"
class Derived extends Number{}var d=new Derived('17');
if(Object.getPrototypeOf(d)!==Derived.prototype||!(d instanceof Derived)||!(d instanceof Number)||d.valueOf()!==17)throw 'derived brand';
class Explicit extends Number{constructor(v){super(v);this.extra=19;}}var explicit=new Explicit(18);
if(Object.getPrototypeOf(explicit)!==Explicit.prototype||explicit.valueOf()!==18||explicit.extra!==19)throw 'explicit super';
function Other(){}Other.prototype={label:'custom'};var n=Reflect.construct(Number,['23'],Other);
if(Object.getPrototypeOf(n)!==Other.prototype||Number.prototype.valueOf.call(n)!==23||Object.prototype.toString.call(n)!=='[object Number]'||Object.getOwnPropertyNames(n).length)throw 'custom brand';
n.extra=31;Object.setPrototypeOf(n,null);if(n.extra!==31||Number.prototype.valueOf.call(n)!==23)throw 'stable slot';
var Bound=Number.bind(null,'37'),b=Reflect.construct(Bound,[],Other);
if(Object.getPrototypeOf(b)!==Other.prototype||Number.prototype.valueOf.call(b)!==37||new Bound().valueOf()!==37)throw 'bound target';
var Target=Other.bind(null),t=Reflect.construct(Number,[41],Target);
if(Object.getPrototypeOf(t)!==Number.prototype||t.valueOf()!==41)throw 'bound newTarget fallback';
"#);
}
#[test]
fn number_construct_conversion_precedes_prototype_and_preserves_abrupt_effects() {
    succeeds(r#"
var log='',marker={},p={},N=(function(){}).bind(null),arg={valueOf:function(){log+='v';return {};},toString:function(){log+='s';return '43';}};
Object.defineProperty(N,'prototype',{configurable:true,get:function(){log+='p';return p;}});
var n=Reflect.construct(Number,[arg],N);if(log!=='vsp'||Object.getPrototypeOf(n)!==p||Number.prototype.valueOf.call(n)!==43)throw 'conversion order';
log='';arg.valueOf=function(){log+='v';throw marker;};var caught;try{Reflect.construct(Number,[arg],N);}catch(e){caught=e;}if(caught!==marker||log!=='v')throw 'conversion abrupt';
log='';caught=undefined;try{Reflect.construct(Number,[Symbol('x')],N);}catch(e){caught=e;}if(!(caught instanceof TypeError)||log!=='')throw 'symbol before prototype';
arg.valueOf=function(){log+='v';p.changed=1;return 47;};Object.defineProperty(N,'prototype',{get:function(){log+='p';throw marker;}});
try{Reflect.construct(Number,[arg],N);}catch(e){caught=e;}if(caught!==marker||log!=='vp'||p.changed!==1)throw 'prototype abrupt preserves conversion';
"#);
}
#[test]
fn number_construct_reentrant_prototype_choice_and_numeric_edge_values() {
    succeeds(r#"
function N(){}var p={};var input={valueOf:function(){N.prototype=p;return BigInt('9007199254740993');}};
var n=Reflect.construct(Number,[input],N);if(Object.getPrototypeOf(n)!==p||Number.prototype.valueOf.call(n)!==9007199254740992)throw 'numeric conversion and later prototype';
if(Number()!==0||1/Number()!==Infinity||1/new Number().valueOf()!==Infinity||!Number.isNaN(new Number(undefined).valueOf()))throw 'missing versus undefined';
for(var x of [-0,NaN,Infinity,-Infinity,1.5]){var w=Reflect.construct(Number,[x],N);if(!Object.is(Number.prototype.valueOf.call(w),x))throw 'numeric payload';}
if(Number(BigInt('7'))!==7||new Number(BigInt('7')).valueOf()!==7||Number(Object(BigInt('9')))!==9)throw 'BigInt conversion';
"#);
}
#[test]
fn number_construct_fallback_uses_actual_new_target_realm_and_restores_callee() {
    let mut runtime=Runtime::for_capacity_test();let realm=runtime.allocate_intrinsic_realm().unwrap();
    let (number,target,error)=runtime.with_intrinsic_realm(Some(realm),|r| {
        r.execute("function Target(){}Target.prototype=17;",&mut NoHost).map_err(Fault::new)?;
        Ok((r.binding_value(r.global_environment,"Number")?,r.binding_value(r.global_environment,"Target")?,r.binding_value(r.global_environment,"TypeError")?))
    }).unwrap();
    runtime.define_global("ChildNumber",number).unwrap();runtime.define_global("ChildTarget",target).unwrap();runtime.define_global("ChildTypeError",error).unwrap();
    runtime.execute(r#"
var a=Reflect.construct(Number,[53],ChildTarget),b=Reflect.construct(ChildNumber,[59],ChildTarget);
if(Object.getPrototypeOf(a)!==ChildNumber.prototype||Object.getPrototypeOf(b)!==ChildNumber.prototype||ChildNumber.prototype.valueOf.call(a)!==53||b.valueOf()!==59)throw 'newTarget realm';
function Local(){}Local.prototype=null;var c=Reflect.construct(ChildNumber,[61],Local);
if(Object.getPrototypeOf(c)!==Number.prototype||c.valueOf()!==61)throw 'local fallback';
var caught;try{Reflect.construct(ChildNumber,[Symbol('bad')],Local);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||caught instanceof TypeError)throw 'callee error realm';
if(Object.getPrototypeOf(new Number(67))!==Number.prototype||Object.getPrototypeOf(new ChildNumber(71))!==ChildNumber.prototype)throw 'realm restoration';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}
#[test]
fn number_construct_preserves_noncoercing_predicates_and_global_conversion() {
    succeeds(r#"
var hits=0,v={valueOf:function(){hits++;return '3';}};
for(var x of [v,new Number(3),BigInt('3'),Symbol('x'),'3',undefined,null,true]){
 if(Number.isFinite(x)||Number.isInteger(x)||Number.isSafeInteger(x)||Number.isNaN(x))throw 'noncoercing predicates';
}if(hits)throw 'unexpected hooks';
if(!isFinite(v)||isNaN(v)||hits!==2)throw 'global conversion';
if(!Number.isSafeInteger(9007199254740991)||Number.isSafeInteger(9007199254740992)||!Number.isInteger(-0)||!Number.isNaN(NaN)||Number.isFinite(Infinity))throw 'number edges';
for(var f of [isFinite,isNaN]){var caught=false;try{f(Symbol('x'));}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'global symbol';caught=false;try{f(BigInt('3'));}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'global BigInt';}
"#);
}
#[test]
fn number_construct_resource_refusal_restores_roots_and_fresh_job_recovers() {
    let mut runtime=Runtime::for_test();runtime.execute("function Target(){}",&mut NoHost).unwrap();
    let number=runtime.binding_value(runtime.global_environment,"Number").unwrap();
    let Value::Function(target)=runtime.binding_value(runtime.global_environment,"Target").unwrap() else {panic!("constructor")};
    let limit=runtime.limits.heap.objects;runtime.limits.heap.objects=runtime.objects.len();
    let error=runtime.construct_value_with_target(number.clone(),&[Value::Number(73.0)],Some(target),&mut NoHost).unwrap_err();
    assert!(error.message.contains("Object identity limit"),"{}",error.message);assert!(runtime.transient_registration_is_empty());
    runtime.limits.heap.objects=limit;
    let retained=runtime.limits.heap.retained_values;assert!(runtime.value_bytes>0);
    runtime.limits.heap.retained_values=runtime.value_bytes-1;
    let error=runtime.construct_value_with_target(number.clone(),&[Value::Number(73.0)],Some(target),&mut NoHost).unwrap_err();
    assert!(error.message.contains("Retained value limit"),"{}",error.message);assert!(runtime.transient_registration_is_empty());
    runtime.limits.heap.retained_values=retained;runtime.begin_job();
    let value=runtime.construct_value_with_target(number,&[Value::Number(73.0)],Some(target),&mut NoHost).unwrap();
    assert!(matches!(runtime.wrapped_data(&value),Some(primitive_wrappers::Data::Number(v)) if *v==73.0));
    assert!(runtime.transient_registration_is_empty());
}

#[test]
fn number_construct_intermediate_bound_substitution_and_distinct_target_observation() {
    succeeds(r#"
var inner=Number.bind(null,7),outer=inner.bind(null);
Object.defineProperty(inner,'prototype',{get:function(){throw 'intermediate prototype must not run';}});
var n=Reflect.construct(outer,[],inner);if(Object.getPrototypeOf(n)!==Number.prototype||n.valueOf()!==7)throw 'intermediate Number substitution';
var hits=0,p={},Other=(function(){}).bind(null);
Object.defineProperty(Other,'prototype',{get:function(){hits++;return p;}});
var distinct=Reflect.construct(outer,[],Other);if(hits!==1||Object.getPrototypeOf(distinct)!==p||Number.prototype.valueOf.call(distinct)!==7)throw 'distinct target observed';
function Base(a,b,c){this.args=[a,b,c];this.target=new.target;}
var first=Base.bind(null,11),second=first.bind(null,13);
Object.defineProperty(first,'prototype',{get:function(){throw 'intermediate script prototype must not run';}});
var s=Reflect.construct(second,[17],first);if(Object.getPrototypeOf(s)!==Base.prototype||s.target!==Base||s.args.join(',')!=='11,13,17')throw 'script substitution and argument order';
"#);
}
