//! Strict property presence without reading property values.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}

#[test]
fn reflect_has_metadata_capture_and_target_rejection_before_key_conversion(){
    Runtime::for_test().execute(r#"
var f=Reflect.has,d=Object.getOwnPropertyDescriptor(Reflect,'has');
if(typeof f!=='function'||f.name!=='has'||f.length!==2||f.prototype!==undefined||f.toString().indexOf('[native code]')<0||d.value!==f||!d.writable||!d.configurable||d.enumerable)throw 'native metadata';
var caught;try{new f({},'x');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';
var calls=0,key={};key[Symbol.toPrimitive]=function(){calls++;throw 'key conversion';};
for(var value of [undefined,null,0,true,'text',BigInt('0'),Symbol('primitive')]){caught=undefined;try{f(value,key);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'primitive target';}if(calls)throw 'key before target';
Reflect.has=7;delete Reflect.has;if(!f.call(key,{x:undefined},'x')||f({},'x'))throw 'captured identity';Object.defineProperty(Reflect,'has',d);if(Reflect.has!==f)throw 'restore';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_has_getter_free_presence_exact_keys_once_conversion_and_abrupt_identity(){
    Runtime::for_test().execute(r#"
var reads=0,parent={},o=Object.create(parent),raw=String.fromCharCode(120,0xd800),symbol=Symbol('key');
Object.defineProperty(parent,'inherited',{get:function(){reads++;throw 'getter';}});o.own=undefined;o[raw]=undefined;o[symbol]=undefined;o.undefined=undefined;
if(!Reflect.has(o,'own')||!Reflect.has(o,'inherited')||!Reflect.has(o,raw)||!Reflect.has(o,symbol)||!Reflect.has(o)||Reflect.has(o,raw+'x')||Reflect.has(o,'absent')||reads)throw 'presence without read';
var calls=0,key={};key[Symbol.toPrimitive]=function(hint){if(hint!=='string')throw 'hint';calls++;o.live=undefined;return 'live';};if(!Reflect.has(o,key)||calls!==1||reads)throw 'once live conversion';
var marker={},caught;key[Symbol.toPrimitive]=function(){throw marker;};try{Reflect.has(o,key);}catch(e){caught=e;}if(caught!==marker)throw 'abrupt identity';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_has_proxy_dynamic_traps_boolean_and_live_own_property_invariants(){
    let mut runtime=Runtime::for_test();runtime.execute(r#"
var target={},parent={},handler=Object.create(parent),p=new Proxy(target,handler),trace='',caught,marker={};
Object.defineProperty(parent,'has',{configurable:true,get:function(){if(this!==handler)throw 'getter receiver';trace+='g';return function(t,k){'use strict';if(this!==handler||t!==target||k!=='searched'||arguments.length!==2)throw 'trap inputs';trace+='t';return {};};}});
if(!Reflect.has(p,'searched')||trace!=='gt')throw 'dynamic trap';delete parent.has;target.present=undefined;if(!Reflect.has(p,'present')||Reflect.has(p,'absent'))throw 'fallback';
handler.has=function(){throw marker;};try{Reflect.has(p,'present');}catch(e){caught=e;}if(caught!==marker)throw 'abrupt identity';
Object.defineProperty(target,'fixed',{value:undefined,configurable:false});handler.has=function(){return 0;};caught=undefined;try{Reflect.has(p,'fixed');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'fixed invariant';
handler.has=function(t){Object.preventExtensions(t);return false;};caught=undefined;try{Reflect.has(p,'present');}catch(e){caught=e;}if(!(caught instanceof TypeError)||Reflect.has(p,'absent'))throw 'live extensibility invariant';
handler.has=1;caught=undefined;try{Reflect.has(p,'present');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'invalid trap';handler.has=null;if(!Reflect.has(p,'fixed'))throw 'null fallback';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}
