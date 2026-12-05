//! Original exact UTF16 Error formatting, ordering and budget witnesses.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn succeeds(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn error_format_utf16_exact_units_empty_cases_defaults_and_genuine_errors(){succeeds(r#"
var f=Error.prototype.toString,high='\ud800',low='\udfff';for(var name of ['',high,low,'Né😀',high+low,undefined])for(var message of ['',high,low,'Mé😀',low+high,undefined]){var n=name===undefined?'Error':name,m=message===undefined?'':message,expected=n===''?m:m===''?n:n+': '+m,o={name:name,message:message},actual=f.call(o);if(actual!==expected||actual.length!==expected.length)throw 'exact format';for(var i=0;i<actual.length;i++)if(actual.charCodeAt(i)!==expected.charCodeAt(i))throw 'code unit';}var e=new TypeError();e.name=high;e.message=low;if(e.toString()!==high+': '+low||!Error.isError(e))throw 'genuine error';
"#);}
#[test]
fn error_format_utf16_converts_once_with_string_hint_before_later_get(){succeeds(r#"
var f=Error.prototype.toString,trace='',receiver={get name(){trace+='gn;';return {[Symbol.toPrimitive]:function(h){if(h!=='string')throw 'name hint';trace+='cn;';Object.defineProperty(receiver,'message',{get:function(){trace+='gm;';return {[Symbol.toPrimitive]:function(h){if(h!=='string')throw 'message hint';trace+='cm;';return '\udfff';}};},configurable:true});return '\ud800';}};}};if(f.call(receiver)!=='\ud800: \udfff'||trace!=='gn;cn;gm;cm;')throw 'ordered exact format';
"#);}
#[test]
fn error_format_utf16_abrupt_conversion_identity_symbol_and_empty_name_still_get_message(){succeeds(r#"
var f=Error.prototype.toString,marker={},reads=0,caught,receiver={name:{toString:function(){throw marker;}},get message(){reads++;throw 'late';}};try{f.call(receiver);}catch(e){caught=e;}if(caught!==marker||reads)throw 'name abrupt';for(var name of ['', '\ud800']){caught=undefined;try{f.call({name:name,message:{toString:function(){throw marker;}}});}catch(e){caught=e;}if(caught!==marker)throw 'message abrupt';caught=undefined;try{f.call({name:name,message:Symbol('x')});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'Symbol message';}caught=undefined;try{f.call({name:Symbol('x'),get message(){reads++;}});}catch(e){caught=e;}if(!(caught instanceof TypeError)||reads)throw 'Symbol name';if(f.call({name:0,message:false})!=='0: false'||f.call({name:null,message:BigInt(7)})!=='null: 7')throw 'other primitives';
"#);}
#[test]
fn error_format_utf16_function_proxy_receiver_and_exact_get_order(){succeeds(r#"
var f=Error.prototype.toString,receiver=function(){},gets=0;Object.defineProperty(receiver,'name',{get:function(){if(this!==receiver)throw 'function receiver';gets++;return '\ud800';}});receiver.message='\udfff';if(f.call(receiver)!=='\ud800: \udfff'||gets!==1)throw 'function raw';var trace='',target={name:'\udfff',message:'\ud800'},p=new Proxy(target,{get:function(t,k,r){if(t!==target||r!==p)throw 'proxy receiver';trace+=k+';';return Reflect.get(t,k,r);}});if(f.call(p)!=='\udfff: \ud800'||trace!=='name;message;')throw 'proxy raw';
"#);}
#[test]
fn error_format_utf16_native_exact_units_and_owner_revocation(){
 struct Native{denied:std::cell::Cell<bool>,revoke:bool,reads:usize}
 impl Host for Native{
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(99)}
  fn validate_window_access(&self,_:Option<u32>,_:u32)->Result<(),String>{if self.denied.get(){Err("UTF16 owner denied".into())}else{Ok(())}}
  fn get(&mut self,o:u32,k:&str)->Result<Value,String>{assert_eq!(o,77);self.reads+=1;if k=="name"{if self.revoke{self.denied.set(true);}Ok(Value::StringUnits(vec![0xd800]))}else{assert_eq!(k,"message");Ok(Value::StringUnits(vec![0xdfff]))}}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected write")}
  fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected call")}
 }
 for revoke in [false,true]{let mut r=Runtime::for_test();r.define_global("nativeReceiver",Value::Host(77)).unwrap();let mut host=Native{denied:std::cell::Cell::new(false),revoke,reads:0};let result=r.execute("Error.prototype.toString.call(nativeReceiver);",&mut host);if revoke{assert!(result.unwrap_err().contains("UTF16 owner denied"));assert_eq!(host.reads,1);}else{let Value::StringUnits(u)=result.unwrap()else{panic!("raw result")};assert_eq!(u,[0xd800,58,32,0xdfff]);assert_eq!(host.reads,2);}assert!(r.transient_registration_is_empty());}
}
#[test]
fn error_format_utf16_actual_intrinsic_realm_and_abrupt_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let error=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"Error")).unwrap();r.define_global("ChildError",error).unwrap();r.execute("var o={name:'\\ud800',message:'\\udfff'};if(ChildError.prototype.toString.call(o)!=='\\ud800: \\udfff')throw 'foreign raw';var marker={},caught;try{ChildError.prototype.toString.call({name:'\\ud800',get message(){throw marker;}});}catch(e){caught=e;}if(caught!==marker||Object.getPrototypeOf([])!==Array.prototype)throw 'caller restore';",&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
#[test]
fn error_format_utf16_string_workspace_copy_and_step_refusals_refund_and_recover(){
 let mut r=Runtime::for_test();r.execute("var o={name:'\\ud800',message:'\\udfff'};",&mut NoHost).unwrap();let receiver=r.binding_value(r.global_environment,"o").unwrap();let bytes=r.value_bytes;let string_limit=r.limits.capacity.string_bytes;let heap=r.limits.heap;
 r.limits.capacity.string_bytes=8;r.begin_job();let Value::StringUnits(u)=r.error_text(&receiver,&mut NoHost).unwrap()else{panic!("raw")};assert_eq!(u,[0xd800,58,32,0xdfff]);assert_eq!(r.value_bytes,bytes);
 for mode in ["string","workspace","copy","steps"]{r.limits.capacity.string_bytes=string_limit;r.limits.heap=heap;r.begin_job();match mode{"string"=>r.limits.capacity.string_bytes=7,"workspace"=>r.limits.heap.retained_values=bytes,"copy"=>r.copy_bytes=0,_=>r.steps=0};let fault=r.error_text(&receiver,&mut NoHost).unwrap_err();assert!(fault.exception.is_none(),"{mode}: {}",fault.message);assert_eq!(r.value_bytes,bytes,"{mode}");assert!(r.transient_registration_is_empty());}
 r.limits.capacity.string_bytes=string_limit;r.limits.heap=heap;r.begin_job();r.execute("if(Error.prototype.toString.call(o)!=='\\ud800: \\udfff')throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn error_format_utf16_fatal_conversion_preserves_effects_and_root_recovery(){
 let mut r=Runtime::for_test();r.execute("var f=Error.prototype.toString,published,o={name:'\\ud800',message:{toString:function(){published={kept:7};while(true){}}}};f.call({});",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("f.call(o);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute("o.message='\\udfff';if(published.kept!==7||f.call(o)!=='\\ud800: \\udfff')throw 'fatal recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
