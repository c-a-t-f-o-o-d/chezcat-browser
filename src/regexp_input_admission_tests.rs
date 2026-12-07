//! Original checked RegExp execution input and staging witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn regex(r:&mut Runtime,source:&str)->usize{let Value::Object(id)=r.execute(source,&mut NoHost).unwrap() else{panic!("regexp")};r.begin_job();id}
#[test]
fn regexp_input_admission_actual_generic_raw_and_live_state(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
var r=/12/g;if(!r.test(12n)||r.lastIndex!==2||r.test(12n)||r.lastIndex!==0)throw 'generic global';var s=/2/y;s.lastIndex=1;if(s.exec(12n)[0]!=='2'||s.lastIndex!==2)throw 'generic sticky';
var log='',x=/2/g,input={[Symbol.toPrimitive]:function(h){log+=h;x.lastIndex=1;return 12n;}};if(!x.test(input)||log!=='string'||x.lastIndex!==2)throw 'conversion live state';
var raw='A\ud800😀\udfff',all=/[\s\S]/g,units=[],m;while(m=all.exec(raw))units.push(m[0]);if(units.length!==5||units[1]!=='\ud800'||units[2]!=='\ud83d'||units[3]!=='\ude00'||units[4]!=='\udfff')throw 'raw units';var result=/\ud800/.exec(raw);if(result[0]!=='\ud800'||result.input!==raw||result.index!==1)throw 'exact result input';
var marker={},caught=undefined;try{x.test({toString:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker||x.lastIndex!==2)throw 'abrupt identity/state';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_input_admission_known_bigint_and_staging_refuse_before_state(){
 for mode in ["size","format-work","retained","stage-work","stage-heap"]{
  let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"var re=/9+/g;re.lastIndex=7;re;");let before=r.value_bytes;let objects=r.objects.len();let cap=r.limits.capacity.string_bytes;let heap=r.limits.heap.retained_values;
  match mode{"size"=>{r.limits.capacity.string_bytes=127;r.copy_bytes=512;},"format-work"=>r.copy_bytes=639,"retained"=>r.limits.heap.retained_values=before+127,"stage-work"=>r.copy_bytes=895,_=>r.limits.heap.retained_values=before+383}
  let initial=r.copy_bytes;let e=r.regexp_method(id,"test",&[Value::BigInt("9".repeat(128).into())],&mut NoHost).unwrap_err();assert!(e.exception.is_none());
  if mode.ends_with("work"){assert!(e.message.contains("String/copy work limit"));let requested=if mode=="format-work"{128}else{256};assert!(r.work_attribution.failure_report().unwrap().contains(&format!("First rejected: category=conversion-output; requested={requested};")));}else{assert!(e.message.contains(if mode=="size"{"String limit"}else{"RegExp input workspace limit"}),"{}",e.message);if mode=="size"||mode=="retained"{assert_eq!(initial-r.copy_bytes,512);}assert!(r.work_attribution.failure_report().is_none());}
  assert_eq!(r.value_bytes,before);assert_eq!(r.objects.len(),objects);clean(&r);r.limits.capacity.string_bytes=cap;r.limits.heap.retained_values=heap;r.begin_job();assert!(matches!(r.get_property(id,"lastIndex").unwrap(),Value::Number(n) if n==7.0));assert!(matches!(r.regexp_method(id,"test",&[Value::BigInt("9".repeat(128).into())],&mut NoHost).unwrap(),Value::Bool(true)));assert_eq!(r.value_bytes,before);clean(&r);
 }
}
#[test]
fn regexp_input_admission_actual_backing_shares_scalar_staging_and_refunds(){
 for kind in ["bigint","scalar","raw"]{for short in [false,true]{
  let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"/[\\s\\S]/;");let before=r.value_bytes;let value=match kind{"bigint"=>Value::BigInt("12".into()),"scalar"=>{let mut s=String::with_capacity(64);s.push('A');Value::String(s)},_=>{let mut u=Vec::with_capacity(32);u.push(0xd800);Value::StringUnits(u)}};
  // regexp_method copies its input before capture. The scalar/raw clone
  // backing is therefore measured from the same Value clone operation.
  let captured=value.clone();let backing=match &captured{Value::String(s)=>s.capacity(),Value::StringUnits(u)=>u.capacity()*2,_=>captured.script_text().unwrap().capacity()};let staging=if kind=="raw"{0}else if kind=="scalar"{2}else{4};
  r.limits.heap.retained_values=before+backing+staging-usize::from(short);r.begin_job();let result=r.regexp_method(id,"test",&[value],&mut NoHost);
  if short{let e=result.unwrap_err();assert!(e.exception.is_none()&&e.message.contains("RegExp input workspace limit"),"{}",e.message);}else{assert!(matches!(result.unwrap(),Value::Bool(true)));}assert_eq!(r.value_bytes,before);clean(&r);
 }}
}
#[test]
fn regexp_input_admission_result_refusal_keeps_normative_last_index_write(){
 let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"/12/g;");let before=r.value_bytes;let objects=r.objects.len();let object_limit=r.limits.heap.objects;r.limits.heap.objects=objects;
 let e=r.regexp_method(id,"exec",&[Value::BigInt("12".into())],&mut NoHost).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("Object identity limit"),"{}",e.message);assert_eq!(r.value_bytes,before);assert_eq!(r.objects.len(),objects);clean(&r);r.begin_job();assert!(matches!(r.get_property(id,"lastIndex").unwrap(),Value::Number(n) if n==2.0));r.limits.heap.objects=object_limit;r.set_property(id,"lastIndex".into(),Value::Number(0.0)).unwrap();assert!(matches!(r.regexp_method(id,"test",&[Value::BigInt("12".into())],&mut NoHost).unwrap(),Value::Bool(true)));assert_eq!(r.value_bytes,before);clean(&r);
}
#[test]
fn regexp_input_admission_refusal_preserves_author_conversion_and_state(){
 fn setup()->(Runtime,usize,Value){let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"var re=/9+/g;re.lastIndex=7;re;");let value=r.execute(&format!("var published=0,input={{toString:function(){{published++;return {}n;}}}};input;","9".repeat(128)),&mut NoHost).unwrap();r.begin_job();(r,id,value)}
 let(mut r,id,input)=setup();let(mut control,_,control_input)=setup();assert!(matches!(control.primitive_with_hint(control_input,true,&mut NoHost).unwrap(),Value::BigInt(_)));let heap=r.limits.heap.retained_values;r.limits.heap.retained_values=control.value_bytes+127;
 let e=r.regexp_method(id,"test",&[input],&mut NoHost).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("RegExp input workspace limit"));assert_eq!(r.value_bytes,control.value_bytes);clean(&r);clean(&control);r.limits.heap.retained_values=heap;r.begin_job();r.execute("if(published!==1||re.lastIndex!==7||!re.test('999999999'))throw 'regexp author recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_input_admission_intrinsic_realms_and_native_authority(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["RegExp","TypeError","Array"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("var re=new ChildRegExp('12'),caught=undefined;try{re.test(Symbol());}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'regexp foreign error';var result=re.exec(12n);if(result.input!=='12'||Object.getPrototypeOf(result)!==ChildArray.prototype||Object.getPrototypeOf([])!==Array.prototype)throw 'regexp realm restore';",&mut NoHost).unwrap();clean(&r);
 let id=regex(&mut r,"/12/;");let before=r.value_bytes;let e=r.regexp_method(id,"test",&[Value::Host(42)],&mut NoHost).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("No conversion permission or hook read was granted"));assert_eq!(r.value_bytes,before);clean(&r);r.begin_job();assert!(matches!(r.regexp_method(id,"test",&[Value::BigInt("12".into())],&mut NoHost).unwrap(),Value::Bool(true)));clean(&r);
}
#[test]
fn regexp_input_admission_existing_strings_obey_size_before_copy_or_match(){
 for raw in [false,true]{
  let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"/x/g;");let before=r.value_bytes;
  let input=if raw{Value::StringUnits(vec![0xd800;64])}else{Value::String("x".repeat(128))};
  r.limits.capacity.string_bytes=127;r.copy_bytes=0;
  let error=r.regexp_method(id,"test",&[input],&mut NoHost).unwrap_err();
  assert!(error.message.contains("String limit"),"{}",error.message);assert_eq!(r.value_bytes,before);assert_eq!(r.copy_bytes,0);clean(&r);
 }
 let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"/x/g;");
 let input=r.execute("({toString:function(){return 'xxxxxxxx';}});",&mut NoHost).unwrap();
 r.begin_job();r.limits.capacity.string_bytes=7;
 assert!(r.regexp_method(id,"test",&[input],&mut NoHost).unwrap_err().message.contains("String limit"));clean(&r);
}
#[test]
fn regexp_input_admission_scalar_exec_transfers_and_raw_exec_preflights_result(){
 let n=4096;
 let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"/x/g;");let before=r.value_bytes;
 r.limits.heap.retained_values=before+3*n+256;
 let Value::Object(result)=r.regexp_method(id,"exec",&[Value::String("x".repeat(n))],&mut NoHost).unwrap()else{panic!("result")};
 assert!(matches!(r.own_property(result,"input").unwrap(),Value::String(s) if s=="x".repeat(n)));
 assert!(r.value_bytes>=before+n&&r.value_bytes<before+n+256,"retained {} baseline {}",r.value_bytes,before);clean(&r);
 let mut r=Runtime::for_capacity_test();let id=regex(&mut r,"/[\\s\\S]/g;");let before=r.value_bytes;let heap=r.limits.heap.retained_values;
 r.limits.heap.retained_values=before+2*n+256;
 let error=r.regexp_method(id,"exec",&[Value::StringUnits(vec![0xd800;n])],&mut NoHost).unwrap_err();
 assert!(error.message.contains("RegExp input workspace limit"),"{}",error.message);
 // Result construction has already published its short capture and index.
 // Those normative effects remain; only temporary input storage is refunded.
 assert!(r.value_bytes>=before&&r.value_bytes<before+256);clean(&r);
 r.limits.heap.retained_values=heap;r.begin_job();assert!(matches!(r.get_property(id,"lastIndex").unwrap(),Value::Number(n) if n==1.0));
 let Value::Object(result)=r.regexp_method(id,"exec",&[Value::StringUnits(vec![0xd800;n])],&mut NoHost).unwrap()else{panic!("result")};
 assert!(matches!(r.own_property(result,"input").unwrap(),Value::StringUnits(u) if u==vec![0xd800;n]));clean(&r);
}
