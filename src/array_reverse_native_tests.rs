//! Original native reverse ordering, partial writes, authority and recovery witnesses.
use super::*;
struct Native {
    values:Vec<Option<Value>>, events:Vec<String>, callers:Vec<Option<u32>>, length:f64,
    allowed:bool, readonly:bool, window:bool, revoke:Option<&'static str>, fail:Option<&'static str>, delete_false:bool, mutate:bool,
}
impl Default for Native {fn default()->Self{Self{values:(1..=4).map(|x|Some(Value::Number(x as f64))).collect(),events:Vec::new(),callers:Vec::new(),length:4.0,allowed:true,readonly:false,window:false,revoke:None,fail:None,delete_false:false,mutate:false}}}
impl Native {fn event(&mut self,name:String)->Result<(),String>{self.events.push(name.clone());if self.revoke==Some(name.as_str()){self.allowed=false;}if self.fail==Some(name.as_str()){Err("Native reverse operation failed".into())}else{Ok(())}}}
impl Host for Native {
    fn owns_property(&self,h:u32,_:&str)->bool{h==1234&&!self.window}
    fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
    fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("Native reverse access denied".into())}}
    fn readonly_property(&self,_:u32,name:&str)->bool{self.readonly&&name.parse::<usize>().is_ok()}
    fn get_with_caller(&mut self,caller:Option<u32>,h:u32,name:&str)->Result<Value,String>{self.callers.push(caller);self.get(h,name)}
    fn get(&mut self,h:u32,name:&str)->Result<Value,String>{assert_eq!(h,1234);self.event(format!("G{name}"))?;if name=="length"{return Ok(Value::Number(self.length));}let i=name.parse::<usize>().expect("constructor must not be read");if i==0&&self.mutate{self.length=0.0;self.values[3]=Some(Value::Number(9.0));}Ok(self.values[i].clone().unwrap_or(Value::Undefined))}
    fn has(&mut self,h:u32,name:&str)->Result<bool,String>{assert_eq!(h,1234);self.event(format!("H{name}"))?;Ok(self.values[name.parse::<usize>().unwrap()].is_some())}
    fn set(&mut self,h:u32,name:&str,value:Value)->Result<(),String>{assert_eq!(h,1234);let i=name.parse::<usize>().expect("reverse must not set length");self.event(format!("S{name}"))?;self.values[i]=Some(value);Ok(())}
    fn delete(&mut self,h:u32,name:&str)->Result<bool,String>{assert_eq!(h,1234);let i=name.parse::<usize>().unwrap();self.event(format!("D{name}"))?;if self.delete_false{return Ok(false);}self.values[i]=None;Ok(true)}
    fn call(&mut self,h:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((h,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
}
fn fixture()->(Runtime,Native){let mut r=Runtime::for_capacity_test();r.define_global("native",Value::Host(1234)).unwrap();(r,Native::default())}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());}
#[test]
fn array_reverse_native_four_presence_cases_exact_order_identity_and_no_length_write(){
    for mask in 0..4 {let(mut r,mut h)=fixture();h.length=2.0;h.values=vec![if mask&1!=0{Some(Value::Number(1.0))}else{None},if mask&2!=0{Some(Value::Number(2.0))}else{None}];r.execute("if(Array.prototype.reverse.call(native)!==native)throw 'reverse receiver identity';",&mut h).unwrap();
        let mut expected=vec!["Glength","H0"];if mask&1!=0{expected.push("G0");}expected.push("H1");if mask&2!=0{expected.push("G1");}match mask{1=>expected.extend(["D0","S1"]),2=>expected.extend(["S0","D1"]),3=>expected.extend(["S0","S1"]),_=>{}}assert_eq!(h.events,expected);assert_eq!(h.values[0].is_some(),mask&2!=0);assert_eq!(h.values[1].is_some(),mask&1!=0);if mask&2!=0{assert_eq!(h.values[0].as_ref().unwrap().to_number(),2.0);}if mask&1!=0{assert_eq!(h.values[1].as_ref().unwrap().to_number(),1.0);}assert_eq!(h.length,2.0);clean(&r);
    }
}
#[test]
fn array_reverse_native_captured_length_live_upper_and_odd_center_raw_identity(){
    let(mut r,mut h)=fixture();h.mutate=true;r.execute("Array.prototype.reverse.call(native);",&mut h).unwrap();assert_eq!(h.events,["Glength","H0","G0","H3","G3","S0","S3","H1","G1","H2","G2","S1","S2"]);for(i,n)in[9.0,3.0,2.0,1.0].into_iter().enumerate(){assert_eq!(h.values[i].as_ref().unwrap().to_number(),n);}assert_eq!(h.length,0.0);clean(&r);
    let(mut r,mut h)=fixture();h.length=3.0;h.values=vec![Some(Value::StringUnits(vec![0xd800])),Some(Value::Number(2.0)),Some(Value::Undefined)];r.execute("Array.prototype.reverse.call(native);",&mut h).unwrap();assert_eq!(h.events,["Glength","H0","G0","H2","G2","S0","S2"]);assert!(matches!(&h.values[0],Some(Value::Undefined)));assert!(matches!(&h.values[2],Some(Value::StringUnits(v)) if v==&vec![0xd800]));clean(&r);
    for n in [0.0,1.0]{let(mut r,mut h)=fixture();h.length=n;h.readonly=true;r.execute("if(Array.prototype.reverse.call(native)!==native)throw 'no-op identity';",&mut h).unwrap();assert_eq!(h.events,["Glength"]);clean(&r);}
}
#[test]
fn array_reverse_native_strict_readonly_and_delete_false_preserve_partial_mutations(){
    let(mut r,mut h)=fixture();h.readonly=true;let previous=r.strict;let e=r.array_reverse_function_receiver(Value::Host(1234),&mut h).unwrap_err();assert!(e.exception.is_some());assert_eq!(r.strict,previous);assert_eq!(h.events,["Glength","H0","G0","H3","G3"]);assert_eq!(h.values[0].as_ref().unwrap().to_number(),1.0);clean(&r);
    for upper in [false,true]{let(mut r,mut h)=fixture();h.length=2.0;h.values=if upper{vec![None,Some(Value::Number(2.0))]}else{vec![Some(Value::Number(1.0)),None]};h.delete_false=true;let previous=r.strict;let e=r.array_reverse_function_receiver(Value::Host(1234),&mut h).unwrap_err();assert!(e.exception.is_some());assert_eq!(r.strict,previous);assert_eq!(h.events.last().map(String::as_str),Some(if upper{"D1"}else{"D0"}));if upper{assert_eq!(h.values[0].as_ref().unwrap().to_number(),2.0);assert!(h.values[1].is_some());}else{assert!(h.values[0].is_some());assert!(h.values[1].is_none());}clean(&r);h.delete_false=false;r.begin_job();r.execute("Array.prototype.reverse.call(native);",&mut h).unwrap();clean(&r);}
}
#[test]
fn array_reverse_native_each_has_get_set_delete_revocation_and_fresh_job(){
    for phase in ["H0","G0","H3","G3","S0","D0"]{let(mut r,mut h)=fixture();if phase=="D0"{h.length=2.0;h.values=vec![Some(Value::Number(1.0)),None];}h.revoke=Some(phase);let previous=r.strict;let e=r.array_reverse_function_receiver(Value::Host(1234),&mut h).unwrap_err();assert!(e.message.contains("access denied"),"{phase}: {e:?}");assert_eq!(h.events.last().map(String::as_str),Some(phase));assert_eq!(r.strict,previous);if phase=="S0"{assert_eq!(h.values[0].as_ref().unwrap().to_number(),4.0);assert_eq!(h.values[3].as_ref().unwrap().to_number(),4.0);}if phase=="D0"{assert!(h.values[0].is_none()&&h.values[1].is_none());}clean(&r);h.allowed=true;h.revoke=None;r.begin_job();r.execute("if(Array.prototype.reverse.call(native)!==native)throw 'authority recovery';",&mut h).unwrap();clean(&r);}
    let(mut r,mut h)=fixture();h.allowed=false;let e=r.execute("Array.prototype.reverse.call(native);",&mut h).unwrap_err();assert!(e.contains("access denied"),"{e}");assert!(h.events.is_empty());clean(&r);
}
#[test]
fn array_reverse_native_window_getters_setters_and_delete_revalidate(){
    for phase in 0..4{let(mut r,mut h)=fixture();h.window=true;r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();r.execute("var first=0,stored=undefined,later=0;Object.defineProperty(native,'length',{value:2,configurable:true});",&mut h).unwrap();
        if phase==3{h.values[0]=None;r.execute("Object.defineProperty(native,'1',{configurable:true,get:function(){Object.defineProperty(native,'0',{configurable:true,set:function(v){first++;stored=v;revoke();}});return 7;}});",&mut h).unwrap();}else{r.execute(match phase{0=>"Object.defineProperty(native,'0',{configurable:true,get:function(){first++;revoke();return 2;},set:function(v){stored=v;}});Object.defineProperty(native,'1',{configurable:true,get:function(){later++;return 1;},set:function(){later++;}});",1=>"Object.defineProperty(native,'0',{configurable:true,get:function(){return 2;},set:function(v){first++;stored=v;}});Object.defineProperty(native,'1',{configurable:true,get:function(){revoke();return 1;},set:function(){later++;}});",_=>"Object.defineProperty(native,'0',{configurable:true,get:function(){return 2;},set:function(v){first++;stored=v;revoke();}});Object.defineProperty(native,'1',{configurable:true,get:function(){return 1;},set:function(){later++;}});"},&mut h).unwrap();}
        let previous=r.strict;let e=r.execute("Array.prototype.reverse.call(native);",&mut h).unwrap_err();assert!(e.contains("access denied"),"phase{phase}: {e}");assert_eq!(r.strict,previous);clean(&r);h.allowed=true;r.begin_job();r.execute(match phase{0=>"if(first!==1||stored!==undefined||later)throw 'getter revocation';",1=>"if(first||stored!==undefined||later)throw 'upper getter reached setter';",2=>"if(first!==1||stored!==1||later)throw 'setter partial effect';",_=>"if(first!==1||stored!==7||!Object.hasOwn(native,'1'))throw 'delete crossed revoked access';"},&mut h).unwrap();r.execute("Object.defineProperty(native,'0',{value:2,writable:true,configurable:true});Object.defineProperty(native,'1',{value:1,writable:true,configurable:true});if(Array.prototype.reverse.call(native)!==native||native[0]!==1||native[1]!==2)throw 'Window recovery';",&mut h).unwrap();clean(&r);
    }
}
#[test]
fn array_reverse_native_fatal_read_write_delete_and_real_guard_recover(){
    for phase in ["G3","S3","D1"]{let(mut r,mut h)=fixture();if phase=="D1"{h.length=2.0;h.values=vec![None,Some(Value::Number(2.0))];}h.fail=Some(phase);r.execute("var caught=false,after=false;",&mut h).unwrap();let previous=r.strict;let e=r.execute("try{Array.prototype.reverse.call(native);}catch(e){caught=true;}after=true;",&mut h).unwrap_err();assert!(e.contains("operation failed"),"{e}");assert_eq!(r.strict,previous);clean(&r);if phase=="S3"{assert_eq!(h.values[0].as_ref().unwrap().to_number(),4.0);assert_eq!(h.values[3].as_ref().unwrap().to_number(),4.0);}h.fail=None;r.begin_job();r.execute("if(caught||after)throw 'fatal became catchable';Array.prototype.reverse.call(native);",&mut h).unwrap();clean(&r);}
    let(mut r,mut h)=fixture();let cap=r.limits.heap.array_length;r.limits.heap.array_length=2;r.begin_job();let e=r.execute("Array.prototype.reverse.call(native);",&mut h).unwrap_err();assert!(e.contains("Array-like length limit"),"{e}");assert_eq!(h.events,["Glength"]);clean(&r);r.limits.heap.array_length=cap;r.begin_job();r.execute("Array.prototype.reverse.call(native);",&mut h).unwrap();clean(&r);
}
#[test]
fn array_reverse_native_foreign_window_callee_error_and_native_caller(){
    let(mut r,mut h)=fixture();let realm=r.allocate_intrinsic_realm().unwrap();r.window_realms.insert(1234,Some(realm));let e=r.execute("Array.prototype.reverse.call(native);",&mut h).unwrap_err();assert!(e.contains("foreign Window"),"{e}");assert!(h.events.is_empty());clean(&r);
    let(mut r,mut h)=fixture();r.bind_browser_global(55).unwrap();let realm=r.allocate_intrinsic_realm().unwrap();for(name,key)in[("ChildReverse","reverse"),("ChildTypeError","TypeError")]{let v=r.with_intrinsic_realm(Some(realm),|r|{if key=="TypeError"{return r.binding_value(r.global_environment,key);}let a=r.binding_value(r.global_environment,"Array")?;let p=r.read_property(&a,"prototype",&mut h)?;r.read_property(&p,key,&mut h)}).unwrap();r.define_global(name,v).unwrap();}h.readonly=true;r.execute("var caught;try{ChildReverse.call(native);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||caught instanceof TypeError||Object.getPrototypeOf([])!==Array.prototype)throw 'callee error/realm restore';",&mut h).unwrap();assert!(!h.callers.is_empty());assert!(h.callers.iter().all(|c|*c==Some(55)));assert_eq!(r.active_realm,None);clean(&r);h.readonly=false;h.callers.clear();r.native_access_caller=Some(Some(999));r.begin_job();r.execute("ChildReverse.call(native);",&mut h).unwrap();assert!(h.callers.iter().all(|c|*c==Some(999)));assert!(!h.callers.is_empty());assert_eq!(r.native_access_caller,Some(Some(999)));clean(&r);
}

#[test]
fn array_reverse_native_owned_payload_move_budget_and_real_post_delete_refusal(){
    for upper in [false,true]{let(mut r,mut h)=fixture();let payload=Value::StringUnits(vec![0xd800;8192]);let bytes=payload.bytes();h.length=2.0;h.values=if upper{vec![None,Some(payload)]}else{vec![Some(payload),None]};r.begin_job();r.copy_bytes=2*bytes+1024;let previous=r.strict;let result=r.array_reverse_function_receiver(Value::Host(1234),&mut h).unwrap();assert!(matches!(result,Value::Host(1234)));assert_eq!(r.strict,previous);assert!(h.values[usize::from(upper)].is_none());assert!(matches!(&h.values[usize::from(!upper)],Some(Value::StringUnits(v)) if v.len()==8192&&v.iter().all(|u|*u==0xd800)));assert!(r.copy_bytes<1024);clean(&r);}
    let(mut r,mut h)=fixture();let payload=Value::StringUnits(vec![0xd800;8192]);let bytes=payload.bytes();h.length=2.0;h.values=vec![Some(payload),None];h.readonly=true;r.begin_job();r.copy_bytes=2*bytes+1024;let previous=r.strict;let error=r.array_reverse_function_receiver(Value::Host(1234),&mut h).unwrap_err();assert!(error.exception.is_some(),"{error:?}");assert_eq!(r.strict,previous);assert_eq!(h.events,["Glength","H0","G0","H1","D0"]);assert!(h.values.iter().all(Option::is_none));clean(&r);h.readonly=false;r.begin_job();r.execute("if(Array.prototype.reverse.call(native)!==native)throw 'postdelete fresh job';",&mut h).unwrap();clean(&r);
}
