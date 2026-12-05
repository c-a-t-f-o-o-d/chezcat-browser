//! Strict prototype reflection through existing guarded internal operations.
use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}

#[test]
fn reflect_prototype_metadata_captured_identity_and_strict_object_targets() {
    Runtime::for_test().execute(r#"
var f=Reflect.getPrototypeOf,d=Object.getOwnPropertyDescriptor(Reflect,'getPrototypeOf');
if(typeof f!=='function'||f.name!=='getPrototypeOf'||f.length!==1||f.prototype!==undefined||f.toString().indexOf('[native code]')<0||d.value!==f||!d.writable||!d.configurable||d.enumerable)throw 'native metadata';
var caught;try{new f({});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';
for(var value of [undefined,null,0,true,'text',BigInt('0'),Symbol('primitive')]){caught=undefined;try{f(value);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'primitive target';}
var base={},o=Object.create(base),nil=Object.create(null),fn=function(){},ignored={toString:function(){throw 'coercion';}};o.toString=ignored.toString;
Reflect.getPrototypeOf=7;delete Reflect.getPrototypeOf;if(f.call(ignored,o,ignored)!==base||f(nil)!==null||f(fn)!==Function.prototype||f([])!==Array.prototype)throw 'ordinary identity';Object.defineProperty(Reflect,'getPrototypeOf',d);if(Reflect.getPrototypeOf!==f)throw 'captured restore';
"#, &mut NoHost).unwrap();
}

#[test]
fn reflect_prototype_proxy_dynamic_getter_trap_live_invariant_and_abrupt_identity() {
    let mut runtime=Runtime::for_test();runtime.execute(r#"
var base={},alt={},target=Object.create(base),trace='',parent={},handler=Object.create(parent),p=new Proxy(target,handler),marker={},caught;
Object.defineProperty(parent,'getPrototypeOf',{configurable:true,get:function(){if(this!==handler)throw 'getter receiver';trace+='g';return function(t){'use strict';if(this!==handler||t!==target||arguments.length!==1)throw 'trap inputs';trace+='t';return alt;};}});
if(Reflect.getPrototypeOf(p)!==alt||trace!=='gt')throw 'inherited dynamic trap';delete parent.getPrototypeOf;if(Reflect.getPrototypeOf(p)!==base)throw 'fallback';
handler.getPrototypeOf=function(){throw marker;};try{Reflect.getPrototypeOf(p);}catch(e){caught=e;}if(caught!==marker)throw 'abrupt identity';
handler.getPrototypeOf=function(t){Object.preventExtensions(t);return alt;};caught=undefined;try{Reflect.getPrototypeOf(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'live invariant';handler.getPrototypeOf=function(){return base;};if(Reflect.getPrototypeOf(p)!==base)throw 'truthful invariant';
handler.getPrototypeOf=function(){return 1;};caught=undefined;try{Reflect.getPrototypeOf(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'invalid result';handler.getPrototypeOf=1;caught=undefined;try{Reflect.getPrototypeOf(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'invalid trap';handler.getPrototypeOf=null;if(Reflect.getPrototypeOf(p)!==base)throw 'null fallback';
"#, &mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}
