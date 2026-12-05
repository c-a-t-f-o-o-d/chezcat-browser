//! Original exact UTF16 Error constructor message witnesses.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn succeeds(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn error_message_utf16_all_shared_constructors_call_new_descriptors_and_exact_units(){succeeds(r#"
for(var C of [Error,EvalError,RangeError,ReferenceError,SyntaxError,TypeError,URIError,AggregateError])for(var raw of ['','\ud800','\udfff','Aé😀\ud800Z','\udfff\ud800'])for(var mode of [0,1]){var cause={},e=C===AggregateError?(mode?new C([],raw,{cause:cause}):C([],raw,{cause:cause})):(mode?new C(raw,{cause:cause}):C(raw,{cause:cause})),d=Object.getOwnPropertyDescriptor(e,'message');if(!d||d.value!==raw||d.enumerable||!d.writable||!d.configurable||e.message!==raw||e.cause!==cause||!Error.isError(e))throw 'exact message';if(e.message.length!==raw.length)throw 'length';for(var i=0;i<raw.length;i++)if(e.message.charCodeAt(i)!==raw.charCodeAt(i))throw 'code unit';e.message='changed';if(e.message!=='changed'||!delete e.message||Object.hasOwn(e,'message'))throw 'flags';}
for(var C of [Error,TypeError,AggregateError]){var e=C===AggregateError?C([],undefined):C(undefined);if(Object.hasOwn(e,'message'))throw 'undefined absent';e=C===AggregateError?C([],''):C('');if(!Object.hasOwn(e,'message')||e.message!=='')throw 'empty present';}
"#);}
#[test]
fn error_message_utf16_message_conversion_once_before_cause_and_aggregate_iterator(){succeeds(r#"
var trace='',cause={},message={[Symbol.toPrimitive]:function(h){if(h!=='string')throw 'hint';trace+='m';return '\ud800';}},options={get cause(){trace+='c';return cause;}},e=Error(message,options);if(trace!=='mc'||e.message!=='\ud800'||e.cause!==cause)throw 'Error order';trace='';var errors={[Symbol.iterator]:function(){trace+='i';return {next:function(){return {done:true};}};}};e=AggregateError(errors,message,options);if(trace!=='mci'||e.message!=='\ud800'||e.cause!==cause||e.errors.length)throw 'Aggregate order';
"#);}
#[test]
fn error_message_utf16_abrupt_and_symbol_conversion_skip_cause_and_iteration(){succeeds(r#"
var marker={},trace='',options={get cause(){trace+='c';throw 'late cause';}},errors={[Symbol.iterator]:function(){trace+='i';throw 'late iterator';}};for(var message of [Symbol('x'),{toString:function(){throw marker;}}])for(var aggregate of [false,true]){var caught;trace='';try{if(aggregate)AggregateError(errors,message,options);else Error(message,options);}catch(e){caught=e;}if(trace)throw 'late effects';if(typeof message==='symbol'){if(!(caught instanceof TypeError))throw 'Symbol error';}else if(caught!==marker)throw 'throw identity';}if(Error({toString:function(){return '\udfff';}}).message!=='\udfff')throw 'fallback conversion';
"#);}
#[test]
fn error_message_utf16_newtarget_prototype_before_message_cause_and_derived(){succeeds(r#"
var trace='',proto={};function Target(){}Target.prototype=proto;var message={toString:function(){trace+='m';Target.prototype={changed:1};return '\ud800';}},options={get cause(){trace+='c';return 7;}},e=Reflect.construct(TypeError,[message,options],Target);if(Object.getPrototypeOf(e)!==proto||e.message!=='\ud800'||e.cause!==7||trace!=='mc'||!Error.isError(e))throw 'newTarget order';class Child extends Error{}e=new Child('\udfff',{cause:9});if(!(e instanceof Child)||e.message!=='\udfff'||e.cause!==9||!Error.isError(e))throw 'derived';class Many extends AggregateError{}e=new Many([],'\ud800');if(!(e instanceof Many)||e.message!=='\ud800'||e.errors.length)throw 'derived Aggregate';
"#);}
#[test]
fn error_message_utf16_actual_intrinsic_realms_and_abrupt_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let values=r.with_intrinsic_realm(Some(realm),|r|["Error","TypeError","AggregateError"].iter().map(|name|r.binding_value(r.global_environment,name).map(|v|(*name,v))).collect::<Result<Vec<_>,_>>()).unwrap();for(name,value)in values{r.define_global(&format!("Child{name}"),value).unwrap();}r.execute(r#"var e=new ChildTypeError('\ud800',{cause:'\udfff'});if(e.message!=='\ud800'||e.cause!=='\udfff'||Object.getPrototypeOf(e)!==ChildTypeError.prototype||!Error.isError(e))throw 'foreign';e=ChildAggregateError([],'\udfff');if(e.message!=='\udfff'||Object.getPrototypeOf(e)!==ChildAggregateError.prototype)throw 'foreign Aggregate';var marker={},caught;try{ChildError({toString:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker||Object.getPrototypeOf([])!==Array.prototype)throw 'restore';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
#[test]
fn error_message_utf16_native_conversion_denial_precedes_hooks_and_cause(){
 let mut r=Runtime::for_test();r.define_global("nativeMessage",Value::Host(77)).unwrap();r.execute("var reads=0,caught=false,finalized=false,options={get cause(){reads++;}};Error('warm');",&mut NoHost).unwrap();let fault=r.execute("try{Error(nativeMessage,options);}catch(e){caught=true;}finally{finalized=true;}",&mut NoHost).unwrap_err();assert!(fault.contains("No conversion permission or hook read was granted"),"{fault}");assert!(r.transient_registration_is_empty());r.begin_job();r.execute("if(reads||caught||finalized||Error('after').message!=='after')throw 'native denial';",&mut NoHost).unwrap();
}
#[test]
fn error_message_utf16_storage_string_retained_copy_and_step_guards_recover(){
 for mode in ["string","retained","copy","steps"]{let mut r=Runtime::for_test();r.execute("var causeReads=0,options={get cause(){causeReads++;return 7;}};Error('warm');",&mut NoHost).unwrap();let options=r.binding_value(r.global_environment,"options").unwrap();let raw=Value::StringUnits(vec![0xd800,0xd800,0xdc00,0xdfff]);let cap=r.limits.capacity.string_bytes;let heap=r.limits.heap;r.begin_job();match mode{"string"=>r.limits.capacity.string_bytes=7,"retained"=>r.limits.heap.retained_values=r.value_bytes,"copy"=>r.copy_bytes=0,_=>r.steps=0};let fault=r.construct_error("Error",&[raw.clone(),options.clone()],None,&mut NoHost).unwrap_err();assert!(fault.exception.is_none(),"{mode}: {}",fault.message);assert!(r.transient_registration_is_empty());r.limits.capacity.string_bytes=cap;r.limits.heap=heap;r.begin_job();r.execute("if(causeReads)throw 'late cause';",&mut NoHost).unwrap();let e=r.construct_error("Error",&[raw,options],None,&mut NoHost).unwrap();let Value::Object(id)=e else{panic!("Error")};let Value::StringUnits(units)=r.get_property_with_host(id,"message",&mut NoHost).unwrap()else{panic!("raw message")};assert_eq!(units,[0xd800,0xd800,0xdc00,0xdfff]);r.execute("if(causeReads!==1)throw 'recovered cause';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
}
#[test]
fn error_message_utf16_fatal_conversion_retains_prior_effects_and_restores_roots(){
 let mut r=Runtime::for_test();r.execute("var published,causeReads=0,options={get cause(){causeReads++;}},message={toString:function(){published={kept:7};while(true){}}};Error('warm');",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("Error(message,options);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute(r#"if(published.kept!==7||causeReads||Error('\ud800').message!=='\ud800')throw 'fatal recovery';"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
