//! Original native mutating sort order, strict writes, authority and recovery witnesses.
use super::*;
struct Native {
    values: Vec<Option<Value>>, events: Vec<String>, callers: Vec<Option<u32>>,
    length: f64, allowed: bool, readonly: bool, window_properties: bool, revoke: Option<&'static str>,
    fail: Option<&'static str>, delete_false: bool,
}
impl Default for Native {
    fn default()->Self{Self{values:vec![Some(Value::Number(2.0)),None,Some(Value::Number(1.0)),Some(Value::Undefined)],events:Vec::new(),callers:Vec::new(),length:4.0,allowed:true,readonly:false,window_properties:false,revoke:None,fail:None,delete_false:false}}
}
impl Native {
    fn event(&mut self,name:String)->Result<(),String>{self.events.push(name.clone());if self.revoke==Some(name.as_str()){self.allowed=false;}if self.fail==Some(name.as_str()){Err("Native sort operation failed".into())}else{Ok(())}}
}
impl Host for Native {
    fn owns_property(&self,handle:u32,_:&str)->bool{handle==1234&&!self.window_properties}
    fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
    fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("Native sort access denied".into())}}
    fn readonly_property(&self,_:u32,name:&str)->bool{self.readonly&&name.parse::<usize>().is_ok()}
    fn get_with_caller(&mut self,caller:Option<u32>,handle:u32,name:&str)->Result<Value,String>{self.callers.push(caller);self.get(handle,name)}
    fn get(&mut self,handle:u32,name:&str)->Result<Value,String>{assert_eq!(handle,1234);self.event(format!("G{name}"))?;if name=="length"{return Ok(Value::Number(self.length));}let index=name.parse::<usize>().unwrap();Ok(self.values[index].clone().unwrap_or(Value::Undefined))}
    fn has(&mut self,handle:u32,name:&str)->Result<bool,String>{assert_eq!(handle,1234);self.event(format!("H{name}"))?;Ok(self.values[name.parse::<usize>().unwrap()].is_some())}
    fn set(&mut self,handle:u32,name:&str,value:Value)->Result<(),String>{assert_eq!(handle,1234);let index=name.parse::<usize>().expect("sort must not set native length");self.event(format!("S{name}"))?;self.values[index]=Some(value);Ok(())}
    fn delete(&mut self,handle:u32,name:&str)->Result<bool,String>{assert_eq!(handle,1234);let index=name.parse::<usize>().unwrap();self.event(format!("D{name}"))?;if self.delete_false{return Ok(false);}self.values[index]=None;Ok(true)}
    fn call(&mut self,handle:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!(handle,1234);if name=="revoke"{self.allowed=false;return Ok(Value::Undefined);}assert_eq!(name,"observe");assert_eq!(&self.events[..8],["Glength","H0","G0","H1","H2","G2","H3","G3"]);self.event("C".into())?;Ok(Value::Undefined)}
}
fn fixture()->(Runtime,Native){let mut r=Runtime::for_capacity_test();r.define_global("native",Value::Host(1234)).unwrap();r.define_host_function("observe",1234,"observe").unwrap();(r,Native::default())}
fn assert_sorted(h:&Native){assert_eq!(h.values[0].as_ref().unwrap().to_number(),1.0);assert_eq!(h.values[1].as_ref().unwrap().to_number(),2.0);assert!(matches!(&h.values[2],Some(Value::Undefined)));assert!(h.values[3].is_none());}

#[test]
fn array_sort_native_collect_compare_write_delete_order_identity_and_no_length_write(){
    let(mut r,mut h)=fixture();r.execute("if(Array.prototype.sort.call(native,function(a,b){observe();return a-b;})!==native)throw 'sort identity';",&mut h).unwrap();
    assert_eq!(h.events,["Glength","H0","G0","H1","H2","G2","H3","G3","C","S0","S1","S2","D3"]);assert_sorted(&h);assert!(r.transient_registration_is_empty());
}
#[test]
fn array_sort_native_default_raw_utf16_undefined_holes_and_nan_stability(){
    for nan in [false,true]{let(mut r,mut h)=fixture();h.values=vec![Some(Value::StringUnits(vec![0xdfff])),None,Some(Value::StringUnits(vec![0xd800])),Some(Value::Undefined)];
        r.execute(if nan{"Array.prototype.sort.call(native,function(){return NaN;});"}else{"Array.prototype.sort.call(native);"},&mut h).unwrap();
        let expected=if nan{[0xdfff,0xd800]}else{[0xd800,0xdfff]};for(i,unit)in expected.into_iter().enumerate(){assert_eq!(match h.values[i].as_ref().unwrap(){Value::StringUnits(units)=>units.clone(),_=>panic!("raw UTF16 lost")},vec![unit]);}assert!(matches!(&h.values[2],Some(Value::Undefined)));assert!(h.values[3].is_none());assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_sort_native_comparator_admission_before_access_and_per_operation_revocation(){
    let(mut r,mut h)=fixture();h.allowed=false;r.execute("var caught=undefined;try{Array.prototype.sort.call(native,7);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'comparator before authority';",&mut h).unwrap();assert!(h.events.is_empty());
    let e=r.execute("Array.prototype.sort.call(native);",&mut h).unwrap_err();assert!(e.contains("access denied"),"{e}");assert!(h.events.is_empty());assert!(r.transient_registration_is_empty());
    for phase in ["H0","G0","C","S0","D3"]{
        let(mut r,mut h)=fixture();h.revoke=Some(phase);if phase=="D3"{h.length=5.0;h.values.push(None);}
        let source=if phase=="D3"{"Array.prototype.sort.call(native);"}else{"Array.prototype.sort.call(native,function(a,b){observe();return a-b;});"};
        let e=r.execute(source,&mut h).unwrap_err();assert!(e.contains("access denied"),"{phase}: {e}");assert_eq!(h.events.last().map(String::as_str),Some(phase));assert!(r.transient_registration_is_empty());
        h.allowed=true;h.revoke=None;r.begin_job();r.execute("Array.prototype.sort.call(native);",&mut h).unwrap();if phase=="S0"{assert_eq!(h.values[0].as_ref().unwrap().to_number(),1.0);assert_eq!(h.values[1].as_ref().unwrap().to_number(),1.0);assert!(matches!(&h.values[2],Some(Value::Undefined)));assert!(h.values[3].is_none());}else{assert_sorted(&h);}assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_sort_native_strict_readonly_and_delete_false_preserve_partial_effects(){
    for readonly in [false,true]{let(mut r,mut h)=fixture();h.readonly=readonly;h.delete_false=!readonly;let strict=r.strict;
        r.execute("var caught=undefined;try{Array.prototype.sort.call(native,function(a,b){observe();return a-b;});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'strict native failure';",&mut h).unwrap();assert_eq!(r.strict,strict);assert!(r.transient_registration_is_empty());
        if readonly{let e=r.array_sort_function_receiver(Value::Host(1234),&[],&mut h).unwrap_err();assert!(e.exception.is_some());assert_eq!(r.strict,strict);assert!(r.transient_registration_is_empty());}
        if readonly{assert!(!h.events.iter().any(|e|e.starts_with('S')||e.starts_with('D')));assert_eq!(h.values[0].as_ref().unwrap().to_number(),2.0);}else{assert_eq!(h.events.last().map(String::as_str),Some("D3"));assert_eq!(h.values[0].as_ref().unwrap().to_number(),1.0);assert!(h.values[3].is_some());}
        h.readonly=false;h.delete_false=false;r.begin_job();r.execute("Array.prototype.sort.call(native);",&mut h).unwrap();assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_sort_native_fatal_partial_writes_and_fresh_job_recover(){
    for fail in ["G2","S1"]{let(mut r,mut h)=fixture();h.fail=Some(fail);r.execute("var caught=false,after=false;",&mut h).unwrap();let strict=r.strict;
        let e=r.execute("try{Array.prototype.sort.call(native);}catch(e){caught=true;}after=true;",&mut h).unwrap_err();assert!(e.contains("operation failed"),"{e}");assert_eq!(r.strict,strict);assert!(r.transient_registration_is_empty());
        if fail=="S1"{assert_eq!(h.values[0].as_ref().unwrap().to_number(),1.0);assert_eq!(h.events.last().map(String::as_str),Some("S1"));}else{assert!(!h.events.iter().any(|e|e.starts_with('S')));}
        h.fail=None;r.begin_job();r.execute("if(caught||after)throw 'fatal became catchable';Array.prototype.sort.call(native);",&mut h).unwrap();assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_sort_native_guard_foreign_window_callee_errors_and_native_caller(){
    let(mut r,mut h)=fixture();let cap=r.limits.heap.array_length;r.limits.heap.array_length=2;r.begin_job();let e=r.execute("Array.prototype.sort.call(native);",&mut h).unwrap_err();assert!(e.contains("Array-like length limit"),"{e}");assert_eq!(h.events,["Glength"]);assert!(r.transient_registration_is_empty());r.limits.heap.array_length=cap;r.begin_job();r.execute("Array.prototype.sort.call(native);",&mut h).unwrap();assert_sorted(&h);
    let(mut r,mut h)=fixture();let realm=r.allocate_intrinsic_realm().unwrap();r.window_realms.insert(1234,Some(realm));let e=r.execute("Array.prototype.sort.call(native);",&mut h).unwrap_err();assert!(e.contains("foreign Window"),"{e}");assert!(h.events.is_empty());
    let(mut r,mut h)=fixture();r.bind_browser_global(55).unwrap();let realm=r.allocate_intrinsic_realm().unwrap();
    for(name,key)in[("ChildSort","sort"),("ChildTypeError","TypeError")]{let value=r.with_intrinsic_realm(Some(realm),|r|{if key=="TypeError"{return r.binding_value(r.global_environment,key);}let a=r.binding_value(r.global_environment,"Array")?;let p=r.read_property(&a,"prototype",&mut h)?;r.read_property(&p,key,&mut h)}).unwrap();r.define_global(name,value).unwrap();}
    h.readonly=true;r.execute("var calls=0,caught=undefined;try{ChildSort.call(native,function(a,b){calls++;if(Object.getPrototypeOf([])!==Array.prototype)throw 'caller realm';return a-b;});}catch(e){caught=e;}if(!calls||!(caught instanceof ChildTypeError)||caught instanceof TypeError)throw 'callee native write error';",&mut h).unwrap();assert!(!h.callers.is_empty());assert!(h.callers.iter().all(|c|*c==Some(55)));assert_eq!(r.active_realm,None);assert!(r.transient_registration_is_empty());
}

#[test]
fn array_sort_native_current_window_comparator_setter_and_delete_revalidation(){
    for phase in 0..3{
        let(mut r,mut h)=fixture();h.window_properties=true;r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();
        r.execute("var entered=0,stored=undefined,later=0;Object.defineProperty(native,'length',{value:2,configurable:true});",&mut h).unwrap();
        if phase==2{
            h.values[0]=None;
            r.execute("Object.defineProperty(native,'1',{configurable:true,get:function(){Object.defineProperty(native,'0',{configurable:true,set:function(v){entered++;stored=v;revoke();}});return 7;}});",&mut h).unwrap();
        }else{
            r.execute(if phase==0{"Object.defineProperty(native,'0',{configurable:true,get:function(){return 2;},set:function(v){entered++;stored=v;}});Object.defineProperty(native,'1',{configurable:true,get:function(){return 1;},set:function(){later++;}});"}else{"Object.defineProperty(native,'0',{configurable:true,get:function(){return 2;},set:function(v){entered++;stored=v;revoke();}});Object.defineProperty(native,'1',{configurable:true,get:function(){return 1;},set:function(){later++;}});"},&mut h).unwrap();
        }
        let error=r.execute(if phase==0{"Array.prototype.sort.call(native,function(a,b){revoke();return a-b;});"}else{"Array.prototype.sort.call(native);"},&mut h).unwrap_err();assert!(error.contains("access denied"),"phase {phase}: {error}");if phase==2{assert_eq!(h.events,["H0"]);}else{assert!(h.events.is_empty());}assert!(r.transient_registration_is_empty());
        h.allowed=true;r.begin_job();
        r.execute(match phase{0=>"if(entered||stored!==undefined||later)throw 'revoked comparator reached setter';",1=>"if(entered!==1||stored!==1||later)throw 'setter effect or later suppression';",_=>"if(entered!==1||stored!==7||!Object.hasOwn(native,'1'))throw 'delete crossed revoked authority';"},&mut h).unwrap();
        r.execute("Object.defineProperty(native,'0',{value:2,writable:true,configurable:true});Object.defineProperty(native,'1',{value:1,writable:true,configurable:true});if(Array.prototype.sort.call(native)!==native||native[0]!==1||native[1]!==2)throw 'Window fresh sort';",&mut h).unwrap();assert!(r.transient_registration_is_empty());
    }
}
