//! Original direct match-result ownership and exact UTF-16 witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn runtime()->Runtime{let mut r=Runtime::for_capacity_test();r.execute("Array;RegExp;",&mut NoHost).unwrap();r.begin_job();r}
fn found(captures:Vec<Option<(usize,usize)>>)->regexp::Match{regexp::Match{captures,named_captures:vec![],has_indices:false}}
#[test]
fn regexp_capture_result_public_descriptors_raw_optional_named_and_match(){
 let mut r=runtime();r.execute(r#"
var calls=0;for(var key of ['0','1','2','index','input','groups'])Object.defineProperty(Array.prototype,key,{set:function(){calls++;throw 'inherited setter';},configurable:true});
var input='a\ud800😀',re=/(?<lead>\ud800)(x)?/g,m=re.exec(input);
if(!Array.isArray(m)||m.length!==3||m[0]!=='\ud800'||m[1]!=='\ud800'||m[2]!==undefined||m.index!==1||m.input!==input||re.lastIndex!==2||calls)throw 'raw optional result';
if(Object.getPrototypeOf(m.groups)!==null||m.groups.lead!=='\ud800'||Object.keys(m).join()!=='0,1,2,index,input,groups')throw 'own result shape';
for(var key of ['0','1','2','index','input','groups']){var d=Object.getOwnPropertyDescriptor(m,key);if(!d||!d.writable||!d.enumerable||!d.configurable||d.get||d.set)throw 'own data descriptor';}
var empty=/(?:)/.exec('x');if(empty[0]!==''||empty.length!==1||empty.index!==0||empty.groups!==undefined)throw 'empty result';
var plain='ba'.match(/(a)(x)?/);if(plain[0]!=='a'||plain[1]!=='a'||plain[2]!==undefined||plain.index!==1||plain.input!=='ba'||calls)throw 'non-global match result';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_capture_result_object_and_length_admission_precede_capture_work(){
 for object in [false,true]{let mut r=runtime();let counts=(r.objects.len(),r.properties,r.value_bytes,r.retained_regexp);if object{r.limits.heap.objects=r.objects.len();}else{r.limits.heap.array_length=0;}let copies=r.copy_bytes;
 let error=r.regexp_array_units(&found(vec![Some((0,4096))]),&vec![97;4096],|_|panic!("input published before result admission")).unwrap_err();assert!(error.exception.is_none()&&error.message.contains(if object{"Object identity limit"}else{"Array length limit"}),"{}",error.message);assert_eq!(r.copy_bytes,copies);assert_eq!((r.objects.len(),r.properties,r.value_bytes,r.retained_regexp),counts);clean(&r);}
}
#[test]
fn regexp_capture_result_second_capture_refusal_rolls_back_prefix_and_recovers(){
 for property in [false,true]{let mut r=runtime();let counts=(r.objects.len(),r.properties,r.value_bytes,r.retained_regexp);let limits=r.limits;
 for _ in 0..16{r.begin_job();if property{r.limits.heap.properties=r.properties+1;}else{r.limits.capacity.string_bytes=4;}let copies=r.copy_bytes;let error=r.regexp_array_units(&found(vec![Some((0,1)),Some((0,5))]),&[97;5],|_|panic!("input callback after failed capture prefix")).unwrap_err();assert!(error.exception.is_none(),"{}",error.message);assert!(error.message.contains(if property{"Object property limit reached"}else{"String limit"}),"{}",error.message);assert!(r.copy_bytes<copies);assert_eq!((r.objects.len(),r.properties,r.value_bytes,r.retained_regexp),counts);clean(&r);r.limits=limits;}
 r.begin_job();let Value::Object(id)=r.regexp_array_units(&found(vec![Some((0,1)),None]),&[97],|_|Ok(Value::String("a".into()))).unwrap()else{panic!("array")};assert!(matches!(r.get_property(id,"0").unwrap(),Value::String(s) if s=="a"));assert!(matches!(r.get_property(id,"1").unwrap(),Value::Undefined));clean(&r);}
}
#[test]
fn regexp_capture_result_payload_moves_with_one_conversion_and_store_allowance(){
 let mut r=runtime();let before=r.value_bytes;let length=4096;r.copy_bytes=length*3+128;
 let Value::Object(id)=r.regexp_array_units(&found(vec![Some((0,length))]),&vec![97;length],|_|Ok(Value::Undefined)).unwrap()else{panic!("array")};assert_eq!(r.value_bytes,before+length+17);assert!(matches!(r.get_property(id,"index").unwrap(),Value::Number(n) if n==0.0));clean(&r);
}
#[test]
fn regexp_capture_result_refusal_keeps_committed_last_index_and_fresh_recovery(){
 let mut r=runtime();let Value::Object(id)=r.execute("var re=/a/g;re;",&mut NoHost).unwrap()else{panic!("regexp")};let limit=r.limits.heap.objects;let counts=(r.objects.len(),r.properties,r.value_bytes,r.retained_regexp);r.limits.heap.objects=r.objects.len();
 for _ in 0..8{r.begin_job();r.set_property(id,"lastIndex".into(),Value::Number(0.0)).unwrap();let error=r.regexp_method(id,"exec",&[Value::String("a".into())],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("Object identity limit"),"{}",error.message);assert!(matches!(r.get_property(id,"lastIndex").unwrap(),Value::Number(n) if n==1.0));assert_eq!((r.objects.len(),r.properties,r.value_bytes,r.retained_regexp),counts);clean(&r);}
 r.limits.heap.objects=limit;r.begin_job();r.execute("re.lastIndex=0;var m=re.exec('a');if(m[0]!=='a'||re.lastIndex!==1)throw 'result refusal recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_capture_result_intrinsic_realms_follow_actual_native_exec(){
 let mut r=runtime();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["RegExp","Array"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("var re=new ChildRegExp('(a)'),m=re.exec('a');if(Object.getPrototypeOf(m)!==ChildArray.prototype||m[1]!=='a')throw 'child result realm';m=RegExp.prototype.exec.call(re,'a');if(Object.getPrototypeOf(m)!==Array.prototype||m[1]!=='a')throw 'borrowed result realm';if(Object.getPrototypeOf([])!==Array.prototype)throw 'result caller recovery';",&mut NoHost).unwrap();clean(&r);
}
