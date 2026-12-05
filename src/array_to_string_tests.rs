//! Original generic Array.toString receiver, ordering and recovery witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _:u32, _:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{panic!("unexpected native call")}
    fn native_access_owner(&self, _:u32)->Option<u32>{Some(7)}
}
fn check(source:&str){let mut r=Runtime::for_test();r.execute(source,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn array_to_string_generic_primitive_function_defaults_nullish_and_ignored_extras(){
    check(r#"
var f=Array.prototype.toString,poison={toString:function(){throw 'extra';}};
for(var value of [12,true,'A\ud800',Symbol(),BigInt(12),function(){}]){
 if(f.call(value,poison,Symbol())!==Object.prototype.toString.call(value))throw 'fallback';
}
for(var value of [null,undefined]){var caught;try{f.call(value,poison);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nullish';}
if(f.call([1,null,undefined,,3])!=='1,,,,3'||f.call(new Uint8Array([1,2]))!=='1,2')throw 'existing joins';
"#);
}
#[test]
fn array_to_string_generic_boxed_receiver_identity_raw_units_and_single_get(){
    check(r#"
var f=Array.prototype.toString,seen,prior,reads=0,calls=0;
Object.defineProperty(String.prototype,'join',{configurable:true,get:function(){'use strict';reads++;seen=this;if(typeof this!=='object'||this===prior||Object.getPrototypeOf(this)!==String.prototype||this.valueOf()!=='A\ud800'||this[1]!=='\ud800')throw 'box';return function(){'use strict';calls++;if(this!==seen||arguments.length)throw 'call receiver';prior=this;return this[1];};}});
if(f.call('A\ud800',Symbol())!=='\ud800'||f.call('A\ud800')!=='\ud800'||reads!==2||calls!==2)throw 'single get/call';delete String.prototype.join;
for(var entry of [[Number.prototype,7],[Boolean.prototype,true],[BigInt.prototype,BigInt(9)],[Symbol.prototype,Symbol()]]){
 var proto=entry[0],value=entry[1],count=0;
 Object.defineProperty(proto,'join',{configurable:true,get:function(){'use strict';count++;if(typeof this!=='object'||Object.getPrototypeOf(this)!==proto||this.valueOf()!==value)throw 'other box';return function(){'use strict';if(arguments.length)throw 'arguments';return this.valueOf();};}});
 if(f.call(value)!==value||count!==1)throw 'boxed result';delete proto.join;
}
"#);
}
#[test]
fn array_to_string_generic_function_proxy_lookup_order_and_arbitrary_result(){
    check(r#"
var f=Array.prototype.toString,log='',marker={},receiver=function(){};
Object.defineProperty(receiver,'length',{get:function(){throw 'length read';}});
Object.defineProperty(receiver,Symbol.toStringTag,{get:function(){throw 'tag read';}});
Object.defineProperty(receiver,'join',{get:function(){log+='get';if(this!==receiver)throw 'getter receiver';return function(){'use strict';log+='call';if(this!==receiver||arguments.length)throw 'call receiver';return marker;};}});
if(f.call(receiver,Symbol())!==marker||log!=='getcall')throw 'function/result';
var p=new Proxy({},{get:function(t,k,r){if(k!=='join'||r!==p)throw 'proxy key';return function(){'use strict';if(this!==p||arguments.length)throw 'proxy receiver';return 'A\ud800';};}});
if(f.call(p)!=='A\ud800')throw 'proxy receiver';
"#);
}
#[test]
fn array_to_string_generic_intrinsic_fallback_abrupt_get_call_and_tag_order(){
    check(r#"
var f=Array.prototype.toString,log='',receiver={get join(){log+='join';return {};},get [Symbol.toStringTag](){log+='tag';return 'Raw\ud800';},toString:function(){throw 'author fallback';}};
Object.prototype.toString=function(){throw 'replaced intrinsic property';};
if(f.call(receiver)!=='[object Raw\ud800]'||log!=='jointag')throw 'intrinsic fallback/order';
for(var phase of ['get','call','tag']){var marker={},caught,reads=0,o={};Object.defineProperty(o,'join',{get:function(){reads++;if(phase==='get')throw marker;if(phase==='call')return function(){throw marker;};return 0;}});Object.defineProperty(o,Symbol.toStringTag,{get:function(){throw marker;}});try{f.call(o);}catch(e){caught=e;}if(caught!==marker||reads!==1)throw 'abrupt';}
var nested={join:function(){return f.call({join:function(){return 'nested';}});}};if(f.call(nested)!=='nested')throw 'reentry';
"#);
}
#[test]
fn array_to_string_generic_native_denial_copy_refusal_and_fresh_job_roots(){
    let mut r=Runtime::for_test();
    let fault=r.array_to_string(Value::Host(42),&mut NoHost).unwrap_err();
    assert!(fault.message.contains("Foreign Window access is not authorized"),"{}",fault.message);
    assert!(fault.exception.is_none());assert!(r.transient_registration_is_empty());
    r.begin_job();r.copy_bytes=0;
    assert!(r.array_to_string(Value::StringUnits(vec![0xd800;128]),&mut NoHost).is_err());
    assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("var published;Object.defineProperty(String.prototype,'join',{configurable:true,get:function(){published=this;while(true){}}});",&mut NoHost).unwrap();
    let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();
    let fault=r.execute("Array.prototype.toString.call('A\\ud800');",&mut NoHost).unwrap_err();
    assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());
    r.limits.steps=limit;r.begin_job();r.execute("delete String.prototype.join;if(published.valueOf()!=='A\\ud800'||published[1]!=='\\ud800')throw 'retained box';var result,tail=0;Promise.resolve().then(function(){result=Array.prototype.toString.call({join:function(){return 'raw\\ud800';}});});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();
    assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();r.execute("if(result!=='raw\\ud800'||tail!==1)throw 'queue';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn array_to_string_generic_callee_box_and_error_realm_restore(){
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
    let f=r.with_intrinsic_realm(Some(realm),|r|{let array=r.binding_value(r.global_environment,"Array")?;let proto=r.read_property(&array,"prototype",&mut NoHost)?;r.read_property(&proto,"toString",&mut NoHost)}).unwrap();r.define_global("ChildToString",f).unwrap();
    for name in ["String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
    r.execute(r#"Object.defineProperty(ChildString.prototype,'join',{get:function(){'use strict';if(Object.getPrototypeOf(this)!==ChildString.prototype)throw 'box realm';return function(){'use strict';return this.valueOf();};}});if(ChildToString.call('A\ud800')!=='A\ud800')throw 'result';var caught;try{ChildToString.call(null);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'callee error/caller restore';"#,&mut NoHost).unwrap();
    assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
