//! Original ErrorData fallback and explicit string-tag witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn succeeds(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}

#[test]
fn error_data_tag_prototypes_and_genuine_instances(){succeeds(r#"
var tag=Object.prototype.toString;for(var C of [Error,EvalError,RangeError,ReferenceError,SyntaxError,TypeError,URIError,AggregateError]){if(tag.call(C.prototype)!=='[object Object]'||Error.isError(C.prototype))throw 'prototype';var args=C===AggregateError?[[],'x']:['x'];for(var value of [Reflect.construct(C,args),C.apply(null,args)])if(tag.call(value)!=='[object Error]'||!Error.isError(value))throw 'genuine';}
var caught;try{null.x;}catch(e){caught=e;}if(tag.call(caught)!=='[object Error]')throw 'runtime fault';
"#);}

#[test]
fn error_data_tag_does_not_inherit_private_brand_or_read_formatting(){succeeds(r#"
var tag=Object.prototype.toString,e=new Error(),fake=Object.create(e);if(tag.call(fake)!=='[object Object]'||tag.call(Object.create(Error.prototype))!=='[object Object]')throw 'inherited brand';
for(var value of [e,fake,Error.prototype])for(var key of ['name','message','constructor'])Object.defineProperty(value,key,{get:function(){throw 'formatting hook';},configurable:true});if(tag.call(e)!=='[object Error]'||tag.call(fake)!=='[object Object]'||tag.call(Error.prototype)!=='[object Object]')throw 'format properties';Object.setPrototypeOf(e,null);if(tag.call(e)!=='[object Error]')throw 'null prototype';
"#);}

#[test]
fn error_data_tag_string_overrides_and_nonstring_fallback(){succeeds(r#"
var tag=Object.prototype.toString,values=[new Error(),Object.create(Error.prototype),Error.prototype];for(var value of values){var expected=Error.isError(value)?'[object Error]':'[object Object]';for(var nonstring of [undefined,null,0,false,Symbol('x'),{},function(){}]){Object.defineProperty(value,Symbol.toStringTag,{value:nonstring,configurable:true});if(tag.call(value)!==expected)throw 'nonstring';}Object.defineProperty(value,Symbol.toStringTag,{value:'custom\ud800',configurable:true});if(tag.call(value)!=='[object custom\ud800]')throw 'raw string';delete value[Symbol.toStringTag];}
Error.prototype[Symbol.toStringTag]='Inherited';if(tag.call(new Error())!=='[object Inherited]'||tag.call(Object.create(Error.prototype))!=='[object Inherited]')throw 'inherited string';
"#);}

#[test]
fn error_data_tag_getter_once_and_abrupt_identity(){succeeds(r#"
var tag=Object.prototype.toString,marker={},calls=0;for(var value of [new Error(),Error.prototype,{}]){Object.defineProperty(value,Symbol.toStringTag,{get:function(){calls++;throw marker;},configurable:true});var before=calls,caught;try{tag.call(value);}catch(e){caught=e;}if(caught!==marker||calls!==before+1)throw 'getter identity/order';delete value[Symbol.toStringTag];}var e=new Error();Object.defineProperty(e,Symbol.toStringTag,{get:function(){calls++;return 'Once';}});var before=calls;if(tag.call(e)!=='[object Once]'||calls!==before+1)throw 'single getter';
"#);}

#[test]
fn error_data_tag_ordinary_proxy_and_alternate_newtarget(){succeeds(r#"
var tag=Object.prototype.toString,reads=0,p=new Proxy(Object.create(Error.prototype),{get:function(t,k,r){if(k===Symbol.toStringTag){reads++;return undefined;}return Reflect.get(t,k,r);}});if(tag.call(p)!=='[object Object]'||reads!==1||Error.isError(p))throw 'ordinary proxy';p[Symbol.toStringTag]='Wrapped';if(tag.call(new Proxy({[Symbol.toStringTag]:'Wrapped'},{}))!=='[object Wrapped]')throw 'proxy explicit tag';
class Child extends Error{}function Alternate(){}Alternate.prototype={};for(var e of [new Child(),Reflect.construct(Error,[],Alternate)])if(tag.call(e)!=='[object Error]'||!Error.isError(e))throw 'new target';
"#);}

#[test]
fn error_data_tag_actual_intrinsic_realms(){
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
    let values=r.with_intrinsic_realm(Some(realm),|r|["Error","TypeError","Object"].iter().map(|name|r.binding_value(r.global_environment,name).map(|v|(*name,v))).collect::<Result<Vec<_>,_>>()).unwrap();
    for(name,value)in values{r.define_global(&format!("Child{name}"),value).unwrap();}
    r.execute(r#"var local=Object.prototype.toString,foreign=ChildObject.prototype.toString;for(var value of [new Error(),new ChildError(),new ChildTypeError()])if(local.call(value)!=='[object Error]'||foreign.call(value)!=='[object Error]')throw 'realm instance';for(var value of [Error.prototype,ChildError.prototype,ChildTypeError.prototype])if(local.call(value)!=='[object Object]'||foreign.call(value)!=='[object Object]')throw 'realm prototype';"#,&mut NoHost).unwrap();
    assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
