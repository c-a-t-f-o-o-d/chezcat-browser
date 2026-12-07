//! Original ordered RegExp compile conversion storage witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn regex(r:&mut Runtime,source:&str)->usize{let Value::Object(id)=r.execute(source,&mut NoHost).unwrap()else{panic!("regexp")};r.begin_job();id}
#[test]
fn regexp_compile_admission_actual_bigint_raw_order_and_syntax(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
var re=/old/g,log='',pattern={[Symbol.toPrimitive]:function(h){log+='p'+h;return 12n;}},flags={toString:function(){log+='f';return 'g';}};
if(re.compile(pattern,flags)!==re||log!=='pstringf'||re.source!=='12'||re.flags!=='g'||!re.test('12'))throw 'actual conversion';
var raw='\ud800x\udfff';if(re.compile(raw).source!==raw||!re.test(raw))throw 'raw';
var caught=false;try{re.compile('new',12n);}catch(e){caught=e.name==='SyntaxError';}if(!caught||re.source!==raw)throw 'flags syntax preserves matcher';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_compile_admission_bigint_preflight_keeps_old_matcher_and_last_index(){
 for mode in ["size","work","heap"]{
  let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"var re=/old/g;re.lastIndex=7;re;");let before=r.value_bytes;let retained=r.retained_regexp;let objects=r.objects.len();let heap=r.limits.heap.retained_values;let cap=r.limits.capacity.string_bytes;
  match mode{"size"=>{r.limits.capacity.string_bytes=127;r.copy_bytes=128;},"work"=>r.copy_bytes=255,_=>r.limits.heap.retained_values=before+127}
  let initial_work=r.copy_bytes;
  let error=r.regexp_compile(id,&[Value::BigInt("9".repeat(128).into()),Value::String("g".into())],&mut NoHost).unwrap_err();assert!(error.exception.is_none());
  assert!(error.message.contains(match mode{"size"=>"String limit","work"=>"String/copy work limit",_=>"RegExp input workspace limit"}),"{}",error.message);
  if mode=="work"{assert!(r.work_attribution.failure_report().unwrap().contains("category=conversion-output; requested=128;"));}
  else{assert_eq!(initial_work-r.copy_bytes,128,"size/heap refusal must precede successful formatter work");assert!(r.work_attribution.failure_report().is_none());}
  assert_eq!(r.value_bytes,before);assert_eq!(r.retained_regexp,retained);assert_eq!(r.objects.len(),objects);clean(&r);
  r.limits.heap.retained_values=heap;r.limits.capacity.string_bytes=cap;r.begin_job();r.execute("if(re.source!=='old'||re.flags!=='g'||re.lastIndex!==7)throw 'unchanged';re.lastIndex=0;if(!re.test('old'))throw 'recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn regexp_compile_admission_pattern_and_flags_share_actual_backing_headroom(){
 for short in [false,true]{
  let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"/old/;");let before=r.value_bytes;let heap=r.limits.heap.retained_values;
  let value=Value::BigInt("12".into());let bytes=value.script_text().unwrap().capacity()+1;
  r.limits.heap.retained_values=before+bytes-usize::from(short);
  let result=r.regexp_compile(id,&[value,Value::String("g".into())],&mut NoHost);
  if short{assert!(result.unwrap_err().message.contains("RegExp input workspace limit"));}else{assert!(matches!(result.unwrap(),Value::Object(n) if n==id));}
  assert_eq!(r.value_bytes,before);clean(&r);r.limits.heap.retained_values=heap;r.begin_job();
  assert!(matches!(r.regexp_metadata("source",Value::Object(id)).unwrap(),Value::String(s) if s==if short{"old"}else{"12"}));
 }
}
#[test]
fn regexp_compile_admission_refunds_only_own_storage_after_author_abrupt_effects(){
 fn setup()->(Runtime,usize,Value,Value){let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"var re=/old/g;re;");let pattern=r.execute("var marker={},published=0,pattern={toString:function(){published++;re.compile('inner','g');return 12n;}};pattern;",&mut NoHost).unwrap();let flags=r.execute("var flags={toString:function(){published++;throw marker;}};flags;",&mut NoHost).unwrap();r.begin_job();(r,id,pattern,flags)}
 let(mut r,id,p,f)=setup();let(mut control,_,cp,cf)=setup();
 control.primitive_with_hint(cp,true,&mut NoHost).unwrap();let control_error=control.primitive_with_hint(cf,true,&mut NoHost).unwrap_err();
 let error=r.regexp_compile(id,&[p,f],&mut NoHost).unwrap_err();assert!(error.exception.is_some()&&control_error.exception.is_some());assert_eq!(r.value_bytes,control.value_bytes);assert_eq!(r.retained_regexp,control.retained_regexp);clean(&r);clean(&control);
 r.begin_job();r.execute("if(published!==2||re.source!=='inner'||re.flags!=='g')throw 'author effects';if(!re.test('inner'))throw 'recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_compile_admission_reset_failure_keeps_published_matcher_and_refunds(){
 let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"var re=/old/g;re.lastIndex=3;Object.defineProperty(re,'lastIndex',{writable:false});re;");let before=r.value_bytes;
 let error=r.regexp_compile(id,&[Value::BigInt("12".into()),Value::String("i".into())],&mut NoHost).unwrap_err();assert!(error.exception.is_some());assert_eq!(r.value_bytes,before);clean(&r);r.begin_job();r.execute("if(re.source!=='12'||re.flags!=='i'||re.lastIndex!==3||!re.test('12'))throw 'published matcher';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_compile_admission_intrinsic_realms_and_native_authority(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["RegExp","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("var re=/old/,compile=ChildRegExp.prototype.compile;if(compile.call(re,12n)!==re||re.source!=='12')throw 'foreign compile';var caught=undefined;try{compile.call(re,Symbol());}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype||re.source!=='12')throw 'callee error';",&mut NoHost).unwrap();clean(&r);
 let id=regex(&mut r,"/old/;");let before=r.value_bytes;let error=r.regexp_compile(id,&[Value::Host(42)],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("No conversion permission or hook read was granted"));assert_eq!(r.value_bytes,before);clean(&r);r.begin_job();r.regexp_compile(id,&[Value::BigInt("12".into())],&mut NoHost).unwrap();clean(&r);
}
