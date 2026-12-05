//! Original genuine ErrorData branding, realm and no-user-code witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn succeeds(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}

#[test]
fn error_is_error_metadata_nonconstructor_and_this_independence(){succeeds(r#"
var f=Error.isError,d=Object.getOwnPropertyDescriptor(Error,'isError');if(f.name!=='isError'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';
var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';var genuine=new Error('x'),unused={get value(){throw 'unused';}};
for(var receiver of [null,undefined,{},1,Error])if(!f.call(receiver,genuine,unused)||f.call(receiver,{},unused))throw 'this independence/extra args';if(f()!==false)throw 'missing argument';
"#);}

#[test]
fn error_is_error_all_constructors_and_caught_semantic_faults(){succeeds(r#"
for(var C of [Error,EvalError,RangeError,ReferenceError,SyntaxError,TypeError,URIError]){if(!Error.isError(new C('x'))||!Error.isError(C('x'))||Error.isError(C.prototype))throw 'native error brand';}
if(!Error.isError(new AggregateError([1,2],'many'))||!Error.isError(AggregateError([]))||Error.isError(AggregateError.prototype))throw 'aggregate';
var caught;try{null.x;}catch(e){caught=e;}if(!Error.isError(caught))throw 'runtime type fault';caught=undefined;try{missingErrorBrandName;}catch(e){caught=e;}if(!Error.isError(caught))throw 'reference fault';caught=undefined;try{decodeURIComponent('%');}catch(e){caught=e;}if(!Error.isError(caught))throw 'URI fault';
"#);}

#[test]
fn error_is_error_primitives_prototypes_and_forged_objects_are_false(){succeeds(r#"
for(var value of [null,undefined,false,0,NaN,Infinity,'Error: x',Symbol('Error'),BigInt(1),{},[],function(){},new Number(1),new String('x'),new Date(0),/x/,new Map(),new Set(),Error.prototype,TypeError.prototype,Object.create(Error.prototype),Object.create(new Error()),{name:'Error',message:'x',[Symbol.toStringTag]:'Error'}])if(Error.isError(value)!==false)throw 'false brand';
"#);}

#[test]
fn error_is_error_ignores_properties_conversion_and_changed_prototypes(){succeeds(r#"
var calls=0,genuine=new Error(),fake={},fail=function(){calls++;throw 'hook';};
for(var object of [genuine,fake]){for(var key of ['name','message','constructor','toString','valueOf',Symbol.toStringTag,Symbol.toPrimitive])Object.defineProperty(object,key,{get:fail,configurable:true});}
Object.setPrototypeOf(genuine,null);Object.setPrototypeOf(fake,Error.prototype);if(!Error.isError(genuine)||Error.isError(fake)||calls)throw 'no hooks/prototype inference';Object.freeze(genuine);Object.freeze(fake);if(!Error.isError(genuine)||Error.isError(fake)||calls)throw 'frozen no hooks';
"#);}

#[test]
fn error_is_error_ordinary_proxy_wrappers_and_revoked_proxies_do_not_infer_brand(){succeeds(r#"
var traps=0,h={get:function(){traps++;throw 'get';},getPrototypeOf:function(){traps++;throw 'prototype';},has:function(){traps++;throw 'has';},ownKeys:function(){traps++;throw 'keys';},getOwnPropertyDescriptor:function(){traps++;throw 'descriptor';}},genuine=new Error(),wrapped=new Proxy(Object.create(Error.prototype),h),fake=new Proxy({},h),revoked=Proxy.revocable({},h);revoked.revoke();
if(Error.isError(wrapped)||Error.isError(fake)||Error.isError(revoked.proxy)||traps||!Error.isError(genuine))throw 'proxy private brand';
"#);}

#[test]
fn error_is_error_subclass_newtarget_and_aggregate_cause_order_remain_genuine(){succeeds(r#"
class Child extends Error{}var error=new Child('child');if(!Error.isError(error)||!(error instanceof Child))throw 'subclass';
function Alternate(){}Alternate.prototype={};var other=Reflect.construct(Error,['alternate'],Alternate);if(!Error.isError(other)||Object.getPrototypeOf(other)!==Alternate.prototype||other instanceof Error)throw 'newTarget brand';
var log='',cause={},message={toString:function(){log+='m';return 'message';}},options=Object.create({get cause(){log+='c';return cause;}}),made=new AggregateError([],message,options);if(log!=='mc'||!Error.isError(made)||made.cause!==cause||Object.getOwnPropertyDescriptor(made,'cause').enumerable)throw 'cause order';
var marker={},caught;try{new AggregateError([],'x',{get cause(){throw marker;}});}catch(e){caught=e;}if(caught!==marker||Error.isError(marker))throw 'cause throw identity';
"#);}

#[test]
fn error_is_error_actual_intrinsic_realms_share_brand_without_prototype_inference(){
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
    let values=r.with_intrinsic_realm(Some(realm),|r|["Error","TypeError","AggregateError","Function"].iter().map(|name|r.binding_value(r.global_environment,name).map(|v|(*name,v))).collect::<Result<Vec<_>,_>>()).unwrap();
    for(name,value)in values{r.define_global(&format!("Child{name}"),value).unwrap();}
    r.execute(r#"
var main=Error.isError,child=ChildError.isError;if(main===child||Object.getPrototypeOf(child)!==ChildFunction.prototype)throw 'owner method identity';
var foreign=new ChildTypeError('foreign'),local=new Error('local'),aggregate=new ChildAggregateError([]);if(foreign instanceof Error||local instanceof ChildError)throw 'independent prototypes';if(!main(foreign)||!child(local)||!main(aggregate)||!child(aggregate)||main(ChildError.prototype)||child(Error.prototype))throw 'cross realm brand';
Object.setPrototypeOf(foreign,null);if(!main(foreign)||!child(foreign)||Object.getPrototypeOf([])!==Array.prototype)throw 'brand/caller restoration';
"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}

#[test]
fn error_is_error_native_handles_are_false_without_host_access_and_invalid_handles_refuse(){
    let mut r=Runtime::for_test();r.define_global("nativeErrorLookalike",Value::Host(77)).unwrap();r.execute("if(Error.isError(nativeErrorLookalike))throw 'native host is not an Error slot';",&mut NoHost).unwrap();
    let error=r.builtin(Builtin::ErrorIsError,&[Value::Object(usize::MAX)],&mut NoHost).unwrap_err();assert!(error.message.contains("Invalid object handle"));assert!(r.transient_registration_is_empty());
}
