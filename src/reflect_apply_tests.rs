//! Reflect invocation composes guarded argument construction and ordinary calls.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}

#[test]
fn reflect_apply_metadata_capture_native_bound_and_receiver_identity(){
 Runtime::for_test().execute(r#"
var f=Reflect.apply,d=Object.getOwnPropertyDescriptor(Reflect,'apply');
if(typeof f!=='function'||f.name!=='apply'||f.length!==3||f.prototype!==undefined||f.toString().indexOf('[native code]')<0||d.value!==f||!d.writable||!d.configurable||d.enumerable)throw 'native metadata';
var caught;try{new f(function(){},null,[]);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';
var receiver={x:2},ignored={},target=function(a,b){'use strict';return this.x+a+b;},bound=target.bind(receiver,3);
Reflect.apply=7;delete Reflect.apply;if(f.call(ignored,target,receiver,[3,5])!==10||f(bound,ignored,[5])!==10||f(Math.max,null,[1,7,3])!==7)throw 'captured target or receiver';Object.defineProperty(Reflect,'apply',d);if(Reflect.apply!==f)throw 'restore';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_apply_target_validation_precedes_list_reads_and_requires_object_list(){
 let mut runtime=Runtime::for_test();runtime.define_global("native",Value::Host(42)).unwrap();runtime.execute(r#"
var reads=0,calls=0,list={},target=function(){calls++;return arguments.length;};Object.defineProperty(list,'length',{get:function(){reads++;throw 'length';}});
for(var invalid of [undefined,null,0,true,'text',{},native]){var caught=undefined;try{Reflect.apply(invalid,null,list);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'invalid target';}if(reads||calls)throw 'list read before callable';
for(var invalidList of [undefined,null,0,true,'text',BigInt('0'),Symbol('primitive')]){caught=undefined;try{Reflect.apply(target,null,invalidList);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'primitive list';}if(calls)throw 'target called for invalid list';
if(Reflect.apply(target,null,{length:0})!==0||calls!==1)throw 'valid empty list';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn reflect_apply_ordered_arraylike_getters_live_values_and_abrupt_identity(){
 let mut runtime=Runtime::for_test();runtime.execute(r#"
var log='',parent={},list=Object.create(parent),receiver={},marker={},calls=0;
Object.defineProperty(list,'length',{get:function(){log+='l';return {valueOf:function(){log+='L';return 2;}};}});
Object.defineProperty(list,'0',{configurable:true,get:function(){log+='0';return 17;}});Object.defineProperty(parent,'1',{get:function(){if(this!==list)throw 'index receiver';log+='1';return undefined;}});
var target=function(a,b){'use strict';calls++;log+='c';if(this!==receiver||arguments.length!==2||a!==17||b!==undefined)throw 'arguments';return marker;};
if(Reflect.apply(target,receiver,list)!==marker||log!=='lL01c'||calls!==1)throw 'ordered invocation';log='';Object.defineProperty(list,'0',{get:function(){log+='0';throw marker;}});var caught;try{Reflect.apply(target,receiver,list);}catch(e){caught=e;}if(caught!==marker||log!=='lL0'||calls!==1)throw 'abrupt list';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn reflect_apply_argument_limit_refuses_before_target_and_restores_roots_for_recovery(){
 let mut runtime=Runtime::for_test();runtime.execute("var calls=0;function target(){calls++;return arguments.length;}",&mut NoHost).unwrap();runtime.limits.capacity.arguments=8;
 let error=runtime.execute("Reflect.apply(target,null,{length:9});",&mut NoHost).unwrap_err();assert!(error.contains("argument limit"),"{error}");assert!(runtime.transient_registration_is_empty());
 runtime.begin_job();runtime.execute("if(calls||Reflect.apply(target,null,{length:1,0:17})!==1||calls!==1)throw 'argument recovery';",&mut NoHost).unwrap();
}
