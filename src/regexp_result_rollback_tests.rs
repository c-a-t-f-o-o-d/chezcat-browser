//! Original late native match-result refusal and input-transfer witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn setup(named:bool)->(Runtime,usize){let mut r=Runtime::for_capacity_test();let Value::Object(id)=r.execute(if named{"Array;var re=/(?<a>a)(?<b>b)/g;re;"}else{"Array;var re=/[\\s\\S]/g;re;"},&mut NoHost).unwrap()else{panic!("regexp")};r.begin_job();(r,id)}
fn counts(r:&Runtime)->(usize,usize,usize,usize){(r.objects.len(),r.properties,r.value_bytes,r.retained_regexp)}
fn reset(r:&mut Runtime,id:usize){r.begin_job();r.set_property(id,"lastIndex".into(),Value::Number(0.0)).unwrap();}
fn index(r:&mut Runtime,id:usize,want:f64){assert!(matches!(r.get_property(id,"lastIndex").unwrap(),Value::Number(n) if n==want));}
#[test]
fn regexp_result_rollback_input_and_final_groups_store_preserve_outer_refund(){
 for raw in [false,true]{for final_groups in [false,true]{let(mut r,id)=setup(false);let baseline=counts(&r);let limit=r.limits.heap.properties;r.limits.heap.properties=r.properties+if final_groups{3}else{2};
 for _ in 0..16{reset(&mut r,id);let copied=r.copy_bytes;let input=if raw{Value::StringUnits(vec![0xd800])}else{Value::String("a".into())};let error=r.regexp_method(id,"exec",&[input],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("Object property limit reached"),"{}",error.message);assert_eq!(counts(&r),baseline);assert!(r.copy_bytes<copied);index(&mut r,id,1.0);clean(&r);}
 r.limits.heap.properties=limit;reset(&mut r,id);r.execute("var m=re.exec('a');if(m[0]!=='a'||re.lastIndex!==1)throw 'late store recovery';",&mut NoHost).unwrap();clean(&r);
 }}
}
#[test]
fn regexp_result_rollback_named_dictionary_object_prefix_and_final_store(){
 for stage in ["object","namedProperty","finalStore"]{let(mut r,id)=setup(true);let limits=r.limits;r.fill_object_slots(100);let baseline=counts(&r);
 match stage{"object"=>r.limits.heap.objects=r.objects.len()+1,"namedProperty"=>r.limits.heap.properties=r.properties+6,_=>r.limits.heap.properties=r.properties+7}
 for _ in 0..16{reset(&mut r,id);let error=r.hold_new_objects(|r|r.regexp_method(id,"exec",&[Value::String("ab".into())],&mut NoHost)).unwrap_err();assert!(error.exception.is_none()&&error.message.contains(if stage=="object"{"Object identity limit"}else{"Object property limit reached"}),"{}",error.message);assert_eq!(counts(&r),baseline);index(&mut r,id,2.0);clean(&r);}
 r.limits=limits;reset(&mut r,id);r.execute("var m=re.exec('ab');if(m.groups.a!=='a'||m.groups.b!=='b'||Object.getPrototypeOf(m.groups)!==null||Object.keys(m.groups).join()!=='a,b'||re.lastIndex!==2)throw 'named result recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn regexp_result_rollback_raw_input_snapshot_refusal_recovers(){
 let(mut r,id)=setup(false);let baseline=counts(&r);let retained=r.limits.heap.retained_values;
 // Captured raw input64 + one raw capture2 + own names0/index6 fits;
 // a second64-byte native input snapshot cannot be reserved.
 r.limits.heap.retained_values=r.value_bytes+72;
 for _ in 0..16{reset(&mut r,id);let error=r.regexp_method(id,"exec",&[Value::StringUnits(vec![0xd800;32])],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("RegExp input workspace limit"),"{}",error.message);assert_eq!(counts(&r),baseline);index(&mut r,id,1.0);clean(&r);}
 r.limits.heap.retained_values=retained;reset(&mut r,id);let Value::Object(result)=r.regexp_method(id,"exec",&[Value::StringUnits(vec![0xd800;32])],&mut NoHost).unwrap()else{panic!("array")};assert!(matches!(r.get_property(result,"input").unwrap(),Value::StringUnits(u) if u==vec![0xd800;32]));clean(&r);
}
#[test]
fn regexp_result_rollback_raw_step_refusal_after_workspace_reservation(){
 let(mut control,control_id)=setup(false);let steps=control.steps;let copies=control.copy_bytes;control.regexp_method(control_id,"exec",&[Value::StringUnits(vec![0xd800;32])],&mut NoHost).unwrap();let consumed_steps=steps-control.steps;let consumed_copies=copies-control.copy_bytes;assert!(consumed_steps>32);
 // The32-unit raw copy loop precedes only two metadata stores. Removing16
 // steps from this exact-source successful control stops inside that loop,
 // after its64-byte workspace reservation and ValueCopy work admission.
 let(mut r,id)=setup(false);let baseline=counts(&r);
 for _ in 0..16{reset(&mut r,id);r.steps=consumed_steps-16;let copies=r.copy_bytes;let error=r.regexp_method(id,"exec",&[Value::StringUnits(vec![0xd800;32])],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("Execution step limit reached"),"{}",error.message);assert_eq!(r.steps,0);assert_eq!(copies-r.copy_bytes,consumed_copies-(64+5+6));assert_eq!(counts(&r),baseline);clean(&r);r.begin_job();index(&mut r,id,1.0);}
 reset(&mut r,id);r.execute("var m=re.exec('a');if(m.input!=='a'||m[0]!=='a'||re.lastIndex!==1)throw 'reserved snapshot recovery';",&mut NoHost).unwrap();clean(&r);
}
