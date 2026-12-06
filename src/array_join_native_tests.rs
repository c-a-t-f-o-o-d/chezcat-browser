//! Original checked native join ordering, conversion, authority and recovery witnesses.
use super::*;

struct Native { length:f64, length_value:Option<Value>, values:Vec<Value>, join:Option<Value>, events:Vec<String>, callers:Vec<Option<u32>>, allowed:bool, window:bool, revoke:Option<&'static str>, fail:Option<&'static str> }
impl Default for Native {fn default()->Self{Self{length:3.0,length_value:None,values:vec![Value::String("A".into()),Value::Undefined,Value::String("B".into())],join:None,events:vec![],callers:vec![],allowed:true,window:false,revoke:None,fail:None}}}
impl Host for Native {
 fn owns_property(&self,h:u32,_:&str)->bool{h==1234&&!self.window}
 fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
 fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("Native join access denied".into())}}
 fn get_with_caller(&mut self,c:Option<u32>,h:u32,n:&str)->Result<Value,String>{self.callers.push(c);self.get(h,n)}
 fn get(&mut self,h:u32,n:&str)->Result<Value,String>{assert_eq!(h,1234);let event=format!("G{n}");self.events.push(event.clone());if self.revoke==Some(event.as_str()){self.allowed=false;}if self.fail==Some(event.as_str()){return Err("Native join getter failed".into());}Ok(match n{"length"=>self.length_value.clone().unwrap_or(Value::Number(self.length)),"zero"=>Value::Number(0.0),"join"=>self.join.clone().unwrap_or(Value::Undefined),_=>self.values.get(n.parse::<usize>().expect("unexpected native property")).cloned().unwrap_or(Value::Undefined)})}
 fn has(&mut self,_:u32,_:&str)->Result<bool,String>{panic!("join must not Has")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("join must not Set")}
 fn delete(&mut self,_:u32,_:&str)->Result<bool,String>{panic!("join must not Delete")}
 fn call(&mut self,h:u32,n:&str,_:&[Value])->Result<Value,String>{assert_eq!(h,1234);self.events.push(n.into());match n{"revoke"=>self.allowed=false,"mutate"=>{self.length=0.0;self.values[1]=Value::String("changed".into());self.values.push(Value::String("outside".into()));},_=>panic!("unexpected call")};Ok(Value::Undefined)}
}
fn fixture()->(Runtime,Native){let mut r=Runtime::for_capacity_test();r.define_global("native",Value::Host(1234)).unwrap();for n in ["revoke","mutate"]{r.define_host_function(n,1234,n).unwrap();}(r,Native::default())}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert!(r.active_array_joins.is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
fn invoke(r:&mut Runtime,args:&[Value],h:&mut Native)->Result<Value,Fault>{r.array_join_function_receiver(Value::Host(1234),args,h)}

#[test]
fn array_join_native_defaults_nullish_holes_raw_units_and_no_has(){
 let(mut r,mut h)=fixture();r.execute(r#"if(Array.prototype.join.call(native)!=='A,,B'||Array.prototype.join.call(native,undefined)!=='A,,B'||Array.prototype.join.call(native,'\ud800')!=='A\ud800\ud800B')throw 'native join';"#,&mut h).unwrap();assert_eq!(h.events,["Glength","G0","G1","G2"].repeat(3));clean(&r);
 h.values=vec![Value::Null,Value::Undefined,Value::Number(7.0)];h.events.clear();r.begin_job();assert_eq!(invoke(&mut r,&[Value::String("|".into())],&mut h).unwrap().to_text(),"||7");assert_eq!(h.events,["Glength","G0","G1","G2"]);clean(&r);
}
#[test]
fn array_join_native_length_separator_conversion_and_live_captured_range(){
 let(mut r,mut h)=fixture();r.execute("var log='';var lengthValue={valueOf:function(){log+='number;';return native.zero+3;}};var sep={toString:function(){log+='separator;';mutate();return '|';}};var element={toString:function(){log+='element;';return 'first';}};",&mut h).unwrap();h.length_value=Some(r.binding_value(r.global_environment,"lengthValue").unwrap());h.values[0]=r.binding_value(r.global_environment,"element").unwrap();r.execute("if(Array.prototype.join.call(native,sep)!=='first|changed|B'||log!=='number;separator;element;')throw 'order/live/captured';",&mut h).unwrap();assert_eq!(h.events,["Glength","Gzero","mutate","G0","G1","G2"]);clean(&r);
 let(mut r,mut h)=fixture();h.length=0.0;r.execute("var calls=0;if(Array.prototype.join.call(native,{toString:function(){calls++;return ',';}})!==''||calls!==1)throw 'empty separator';",&mut h).unwrap();assert_eq!(h.events,["Glength"]);clean(&r);
}
#[test]
fn array_join_native_abrupt_conversion_identity_and_symbol_errors(){
 for phase in ["length","separator","element"]{let(mut r,mut h)=fixture();r.execute("var marker={},caught;var bad={toString:function(){throw marker;},valueOf:function(){throw marker;}};",&mut h).unwrap();let bad=r.binding_value(r.global_environment,"bad").unwrap();if phase=="length"{h.length_value=Some(bad);}else if phase=="element"{h.values[0]=bad;}r.execute(&format!("try{{Array.prototype.join.call(native,{});}}catch(e){{caught=e;}}if(caught!==marker)throw 'abrupt identity';",if phase=="separator"{"bad"}else{"'|'"}),&mut h).unwrap();assert_eq!(h.events,if phase=="element"{vec!["Glength","G0"]}else{vec!["Glength"]});clean(&r);}
 for element in [false,true]{let(mut r,mut h)=fixture();r.execute("var symbol=Symbol();",&mut h).unwrap();if element{h.values[0]=r.binding_value(r.global_environment,"symbol").unwrap();}r.execute(&format!("var caught;try{{Array.prototype.join.call(native,{});}}catch(e){{caught=e;}}if(!(caught instanceof TypeError))throw 'Symbol conversion';",if element{"','"}else{"symbol"}),&mut h).unwrap();clean(&r);}
}
#[test]
fn array_join_native_revocation_initial_length_separator_index_and_completed_read(){
 for phase in ["initial","length","separator","index"]{let(mut r,mut h)=fixture();match phase{"initial"=>h.allowed=false,"length"=>h.revoke=Some("Glength"),"index"=>h.revoke=Some("G0"),_=>{}}r.execute("var separator={toString:function(){revoke();return '|';}};",&mut h).unwrap();let args=if phase=="separator"{vec![r.binding_value(r.global_environment,"separator").unwrap()]}else{vec![]};let e=invoke(&mut r,&args,&mut h).unwrap_err();assert!(e.message.contains("access denied"),"{phase}: {e:?}");assert_eq!(h.events,match phase{"initial"=>vec![],"length"=>vec!["Glength"],"separator"=>vec!["Glength","revoke"],_=>vec!["Glength","G0"]});clean(&r);h.allowed=true;h.revoke=None;h.events.clear();r.begin_job();assert_eq!(invoke(&mut r,&[],&mut h).unwrap().to_text(),"A,,B");clean(&r);}
 let(mut r,mut h)=fixture();h.length=1.0;h.revoke=Some("G0");assert_eq!(invoke(&mut r,&[],&mut h).unwrap().to_text(),"A");assert!(!h.allowed);clean(&r);
 let(mut r,mut h)=fixture();h.length=1.0;r.execute("var value={toString:function(){revoke();return 'done';}};",&mut h).unwrap();h.values[0]=r.binding_value(r.global_environment,"value").unwrap();assert_eq!(invoke(&mut r,&[],&mut h).unwrap().to_text(),"done");clean(&r);
}
#[test]
fn array_join_native_current_window_revalidates_ordinary_getters_and_foreign_denial(){
 let(mut r,mut h)=fixture();h.window=true;r.bind_browser_global(1234).unwrap();r.execute("var gets=0;Object.defineProperty(native,'length',{get:function(){return {valueOf:function(){revoke();return 1;}};},configurable:true});Object.defineProperty(native,'0',{get:function(){gets++;return 'value';},configurable:true});",&mut h).unwrap();let e=invoke(&mut r,&[],&mut h).unwrap_err();assert!(e.message.contains("access denied"));assert_eq!(h.events,["revoke"]);clean(&r);h.allowed=true;r.begin_job();r.execute("if(gets)throw 'revoked getter';Object.defineProperty(native,'length',{value:1,configurable:true});if(Array.prototype.join.call(native)!=='value'||gets!==1)throw 'fresh Window';",&mut h).unwrap();clean(&r);
 let(mut r,mut h)=fixture();let realm=r.allocate_intrinsic_realm().unwrap();r.window_realms.insert(1234,Some(realm));let e=invoke(&mut r,&[],&mut h).unwrap_err();assert!(e.message.contains("foreign Window"));assert!(h.events.is_empty());clean(&r);
}
#[test]
fn array_join_native_nested_array_cycles_custom_conversion_and_native_element_boundary(){
 let(mut r,mut h)=fixture();r.execute("var a=['x'];a.push(a);var custom=['ignored'];custom.toString=function(){return 'custom';};var converted={toString:function(){return null;}};",&mut h).unwrap();for(i,n)in ["a","custom","converted"].iter().enumerate(){h.values[i]=r.binding_value(r.global_environment,n).unwrap();}assert_eq!(invoke(&mut r,&[Value::String("|".into())],&mut h).unwrap().to_text(),"x,|custom|null");clean(&r);
 h.values=vec![Value::Host(1234)];h.length=1.0;h.events.clear();r.begin_job();let e=invoke(&mut r,&[],&mut h).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("cannot implicitly convert host"));assert_eq!(h.events,["Glength","G0"]);clean(&r);h.values[0]=Value::String("fresh".into());r.begin_job();assert_eq!(invoke(&mut r,&[],&mut h).unwrap().to_text(),"fresh");clean(&r);
}
#[test]
fn array_join_native_to_string_alias_preserves_native_receiver(){
 let(mut r,mut h)=fixture();r.execute("var join=Array.prototype.join;",&mut h).unwrap();h.join=Some(r.binding_value(r.global_environment,"join").unwrap());r.execute("if(Array.prototype.toString.call(native)!=='A,,B')throw 'native join alias';",&mut h).unwrap();assert_eq!(h.events,["Gjoin","Glength","G0","G1","G2"]);clean(&r);
}
#[test]
fn array_join_native_raw_output_real_limits_partial_failure_and_recovery(){
 let(mut r,mut h)=fixture();h.length=2.0;h.values=vec![Value::StringUnits(vec![0xd800]),Value::StringUnits(vec![0xdc00])];let out=invoke(&mut r,&[Value::String(String::new())],&mut h).unwrap();assert!(matches!(out,Value::String(ref s) if s=="\u{10000}"));clean(&r);
 h.values=vec![Value::String("A".repeat(200)),Value::StringUnits(vec![0xd800])];let limit=r.limits.capacity.string_bytes;r.limits.capacity.string_bytes=256;r.begin_job();let before=r.value_bytes;let e=invoke(&mut r,&[Value::String(String::new())],&mut h).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("limit"),"{e:?}");assert_eq!(r.value_bytes,before);clean(&r);r.limits.capacity.string_bytes=limit;r.begin_job();let out=invoke(&mut r,&[Value::String(String::new())],&mut h).unwrap();assert!(matches!(out,Value::StringUnits(ref u) if u.len()==201&&u[200]==0xd800));clean(&r);
 h.fail=Some("G1");r.begin_job();let before=r.value_bytes;let e=invoke(&mut r,&[],&mut h).unwrap_err();assert!(e.message.contains("getter failed"));assert_eq!(r.value_bytes,before);clean(&r);h.fail=None;r.begin_job();assert!(invoke(&mut r,&[],&mut h).is_ok());clean(&r);
}
#[test]
fn array_join_native_callee_errors_and_native_caller_restore(){
 let(mut r,mut h)=fixture();r.bind_browser_global(55).unwrap();let realm=r.allocate_intrinsic_realm().unwrap();for(name,key)in [("ChildJoin","join"),("ChildTypeError","TypeError")]{let v=r.with_intrinsic_realm(Some(realm),|r|{if key=="TypeError"{return r.binding_value(r.global_environment,key)}let a=r.binding_value(r.global_environment,"Array")?;let p=r.read_property(&a,"prototype",&mut h)?;r.read_property(&p,key,&mut h)}).unwrap();r.define_global(name,v).unwrap();}r.execute("var caught;try{ChildJoin.call(native,Symbol());}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||caught instanceof TypeError)throw 'callee error';if(ChildJoin.call(native)!=='A,,B')throw 'child join';",&mut h).unwrap();assert_eq!(h.callers,vec![Some(55);5]);assert_eq!(r.active_realm,None);clean(&r);h.callers.clear();r.native_access_caller=Some(Some(999));r.begin_job();r.execute("if(ChildJoin.call(native)!=='A,,B')throw 'explicit caller';",&mut h).unwrap();assert_eq!(h.callers,vec![Some(999);4]);assert_eq!(r.native_access_caller,Some(Some(999)));clean(&r);
}
#[test]
fn array_join_native_separator_before_traversal_guard_and_copy_refusal(){
 let(mut r,mut h)=fixture();r.execute("var calls=0,sep={toString:function(){calls++;return '|';}};",&mut h).unwrap();let sep=r.binding_value(r.global_environment,"sep").unwrap();let limit=r.limits.heap.array_length;r.limits.heap.array_length=2;let e=invoke(&mut r,&[sep],&mut h).unwrap_err();assert!(e.exception.is_none()&&e.message.contains("Array-like length limit"));assert_eq!(h.events,["Glength"]);assert_eq!(r.binding_value(r.global_environment,"calls").unwrap().to_text(),"1");clean(&r);r.begin_job();h.events.clear();r.execute("var marker={},caught;try{Array.prototype.join.call(native,{toString:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'separator before cap';caught=undefined;try{Array.prototype.join.call(native,Symbol());}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'Symbol before cap';",&mut h).unwrap();assert_eq!(h.events,["Glength","Glength"]);clean(&r);r.limits.heap.array_length=limit;r.begin_job();h.length=1.0;h.values=vec![Value::StringUnits(vec![0xd800;8192])];r.copy_bytes=1;h.events.clear();let e=invoke(&mut r,&[],&mut h).unwrap_err();assert!(e.exception.is_none());let report=r.work_attribution.failure_report().unwrap();assert!(report.contains("First rejected: category=conversion-output; requested=16384;"),"{report}");assert_eq!(h.events,["Glength","G0"]);clean(&r);r.begin_job();let out=invoke(&mut r,&[],&mut h).unwrap();assert!(matches!(out,Value::StringUnits(ref u) if u.len()==8192&&u.iter().all(|&u|u==0xd800)));clean(&r);
}
