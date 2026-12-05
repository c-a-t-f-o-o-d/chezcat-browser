//! Boolean deletion preserves callback strictness and exact property keys.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}

#[test]
fn reflect_deletion_metadata_capture_and_target_before_key_conversion(){
 Runtime::for_test().execute(r#"
var f=Reflect.deleteProperty,d=Object.getOwnPropertyDescriptor(Reflect,'deleteProperty');
if(typeof f!=='function'||f.name!=='deleteProperty'||f.length!==2||f.prototype!==undefined||f.toString().indexOf('[native code]')<0||d.value!==f||!d.writable||!d.configurable||d.enumerable)throw 'native metadata';
var caught;try{new f({},'x');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';var calls=0,key={};key[Symbol.toPrimitive]=function(){calls++;throw 'conversion';};
for(var value of [undefined,null,0,true,'text',BigInt('0'),Symbol('primitive')]){caught=undefined;try{f(value,key);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'primitive target';}if(calls)throw 'key before target';
var o={x:1};Reflect.deleteProperty=7;delete Reflect.deleteProperty;if(f.call(key,o,'x')!==true||Object.hasOwn(o,'x'))throw 'captured identity';Object.defineProperty(Reflect,'deleteProperty',d);if(Reflect.deleteProperty!==f)throw 'restore';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_deletion_strict_boolean_exact_keys_once_conversion_and_callback_strictness(){
 let mut runtime=Runtime::for_test();runtime.execute(r#"
'use strict';var fixed={},o={gone:1},raw=String.fromCharCode(120,0xd800),symbol=Symbol('key'),calls=0;
Object.defineProperty(fixed,'x',{value:1});o[raw]=2;o[symbol]=3;
if(Reflect.deleteProperty(fixed,'x')!==false||Reflect.deleteProperty(o,'absent')!==true||!Reflect.deleteProperty(o,raw)||!Reflect.deleteProperty(o,symbol)||Object.hasOwn(o,raw)||Object.hasOwn(o,symbol))throw 'boolean exact deletion';
var key={};key[Symbol.toPrimitive]=function(hint){'use strict';calls++;if(hint!=='string')throw 'hint';var caught;try{delete fixed.x;}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'callback lost strictness';return 'gone';};
if(Reflect.deleteProperty(o,key)!==true||calls!==1||Object.hasOwn(o,'gone'))throw 'once conversion';var marker={},caught;key[Symbol.toPrimitive]=function(){throw marker;};try{Reflect.deleteProperty(o,key);}catch(e){caught=e;}if(caught!==marker||fixed.x!==1)throw 'abrupt identity';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn reflect_deletion_array_holes_boxed_string_typed_index_and_function_descriptor(){
 Runtime::for_test().execute(r#"
'use strict';var array=[1,2],typed=new Uint8Array(1),boxed=Object('x'),fn=function(){};Object.defineProperty(fn,'fixed',{value:1});
if(Reflect.deleteProperty(array,0)!==true||array.length!==2||Object.hasOwn(array,'0')||array[1]!==2||Reflect.deleteProperty(array,'length')!==false||Reflect.deleteProperty(typed,0)!==false||Reflect.deleteProperty(typed,1)!==true||Reflect.deleteProperty(boxed,0)!==false||Reflect.deleteProperty(fn,'fixed')!==false)throw 'existing exotic and function rules';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_deletion_unsupported_proxy_refusal_preserves_target_and_roots(){
 let mut runtime=Runtime::for_test();runtime.execute("var target={x:1},p=new Proxy(target,{});",&mut NoHost).unwrap();
 let error=runtime.execute("Reflect.deleteProperty(p,'x');",&mut NoHost).unwrap_err();
 assert!(error.contains("Proxy deleteProperty is not implemented"),"{error}");assert!(runtime.transient_registration_is_empty());
 runtime.begin_job();runtime.execute("if(target.x!==1||!Object.hasOwn(target,'x'))throw 'refused mutation';",&mut NoHost).unwrap();
}
