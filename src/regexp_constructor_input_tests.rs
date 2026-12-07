//! Original RegExp argument-selection, conversion and recovery witnesses.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
#[test]
fn regexp_constructor_input_selects_both_properties_before_ordered_conversion(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
for(var construct of [false,true]){
 var seen='',live='old',p={get [Symbol.match](){seen+='M';return true;},get constructor(){seen+='C';return null;},get source(){seen+='S';return {[Symbol.toPrimitive]:function(h){seen+='P'+h;return live;}};},get flags(){seen+='F';live='12';return {toString:function(){seen+='Q';return 'i';}};}};
 var re=construct?new RegExp(p):RegExp(p);
 if(seen!==(construct?'MSFPstringQ':'MCSFPstringQ')||re.source!=='12'||re.flags!=='i'||!re.test('12'))throw 'Get before conversion';
 var raw='\ud800x\udfff',re=construct?new RegExp({toString:function(){return raw;}}):RegExp({toString:function(){return raw;}});if(re.source!==raw||!re.test(raw))throw 'actual raw conversion';
}
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_constructor_input_explicit_flags_false_match_and_internal_snapshot(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
for(var construct of [false,true]){
 var seen='',p={get [Symbol.match](){seen+='M';return true;},get constructor(){seen+='C';return null;},get source(){seen+='S';return 'a';},get flags(){throw 'explicit flags suppress Get';}},f={toString:function(){seen+='F';return 'i';}};
 var re=construct?new RegExp(p,f):RegExp(p,f);if(seen!=='MSF'||re.flags!=='i'||!re.test('A'))throw 'explicit flags';
 p={get [Symbol.match](){seen+='m';return false;},get constructor(){throw 'false constructor';},get source(){throw 'false source';},get flags(){throw 'false flags';},toString:function(){seen+='p';return 12n;}};seen='';re=construct?new RegExp(p):RegExp(p);if(seen!=='mp'||re.source!=='12')throw 'false match string hint';
 var original=/a/g;original.lastIndex=7;original[Symbol.match]=false;Object.defineProperty(original,'constructor',{get:function(){throw 'false brand constructor';}});Object.defineProperty(original,'source',{get:function(){throw 'brand source';}});Object.defineProperty(original,'flags',{get:function(){throw 'brand flags';}});
 re=construct?new RegExp(original):RegExp(original);if(re===original||re.source!=='a'||re.flags!=='g'||re.lastIndex!==0||original.lastIndex!==7)throw 'brand snapshot';
 re=construct?new RegExp(original,{toString:function(){original.compile('later');return 'i';}}):RegExp(original,{toString:function(){original.compile('later');return 'i';}});if(re.source!=='a'||re.flags!=='i'||!re.test('A'))throw 'snapshot before flags hook';
}
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_constructor_input_abrupt_identity_stops_later_selection_and_conversion(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
for(var construct of [false,true])for(var phase of ['M','S','F','P','Q']){
 var seen='',mark={},caught=undefined,p={get [Symbol.match](){seen+='M';if(phase==='M')throw mark;return true;},get constructor(){return null;},get source(){seen+='S';if(phase==='S')throw mark;return {toString:function(){seen+='P';if(phase==='P')throw mark;return 'a';}};},get flags(){seen+='F';if(phase==='F')throw mark;return {toString:function(){seen+='Q';throw mark;}};}};
 try{if(construct)new RegExp(p);else RegExp(p);}catch(e){caught=e;}
 var expected=phase==='M'?'M':phase==='S'?'MS':phase==='F'?'MSF':phase==='P'?'MSFP':'MSFPQ';if(caught!==mark||seen!==expected)throw 'abrupt prefix';
}
var caught=false;try{new RegExp({toString:function(){return Symbol();}});}catch(e){caught=e.name==='TypeError';}if(!caught||new RegExp(undefined).source!=='(?:)'||RegExp(null).source!=='null')throw 'undefined and symbol';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_constructor_input_bigint_refusal_publishes_no_matcher_and_recovers(){
 for mode in ["size","work","heap"]{
  let mut r=Runtime::for_capacity_test();r.execute("RegExp;var flagsCalls=0,f={toString:function(){flagsCalls++;return 'g';}};",&mut NoHost).unwrap();let f=r.binding_value(r.global_environment,"f").unwrap();r.begin_job();let before=r.value_bytes;let retained=r.retained_regexp;let objects=r.objects.len();let heap=r.limits.heap.retained_values;let cap=r.limits.capacity.string_bytes;
  match mode{"size"=>r.limits.capacity.string_bytes=127,"work"=>r.copy_bytes=255,_=>r.limits.heap.retained_values=before+127}
  let error=r.regexp_construct(&[Value::BigInt("9".repeat(128).into()),f],&mut NoHost).unwrap_err();assert!(error.exception.is_none());assert!(error.message.contains(match mode{"size"=>"String limit","work"=>"String/copy work limit",_=>"RegExp input workspace limit"}),"{}",error.message);assert_eq!(r.value_bytes,before);assert_eq!(r.retained_regexp,retained);assert_eq!(r.objects.len(),objects);clean(&r);
  r.limits.heap.retained_values=heap;r.limits.capacity.string_bytes=cap;r.begin_job();r.execute("if(flagsCalls!==0)throw 'later flags conversion';if(!new RegExp({toString:function(){return 12n;}},'g').test('12'))throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn regexp_constructor_input_selected_flags_and_formatted_pattern_share_backing(){
 for short in [false,true]{
  let mut r=Runtime::for_capacity_test();r.execute("RegExp;",&mut NoHost).unwrap();r.begin_job();let before=r.value_bytes;let heap=r.limits.heap.retained_values;let objects=r.objects.len();let retained=r.retained_regexp;let p=Value::BigInt("12".into());let bytes=p.script_text().unwrap().capacity()+1;r.limits.heap.retained_values=before+bytes-usize::from(short);
  let error=r.regexp_construct(&[p,Value::String("z".into())],&mut NoHost).unwrap_err();
  if short{assert!(error.exception.is_none()&&error.message.contains("RegExp input workspace limit"),"{}",error.message);}else{assert!(error.exception.is_some()&&error.message.contains("flag"),"{}",error.message);}
  assert_eq!(r.value_bytes,before);assert_eq!(r.retained_regexp,retained);assert_eq!(r.objects.len(),objects);clean(&r);r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(RegExp('a').source!=='a')throw 'recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn regexp_constructor_input_intrinsic_realms_and_fatal_recovery(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["RegExp","TypeError"]{let v=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),v).unwrap();}
 r.execute("var p={[Symbol.match]:true,source:{toString:function(){return 12n;}},flags:'g'},re=new ChildRegExp(p);if(Object.getPrototypeOf(re)!==ChildRegExp.prototype||!re.test('12'))throw 'callee object';var caught;try{ChildRegExp({toString:function(){return Symbol();}});}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'callee error';var hits=0,flagsHits=0,caughtCount=0,finalized=0,tail=0,o={toString:function(){hits++;while(true){}}},f={toString:function(){flagsHits++;return 'g';}};",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();
 let error=r.execute("try{new RegExp(o,f);}catch(e){caughtCount++;}finally{finalized++;}tail++;",&mut NoHost).unwrap_err();assert!(error.contains("Execution step limit reached"),"{error}");clean(&r);r.limits.steps=steps;r.begin_job();r.execute("if(hits!==1||flagsHits||caughtCount||finalized||tail)throw 'fatal prefix';if(Object.getPrototypeOf(RegExp('x'))!==RegExp.prototype)throw 'recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_constructor_input_window_source_revocation_prevents_flags_get_and_recovers(){
 struct Native{allowed:bool}
 impl Host for Native{
  fn owns_property(&self,_:u32,_:&str)->bool{false}
  fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
  fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("constructor Window access denied".into())}}
  fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("ordinary Window Get must stay in VM")}
  fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
  fn call(&mut self,id:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((id,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
 }
 for construct in [false,true]{let mut r=Runtime::for_capacity_test();let mut h=Native{allowed:true};r.define_global("native",Value::Host(1234)).unwrap();r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();r.execute("var sourceGets=0,flagsGets=0,revoking=false;native[Symbol.match]=true;Object.defineProperty(native,'constructor',{get:function(){return null;}});Object.defineProperty(native,'source',{get:function(){sourceGets++;if(revoking)revoke();return 'a';}});Object.defineProperty(native,'flags',{get:function(){flagsGets++;return 'i';}});native.constructor;native.source;native.flags;sourceGets=0;flagsGets=0;revoking=true;",&mut h).unwrap();r.begin_job();let before=r.value_bytes;
  let result=if construct{r.regexp_construct(&[Value::Host(1234)],&mut h)}else{r.regexp_call(&[Value::Host(1234)],&mut h)};let error=result.unwrap_err();assert!(error.exception.is_none()&&error.message.contains("constructor Window access denied"));assert_eq!(r.value_bytes,before);clean(&r);h.allowed=true;r.begin_job();r.execute("if(sourceGets!==1||flagsGets)throw 'denied flags prefix';revoking=false;",&mut h).unwrap();let result=if construct{r.regexp_construct(&[Value::Host(1234)],&mut h)}else{r.regexp_call(&[Value::Host(1234)],&mut h)};assert!(matches!(result.unwrap(),Value::Object(_)));r.execute("if(sourceGets!==2||flagsGets!==1)throw 'restored Get sequence';",&mut h).unwrap();clean(&r);
 }
}

#[test]
fn regexp_constructor_input_oversized_direct_strings_refuse_before_copy(){
 for flags in [false,true]{let mut r=Runtime::for_capacity_test();r.execute("RegExp;",&mut NoHost).unwrap();r.begin_job();let before=r.value_bytes;let objects=r.objects.len();let retained=r.retained_regexp;let cap=r.limits.capacity.string_bytes;r.limits.capacity.string_bytes=127;r.copy_bytes=0;
  let value=Value::String("a".repeat(128));let args=if flags{vec![Value::Undefined,value]}else{vec![value]};let error=r.regexp_construct(&args,&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("String limit"),"{}",error.message);assert!(r.work_attribution.failure_report().is_none());assert_eq!(r.copy_bytes,0);assert_eq!(r.value_bytes,before);assert_eq!(r.objects.len(),objects);assert_eq!(r.retained_regexp,retained);clean(&r);r.limits.capacity.string_bytes=cap;r.begin_job();r.execute("if(!RegExp('a').test('a'))throw 'recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn regexp_constructor_input_reentrant_flags_release_only_displaced_matcher(){
 fn setup()->(Runtime,Value,Value){let mut r=Runtime::for_capacity_test();let p=r.execute("var original=new RegExp('a','g'),marker={},published=0,flags={toString:function(){published++;original.compile('later','i');throw marker;}};RegExp(original);original;",&mut NoHost).unwrap();let Value::Object(id)=p else{panic!("regexp")};assert_eq!(Rc::strong_count(r.object(id).unwrap().regexp.as_ref().unwrap()),1);let f=r.binding_value(r.global_environment,"flags").unwrap();r.begin_job();(r,p,f)}
 let(mut r,p,f)=setup();let(mut control,_,cf)=setup();let control_error=control.primitive_with_hint(cf,true,&mut NoHost).unwrap_err();let error=r.regexp_construct(&[p,f],&mut NoHost).unwrap_err();assert!(error.exception.is_some()&&control_error.exception.is_some());assert_eq!(r.retained_regexp,control.retained_regexp);assert_eq!(r.value_bytes,control.value_bytes);clean(&r);clean(&control);r.begin_job();r.execute("if(published!==1||original.source!=='later'||original.flags!=='i'||!original.test('LATER'))throw 'author replacement survives';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_constructor_input_initialization_refusal_is_atomic_for_unique_and_shared_matchers(){
 for shared in [false,true]{for mode in ["objects","properties"]{let mut r=Runtime::for_capacity_test();let p=r.execute("var original=new RegExp('a','g');RegExp(original);original;",&mut NoHost).unwrap();r.begin_job();let before=(r.objects.len(),r.properties,r.value_bytes,r.retained_regexp);let objects=r.limits.heap.objects;let properties=r.limits.heap.properties;
   if mode=="objects"{r.limits.heap.objects=r.objects.len();}else{r.limits.heap.properties=r.properties;}
   for _ in 0..3{r.begin_job();let arg=if shared{p.clone()}else{Value::String("new".into())};let error=r.regexp_construct(&[arg],&mut NoHost).unwrap_err();assert!(error.exception.is_none());assert!(error.message.contains(if mode=="objects"{"Object identity limit"}else{"Object property limit"}),"{}",error.message);assert_eq!((r.objects.len(),r.properties,r.value_bytes,r.retained_regexp),before);clean(&r);}
   r.limits.heap.objects=objects;r.limits.heap.properties=properties;r.begin_job();r.execute("if(original.source!=='a'||original.flags!=='g'||!original.test('a')||new RegExp('new').source!=='new')throw 'real initialization recovery';",&mut NoHost).unwrap();clean(&r);
  }}
}
