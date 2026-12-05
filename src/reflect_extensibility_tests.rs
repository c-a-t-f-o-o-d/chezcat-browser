use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}

#[test]
fn reflect_prevention_metadata_identity_primitive_rejection_and_ordinary_state(){
    Runtime::for_test().execute(r#"
var f=Reflect.preventExtensions,d=Object.getOwnPropertyDescriptor(Reflect,'preventExtensions');
if(typeof f!=='function'||f.name!=='preventExtensions'||f.length!==1||f.prototype!==undefined||f.toString().indexOf('[native code]')<0||d.value!==f||!d.writable||!d.configurable||d.enumerable)throw 'native metadata';
var caught;try{new f({});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';
for(var value of [undefined,null,0,true,'text',BigInt('0'),Symbol('primitive')]){caught=undefined;try{f(value);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'primitive target';}
var o={},fn=function(){},ignored={toString:function(){throw 'coercion';}};Reflect.preventExtensions=7;delete Reflect.preventExtensions;
if(f.call(ignored,o,ignored)!==true||f(fn)!==true||Reflect.isExtensible(o)||Reflect.isExtensible(fn)||f(o)!==true)throw 'ordinary boolean state';Object.defineProperty(Reflect,'preventExtensions',d);if(Reflect.preventExtensions!==f)throw 'captured restore';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_prevention_proxy_boolean_refusal_live_invariant_and_abrupt_identity(){
    let mut runtime=Runtime::for_test();runtime.execute(r#"
var target={},handler={preventExtensions:function(t){'use strict';if(this!==handler||t!==target||arguments.length!==1)throw 'inputs';return false;}},p=new Proxy(target,handler),marker={},caught;
if(Reflect.preventExtensions(p)!==false||!Reflect.isExtensible(target))throw 'false refusal';handler.preventExtensions=function(){return true;};try{Reflect.preventExtensions(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||!Reflect.isExtensible(target))throw 'truthy invariant';
handler.preventExtensions=function(){throw marker;};caught=undefined;try{Reflect.preventExtensions(p);}catch(e){caught=e;}if(caught!==marker)throw 'abrupt identity';
handler.preventExtensions=function(t){Object.preventExtensions(t);return {};};if(Reflect.preventExtensions(p)!==true||Reflect.isExtensible(target))throw 'truthful success';handler.preventExtensions=undefined;if(Reflect.preventExtensions(p)!==true)throw 'fallback';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn reflect_prevention_window_properties_internal_false_and_proxy_fallback(){
    let mut runtime=Runtime::for_test();let target=match runtime.execute("var target={},p=new Proxy(target,{});target;",&mut NoHost).unwrap(){Value::Object(id)=>id,_=>panic!("ordinary storage")};
    runtime.objects[target].window_named_properties=true;
    runtime.execute(r#"
if(Reflect.preventExtensions(target)!==false||Reflect.preventExtensions(p)!==false||!Reflect.isExtensible(target)||!Reflect.isExtensible(p))throw 'internal false';
var caught;try{Object.preventExtensions(p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||!Reflect.isExtensible(target))throw 'Object throw on false';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn reflect_prevention_native_guard_once_and_legacy_refusal_without_backing(){
    struct IntegrityHost{queries:usize,legacy:bool}
    impl Host for IntegrityHost{
        fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
        fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
        fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
        fn unpreventable_extensions(&mut self,object:u32)->Result<bool,String>{assert_eq!(object,42);self.queries+=1;Ok(self.legacy)}
        fn expando_owner(&self,object:u32)->Option<u32>{(object==42).then_some(77)}
        fn native_access_owner(&self,object:u32)->Option<u32>{self.expando_owner(object)}
        fn instance_ancestry(&self,object:u32)->Option<NativeAncestry>{self.expando_owner(object).map(|window|NativeAncestry{window,constructor:None})}
        fn ordinary_integrity(&self,object:u32)->bool{object==42}
    }
    for legacy in [false,true]{
        let mut runtime=Runtime::for_test();runtime.bind_browser_global(77).unwrap();let mut host=IntegrityHost{queries:0,legacy};
        let result=runtime.reflect_prevent_extensions(&[Value::Host(42)],&mut host).unwrap();
        assert!(matches!(result,Value::Bool(value) if value==!legacy));
        assert_eq!(host.queries,1);assert_eq!(runtime.host_objects.contains_key(&42),!legacy);
        let state=runtime.reflect_is_extensible(&[Value::Host(42)],&mut host).unwrap();
        assert!(matches!(state,Value::Bool(value) if value==legacy));assert_eq!(host.queries,2);
        assert!(runtime.transient_registration_is_empty());
    }
}

#[test]
fn reflect_extensibility_metadata_captured_identity_override_and_restore(){
    Runtime::for_test().execute(r#"
var f=Reflect.isExtensible,d=Object.getOwnPropertyDescriptor(Reflect,'isExtensible');
if(typeof f!=='function'||f.name!=='isExtensible'||f.length!==1||f.prototype!==undefined||f.toString().indexOf('[native code]')<0)throw 'native metadata';
if(d.value!==f||!d.writable||!d.configurable||d.enumerable)throw 'method descriptor';
var caught;try{new f({});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';
Reflect.isExtensible=7;if(Reflect.isExtensible!==7||!f({}))throw 'captured override';delete Reflect.isExtensible;if(Reflect.isExtensible!==undefined||'isExtensible' in Reflect)throw 'resurrection';Object.defineProperty(Reflect,'isExtensible',d);if(Reflect.isExtensible!==f)throw 'restore';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_extensibility_primitive_rejection_ordinary_functions_and_no_coercion(){
    Runtime::for_test().execute(r#"
var f=Reflect.isExtensible;for(var value of [undefined,null,0,true,'text',BigInt('0'),Symbol('primitive')]){var caught=undefined;try{f(value);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'primitive target';}
var ignored={toString:function(){throw 'extra coercion';}},o={toString:function(){throw 'target coercion';}},fn=function(){};
if(f.call(ignored,o,ignored)!==true||f.apply(null,[fn,ignored])!==true)throw 'object target';Object.preventExtensions(o);Object.preventExtensions(fn);if(f(o)!==false||f(fn)!==false)throw 'ordinary state';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_extensibility_proxy_dynamic_traps_abrupt_identity_and_invariants(){
    let mut runtime=Runtime::for_test();runtime.execute(r#"
var target={},calls=0,marker={},handler={isExtensible:function(t){'use strict';if(this!==handler||t!==target||arguments.length!==1)throw 'inputs';calls++;return 1;}},p=new Proxy(target,handler);
if(Reflect.isExtensible(p)!==true||calls!==1)throw 'proxy trap';handler.isExtensible=function(){throw marker;};var caught;try{Reflect.isExtensible(p);}catch(e){caught=e;}if(caught!==marker)throw 'abrupt identity';
handler.isExtensible=function(t){Object.preventExtensions(t);return 0;};if(Reflect.isExtensible(p)!==false)throw 'live invariant';handler.isExtensible=function(){return true;};caught=undefined;try{Reflect.isExtensible(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'liar';handler.isExtensible=null;if(Reflect.isExtensible(p)!==false)throw 'fallback';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}
