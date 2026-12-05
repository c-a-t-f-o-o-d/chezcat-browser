//! Original ordered ordinary Error cause installation witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn succeeds(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}

#[test]
fn error_cause_shared_constructors_call_new_descriptors_and_exact_values(){succeeds(r#"
var symbol=Symbol('cause'),object={},raw='x\ud800';for(var C of [Error,EvalError,RangeError,ReferenceError,SyntaxError,TypeError,URIError])for(var cause of [undefined,null,false,0,NaN,symbol,object,raw])for(var mode of [0,1]){var options={cause:cause},e=mode?new C('m',options):C('m',options),d=Object.getOwnPropertyDescriptor(e,'cause');if(!d||d.enumerable||!d.writable||!d.configurable||!Object.is(d.value,cause)||!Error.isError(e)||e.message!=='m')throw 'cause descriptor/identity';e.cause=7;if(e.cause!==7||!delete e.cause||Object.hasOwn(e,'cause'))throw 'cause writable/configurable';}
"#);}

#[test]
fn error_cause_inherited_non_enumerable_function_and_present_undefined(){succeeds(r#"
var cause={},reads=0,parent={};Object.defineProperty(parent,'cause',{get:function(){if(this!==options)throw 'receiver';reads++;return cause;}});var options=Object.create(parent),e=new Error(undefined,options);if(e.cause!==cause||reads!==1||Object.hasOwn(e,'message'))throw 'inherited getter';
function f(){}Object.defineProperty(f,'cause',{value:undefined});e=Error(undefined,f);if(!Object.hasOwn(e,'cause')||e.cause!==undefined||Object.hasOwn(e,'message'))throw 'function/undefined';for(var options of [{},Object.create(null)])if(Object.hasOwn(new Error('x',options),'cause'))throw 'absent';
"#);}

#[test]
fn error_cause_proxy_has_then_get_cached_receiver_and_live_mutation(){succeeds(r#"
var trace='',target={},cause={},handler={has:function(t,k){if(this!==handler||t!==target||k!=='cause'||arguments.length!==2)throw 'has inputs';trace+='h';t.cause=cause;return true;},get:function(t,k,r){if(this!==handler||r!==options||k!=='cause')throw 'get inputs';trace+='g';return Reflect.get(t,k,r);}},options=new Proxy(target,handler),message={toString:function(){trace+='m';return 'x';}},e=new Error(message,options);if(trace!=='mhg'||e.cause!==cause)throw 'ordered cause';
trace='';handler.has=function(){trace+='h';return false;};handler.get=function(){throw 'get after false';};e=Error(undefined,options);if(trace!=='h'||Object.hasOwn(e,'cause'))throw 'false presence';
"#);}

#[test]
fn error_cause_abrupt_message_has_and_get_preserve_identity_and_prior_effects(){succeeds(r#"
var marker={},trace='',options=new Proxy({},{has:function(){trace+='h';throw marker;}}),caught;try{new Error({toString:function(){trace+='m';throw marker;}},options);}catch(e){caught=e;}if(caught!==marker||trace!=='m')throw 'message abort';
trace='';caught=undefined;try{new Error('x',options);}catch(e){caught=e;}if(caught!==marker||trace!=='h')throw 'has abort';
trace='';caught=undefined;options=new Proxy({},{has:function(){trace+='h';return true;},get:function(){trace+='g';throw marker;}});try{new Error('x',options);}catch(e){caught=e;}if(caught!==marker||trace!=='hg')throw 'get abort';if(new Error('recovered',{cause:marker}).cause!==marker)throw 'recovery';
"#);}

#[test]
fn error_cause_primitive_options_are_ignored_without_boxing_or_conversion(){succeeds(r#"
var reads=0;for(var proto of [Boolean.prototype,Number.prototype,String.prototype,BigInt.prototype,Symbol.prototype])Object.defineProperty(proto,'cause',{get:function(){reads++;throw 'boxed';},configurable:true});for(var value of [undefined,null,false,0,'x',BigInt(1),Symbol('x')])if(Object.hasOwn(Error('x',value),'cause'))throw 'primitive option';if(reads)throw 'primitive read';
var cause={toString:function(){throw 'cause conversion';},valueOf:function(){throw 'cause conversion';}},e=Error('x',{cause:cause});if(e.cause!==cause)throw 'cause identity';
"#);}

#[test]
fn error_cause_newtarget_prototype_then_message_then_cause_and_subclass(){succeeds(r#"
var trace='',proto={},target=new Proxy(function(){},{get:function(t,k,r){if(k==='prototype'){trace+='p';return proto;}return Reflect.get(t,k,r);}}),message={toString:function(){trace+='m';return 'message';}},options={get cause(){trace+='c';return 7;}},e=Reflect.construct(Error,[message,options],target);if(trace!=='pmc'||Object.getPrototypeOf(e)!==proto||e.cause!==7||!Error.isError(e))throw 'newTarget order';class Child extends TypeError{}e=new Child('child',{cause:9});if(!(e instanceof Child)||e.cause!==9||!Error.isError(e))throw 'subclass';
"#);}

#[test]
fn error_cause_actual_intrinsic_realms_restore_caller_and_exact_cause(){
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
    let values=r.with_intrinsic_realm(Some(realm),|r|["Error","TypeError"].iter().map(|name|r.binding_value(r.global_environment,name).map(|v|(*name,v))).collect::<Result<Vec<_>,_>>()).unwrap();
    for(name,value)in values{r.define_global(&format!("Child{name}"),value).unwrap();}
    r.execute(r#"var cause={},e=new ChildError('foreign',{cause:cause});if(Object.getPrototypeOf(e)!==ChildError.prototype||e.cause!==cause||!Error.isError(e))throw 'realm result';var marker={},caught;try{ChildTypeError(undefined,{get cause(){throw marker;}});}catch(e){caught=e;}if(caught!==marker||Error('local',{cause:7}).cause!==7||Object.getPrototypeOf([])!==Array.prototype)throw 'caller restore';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}

#[test]
fn error_cause_fatal_callback_restores_private_roots_and_preserves_prior_effects(){
    let mut r=Runtime::for_test();r.execute("var published,closed=false,options={get cause(){published={kept:7};while(true){}}};new Error('warm',{cause:1});",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("new Error('x',options);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute("if(published.kept!==7||new Error('after',{cause:9}).cause!==9)throw 'fatal recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn error_cause_native_presence_get_and_owner_denial_are_checked_separately(){
    struct Native{denied:std::cell::Cell<bool>,revoke:bool,present:bool,has:usize,gets:usize}
    impl Host for Native{
        fn native_access_owner(&self,_:u32)->Option<u32>{Some(99)}
        fn validate_window_access(&self,_:Option<u32>,_:u32)->Result<(),String>{if self.denied.get(){Err("cause owner denied".into())}else{Ok(())}}
        fn has(&mut self,object:u32,key:&str)->Result<bool,String>{assert_eq!((object,key),(77,"cause"));self.has+=1;if self.revoke{self.denied.set(true);}Ok(self.present)}
        fn get(&mut self,object:u32,key:&str)->Result<Value,String>{assert_eq!((object,key),(77,"cause"));self.gets+=1;Ok(Value::Number(23.0))}
        fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected write")}
        fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected call")}
    }
    for mode in ["present","absent","denied","revoked"]{
        let mut r=Runtime::for_test();r.define_global("nativeOptions",Value::Host(77)).unwrap();let mut host=Native{denied:std::cell::Cell::new(mode=="denied"),revoke:mode=="revoked",present:mode!="absent",has:0,gets:0};
        let result=r.execute("var made=new Error('x',nativeOptions);",&mut host);
        if mode=="denied"||mode=="revoked"{assert!(result.unwrap_err().contains("cause owner denied"));assert_eq!(host.gets,0);assert_eq!(host.has,usize::from(mode=="revoked"));}
        else{result.unwrap();r.execute(if mode=="present"{"if(made.cause!==23)throw 'native cause';"}else{"if(Object.hasOwn(made,'cause'))throw 'absent native cause';"},&mut host).unwrap();assert_eq!(host.has,1);assert_eq!(host.gets,usize::from(mode=="present"));}
        assert!(r.transient_registration_is_empty());
    }
}
