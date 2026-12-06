//! Original native concat identity, sparse traversal, authority and recovery witnesses.
use super::*;

struct Native {
    events: Vec<String>,
    callers: Vec<Option<u32>>,
    allowed: bool,
    length: f64,
    revoke_has: bool,
    revoke_get: bool,
    mutate: bool,
    live_tail: bool,
    fail: Option<&'static str>,
}
impl Default for Native {
    fn default() -> Self { Self { events:Vec::new(),callers:Vec::new(),allowed:true,length:3.0,revoke_has:false,revoke_get:false,mutate:false,live_tail:false,fail:None } }
}
impl Host for Native {
    fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
    fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed {Ok(())}else{Err("Native concat access denied".into())}}
    fn get_with_caller(&mut self,caller:Option<u32>,handle:u32,name:&str)->Result<Value,String>{self.callers.push(caller);self.get(handle,name)}
    fn get(&mut self,handle:u32,name:&str)->Result<Value,String>{
        assert_eq!(handle,1234);self.events.push(format!("G{name}"));
        if self.fail==Some(name){return Err("Native concat Get failed".into());}
        match name {
            "length"=>Ok(Value::Number(self.length)),
            "0"=>{if self.revoke_get{self.allowed=false;}if self.mutate{self.length=0.0;self.live_tail=true;}Ok(Value::String("first".into()))},
            "2"=>Ok(if self.live_tail{Value::String("live".into())}else{Value::StringUnits(vec![0xd800])}),
            _=>panic!("unexpected Get {name}"),
        }
    }
    fn has(&mut self,handle:u32,name:&str)->Result<bool,String>{
        assert_eq!(handle,1234);self.events.push(format!("H{name}"));
        if self.fail==Some("has"){return Err("Native concat Has failed".into());}
        if name=="0"&&self.revoke_has{self.allowed=false;}
        Ok(matches!(name,"0"|"2"))
    }
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("concat must not write native source")}
    fn call(&mut self,handle:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((handle,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
}
fn fixture()->(Runtime,Native){
    let mut r=Runtime::for_capacity_test();r.bind_host_object(1234,&[]).unwrap();r.define_global("native",Value::Host(1234)).unwrap();(r,Native::default())
}
fn spread(r:&mut Runtime,h:&mut Native){r.execute("native[Symbol.isConcatSpreadable]=true;",h).unwrap();h.events.clear();h.callers.clear();}

#[test]
fn array_concat_native_default_identity_and_explicit_false_skip_length_species(){
    let(mut r,mut h)=fixture();
    r.execute("var a=Array.prototype.concat.call(native,'tail');if(!Array.isArray(a)||a.length!==2||a[0]!==native||a[1]!=='tail'||Object.getPrototypeOf(a)!==Array.prototype)throw 'native default identity';native[Symbol.isConcatSpreadable]=false;a=Array.prototype.concat.call([],native);if(a.length!==1||a[0]!==native)throw 'native false spread';",&mut h).unwrap();
    assert!(h.events.is_empty());assert!(r.transient_registration_is_empty());
}
#[test]
fn array_concat_native_sparse_exact_has_get_order_and_captured_live_source(){
    for argument in [false,true]{for mutate in [false,true]{
        let(mut r,mut h)=fixture();spread(&mut r,&mut h);h.mutate=mutate;
        let source=if argument{"var a=Array.prototype.concat.call(['prefix'],native,'tail');"}else{"var a=Array.prototype.concat.call(native,'tail');"};
        r.execute(source,&mut h).unwrap();let offset=usize::from(argument);
        r.execute(&format!("if(!Array.isArray(a)||a.length!=={}||a[{}]!=='first'||Object.hasOwn(a,'{}')||a[{}]!=='tail')throw 'native sparse result';",4+offset,offset,1+offset,3+offset),&mut h).unwrap();
        r.execute(&format!("if({})throw 'native tail';",if mutate{format!("a[{}]!=='live'",2+offset)}else{format!("a[{}].charCodeAt(0)!==55296",2+offset)}),&mut h).unwrap();
        assert_eq!(h.events,["Glength","H0","G0","H1","H2","G2"]);assert_eq!(h.length,if mutate{0.0}else{3.0});assert!(r.transient_registration_is_empty());
    }}
}
#[test]
fn array_concat_native_owner_revocation_at_has_get_and_symbol_callback(){
    for phase in 0..3{
        let(mut r,mut h)=fixture();spread(&mut r,&mut h);
        if phase==0{h.allowed=false;}else if phase==1{h.revoke_has=true;}else{h.revoke_get=true;}
        if phase==0 {let before=r.objects.len();let error=r.array_concat_receiver(Value::Host(1234),&[],&mut h).unwrap_err();assert!(error.message.contains("access denied"),"{error:?}");assert_eq!(r.objects.len(),before);assert!(r.transient_registration_is_empty());}
        let e=r.execute("Array.prototype.concat.call(native);",&mut h).unwrap_err();assert!(e.contains("access denied"),"{e}");
        let expected=match phase{0=>vec![],1=>vec!["Glength","H0"],_=>vec!["Glength","H0","G0"]};assert_eq!(h.events,expected);assert!(r.transient_registration_is_empty());
        h.allowed=true;h.revoke_has=false;h.revoke_get=false;h.events.clear();r.begin_job();r.execute("if(Array.prototype.concat.call(native).length!==3)throw 'authority recovery';",&mut h).unwrap();assert_eq!(h.events,["Glength","H0","G0","H1","H2","G2"]);
    }
    let(mut r,mut h)=fixture();r.define_host_function("revoke",1234,"revoke").unwrap();
    r.execute("Object.defineProperty(native,Symbol.isConcatSpreadable,{configurable:true,get:function(){revoke();return true;}});",&mut h).unwrap();
    let e=r.execute("Array.prototype.concat.call(native);",&mut h).unwrap_err();assert!(e.contains("access denied"),"{e}");assert!(h.events.is_empty());assert!(r.transient_registration_is_empty());
    h.allowed=true;r.begin_job();r.execute("Object.defineProperty(native,Symbol.isConcatSpreadable,{value:false,configurable:true});if(Array.prototype.concat.call(native)[0]!==native)throw 'symbol recovery';",&mut h).unwrap();
}
#[test]
fn array_concat_native_foreign_window_and_initial_argument_owner_refused(){
    let(mut r,mut h)=fixture();
    r.execute("var seen=0,source=[],constructor={};Object.defineProperty(constructor,Symbol.species,{get:function(){seen++;return Array;}});source.constructor=constructor;var earlier={length:0};Object.defineProperty(earlier,Symbol.isConcatSpreadable,{get:function(){seen++;return true;}});",&mut h).unwrap();
    h.allowed=false;let e=r.execute("Array.prototype.concat.call(source,earlier,native);",&mut h).unwrap_err();assert!(e.contains("access denied"),"{e}");assert!(h.events.is_empty());assert!(r.transient_registration_is_empty());
    h.allowed=true;r.begin_job();r.execute("if(seen!==2||source.length!==0)throw 'argument checked out of order';",&mut h).unwrap();

    for argument in [false,true]{
        let(mut r,mut h)=fixture();let realm=r.allocate_intrinsic_realm().unwrap();r.window_realms.insert(1234,Some(realm));
        let e=r.execute(if argument{"Array.prototype.concat.call([],native);"}else{"Array.prototype.concat.call(native);"},&mut h).unwrap_err();assert!(e.contains("foreign Window"),"{e}");assert!(h.events.is_empty());assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_concat_native_real_guard_fatal_has_get_and_fresh_job_recovery(){
    for fail in ["has","2"]{
        let(mut r,mut h)=fixture();spread(&mut r,&mut h);r.execute("var caught=false,after=false;",&mut h).unwrap();h.fail=Some(fail);
        let e=r.execute("try{Array.prototype.concat.call(native);}catch(e){caught=true;}after=true;",&mut h).unwrap_err();assert!(e.contains(if fail=="has"{"Has failed"}else{"Get failed"}),"{e}");assert!(r.transient_registration_is_empty());
        h.fail=None;r.begin_job();r.execute("if(caught||after)throw 'fatal was catchable';if(Array.prototype.concat.call(native).length!==3)throw 'fresh copy';",&mut h).unwrap();assert!(r.transient_registration_is_empty());
    }
    let(mut r,mut h)=fixture();spread(&mut r,&mut h);let cap=r.limits.heap.array_length;r.limits.heap.array_length=2;r.begin_job();
    let e=r.execute("Array.prototype.concat.call(native);",&mut h).unwrap_err();assert!(e.contains("Array-like length limit"),"{e}");assert_eq!(h.events,["Glength"]);assert!(r.transient_registration_is_empty());
    r.limits.heap.array_length=cap;r.begin_job();h.length=f64::INFINITY;h.events.clear();
    r.execute("var caught=undefined;try{Array.prototype.concat.call(['prefix'],native);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'safe length maximum';",&mut h).unwrap();assert_eq!(h.events,["Glength"]);
    h.length=3.0;r.begin_job();r.execute("if(Array.prototype.concat.call(native).length!==3)throw 'guard recovery';",&mut h).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn array_concat_native_callee_array_and_preserved_native_caller(){
    let(mut r,mut h)=fixture();r.bind_browser_global(55).unwrap();let realm=r.allocate_intrinsic_realm().unwrap();
    for(name,key)in[("ChildConcat","concat"),("ChildArray","Array")]{let value=r.with_intrinsic_realm(Some(realm),|r|{let a=r.binding_value(r.global_environment,"Array")?;if key=="Array"{return Ok(a);}let p=r.read_property(&a,"prototype",&mut h)?;r.read_property(&p,key,&mut h)}).unwrap();r.define_global(name,value).unwrap();}
    spread(&mut r,&mut h);r.execute("var a=ChildConcat.call(native);if(a.length!==3||Object.getPrototypeOf(a)!==ChildArray.prototype||Object.getPrototypeOf([])!==Array.prototype)throw 'callee Array';",&mut h).unwrap();assert!(!h.callers.is_empty());assert!(h.callers.iter().all(|c|*c==Some(55)));assert_eq!(r.active_realm,None);assert!(r.transient_registration_is_empty());
}
