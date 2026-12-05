use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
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
