//! Boolean definition outcomes share the throwing API's checked machinery.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}

#[test]
fn reflect_define_property_metadata_and_strict_target_before_hooks() {
    Runtime::for_test().execute(r#"
var f=Reflect.defineProperty,d=Object.getOwnPropertyDescriptor(Reflect,'defineProperty');
if(typeof f!=='function'||f.name!=='defineProperty'||f.length!==3||f.prototype!==undefined||d.value!==f||!d.writable||!d.configurable||d.enumerable||f.toString().indexOf('[native code]')<0)throw 'metadata';
var caught,calls=0,key={toString:function(){calls++;throw 'key';}},attrs={get value(){calls++;throw 'attrs';}};
for(var bad of [undefined,null,0,true,'s',BigInt(0),Symbol('s')]){caught=undefined;try{f(bad,key,attrs);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'target';}if(calls)throw 'early hooks';
caught=undefined;try{new f({},'x',{});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructor';
Reflect.defineProperty=7;delete Reflect.defineProperty;var target={};if(f.call(null,target,'x',{value:17})!==true||target.x!==17)throw 'captured';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_define_property_ordered_descriptor_presence_and_inheritance() {
    Runtime::for_test().execute(r#"
var log='',target={},key={toString:function(){log+='k';return 'x';}},base={};
Object.defineProperty(base,'enumerable',{get:function(){log+='e';return true;}});
Object.defineProperty(base,'configurable',{get:function(){log+='c';return true;}});
Object.defineProperty(base,'value',{get:function(){log+='v';return 23;}});
Object.defineProperty(base,'writable',{get:function(){log+='w';return true;}});
var attrs=Object.create(base);if(Reflect.defineProperty(target,key,attrs)!==true||log!=='kecvw')throw 'order';
var d=Object.getOwnPropertyDescriptor(target,'x');if(d.value!==23||!d.writable||!d.enumerable||!d.configurable)throw 'flags';
if(!Reflect.defineProperty(target,'empty',{}))throw 'empty';d=Object.getOwnPropertyDescriptor(target,'empty');if(d.value!==undefined||d.writable||d.enumerable||d.configurable)throw 'defaults';
var seen='',handler={has:function(t,k){seen+='h'+k+';';return Reflect.has(t,k);},get:function(t,k,r){seen+='g'+k+';';return Reflect.get(t,k,r);}};
if(!Reflect.defineProperty(target,'proxy',new Proxy({value:31},handler))||target.proxy!==31||seen!=='henumerable;hconfigurable;hvalue;gvalue;hwritable;hget;hset;')throw 'descriptor internal methods';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_define_property_accessor_merge_without_invocation() {
    Runtime::for_test().execute(r#"
var calls=0,get=function(){calls++;throw 'getter';},set=function(){calls++;throw 'setter';},o={};
if(!Reflect.defineProperty(o,'x',{get:get,configurable:true})||!Reflect.defineProperty(o,'x',{set:set}))throw 'define';
var d=Object.getOwnPropertyDescriptor(o,'x');if(d.get!==get||d.set!==set||d.enumerable||!d.configurable||calls)throw 'merge';
if(!Reflect.defineProperty(o,'x',{configurable:false})||Reflect.defineProperty(o,'x',{get:undefined})!==false||!Reflect.defineProperty(o,'x',{get:get}))throw 'frozen accessor';
var caught;try{Object.defineProperty(o,'x',{get:undefined});}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'throwing API';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_define_property_closed_frozen_same_value_and_function_targets() {
    Runtime::for_test().execute(r#"
var o={};Object.preventExtensions(o);if(Reflect.defineProperty(o,'x',{value:1})!==false||Object.hasOwn(o,'x'))throw 'closed';
o={};Object.defineProperty(o,'x',{value:NaN});if(!Reflect.defineProperty(o,'x',{value:NaN})||Reflect.defineProperty(o,'x',{value:0})!==false||Reflect.defineProperty(o,'x',{writable:true})!==false||Reflect.defineProperty(o,'x',{configurable:true})!==false)throw 'frozen';
var z={};Object.defineProperty(z,'x',{value:0});if(Reflect.defineProperty(z,'x',{value:-0})!==false||!Reflect.defineProperty(z,'x',{value:0}))throw 'signed zero';
function f(){}if(!Reflect.defineProperty(f,'x',{value:37})||f.x!==37)throw 'function';
var caught;try{Object.defineProperty(o,'x',{value:0});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'object throw';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_define_property_symbol_and_raw_utf16_keys_keep_identity_and_refusals() {
    Runtime::for_test().execute(r#"
var raw=String.fromCharCode(0xD800),s=Symbol('x'),o={},calls=0,key={toString:function(){calls++;return raw;}};
if(!Reflect.defineProperty(o,key,{value:41})||calls!==1||o[raw]!==41||!Reflect.defineProperty(o,s,{value:43})||o[s]!==43)throw 'keys';
if(Reflect.defineProperty(o,raw,{value:42})!==false||Reflect.defineProperty(o,s,{value:44})!==false||o[raw]!==41||o[s]!==43)throw 'refusal';
var closed=Object.preventExtensions({});if(Reflect.defineProperty(closed,raw,{get:function(){}})!==false||Reflect.defineProperty(closed,s,{value:1})!==false)throw 'closed keys';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_define_property_array_length_partial_failure_and_conversion_errors() {
    Runtime::for_test().execute(r#"
var a=[1,2,3,4];Object.defineProperty(a,'1',{configurable:false});
if(Reflect.defineProperty(a,'length',{value:0,writable:false})!==false||a.length!==2||Object.hasOwn(a,'2')||Object.hasOwn(a,'3')||Object.getOwnPropertyDescriptor(a,'length').writable)throw 'partial truncation';
if(Reflect.defineProperty(a,'2',{value:9})!==false||a.length!==2||Object.hasOwn(a,'2'))throw 'readonly index';
var marker=new TypeError('author'),calls=0,caught;try{Reflect.defineProperty(a,'length',{value:{valueOf:function(){calls++;throw marker;}}});}catch(e){caught=e;}if(caught!==marker||calls!==1)throw 'author error';
caught=undefined;try{Reflect.defineProperty([], 'length',{value:1.5});}catch(e){caught=e;}if(!(caught instanceof RangeError))throw 'range';
var b=[];if(!Reflect.defineProperty(b,'2',{value:7})||b.length!==3||b[2]!==7)throw 'index growth';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_define_property_string_and_typed_numeric_exotic_outcomes() {
    Runtime::for_test().execute(r#"
var s=Object('ab');if(!Reflect.defineProperty(s,'0',{value:'a'})||Reflect.defineProperty(s,'0',{value:'b'})!==false||Reflect.defineProperty(s,'0',{writable:true})!==false)throw 'string';
var a=new Uint8Array(2);if(!Reflect.defineProperty(a,'0',{value:257})||a[0]!==1||Reflect.defineProperty(a,'2',{value:3})!==false||Reflect.defineProperty(a,'-0',{value:3})!==false||Reflect.defineProperty(a,'0',{writable:false})!==false||Reflect.defineProperty(a,'0',{get:function(){}})!==false)throw 'typed';
var marker=new TypeError('numeric conversion'),caught;try{Reflect.defineProperty(a,'0',{value:{valueOf:function(){throw marker;}}});}catch(e){caught=e;}if(caught!==marker||a[0]!==1)throw 'typed abrupt';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_define_property_abrupt_keys_descriptors_and_recovery() {
    let mut r=Runtime::for_test();r.execute(r#"
var o={},marker=new TypeError('author'),caught,log='';try{Reflect.defineProperty(o,{toString:function(){o.effect=17;throw marker;}},{get value(){throw 'late';}});}catch(e){caught=e;}if(caught!==marker||o.effect!==17||Object.hasOwn(o,'x'))throw 'key abrupt';
caught=undefined;try{Reflect.defineProperty(o,{toString:function(){log+='k';return 'x';}},{get enumerable(){log+='e';throw marker;},get value(){log+='v';return 1;}});}catch(e){caught=e;}if(caught!==marker||log!=='ke'||Object.hasOwn(o,'x'))throw 'descriptor abrupt';
caught=undefined;try{Reflect.defineProperty(o,'x',{value:1,get:undefined});}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.hasOwn(o,'x'))throw 'mixed';
caught=undefined;try{Reflect.defineProperty(o,'x',1);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'descriptor object';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());r.begin_job();r.execute("if(!Reflect.defineProperty(o,'x',{value:19})||o.x!==19)throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn reflect_define_property_proxy_forwarded_boolean_live_trap_and_abrupt_identity() {
    let mut r=Runtime::for_test();r.execute(r#"
var o={},log='',marker=new TypeError('trap'),handler={get defineProperty(){log+='t';if(this!==handler)throw 'receiver';Object.preventExtensions(o);return null;}},p=new Proxy(o,handler),key={toString:function(){log+='k';return 'x';}};
if(Reflect.defineProperty(p,key,{get value(){log+='d';return 1;}})!==false||log!=='kdt'||Object.hasOwn(o,'x'))throw 'live refusal';
Object.defineProperty(handler,'defineProperty',{configurable:true,get:function(){handler.effect=23;throw marker;}});var caught;try{Reflect.defineProperty(p,'x',{});}catch(e){caught=e;}if(caught!==marker||handler.effect!==23)throw 'abrupt';
Object.defineProperty(handler,'defineProperty',{configurable:true,writable:true,value:undefined});
var target={},raw=String.fromCharCode(0xD800),s=Symbol('s'),q=new Proxy(target,{});if(!Reflect.defineProperty(q,raw,{value:29})||!Reflect.defineProperty(q,s,{value:31})||target[raw]!==29||target[s]!==31)throw 'forward keys';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn reflect_define_property_proxy_unsupported_trap_and_depth_guard_recover() {
    let mut r=Runtime::for_test();r.execute("var calls=0,target={},handler={defineProperty:function(){calls++;return true;}},p=new Proxy(target,handler);",&mut NoHost).unwrap();
    let error=r.execute("Reflect.defineProperty(p,'x',{value:1});",&mut NoHost).unwrap_err();assert!(error.contains("Proxy defineProperty trap is not implemented"),"{error}");assert!(r.transient_registration_is_empty());
    r.begin_job();let p=r.execute("handler.defineProperty=undefined;if(calls||Object.hasOwn(target,'x'))throw 'guard effects';p;",&mut NoHost).unwrap();
    let descriptor=r.new_object(None).unwrap();
    r.call_depth=crate::javascript::MAX_CALL_DEPTH;let error=r.reflect_define_property(&[p,Value::String("x".into()),Value::Object(descriptor)],&mut NoHost).unwrap_err();
    assert!(error.message.contains("Proxy operation call limit"),"{}",error.message);assert_eq!(r.call_depth,crate::javascript::MAX_CALL_DEPTH);assert!(r.transient_registration_is_empty());
    r.call_depth=0;r.begin_job();r.execute("if(!Reflect.defineProperty(p,'x',{value:37})||target.x!==37)throw 'guard recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
