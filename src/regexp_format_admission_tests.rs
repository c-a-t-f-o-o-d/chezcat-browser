//! Original generic RegExp formatting capture and output admission witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn receiver(r:&mut Runtime,source:&str)->Value{let value=r.execute(source,&mut NoHost).unwrap();r.begin_job();value}
#[test]
fn regexp_format_admission_actual_values_order_and_distinct_compile_undefined(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
var f=RegExp.prototype.toString,log='',o={get source(){log+='s';return {[Symbol.toPrimitive]:function(h){log+=h;o.next=12n;return 12n;}};},get flags(){log+='f';return this.next;}};
if(f.call(o)!=='/12/12'||log!=='sstringf')throw 'actual ordered conversion';
if(f.call({})!=='/undefined/undefined'||/old/.compile().source!=='(?:)')throw 'undefined distinction';
if(f.call({source:'\ud800😀',flags:'\udfff'})!=='/\ud800😀/\udfff')throw 'exact units';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_format_admission_bigint_preflight_precedes_flags_get(){
 for mode in ["size","work","heap"]{
  let mut r=Runtime::for_capacity_test();let value=receiver(&mut r,&format!("var flagsRead=0,receiver={{source:{}n,get flags(){{flagsRead++;return 'g';}}}};receiver;","9".repeat(128)));let before=r.value_bytes;let heap=r.limits.heap.retained_values;let cap=r.limits.capacity.string_bytes;
  match mode{"size"=>r.limits.capacity.string_bytes=127,"work"=>r.copy_bytes=261,_=>r.limits.heap.retained_values=before+127}
  let initial=r.copy_bytes;let error=r.regexp_to_string(value,&mut NoHost).unwrap_err();assert!(error.exception.is_none());
  assert!(error.message.contains(match mode{"size"=>"String limit","work"=>"String/copy work limit",_=>"RegExp input workspace limit"}),"{}",error.message);
  if mode=="work"{assert_eq!(r.copy_bytes,0);assert!(r.work_attribution.failure_report().unwrap().contains("First rejected: category=conversion-output; requested=128; remaining-before=127."));}else{assert_eq!(initial-r.copy_bytes,134,"source property name and copy only before formatter");assert!(r.work_attribution.failure_report().is_none());}
  assert_eq!(r.value_bytes,before);clean(&r);r.limits.capacity.string_bytes=cap;r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(flagsRead!==0)throw 'late flags Get';if(RegExp.prototype.toString.call(receiver).length!==131||flagsRead!==1)throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn regexp_format_admission_scalar_captures_and_output_share_actual_backing(){
 for mode in ["captures","output","fit"]{
  let mut r=Runtime::for_capacity_test();let value=receiver(&mut r,"({source:12n,flags:'g'});");let before=r.value_bytes;
  let capture=Value::BigInt("12".into()).script_text().unwrap().capacity()+1;
  r.limits.heap.retained_values=before+capture+match mode{"captures"=>0,"output"=>4,_=>5}-usize::from(mode=="captures");
  let result=r.regexp_to_string(value,&mut NoHost);
  if mode=="fit"{assert!(matches!(result.unwrap(),Value::String(s) if s=="/12/g"));}else{let error=result.unwrap_err();assert!(error.message.contains(if mode=="captures"{"RegExp input workspace limit"}else{"RegExp formatting workspace limit"}),"{}",error.message);}
  assert_eq!(r.value_bytes,before);clean(&r);
 }
}
#[test]
fn regexp_format_admission_raw_captures_and_output_preserve_exact_headroom(){
 for short in [false,true]{
  let mut r=Runtime::for_capacity_test();let value=receiver(&mut r,r#"({source:'\ud800',flags:'\udfff'});"#);let before=r.value_bytes;
  r.limits.heap.retained_values=before+12-usize::from(short);
  let result=r.regexp_to_string(value,&mut NoHost);
  if short{assert!(result.unwrap_err().message.contains("RegExp formatting workspace limit"));}else{assert!(matches!(result.unwrap(),Value::StringUnits(u) if u==vec![0x2f,0xd800,0x2f,0xdfff]));}
  assert_eq!(r.value_bytes,before);clean(&r);
 }
}
#[test]
fn regexp_format_admission_abrupt_flags_preserves_author_storage(){
 fn setup()->(Runtime,Value){let mut r=Runtime::for_capacity_test();let value=receiver(&mut r,"var marker={},published=0,o={source:{toString:function(){published++;return 12n;}},get flags(){published++;throw marker;}};o;");(r,value)}
 let(mut r,value)=setup();let(mut control,other)=setup();let source=control.read_property(&other,"source",&mut NoHost).unwrap();control.primitive_with_hint(source,true,&mut NoHost).unwrap();assert!(control.read_property(&other,"flags",&mut NoHost).unwrap_err().exception.is_some());
 assert!(r.regexp_to_string(value,&mut NoHost).unwrap_err().exception.is_some());assert_eq!(r.value_bytes,control.value_bytes);clean(&r);clean(&control);r.begin_job();r.execute("if(published!==2)throw 'effects';if(RegExp.prototype.toString.call({source:12n,flags:'g'})!=='/12/g')throw 'recover';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_format_admission_intrinsic_realms_and_native_authority(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["RegExp","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("var f=ChildRegExp.prototype.toString;if(f.call({source:12n,flags:12n})!=='/12/12')throw 'callee format';var caught=undefined;try{f.call({source:Symbol(),flags:''});}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'callee error';",&mut NoHost).unwrap();clean(&r);
 struct Denied;impl Host for Denied{
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(99)}
  fn validate_window_access(&self,_:Option<u32>,_:u32)->Result<(),String>{Err("format owner denied".into())}
  fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("read after denial")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("write after denial")}
  fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("call after denial")}
 }
 let before=r.value_bytes;let error=r.regexp_to_string(Value::Host(42),&mut Denied).unwrap_err();assert!(error.exception.is_none()&&error.message=="format owner denied");assert_eq!(r.value_bytes,before);clean(&r);r.begin_job();r.execute("if(RegExp.prototype.toString.call({source:12n,flags:''})!=='/12/')throw 'fresh native recovery';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn regexp_format_admission_current_window_revalidates_after_source_effects(){
 struct Native{allowed:bool}
 impl Host for Native{
  fn owns_property(&self,_:u32,_:&str)->bool{false}
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
  fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("format Window access denied".into())}}
  fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("ordinary global getter must stay in VM")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
  fn call(&mut self,id:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((id,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
 }
 for phase in ["get","convert"]{
  let mut r=Runtime::for_capacity_test();let mut h=Native{allowed:true};r.define_global("native",Value::Host(1234)).unwrap();r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();
  let source=if phase=="get"{"sourceGets++;revoke();return 12n;"}else{"sourceGets++;return {toString:function(){conversions++;revoke();return 12n;}};"};
  r.execute(&format!("var sourceGets=0,conversions=0,flagsGets=0;Object.defineProperty(native,'source',{{configurable:true,get:function(){{{source}}}}});Object.defineProperty(native,'flags',{{configurable:true,get:function(){{flagsGets++;return 'g';}}}});"),&mut h).unwrap();r.begin_job();
  let error=r.regexp_to_string(Value::Host(1234),&mut h).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("format Window access denied"),"{}",error.message);assert!(!h.allowed);clean(&r);
  // Restore authority before inspecting any Window-owned observation.
  h.allowed=true;r.begin_job();r.execute(&format!("if(sourceGets!==1||conversions!=={}||flagsGets!==0)throw 'revoked later Get';Object.defineProperty(native,'source',{{configurable:true,value:12n}});",usize::from(phase=="convert")),&mut h).unwrap();
  assert!(matches!(r.regexp_to_string(Value::Host(1234),&mut h).unwrap(),Value::String(s) if s=="/12/g"));r.execute("if(flagsGets!==1)throw 'restored flags Get';",&mut h).unwrap();clean(&r);
 }
}
