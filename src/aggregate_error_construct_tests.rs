//! Original AggregateError constructor-selected prototype and ordering witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn succeeds(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}

#[test]
fn aggregate_error_construct_call_new_subclass_and_alternate_prototypes(){succeeds(r#"
var cause={},item={};for(var e of [AggregateError([item],'x',{cause:cause}),new AggregateError([item],'x',{cause:cause})])if(Object.getPrototypeOf(e)!==AggregateError.prototype||!Error.isError(e)||e.cause!==cause||e.errors[0]!==item)throw 'default';class Child extends AggregateError{}var child=new Child([item],'child',{cause:cause});if(!(child instanceof Child)||!(child instanceof AggregateError)||child.cause!==cause||child.errors[0]!==item||!Error.isError(child))throw 'subclass';
function Alternate(){}for(var proto of [{},function(){}]){Alternate.prototype=proto;var e=Reflect.construct(AggregateError,[[item],'x',{cause:cause}],Alternate);if(Object.getPrototypeOf(e)!==proto||e instanceof AggregateError||!Error.isError(e)||e.errors[0]!==item||e.cause!==cause)throw 'alternate';}var bound=AggregateError.bind(null,[item]);var e=Reflect.construct(bound,['bound',{cause:cause}],Alternate);if(Object.getPrototypeOf(e)!==Alternate.prototype||e.message!=='bound'||e.errors[0]!==item||e.cause!==cause)throw 'bound target';
"#);}

#[test]
fn aggregate_error_construct_prototype_message_cause_iterator_order_and_abrupt(){succeeds(r#"
var trace='',proto={},target=(function(){}).bind(null),source={};Object.defineProperty(target,'prototype',{get:function(){trace+='p';return proto;},configurable:true});source[Symbol.iterator]=function(){trace+='i';return [7].values();};var message={toString:function(){trace+='m';return 'x';}},options={get cause(){trace+='c';return 3;}},e=Reflect.construct(AggregateError,[source,message,options],target);if(trace!=='pmci'||Object.getPrototypeOf(e)!==proto||e.cause!==3||e.errors[0]!==7)throw 'order';
var marker={},caught;trace='';Object.defineProperty(target,'prototype',{get:function(){trace+='p';throw marker;}});try{Reflect.construct(AggregateError,[source,message,options],target);}catch(e){caught=e;}if(caught!==marker||trace!=='p')throw 'prototype abrupt';
"#);}

#[test]
fn aggregate_error_construct_captures_prototype_before_message_changes_it(){succeeds(r#"
function Target(){}var proto=Target.prototype,trace='',message={toString:function(){trace+='m';Target.prototype={changed:true};return 'x';}},e=Reflect.construct(AggregateError,[[1],message,{get cause(){trace+='c';return 2;}}],Target);if(trace!=='mc'||Object.getPrototypeOf(e)!==proto||e.cause!==2)throw 'snapshot';
"#);}

#[test]
fn aggregate_error_construct_own_fields_bypass_inherited_setters_and_keep_metadata(){succeeds(r#"
var calls=0,proto={};for(var key of ['message','cause','errors'])Object.defineProperty(proto,key,{set:function(){calls++;throw 'setter';},configurable:true});function Target(){}Target.prototype=proto;var item={},e=Reflect.construct(AggregateError,[[item],'x',{cause:undefined}],Target);for(var key of ['message','cause','errors']){var d=Object.getOwnPropertyDescriptor(e,key);if(!d||d.enumerable||!d.writable||!d.configurable)throw 'own field';}if(calls||e.errors[0]!==item||!Error.isError(e)||AggregateError.length!==2||AggregateError.name!=='AggregateError')throw 'own setup';
"#);}

#[test]
fn aggregate_error_construct_actual_newtarget_realm_fallback_and_caller_restore(){
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
    let (constructor,target)=r.with_intrinsic_realm(Some(realm),|r|{r.execute("function ForeignTarget(){}ForeignTarget.prototype=1;",&mut NoHost).map_err(Fault::new)?;Ok((r.binding_value(r.global_environment,"AggregateError")?,r.binding_value(r.global_environment,"ForeignTarget")?))}).unwrap();r.define_global("ChildAggregateError",constructor).unwrap();r.define_global("ForeignTarget",target).unwrap();
    r.execute(r#"function LocalTarget(){}LocalTarget.prototype=1;var local=Reflect.construct(ChildAggregateError,[[]],LocalTarget),foreign=Reflect.construct(AggregateError,[[]],ForeignTarget);if(Object.getPrototypeOf(local)!==AggregateError.prototype||Object.getPrototypeOf(foreign)!==ChildAggregateError.prototype||!Error.isError(local)||!Error.isError(foreign))throw 'newTarget realm';var e=new ChildAggregateError([1],'foreign',{cause:3});if(e.cause!==3||e.errors[0]!==1||Object.getPrototypeOf(e)!==ChildAggregateError.prototype||Object.getPrototypeOf([])!==Array.prototype)throw 'caller restore';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}

#[test]
fn aggregate_error_construct_allocation_failure_precedes_message_cause_and_iteration(){
    let mut r=Runtime::for_test();r.execute("var effects=0,source={},message={toString:function(){effects++;return 'x';}},options={get cause(){effects++;return 1;}};source[Symbol.iterator]=function(){effects++;return [].values();};new AggregateError([]);",&mut NoHost).unwrap();let constructor=r.binding_value(r.global_environment,"AggregateError").unwrap();let args=[r.binding_value(r.global_environment,"source").unwrap(),r.binding_value(r.global_environment,"message").unwrap(),r.binding_value(r.global_environment,"options").unwrap()];let limit=r.limits.heap.objects;r.limits.heap.objects=r.objects.len();r.begin_job();let fault=r.construct_value(constructor,&args,&mut NoHost).unwrap_err();assert!(fault.exception.is_none(),"{}",fault.message);assert!(fault.message.contains("Object identity limit"),"{}",fault.message);assert!(r.transient_registration_is_empty());r.limits.heap.objects=limit;r.begin_job();r.execute("if(effects)throw 'early hook';if(new AggregateError([1],'after',{cause:9}).cause!==9)throw 'allocation recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn aggregate_error_construct_native_prototype_refusal_keeps_callbacks_unrun(){
    let mut r=Runtime::for_test();r.define_global("nativePrototype",Value::Host(77)).unwrap();r.execute("var effects=0;function Target(){}Target.prototype=nativePrototype;var message={toString:function(){effects++;return 'x';}};",&mut NoHost).unwrap();let fault=r.execute("Reflect.construct(AggregateError,[[],message,{get cause(){effects++;return 3;}}],Target);",&mut NoHost).unwrap_err();assert!(fault.contains("Native host object class prototypes are not implemented"),"{fault}");assert!(r.transient_registration_is_empty());r.begin_job();r.execute("if(effects||new AggregateError([]).errors.length)throw 'native refusal recovery';",&mut NoHost).unwrap();
}
