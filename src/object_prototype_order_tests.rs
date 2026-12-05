//! Original isPrototypeOf receiver-order and native authority witnesses.
use super::*;
use std::cell::Cell;

struct Native {
    owner: u32,
    allowed: bool,
    enabled: bool,
    probes: Cell<usize>,
    accesses: Cell<usize>,
    ancestry: Cell<usize>,
}
impl Native {
    fn new() -> Self { Self { owner:77, allowed:true, enabled:true, probes:Cell::new(0), accesses:Cell::new(0), ancestry:Cell::new(0) } }
}
impl Host for Native {
    fn native_access_owner(&self, h:u32)->Option<u32> { assert_eq!(h,42); self.probes.set(self.probes.get()+1); Some(self.owner) }
    fn validate_window_access(&self,_:Option<u32>,_:u32)->Result<(),String> { self.accesses.set(self.accesses.get()+1); if self.allowed {Ok(())} else {Err("prototype owner denied".into())} }
    fn native_ancestry_inspection(&self,h:u32)->bool { assert_eq!(h,42); self.enabled }
    fn instance_ancestry(&self,h:u32)->Option<NativeAncestry> { assert_eq!(h,42); self.ancestry.set(self.ancestry.get()+1); Some(NativeAncestry{window:77,constructor:None}) }
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected getter")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected setter")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}

#[test]
fn object_prototype_order_nullish_receiver_precedes_native_capability_probes() {
    let mut r=Runtime::for_test(); let mut host=Native::new(); host.allowed=false; host.owner=88;
    for receiver in [Value::Null,Value::Undefined] {
        let error=r.object_method("isPrototypeOf",receiver,&[Value::Host(42)],&mut host).unwrap_err();
        assert!(matches!(error.exception.as_deref(),Some(Exception::Error("TypeError"))));
        assert_eq!((host.probes.get(),host.accesses.get(),host.ancestry.get()),(0,0,0));
    }
    assert!(r.transient_registration_is_empty());
}

#[test]
fn object_prototype_order_receiver_boxing_refusal_precedes_native_inspection() {
    for receiver in [Value::Number(1.0),Value::Bool(true),Value::String("x".into())] {
        let mut r=Runtime::for_test();let mut host=Native::new();let heap=r.limits.heap;
        r.limits.heap.objects=r.objects.len();r.begin_job();
        let error=r.object_method("isPrototypeOf",receiver.clone(),&[Value::Host(42)],&mut host).unwrap_err();
        assert!(error.message.contains("Object identity limit"),"{}",error.message);
        assert_eq!(host.probes.get(),0);assert!(r.transient_registration_is_empty());
        r.limits.heap=heap;r.begin_job();r.bind_browser_global(77).unwrap();
        assert!(matches!(r.object_method("isPrototypeOf",receiver,&[Value::Host(42)],&mut host).unwrap(),Value::Bool(false)));
        assert!(host.probes.get()>0);
    }
}

#[test]
fn object_prototype_order_native_denial_revocation_and_native_receiver_remain_checked() {
    let mut r=Runtime::for_test();r.bind_browser_global(77).unwrap();let mut host=Native::new();
    let receiver=Value::Object(r.object_prototype.unwrap());
    assert!(matches!(r.object_method("isPrototypeOf",receiver.clone(),&[Value::Host(42)],&mut host).unwrap(),Value::Bool(true)));
    host.owner=88;host.allowed=false;
    for receiver in [receiver.clone(),Value::Host(99)] {
        let before=host.probes.get();let error=r.object_method("isPrototypeOf",receiver,&[Value::Host(42)],&mut host).unwrap_err();
        assert!(error.message.contains("prototype owner denied"));assert!(host.probes.get()>before);
    }
    host.owner=77;host.allowed=true;host.enabled=false;
    let error=r.object_method("isPrototypeOf",receiver.clone(),&[Value::Host(42)],&mut host).unwrap_err();
    assert!(error.message.contains("ancestry inspection"));
    host.enabled=true;
    assert!(matches!(r.object_method("isPrototypeOf",receiver,&[Value::Host(42)],&mut host).unwrap(),Value::Bool(true)));
    assert!(r.transient_registration_is_empty());
}

#[test]
fn object_prototype_order_nonobject_candidates_and_proxy_abrupt_reentrancy() {
    let mut r=Runtime::for_test();r.execute(r#"
var f=Object.prototype.isPrototypeOf,calls=0,poison={valueOf:function(){throw 'boxed conversion';},toString:function(){throw 'boxed conversion';}};
for(var value of [undefined,null,false,1,'x',BigInt(1),Symbol('x')])if(f.call(null,value)!==false||f.call(undefined,value)!==false)throw 'early candidate';
var marker={},p=new Proxy({},{getPrototypeOf:function(){calls++;throw marker;}}),caught;
try{f.call(null,p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'receiver before proxy';
caught=undefined;try{f.call(poison,p);}catch(e){caught=e;}if(caught!==marker||calls!==1)throw 'proxy identity';
var proto={},pair=Proxy.revocable(Object.create(proto),{getPrototypeOf:function(t){pair.revoke();return Object.getPrototypeOf(t);}});
if(!f.call(proto,pair.proxy))throw 'active captured ancestry';caught=undefined;try{f.call(proto,pair.proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'later revoked ancestry';
if(f.call(proto,proto)||!f.call(proto,Object.create(proto))||f.call({},Object.create(null)))throw 'actual chain';
"#,&mut Native::new()).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn object_prototype_order_borrowed_intrinsic_realm_uses_actual_native_owner() {
    let mut r=Runtime::for_capacity_test();r.bind_browser_global(77).unwrap();let realm=r.allocate_intrinsic_realm().unwrap();
    let child=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"Object")).unwrap();
    r.define_global("ChildObject",child).unwrap();let child_error=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"TypeError")).unwrap();r.define_global("ChildTypeError",child_error).unwrap();r.define_global("native",Value::Host(42)).unwrap();let mut host=Native::new();
    r.execute("var f=ChildObject.prototype.isPrototypeOf;if(!f.call(Object.prototype,native)||f.call(ChildObject.prototype,native))throw 'owner ancestry';var caught;try{f.call(null,native);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'builtin error realm/caller restore';",&mut host).unwrap();
    assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}

#[test]
fn object_prototype_order_fatal_ancestry_callback_restores_roots_and_prior_effects() {
    let mut r=Runtime::for_test();r.execute("var kept=0,pair=Proxy.revocable({},{getPrototypeOf:function(){pair.revoke();kept=7;while(true){}}});",&mut Native::new()).unwrap();
    let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let error=r.execute("Object.prototype.isPrototypeOf.call({},pair.proxy);",&mut Native::new()).unwrap_err();
    assert!(error.contains("2048"),"{error}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();
    r.execute("var caught;try{Object.prototype.isPrototypeOf.call({},pair.proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||kept!==7||!Object.prototype.isPrototypeOf.call(Object.prototype,{}))throw 'fresh recovery';",&mut Native::new()).unwrap();assert!(r.transient_registration_is_empty());
}
