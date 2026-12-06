//! Original native flatten traversal, authority, realm and recovery witnesses.
use super::*;
struct Native {
    length: Value, values: [Option<Value>;3], events: Vec<String>, callers: Vec<Option<u32>>,
    allowed: bool, revoke_has: bool, revoke_get: bool, mutate: bool, fail: Option<&'static str>, window: bool,
}
impl Default for Native {
    fn default()->Self { Self {length:Value::Number(3.0),values:[None,None,Some(Value::Number(3.0))],events:Vec::new(),callers:Vec::new(),allowed:true,revoke_has:false,revoke_get:false,mutate:false,fail:None,window:false} }
}
impl Host for Native {
    fn owns_property(&self,handle:u32,_:&str)->bool{handle==1234&&!self.window}
    fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
    fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("Native flat access denied".into())}}
    fn get_with_caller(&mut self,caller:Option<u32>,handle:u32,name:&str)->Result<Value,String>{self.callers.push(caller);self.get(handle,name)}
    fn get(&mut self,handle:u32,name:&str)->Result<Value,String>{
        assert_eq!(handle,1234);self.events.push(format!("G{name}"));if self.fail==Some(name){return Err("Native flat Get failed".into());}
        if name=="length"{return Ok(self.length.clone());}
        let index=name.parse::<usize>().expect("native constructor/species must not be read");
        if index==0 {if self.revoke_get{self.allowed=false;}if self.mutate{self.length=Value::Number(0.0);self.values[1]=Some(Value::Number(4.0));self.values[2]=Some(Value::Number(5.0));}}
        Ok(self.values.get(index).and_then(Clone::clone).unwrap_or(Value::Undefined))
    }
    fn has(&mut self,handle:u32,name:&str)->Result<bool,String>{assert_eq!(handle,1234);self.events.push(format!("H{name}"));if self.fail==Some("has"){return Err("Native flat Has failed".into());}if name=="0"&&self.revoke_has{self.allowed=false;}Ok(name.parse::<usize>().ok().and_then(|i|self.values.get(i)).is_some_and(Option::is_some))}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("flatten must not write native source")}
    fn call(&mut self,handle:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((handle,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
}
fn fixture()->(Runtime,Native){let mut r=Runtime::for_capacity_test();r.define_global("native",Value::Host(1234)).unwrap();let mut h=Native::default();let child=r.execute("var child=[1,,2];child;",&mut h).unwrap();h.values[0]=Some(child);(r,h)}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.array_flat_workspace_bytes,0);}
#[test]
fn array_flat_native_sparse_depths_exact_trace_and_live_outer_nested_values(){
    for (depth,expected) in [("0","a.length!==2||a[0]!==child||a[1]!==3"),("1","a.join()!=='1,2,3'"),("Infinity","a.join()!=='1,2,3'"),("-1","a.length!==2||a[0]!==child"),("NaN","a.length!==2||a[0]!==child")] {
        let(mut r,mut h)=fixture();r.execute(&format!("var a=Array.prototype.flat.call(native,{depth});if(!Array.isArray(a)||{expected})throw 'depth/hole';"),&mut h).unwrap();assert_eq!(h.events,["Glength","H0","G0","H1","H2","G2"]);clean(&r);
    }
    let(mut r,mut h)=fixture();h.mutate=true;r.execute("Object.defineProperty(child,'0',{get:function(){child[2]=7;child[3]=99;return 6;}});var a=Array.prototype.flat.call(native);if(a.join()!=='6,7,4,5'||child.length!==4)throw 'captured/live outer and nested';",&mut h).unwrap();assert_eq!(h.events,["Glength","H0","G0","H1","G1","H2","G2"]);clean(&r);
}
#[test]
fn array_flat_native_mapper_only_first_level_identity_arrays_only_and_own_results(){
    let(mut r,mut h)=fixture();r.execute("var marker={length:1,0:'not flattened'},seen='',thisArg={};Object.defineProperty(Array.prototype,'0',{configurable:true,set:function(){throw 'prototype setter';}});var a=Array.prototype.flatMap.call(native,function(v,i,s){'use strict';if(this!==thisArg||s!==native||arguments.length!==3)throw 'mapper identity';seen+=i;return i===0?[v,marker]:[v];},thisArg);delete Array.prototype[0];var d=Object.getOwnPropertyDescriptor(a,'0');if(seen!=='02'||a.length!==3||a[0]!==child||a[1]!==marker||a[2]!==3||!d.writable||!d.enumerable||!d.configurable)throw 'one mapper level and own data';",&mut h).unwrap();assert_eq!(h.events,["Glength","H0","G0","H1","H2","G2"]);clean(&r);
}
#[test]
fn array_flat_native_length_conversion_depth_mapper_order_empty_abrupt_and_species(){
    for method in ["flat","flatMap"] {
        let(mut r,mut h)=fixture();h.length=r.execute("var marker={},log='';var lengthValue={valueOf:function(){log+='L';return 0;}};lengthValue;",&mut h).unwrap();
        let code=if method=="flat"{"var a=Array.prototype.flat.call(native,{valueOf:function(){log+='D';return Infinity;}});if(log!=='LD'||a.length!==0)throw 'length/depth order';"}else{"var caught;try{Array.prototype.flatMap.call(native,null);}catch(e){caught=e;}if(!(caught instanceof TypeError)||log!=='L')throw 'mapper validation order';"};r.execute(code,&mut h).unwrap();assert_eq!(h.events,["Glength"]);clean(&r);
    }
    let(mut r,mut h)=fixture();r.execute("var marker={},caught;try{Array.prototype.flat.call(native,{valueOf:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'depth abrupt identity';caught=undefined;try{Array.prototype.flatMap.call(native,function(){throw marker;});}catch(e){caught=e;}if(caught!==marker)throw 'mapper abrupt identity';",&mut h).unwrap();clean(&r);r.begin_job();r.execute("if(Array.prototype.flat.call(native).join()!=='1,2,3')throw 'abrupt recovery';",&mut h).unwrap();clean(&r);
}
#[test]
fn array_flat_native_owner_has_get_and_mapper_revocation_recover(){
    for phase in 0..4 {
        let(mut r,mut h)=fixture();r.define_host_function("revoke",1234,"revoke").unwrap();h.allowed=phase!=0;h.revoke_has=phase==1;h.revoke_get=phase==2;
        let code=if phase==3{"Array.prototype.flatMap.call(native,function(v){revoke();return [v];});"}else{"Array.prototype.flat.call(native);"};let e=r.execute(code,&mut h).unwrap_err();assert!(e.contains("access denied"),"{e}");let expected=match phase{0=>vec![],1=>vec!["Glength","H0"],_=>vec!["Glength","H0","G0"]};assert_eq!(h.events,expected);clean(&r);
        h.allowed=true;h.revoke_has=false;h.revoke_get=false;r.begin_job();r.execute("if(Array.prototype.flat.call(native).join()!=='1,2,3')throw 'owner recovery';",&mut h).unwrap();clean(&r);
    }
}
#[test]
fn array_flat_native_window_ordinary_getter_and_depth_callbacks_revalidate(){
    for depth in [false,true] {
        let(mut r,mut h)=fixture();h.window=true;r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();
        r.execute("var first=0,later=0;Object.defineProperty(native,'length',{value:2,configurable:true});Object.defineProperty(native,'0',{configurable:true,get:function(){first++;revoke();return [7];}});Object.defineProperty(native,'1',{configurable:true,get:function(){later++;return [8];}});",&mut h).unwrap();
        let e=r.execute(if depth{"Array.prototype.flat.call(native,{valueOf:function(){revoke();return 1;}});"}else{"Array.prototype.flat.call(native);"},&mut h).unwrap_err();assert!(e.contains("access denied"),"{e}");clean(&r);
        h.allowed=true;r.begin_job();r.execute(&format!("if(first!=={}||later!==0)throw 'later callback entered';Object.defineProperty(native,'0',{{value:[7],configurable:true}});if(Array.prototype.flat.call(native).join()!=='7,8')throw 'Window recovery';",if depth{0}else{1}),&mut h).unwrap();clean(&r);
    }
}
#[test]
fn array_flat_native_real_guards_fatal_has_get_mapper_and_fresh_job(){
    for fail in ["has","2"] {
        let(mut r,mut h)=fixture();h.fail=Some(fail);r.execute("var caught=false,after=false;",&mut h).unwrap();let e=r.execute("try{Array.prototype.flat.call(native);}catch(e){caught=true;}after=true;",&mut h).unwrap_err();assert!(e.contains(if fail=="has"{"Has failed"}else{"Get failed"}),"{e}");clean(&r);h.fail=None;r.begin_job();r.execute("if(caught||after||Array.prototype.flat.call(native).join()!=='1,2,3')throw 'fatal recovery';",&mut h).unwrap();clean(&r);
    }
    let(mut r,mut h)=fixture();let cap=r.limits.heap.array_length;r.limits.heap.array_length=2;r.begin_job();let e=r.execute("Array.prototype.flat.call(native);",&mut h).unwrap_err();assert!(e.contains("Array-like length limit"),"{e}");assert_eq!(h.events,["Glength"]);clean(&r);r.limits.heap.array_length=cap;
    let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let e=r.execute("Array.prototype.flatMap.call(native,function(v){while(true){}});",&mut h).unwrap_err();assert!(e.contains("2048"),"{e}");clean(&r);r.limits.steps=steps;r.begin_job();r.execute("if(Array.prototype.flatMap.call(native,function(v){return v;}).join()!=='1,2,3')throw 'fresh mapper';",&mut h).unwrap();clean(&r);
}
#[test]
fn array_flat_native_foreign_window_callee_arrays_errors_and_caller_restore(){
    let(mut r,mut h)=fixture();let realm=r.allocate_intrinsic_realm().unwrap();r.window_realms.insert(1234,Some(realm));let e=r.execute("Array.prototype.flat.call(native);",&mut h).unwrap_err();assert!(e.contains("foreign Window"),"{e}");assert!(h.events.is_empty());clean(&r);
    let(mut r,mut h)=fixture();r.bind_browser_global(55).unwrap();let realm=r.allocate_intrinsic_realm().unwrap();
    for(name,key)in[("ChildFlat","flat"),("ChildFlatMap","flatMap"),("ChildArray","Array"),("ChildTypeError","TypeError")]{let v=r.with_intrinsic_realm(Some(realm),|r|{if key=="Array"||key=="TypeError"{return r.binding_value(r.global_environment,key);}let a=r.binding_value(r.global_environment,"Array")?;let p=r.read_property(&a,"prototype",&mut h)?;r.read_property(&p,key,&mut h)}).unwrap();r.define_global(name,v).unwrap();}
    r.execute("var a=ChildFlat.call(native),b=ChildFlatMap.call(native,function(v,i,s){if(s!==native||Object.getPrototypeOf([])!==Array.prototype)throw 'caller mapper realm';return v;});if(a.join()!=='1,2,3'||b.join()!=='1,2,3'||Object.getPrototypeOf(a)!==ChildArray.prototype||Object.getPrototypeOf(b)!==ChildArray.prototype)throw 'callee Array';var caught;try{ChildFlatMap.call(native,null);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||caught instanceof TypeError)throw 'callee error';",&mut h).unwrap();assert!(!h.callers.is_empty());assert!(h.callers.iter().all(|c|*c==Some(55)));assert_eq!(r.active_realm,None);clean(&r);
    h.callers.clear();r.native_access_caller=Some(Some(999));r.execute("ChildFlat.call(native);",&mut h).unwrap();assert!(h.callers.iter().all(|c|*c==Some(999)));assert!(!h.callers.is_empty());assert_eq!(r.native_access_caller,Some(Some(999)));clean(&r);
}

#[test]
fn array_flat_native_revoked_leaf_depth_zero_positive_mapper_and_live_proxy(){
    for mapper in [false,true] {
        let(mut r,mut h)=fixture();let proxy=r.execute("var pair=Proxy.revocable({},{get:function(){throw 'IsArray must not trap';}}),revoked=pair.proxy;pair.revoke();revoked;",&mut h).unwrap();
        h.values[0]=Some(proxy);r.execute("var a=Array.prototype.flat.call(native,0);if(a.length!==2||a[0]!==revoked||a[1]!==3)throw 'zero depth revoked identity';",&mut h).unwrap();h.events.clear();
        if mapper { h.values[0]=Some(Value::Number(7.0)); }
        let source=if mapper{"var caught,calls=0;try{Array.prototype.flatMap.call(native,function(v,i,s){calls++;if(v!==7||i!==0||s!==native)throw 'mapper order';return revoked;});}catch(e){caught=e;}if(calls!==1||!(caught instanceof TypeError))throw 'mapper IsArray revoked';"}else{"var caught;try{Array.prototype.flat.call(native);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'positive IsArray revoked';"};r.execute(source,&mut h).unwrap();assert_eq!(h.events,["Glength","H0","G0"]);clean(&r);
        let live=r.execute("var live=new Proxy({0:99,length:1},{get:function(){throw 'non-array Proxy must not be read';}});live;",&mut h).unwrap();h.values[0]=Some(live);r.begin_job();r.execute("var a=Array.prototype.flat.call(native,Infinity);if(a.length!==2||a[0]!==live||a[1]!==3)throw 'live Proxy leaf recovery';",&mut h).unwrap();clean(&r);
    }
}
