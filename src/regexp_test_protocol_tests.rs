//! Original observable RegExp.prototype.test execution protocol witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn succeeds(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}
#[test]
fn regexp_test_protocol_generic_receivers_call_once_and_validate_results(){
 succeeds(r#"
var test=RegExp.prototype.test,reads=0,calls=0;
for(var receiver of [{},function(){},new Proxy({},{})]){
 Object.defineProperty(receiver,'exec',{configurable:true,get:function(){reads++;return function(s){if(this!==receiver||arguments.length!==1||s!=='12')throw 'call shape';calls++;return null;};}});
 if(test.call(receiver,12n)!==false)throw 'null result';
 for(var result of [{},function(){},new Proxy({},{})]){receiver.exec;Object.defineProperty(receiver,'exec',{configurable:true,value:function(s){if(this!==receiver||s!=='x')throw 'object result shape';return result;}});if(test.call(receiver,'x')!==true)throw 'object result';}
}
if(calls!==3)throw 'custom calls';
for(var result of [undefined,false,0,'',Symbol('bad'),1n]){var receiver={exec:function(){return result;}},caught=false;try{test.call(receiver,'x');}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'invalid result';}
"#);
}
#[test]
fn regexp_test_protocol_orders_conversion_lookup_call_and_preserves_abrupt(){
 succeeds(r#"
var trace='',receiver={},input={};input[Symbol.toPrimitive]=function(h){if(h!=='string'||this!==input)throw 'hint';trace+='S';return '\ud800x';};
Object.defineProperty(receiver,'exec',{configurable:true,get:function(){trace+='G';return function(s){trace+='C';if(this!==receiver||s.length!==2||s.charCodeAt(0)!==55296)throw 'raw text';return {};};}});
if(!RegExp.prototype.test.call(receiver,input)||trace!=='SGC')throw 'ordered once';
var marker={},caught;trace='';input[Symbol.toPrimitive]=function(){trace+='S';throw marker;};try{RegExp.prototype.test.call(receiver,input);}catch(e){caught=e;}if(caught!==marker||trace!=='S')throw 'conversion abrupt';
input[Symbol.toPrimitive]=function(){trace+='S';return 'x';};Object.defineProperty(receiver,'exec',{configurable:true,get:function(){trace+='G';throw marker;}});trace='';caught=undefined;try{RegExp.prototype.test.call(receiver,input);}catch(e){caught=e;}if(caught!==marker||trace!=='SG')throw 'getter abrupt';
Object.defineProperty(receiver,'exec',{configurable:true,value:function(){trace+='C';throw marker;}});trace='';caught=undefined;try{RegExp.prototype.test.call(receiver,input);}catch(e){caught=e;}if(caught!==marker||trace!=='SC')throw 'call abrupt';
"#);
}
#[test]
fn regexp_test_protocol_fallback_brand_and_live_native_state(){
 succeeds(r#"
var test=RegExp.prototype.test,converted=0,input={toString:function(){converted++;return 'ba';}};
for(var receiver of [undefined,null,false,1,'x',Symbol(),1n]){var caught=false;try{test.call(receiver,input);}catch(e){caught=e instanceof TypeError;}if(!caught||converted)throw 'primitive brand first';}
for(var exec of [undefined,null,false,1,{},'x']){var re=/a/g;re.exec=exec;re.lastIndex=1;if(!test.call(re,input)||re.lastIndex!==2||test.call(re,'x')||re.lastIndex!==0)throw 'native fallback';}
var re=/a/g;re.lastIndex=7;re.exec=function(s){if(s!=='x')throw 'override argument';return {};};if(!re.test('x')||re.lastIndex!==7)throw 'native override skips matcher';
var receiver={exec:1},caught=false;try{test.call(receiver,input);}catch(e){caught=e instanceof TypeError;}if(!caught||converted!==7)throw 'generic fallback after conversion';
var re=/a/g;Object.defineProperty(re,'lastIndex',{writable:false});re.exec=null;var caught=false;try{re.test('a');}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'strict lastIndex';
"#);
}
#[test]
fn regexp_test_protocol_intrinsic_realms_keep_method_errors_and_restore_caller(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["RegExp","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("var receiver={exec:function(){return 1;}},caught;try{ChildRegExp.prototype.test.call(receiver,'x');}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'method realm';caught=undefined;try{RegExp.prototype.test.call(receiver,'x');}catch(e){caught=e;}if(Object.getPrototypeOf(caught)!==TypeError.prototype||!/x/.test('x'))throw 'caller recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_test_protocol_capture_refusal_preserves_conversion_and_skips_exec_get(){
 fn setup()->(Runtime,Value,Value){let mut r=Runtime::for_capacity_test();r.execute(&format!("var published=0,gets=0,receiver={{}},input={{toString:function(){{published++;return {}n;}}}};Object.defineProperty(receiver,'exec',{{get:function(){{gets++;return function(){{return null;}};}}}});", "9".repeat(128)),&mut NoHost).unwrap();let receiver=r.binding_value(r.global_environment,"receiver").unwrap();let input=r.binding_value(r.global_environment,"input").unwrap();r.begin_job();(r,receiver,input)}
 let(mut r,receiver,input)=setup();let(mut control,_,ci)=setup();assert!(matches!(control.primitive_with_hint(ci,true,&mut NoHost).unwrap(),Value::BigInt(_)));let heap=r.limits.heap.retained_values;r.limits.heap.retained_values=control.value_bytes+127;
 let error=r.regexp_test_value(receiver,&[input],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("RegExp input workspace limit"),"{}",error.message);assert_eq!(r.value_bytes,control.value_bytes);clean(&r);clean(&control);r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(published!==1||gets)throw 'capture refusal boundary';if(RegExp.prototype.test.call(receiver,input)!==false||published!==2||gets!==1)throw 'recovery';",&mut NoHost).unwrap();clean(&r);
}
struct Native{allowed:bool}
impl Host for Native{
 fn owns_property(&self,_:u32,_:&str)->bool{false}
 fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
 fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("test Window access denied".into())}}
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("ordinary exec accessor must remain in VM")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,id:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((id,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
}
#[test]
fn regexp_test_protocol_window_revalidates_after_conversion_and_exec_get(){
 for stage in ["initial","conversion","getter"]{
  let mut r=Runtime::for_capacity_test();r.define_global("native",Value::Host(1234)).unwrap();r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();let mut h=Native{allowed:true};
  r.execute(&format!("var converted=0,gets=0,calls=0,revoking=true,input={{toString:function(){{converted++;if(revoking&&'{stage}'==='conversion')revoke();return 'x';}}}};Object.defineProperty(native,'exec',{{get:function(){{gets++;if(revoking&&'{stage}'==='getter')revoke();return function(s){{calls++;if(this!==native||s!=='x')throw 'native call shape';return {{}};}};}}}});"),&mut h).unwrap();let input=r.binding_value(r.global_environment,"input").unwrap();r.begin_job();if stage=="initial"{h.allowed=false;}
  let error=r.regexp_test_value(Value::Host(1234),&[input],&mut h).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("test Window access denied"),"{}",error.message);clean(&r);h.allowed=true;r.begin_job();r.execute(&format!("if(converted!=={}||gets!=={}||calls)throw 'denied prefix';revoking=false;if(!RegExp.prototype.test.call(native,input)||calls!==1)throw 'fresh native recovery';",if stage=="initial"{0}else{1},if stage=="getter"{1}else{0}),&mut h).unwrap();clean(&r);
 }
}
