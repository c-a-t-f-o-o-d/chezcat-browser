//! Strict own-descriptor reflection reuses guarded descriptor inspection.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
#[test]
fn reflect_own_descriptor_metadata_capture_and_object_validation_before_key(){
 Runtime::for_test().execute(r#"
var f=Reflect.getOwnPropertyDescriptor,d=Object.getOwnPropertyDescriptor(Reflect,'getOwnPropertyDescriptor');if(typeof f!=='function'||f.name!=='getOwnPropertyDescriptor'||f.length!==2||f.prototype!==undefined||f.toString().indexOf('[native code]')<0||d.value!==f||!d.writable||!d.configurable||d.enumerable)throw 'metadata';
var caught;try{new f({},'x');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';var calls=0,key={toString:function(){calls++;throw 'coerced';}};for(var bad of [undefined,null,0,true,'text',BigInt('0'),Symbol('primitive')]){caught=undefined;try{f(bad,key);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'strict object';}if(calls)throw 'conversion before target validation';
Reflect.getOwnPropertyDescriptor=7;delete Reflect.getOwnPropertyDescriptor;if(f.call(null,{x:17},'x').value!==17)throw 'captured entry';Object.defineProperty(Reflect,'getOwnPropertyDescriptor',d);
"#,&mut NoHost).unwrap();
}
#[test]
fn reflect_own_descriptor_getter_free_snapshot_flags_and_function_target(){
 Runtime::for_test().execute(r#"
var reads=0,get=function(){reads++;throw 'getter';},set=function(){throw 'setter';},parent={inherited:31},target=Object.create(parent);Object.defineProperty(target,'accessor',{get:get,set:set,enumerable:true,configurable:false});var d=Reflect.getOwnPropertyDescriptor(target,'accessor');if(d.get!==get||d.set!==set||!d.enumerable||d.configurable||Object.hasOwn(d,'value')||Object.hasOwn(d,'writable')||reads)throw 'accessor descriptor';
var marker={};Object.defineProperty(target,'data',{value:marker,writable:true,enumerable:false,configurable:true});d=Reflect.getOwnPropertyDescriptor(target,'data');if(d.value!==marker||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(d,'get'))throw 'data descriptor';d.value=7;if(Reflect.getOwnPropertyDescriptor(target,'data').value!==marker||Reflect.getOwnPropertyDescriptor(target,'inherited')!==undefined||Reflect.getOwnPropertyDescriptor(target,'missing')!==undefined)throw 'snapshot or inherited';
function fn(){}fn.x=41;if(Reflect.getOwnPropertyDescriptor(fn,'x').value!==41||Reflect.getOwnPropertyDescriptor(fn,'length').value!==0)throw 'function target';
"#,&mut NoHost).unwrap();
}
#[test]
fn reflect_own_descriptor_key_once_raw_utf16_symbols_and_abrupt_identity(){
 let mut r=Runtime::for_test();r.execute(r#"
var raw=String.fromCharCode(0xD800),symbol=Symbol('own'),marker={},target={},calls=0,key={toString:function(){calls++;return raw;}};target[raw]=17;target[symbol]=23;target.undefined=31;
if(Reflect.getOwnPropertyDescriptor(target,key).value!==17||calls!==1||Reflect.getOwnPropertyDescriptor(target,symbol).value!==23||Reflect.getOwnPropertyDescriptor(target).value!==31)throw 'key identity';var caught;try{Reflect.getOwnPropertyDescriptor(target,{toString:function(){target.effect=marker;throw marker;}});}catch(e){caught=e;}if(caught!==marker||target.effect!==marker)throw 'key abrupt effects';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn reflect_own_descriptor_proxy_nullish_order_getter_effects_and_guarded_traps(){
 let mut r=Runtime::for_test();r.execute(r#"
var target={x:17},log='',marker={},calls=0,handler={get getOwnPropertyDescriptor(){log+='g';if(this!==handler)throw 'lookup receiver';target.x=23;return null;}},proxy=new Proxy(target,handler),key={toString:function(){log+='k';return 'x';}};
var d=Reflect.getOwnPropertyDescriptor(proxy,key);if(d.value!==23||log!=='kg'||target.x!==23)throw 'live nullish entry order';var caught;Object.defineProperty(handler,'getOwnPropertyDescriptor',{configurable:true,get:function(){target.effect=marker;throw marker;}});try{Reflect.getOwnPropertyDescriptor(proxy,'x');}catch(e){caught=e;}if(caught!==marker||target.effect!==marker)throw 'getter abrupt identity';
Object.defineProperty(handler,'getOwnPropertyDescriptor',{configurable:true,writable:true,value:7});caught=undefined;try{Reflect.getOwnPropertyDescriptor(proxy,'x');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'noncallable trap';handler.getOwnPropertyDescriptor=function(){calls++;return undefined;};
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
 let error=r.execute("Reflect.getOwnPropertyDescriptor(proxy,'x');",&mut NoHost).unwrap_err();assert!(error.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{error}");assert!(r.transient_registration_is_empty());r.begin_job();r.execute("if(calls)throw 'unsupported trap executed';handler.getOwnPropertyDescriptor=undefined;if(Reflect.getOwnPropertyDescriptor(proxy,'x').value!==23)throw 'guard recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn reflect_own_descriptor_proxy_depth_refusal_and_fresh_job_recovery(){
 let mut r=Runtime::for_test();let proxy=r.execute("var calls=0,target={x:17},proxy=new Proxy(target,{get getOwnPropertyDescriptor(){calls++;return undefined;}});proxy;",&mut NoHost).unwrap();
 r.begin_job();r.call_depth=crate::javascript::MAX_CALL_DEPTH;let error=r.reflect_get_own_property_descriptor(&[proxy,Value::String("x".into())],&mut NoHost).unwrap_err();assert!(error.message.contains("Proxy operation call limit"),"{}",error.message);assert_eq!(r.call_depth,crate::javascript::MAX_CALL_DEPTH);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());
 r.call_depth=0;r.begin_job();r.execute("if(calls||Reflect.getOwnPropertyDescriptor(proxy,'x').value!==17||calls!==1)throw 'descriptor depth recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
