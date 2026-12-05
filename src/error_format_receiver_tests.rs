//! Original generic Error formatting receiver and native capability witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn succeeds(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn error_format_receiver_function_accessors_keep_exact_function_and_live_order(){succeeds(r#"
var format=Error.prototype.toString,trace='',receiver=function(){};Object.defineProperty(receiver,'name',{get:function(){if(this!==receiver||typeof this!=='function')throw 'name receiver';trace+='n';return {toString:function(){trace+='c';receiver.message='live';return 'Function';}};},configurable:true});Object.defineProperty(receiver,'message',{get:function(){if(this!==receiver)throw 'message receiver';trace+='m';return 'before';},set:function(v){Object.defineProperty(receiver,'message',{value:v,configurable:true});},configurable:true});if(format.call(receiver)!=='Function: live'||trace!=='nc')throw 'function order';delete receiver.message;Object.defineProperty(receiver,'message',{get:function(){if(this!==receiver)throw 'message receiver';trace+='m';return 'after';},configurable:true});Object.defineProperty(receiver,'name',{get:function(){if(this!==receiver)throw 'name receiver';trace+='n';return 'F';}});trace='';if(format.call(receiver)!=='F: after'||trace!=='nm')throw 'function getters';
"#);}
#[test]
fn error_format_receiver_generic_objects_defaults_empty_and_primitive_typeerrors(){succeeds(r#"
var f=Error.prototype.toString;for(var o of [{},[],new Number(1),new Boolean(false),new String('box'),new Date(0),/x/,new Map(),new Set()]){Object.defineProperty(o,'name',{value:undefined,configurable:true});if(f.call(o)!=='Error')throw 'generic default';o.message='message';if(f.call(o)!=='Error: message')throw 'generic message';Object.defineProperty(o,'name',{value:'',configurable:true});if(f.call(o)!=='message')throw 'empty name';o.message='';if(f.call(o)!=='')throw 'empty both';}for(var primitive of [undefined,null,false,1,'text',BigInt(1),Symbol('x')]){var caught;try{f.call(primitive);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'primitive type';}
"#);}
#[test]
fn error_format_receiver_abrupt_name_conversion_skips_message_and_keeps_identity(){succeeds(r#"
var f=Error.prototype.toString,marker={},reads=0,receiver=function(){},caught;Object.defineProperty(receiver,'name',{get:function(){if(this!==receiver)throw 'receiver';return {toString:function(){throw marker;}};},configurable:true});Object.defineProperty(receiver,'message',{get:function(){reads++;throw 'late message';}});try{f.call(receiver);}catch(e){caught=e;}if(caught!==marker||reads)throw 'name abrupt';Object.defineProperty(receiver,'name',{value:Symbol('name')});caught=undefined;try{f.call(receiver);}catch(e){caught=e;}if(!(caught instanceof TypeError)||reads)throw 'Symbol name';
"#);}
#[test]
fn error_format_receiver_proxy_get_and_conversion_order_are_preserved(){succeeds(r#"
var f=Error.prototype.toString,trace='',target={},proxy=new Proxy(target,{get:function(t,k,r){if(r!==proxy||t!==target)throw 'proxy receiver';trace+=k+';';return Reflect.get(t,k,r);}});target.name={toString:function(){trace+='convert;';target.message='changed';return 'Proxy';}};if(f.call(proxy)!=='Proxy: changed'||trace!=='name;convert;message;')throw 'proxy order';
"#);}
#[test]
fn error_format_receiver_native_owner_is_rechecked_between_property_reads(){
 struct Native{denied:std::cell::Cell<bool>,revoke:bool,absent:bool,gets:Vec<String>}
 impl Host for Native{
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(99)}
  fn validate_window_access(&self,_:Option<u32>,_:u32)->Result<(),String>{if self.denied.get(){Err("format owner denied".into())}else{Ok(())}}
  fn get(&mut self,o:u32,k:&str)->Result<Value,String>{assert_eq!(o,77);assert!(k=="name"||k=="message");self.gets.push(k.into());if k=="name"&&self.revoke{self.denied.set(true);}Ok(if self.absent{Value::Undefined}else{Value::String(if k=="name"{"Native"}else{"message"}.into())})}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected write")}
  fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected call")}
 }
 for mode in ["allowed","absent","denied","revoked"]{let mut r=Runtime::for_test();r.define_global("nativeReceiver",Value::Host(77)).unwrap();let mut host=Native{denied:std::cell::Cell::new(mode=="denied"),revoke:mode=="revoked",absent:mode=="absent",gets:vec![]};let result=r.execute("Error.prototype.toString.call(nativeReceiver);",&mut host);if mode=="denied"||mode=="revoked"{assert!(result.unwrap_err().contains("format owner denied"));assert_eq!(host.gets,if mode=="revoked"{vec!["name"]}else{vec![]});}else{assert_eq!(result.unwrap().to_text(),if mode=="absent"{"Error"}else{"Native: message"});assert_eq!(host.gets,vec!["name","message"]);}assert!(r.transient_registration_is_empty());}
}
#[test]
fn error_format_receiver_native_message_failure_preserves_prior_read(){
 struct Native{gets:Vec<String>}
 impl Host for Native{
  fn get(&mut self,_:u32,k:&str)->Result<Value,String>{self.gets.push(k.into());if k=="name"{Ok(Value::String("Native".into()))}else{Err("native message failed".into())}}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected write")}
  fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected call")}
 }
 let mut r=Runtime::for_test();r.define_global("nativeReceiver",Value::Host(77)).unwrap();let mut host=Native{gets:vec![]};assert!(r.execute("Error.prototype.toString.call(nativeReceiver);",&mut host).unwrap_err().contains("native message failed"));assert_eq!(host.gets,vec!["name","message"]);assert!(r.transient_registration_is_empty());
}
#[test]
fn error_format_receiver_actual_intrinsic_realm_restores_caller_after_abrupt(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let error=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"Error")).unwrap();r.define_global("ChildError",error).unwrap();r.execute("var receiver=function(){},marker={};Object.defineProperty(receiver,'name',{get:function(){if(this!==receiver)throw 'foreign receiver';return 'Foreign';},configurable:true});receiver.message='message';if(ChildError.prototype.toString.call(receiver)!=='Foreign: message')throw 'foreign format';Object.defineProperty(receiver,'name',{get:function(){throw marker;}});var caught;try{ChildError.prototype.toString.call(receiver);}catch(e){caught=e;}if(caught!==marker||Object.getPrototypeOf([])!==Array.prototype)throw 'realm restore';",&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
#[test]
fn error_format_receiver_fatal_accessor_restores_roots_and_prior_effects(){
 let mut r=Runtime::for_test();r.execute("var f=Error.prototype.toString,receiver=function(){},published;f.call({});Object.defineProperty(receiver,'name',{get:function(){published={kept:7};while(true){}},configurable:true});",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("f.call(receiver);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute("Object.defineProperty(receiver,'name',{value:'Recovered'});receiver.message='message';if(published.kept!==7||f.call(receiver)!=='Recovered: message')throw 'format recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
