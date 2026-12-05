//! Original AggregateError cause-before-iteration and access witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn succeeds(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}

#[test]
fn aggregate_error_cause_proxy_presence_read_then_iterator_and_live_mutation(){succeeds(r#"
var trace='',cause={},target={},options=new Proxy(target,{has:function(t,k){if(t!==target||k!=='cause')throw 'has input';trace+='h';t.cause=cause;return true;},get:function(t,k,r){if(r!==options||k!=='cause')throw 'get receiver';trace+='g';return t[k];}}),source={};source[Symbol.iterator]=function(){trace+='i';return [1,cause][Symbol.iterator]();};var message={toString:function(){trace+='m';return 'many';}},e=new AggregateError(source,message,options);if(trace!=='mhgi'||e.cause!==cause||e.errors[1]!==cause||e.errors[0]!==1)throw 'cause iteration order';var d=Object.getOwnPropertyDescriptor(e,'cause');if(d.enumerable||!d.writable||!d.configurable)throw 'descriptor';
"#);}

#[test]
fn aggregate_error_cause_false_presence_skips_read_but_still_consumes(){succeeds(r#"
var trace='',options=new Proxy({cause:7},{has:function(){trace+='h';return false;},get:function(){throw 'unexpected get';}}),source={};source[Symbol.iterator]=function(){trace+='i';return [3].values();};var e=AggregateError(source,undefined,options);if(trace!=='hi'||Object.hasOwn(e,'cause')||Object.hasOwn(e,'message')||e.errors[0]!==3)throw 'false presence';
"#);}

#[test]
fn aggregate_error_cause_inherited_function_exact_values_and_ignored_primitives(){succeeds(r#"
var object={},symbol=Symbol('cause');for(var cause of [undefined,null,NaN,false,0,'x\ud800',object,symbol]){var options=Object.create({cause:cause}),e=new AggregateError([],undefined,options);if(!Object.hasOwn(e,'cause')||!Object.is(e.cause,cause)||Object.getOwnPropertyDescriptor(e,'cause').enumerable)throw 'exact cause';}function options(){}Object.defineProperty(options,'cause',{value:object});if(AggregateError([],undefined,options).cause!==object)throw 'function cause';var reads=0;for(var proto of [Boolean.prototype,Number.prototype,String.prototype,BigInt.prototype,Symbol.prototype])Object.defineProperty(proto,'cause',{get:function(){reads++;throw 'boxed';},configurable:true});for(var primitive of [undefined,null,false,0,'x',BigInt(1),Symbol('x')])if(Object.hasOwn(new AggregateError([],undefined,primitive),'cause'))throw 'primitive cause';if(reads)throw 'primitive lookup';
"#);}

#[test]
fn aggregate_error_cause_abrupt_setup_never_acquires_iterator(){succeeds(r#"
var marker={},trace='',source={};Object.defineProperty(source,Symbol.iterator,{get:function(){trace+='i';throw 'iterator acquired';}});var caught;try{new AggregateError(source,{toString:function(){trace+='m';throw marker;}},{get cause(){trace+='c';return 1;}});}catch(e){caught=e;}if(caught!==marker||trace!=='m')throw 'message abort';
trace='';caught=undefined;try{new AggregateError(source,'x',new Proxy({},{has:function(){trace+='h';throw marker;}}));}catch(e){caught=e;}if(caught!==marker||trace!=='h')throw 'has abort';
trace='';caught=undefined;try{new AggregateError(source,'x',new Proxy({},{has:function(){trace+='h';return true;},get:function(){trace+='g';throw marker;}}));}catch(e){caught=e;}if(caught!==marker||trace!=='hg')throw 'get abort';
"#);}

#[test]
fn aggregate_error_cause_iterator_abrupt_keeps_setup_effects_without_extra_close(){succeeds(r#"
var marker={},trace='',closed=0,source={};source[Symbol.iterator]=function(){trace+='i';return {next:function(){trace+='n';throw marker;},return:function(){closed++;return {};}};};var caught;try{new AggregateError(source,'x',{get cause(){trace+='c';return 7;}});}catch(e){caught=e;}if(caught!==marker||trace!=='cin'||closed)throw 'iterator abrupt';var e=new AggregateError([marker],undefined,{cause:marker});if(e.errors[0]!==marker||e.cause!==marker||!Error.isError(e))throw 'recovery';
"#);}

#[test]
fn aggregate_error_cause_native_access_presence_and_revocation_precede_iterator(){
    struct Native{denied:std::cell::Cell<bool>,revoke:bool,present:bool,has:usize,gets:usize}
    impl Host for Native{
        fn native_access_owner(&self,_:u32)->Option<u32>{Some(99)}
        fn validate_window_access(&self,_:Option<u32>,_:u32)->Result<(),String>{if self.denied.get(){Err("aggregate cause owner denied".into())}else{Ok(())}}
        fn has(&mut self,o:u32,k:&str)->Result<bool,String>{assert_eq!((o,k),(77,"cause"));self.has+=1;if self.revoke{self.denied.set(true);}Ok(self.present)}
        fn get(&mut self,o:u32,k:&str)->Result<Value,String>{assert_eq!((o,k),(77,"cause"));self.gets+=1;Ok(Value::Number(23.0))}
        fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected write")}
        fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected call")}
    }
    for mode in ["present","absent","denied","revoked"]{
        let mut r=Runtime::for_test();r.define_global("nativeOptions",Value::Host(77)).unwrap();let mut host=Native{denied:std::cell::Cell::new(mode=="denied"),revoke:mode=="revoked",present:mode!="absent",has:0,gets:0};
        r.execute("var iterations=0,source={};source[Symbol.iterator]=function(){iterations++;return [1].values();};",&mut host).unwrap();let result=r.execute("var made=new AggregateError(source,'x',nativeOptions);",&mut host);
        if mode=="denied"||mode=="revoked"{assert!(result.unwrap_err().contains("aggregate cause owner denied"));assert_eq!(host.gets,0);assert_eq!(host.has,usize::from(mode=="revoked"));r.begin_job();r.execute("if(iterations)throw 'early iterator';",&mut NoHost).unwrap();}
        else{result.unwrap();r.execute(if mode=="present"{"if(iterations!==1||made.cause!==23)throw 'native cause';"}else{"if(iterations!==1||Object.hasOwn(made,'cause'))throw 'absent native cause';"},&mut host).unwrap();assert_eq!(host.has,1);assert_eq!(host.gets,usize::from(mode=="present"));}assert!(r.transient_registration_is_empty());
    }
}

#[test]
fn aggregate_error_cause_actual_intrinsic_realm_and_callback_identity(){
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let constructor=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"AggregateError")).unwrap();r.define_global("ChildAggregateError",constructor).unwrap();r.execute(r#"var cause={},source=[cause],e=new ChildAggregateError(source,'foreign',{cause:cause});if(Object.getPrototypeOf(e)!==ChildAggregateError.prototype||e.cause!==cause||e.errors[0]!==cause||!Error.isError(e))throw 'realm';var marker={},caught;try{ChildAggregateError([],undefined,{get cause(){throw marker;}});}catch(e){caught=e;}if(caught!==marker||Object.getPrototypeOf([])!==Array.prototype)throw 'restore';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}

#[test]
fn aggregate_error_cause_fatal_callback_restores_roots_and_stops_iteration(){
    let mut r=Runtime::for_test();r.execute("var published,iterations=0,source={};source[Symbol.iterator]=function(){iterations++;return [].values();};var options={get cause(){published={kept:7};while(true){}}};new AggregateError([],undefined,{cause:1});",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("new AggregateError(source,'x',options);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute("if(published.kept!==7||iterations||new AggregateError([],undefined,{cause:9}).cause!==9)throw 'fatal recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
