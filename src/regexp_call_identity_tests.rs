//! Original observable RegExp function-call identity selection witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn succeeds(source:&str){let mut r=Runtime::for_capacity_test();r.execute(source,&mut NoHost).unwrap();clean(&r);}

#[test]
fn regexp_call_identity_generic_and_proxy_observe_real_symbol_before_constructor(){
 succeeds(r#"
var seen='',o={get [Symbol.match](){seen+='M';return {};},get constructor(){seen+='C';return RegExp;},get source(){throw 'source must not be read';},get flags(){throw 'flags must not be read';}};
if(RegExp(o)!==o||seen!=='MC')throw 'generic identity order';
function f(){};f[Symbol.match]=true;f.constructor=RegExp;if(RegExp(f)!==f)throw 'function identity';
var keys=[],p=new Proxy({},{get:function(target,key){keys.push(key);if(key===Symbol.match)return true;if(key==='constructor')return RegExp;throw 'late proxy Get';}});
if(RegExp(p)!==p||keys.length!==2||keys[0]!==Symbol.match||keys[1]!=='constructor')throw 'proxy identity';
var r=/a/g;r.lastIndex=7;if(RegExp(r)!==r||r.lastIndex!==7)throw 'ordinary identity';
"#);
}

#[test]
fn regexp_call_identity_false_match_skips_constructor_and_keeps_internal_pattern(){
 succeeds(r#"
var seen='',r=/a/g;r.lastIndex=7;
Object.defineProperty(r,Symbol.match,{configurable:true,get:function(){seen+='M';return false;}});
Object.defineProperty(r,'constructor',{configurable:true,get:function(){seen+='C';throw 'constructor must be skipped';}});
Object.defineProperty(r,'source',{get:function(){throw 'internal source';}});Object.defineProperty(r,'flags',{get:function(){throw 'internal flags';}});
var copy=RegExp(r);if(copy===r||seen!=='M'||copy.source!=='a'||copy.flags!=='g'||copy.lastIndex!==0||r.lastIndex!==7)throw 'false match internal snapshot';
seen='';copy=RegExp(r,'i');if(seen!=='M'||copy.flags!=='i'||!copy.test('A'))throw 'explicit flags still read match';
Object.defineProperty(r,Symbol.match,{configurable:true,get:function(){seen+='T';return true;}});
seen='';copy=RegExp(r,'i');if(seen!=='T'||copy===r||copy.source!=='a'||copy.flags!=='i'||!copy.test('A')||r.lastIndex!==7)throw 'truthy match explicit flags skips constructor';
Object.defineProperty(r,Symbol.match,{get:function(){seen+='U';return undefined;}});Object.defineProperty(r,'constructor',{get:function(){seen+='C';return RegExp;}});
seen='';if(RegExp(r)!==r||seen!=='UC')throw 'undefined match uses brand';
"#);
}

#[test]
fn regexp_call_identity_abrupt_gets_and_mutation_preserve_exact_effects(){
 succeeds(r#"
var mark={},seen='',caught,o={get [Symbol.match](){seen+='M';throw mark;},get constructor(){seen+='C';return RegExp;}};
for(var flags of [undefined,'g']){seen='';caught=undefined;try{RegExp(o,flags);}catch(e){caught=e;}if(caught!==mark||seen!=='M')throw 'match abrupt identity';}
o={get [Symbol.match](){seen+='M';return true;},get constructor(){seen+='C';throw mark;}};seen='';caught=undefined;try{RegExp(o);}catch(e){caught=e;}if(caught!==mark||seen!=='MC')throw 'constructor abrupt identity';
var r=/a/,reads=0;Object.defineProperty(r,Symbol.match,{get:function(){reads++;r.constructor=RegExp;return true;}});r.constructor=null;if(RegExp(r)!==r||reads!==1)throw 'live constructor after match';
// A falsy real symbol on a branded object must skip even a throwing constructor.
var b=/b/;b[Symbol.match]=0;Object.defineProperty(b,'constructor',{get:function(){throw mark;}});if(RegExp(b)===b)throw 'false identity';
"#);
}

#[test]
fn regexp_call_identity_intrinsic_realms_compare_active_constructor(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let constructor=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"RegExp")).unwrap();r.define_global("ChildRegExp",constructor).unwrap();
 r.execute(r#"
var main=/a/,child=new ChildRegExp('b');if(ChildRegExp(child)!==child||RegExp(main)!==main)throw 'own realm identity';
if(ChildRegExp(main)===main||RegExp(child)===child)throw 'different active constructor';
var o={[Symbol.match]:true,constructor:ChildRegExp};if(ChildRegExp(o)!==o)throw 'callee realm generic identity';
var mark={},caught;o={get [Symbol.match](){throw mark;}};try{ChildRegExp(o);}catch(e){caught=e;}if(caught!==mark||RegExp(/x/).source!=='x')throw 'realm abrupt and recovery';
"#,&mut NoHost).unwrap();clean(&r);
}

#[test]
fn regexp_call_identity_fatal_match_getter_stops_later_effects_and_recovers(){
 let mut r=Runtime::for_capacity_test();r.execute("var matchGets=0,constructorGets=0,caught=0,finalized=0,tail=0,o={get [Symbol.match](){matchGets++;while(true){}},get constructor(){constructorGets++;return RegExp;}};",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();
 let error=r.execute("try{RegExp(o);}catch(e){caught++;}finally{finalized++;}tail++;",&mut NoHost).unwrap_err();assert!(error.contains("Execution step limit reached"),"{error}");clean(&r);
 r.limits.steps=steps;r.begin_job();r.execute("if(matchGets!==1||constructorGets||caught||finalized||tail)throw 'fatal prefix';var p={[Symbol.match]:true,constructor:RegExp};if(RegExp(p)!==p||RegExp('x').source!=='x')throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn regexp_call_identity_window_revocation_prevents_later_constructor_get_and_recovers(){
 struct Native{allowed:bool}
 impl Host for Native{
  fn owns_property(&self,_:u32,_:&str)->bool{false}
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
  fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("identity Window access denied".into())}}
  fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("ordinary Window getter must stay in VM")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
  fn call(&mut self,id:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((id,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
 }
 let mut r=Runtime::for_capacity_test();let mut h=Native{allowed:true};r.define_global("native",Value::Host(1234)).unwrap();r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();
 r.execute("var gets=0,matchGets=0,revoking=true;Object.defineProperty(native,Symbol.match,{get:function(){matchGets++;if(revoking)revoke();return true;}});Object.defineProperty(native,'constructor',{get:function(){gets++;return RegExp;}});",&mut h).unwrap();r.begin_job();
 let error=r.regexp_call(&[Value::Host(1234)],&mut h).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("identity Window access denied"));assert!(!h.allowed);clean(&r);
 h.allowed=true;r.begin_job();r.execute("if(gets!==0||matchGets!==1)throw 'revocation prefix';revoking=false;",&mut h).unwrap();assert!(matches!(r.regexp_call(&[Value::Host(1234)],&mut h).unwrap(),Value::Host(1234)));r.execute("if(gets!==1||matchGets!==2)throw 'restored identity';",&mut h).unwrap();clean(&r);
 h.allowed=false;r.begin_job();assert!(r.regexp_call(&[Value::Host(1234)],&mut h).is_err());clean(&r);h.allowed=true;r.begin_job();r.execute("if(gets!==1||matchGets!==2)throw 'initial denied reads';",&mut h).unwrap();clean(&r);
}
