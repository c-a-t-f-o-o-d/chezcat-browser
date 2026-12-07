//! Prepared original current-Window RegExp flags authority witnesses.
use super::*;
struct Native{allowed:bool}
impl Host for Native{
 fn owns_property(&self,_:u32,_:&str)->bool{false}
 fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
 fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("flags Window access denied".into())}}
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("ordinary flags accessor must stay in VM")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,id:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((id,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
}
fn fixture()->(Runtime,Native){let mut r=Runtime::for_capacity_test();r.define_global("native",Value::Host(1234)).unwrap();r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();(r,Native{allowed:true})}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
#[test]
fn regexp_flags_window_revalidates_before_each_later_ordinary_get(){
 for stop in 0..8{
  let(mut r,mut h)=fixture();
  let mut setup="var keys=['hasIndices','global','ignoreCase','multiline','dotAll','unicode','unicodeSets','sticky'],seen='',gets=0,revoking=true;".to_owned();
  for (index,name) in ["hasIndices","global","ignoreCase","multiline","dotAll","unicode","unicodeSets","sticky"].into_iter().enumerate(){setup.push_str(&format!("Object.defineProperty(native,'{name}',{{configurable:true,get:function(){{seen+='{name};';gets++;if(revoking&&{index}==={stop})revoke();return true;}}}});"));}
  r.execute(&setup,&mut h).unwrap();r.begin_job();
  let result=r.regexp_flags(Value::Host(1234),&mut h);
  if stop<7{let error=result.unwrap_err();assert!(error.exception.is_none()&&error.message.contains("flags Window access denied"));}else{assert!(matches!(result.unwrap(),Value::String(s) if s=="dgimsuvy"));}
  assert!(!h.allowed);clean(&r);h.allowed=true;r.begin_job();
  r.execute(&format!("if(gets!=={})throw 'late denied Get';var expected='';for(var i=0;i<{};i++)expected+=keys[i]+';';if(seen!==expected)throw 'ordered prefix';revoking=false;seen='';gets=0;",stop+1,stop+1),&mut h).unwrap();
  assert!(matches!(r.regexp_flags(Value::Host(1234),&mut h).unwrap(),Value::String(s) if s=="dgimsuvy"));
  r.execute("if(gets!==8||seen!==keys.join(';')+';')throw 'fresh ordered recovery';",&mut h).unwrap();clean(&r);
 }
}
#[test]
fn regexp_flags_window_initial_denial_reads_no_ordinary_getter(){
 let(mut r,mut h)=fixture();r.execute("var gets=0;Object.defineProperty(native,'hasIndices',{get:function(){gets++;return true;},configurable:true});",&mut h).unwrap();r.begin_job();h.allowed=false;
 let error=r.regexp_flags(Value::Host(1234),&mut h).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("flags Window access denied"));clean(&r);h.allowed=true;r.begin_job();r.execute("if(gets!==0)throw 'initial denied Get';",&mut h).unwrap();clean(&r);
}
