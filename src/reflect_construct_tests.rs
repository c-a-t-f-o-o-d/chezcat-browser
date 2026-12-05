//! Reflect construction composes guarded argument lists and existing constructor contexts.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}

#[test]
fn reflect_construct_metadata_capture_and_default_or_explicit_new_target(){
 Runtime::for_test().execute(r#"
var f=Reflect.construct,d=Object.getOwnPropertyDescriptor(Reflect,'construct');if(typeof f!=='function'||f.name!=='construct'||f.length!==2||f.prototype!==undefined||f.toString().indexOf('[native code]')<0||d.value!==f||!d.writable||!d.configurable||d.enumerable)throw 'metadata';
var caught;try{new f(function(){},[]);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'entry constructible';
function Target(value){this.value=value;this.observed=new.target;}function Other(){}var ignored={};Reflect.construct=7;delete Reflect.construct;var a=f.call(ignored,Target,[17]),b=f(Target,[23],Other);if(a.value!==17||a.observed!==Target||Object.getPrototypeOf(a)!==Target.prototype||b.value!==23||b.observed!==Other||Object.getPrototypeOf(b)!==Other.prototype)throw 'identity and capture';Object.defineProperty(Reflect,'construct',d);if(Reflect.construct!==f)throw 'restore';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_construct_validates_both_constructors_before_list_reads(){
 let mut runtime=Runtime::for_test();runtime.define_global("native",Value::Host(42)).unwrap();runtime.execute(r#"
var reads=0,calls=0,list={},Target=function(){calls++;};Object.defineProperty(list,'length',{get:function(){reads++;throw 'length';}});
for(var bad of [undefined,null,0,true,'text',{},native,()=>0,Math.max]){var caught=undefined;try{Reflect.construct(bad,list);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'target validation';caught=undefined;try{Reflect.construct(Target,list,bad);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'newTarget validation';}if(reads||calls)throw 'reads before constructor validation';
for(var badList of [undefined,null,0,true,'text',BigInt('0'),Symbol('primitive')]){caught=undefined;try{Reflect.construct(Target,badList);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'list must be object';}if(calls)throw 'constructor called for invalid list';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn reflect_construct_ordered_arraylike_prototype_lookup_and_abrupt_identity(){
 let mut runtime=Runtime::for_test();runtime.execute(r#"
var log='',calls=0,marker={},parent={},list=Object.create(parent),prototype={},NewTarget=(function(){}).bind(null);
Object.defineProperty(NewTarget,'prototype',{get:function(){log+='p';return prototype;}});Object.defineProperty(list,'length',{get:function(){log+='l';return {valueOf:function(){log+='L';return 2;}};}});Object.defineProperty(list,'0',{configurable:true,get:function(){log+='0';return 17;}});Object.defineProperty(parent,'1',{get:function(){if(this!==list)throw 'index receiver';log+='1';return undefined;}});
function Target(a,b){calls++;log+='c';if(new.target!==NewTarget||a!==17||b!==undefined||arguments.length!==2)throw 'constructor inputs';this.value=a;}
var result=Reflect.construct(Target,list,NewTarget);if(result.value!==17||Object.getPrototypeOf(result)!==prototype||log!=='lL01pc'||calls!==1)throw 'ordered construction';
log='';Object.defineProperty(list,'0',{get:function(){log+='0';throw marker;}});var caught;try{Reflect.construct(Target,list,NewTarget);}catch(e){caught=e;}if(caught!==marker||log!=='lL0'||calls!==1)throw 'list abrupt identity';
function Throwing(){calls++;throw marker;}caught=undefined;try{Reflect.construct(Throwing,[]);}catch(e){caught=e;}if(caught!==marker||calls!==2)throw 'constructor abrupt identity';function Returning(){return marker;}if(Reflect.construct(Returning,[])!==marker)throw 'object return override';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn reflect_construct_bound_substitution_derived_classes_and_selected_native_targets(){
 Runtime::for_test().execute(r#"
function Target(a,b){this.first=a;this.second=b;this.observed=new.target;}var ignored={},bound=Target.bind(ignored,17),twice=bound.bind(null,23),a=Reflect.construct(twice,[]);if(a.first!==17||a.second!==23||a.observed!==Target||Object.getPrototypeOf(a)!==Target.prototype||Object.hasOwn(ignored,'first'))throw 'bound substitution';
var b=Reflect.construct(Target,[31],bound);if(b.observed!==bound||b.first!==31||Object.getPrototypeOf(b)!==Object.prototype)throw 'distinct bound newTarget';
class Base{constructor(value){this.value=value;this.observed=new.target;}}class Child extends Base{}var child=Reflect.construct(Child,[41]);if(child.value!==41||child.observed!==Child||Object.getPrototypeOf(child)!==Child.prototype)throw 'derived constructor';
function Custom(){}Custom.prototype=Object.create(Map.prototype);var map=Reflect.construct(Map,[],Custom);map.set('x',47);if(map.get('x')!==47||Object.getPrototypeOf(map)!==Custom.prototype)throw 'native collection prototype';
var error=Reflect.construct(TypeError,['exact'],Custom);if(error.message!=='exact'||Object.getPrototypeOf(error)!==Custom.prototype)throw 'native error prototype';var array=Reflect.construct(Array,[2,3]);if(!Array.isArray(array)||array.length!==2||array[0]!==2||array[1]!==3||Reflect.construct(Date,[0]).getTime()!==0)throw 'default native constructors';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_construct_argument_limit_restores_roots_and_fresh_job_recovers(){
 let mut runtime=Runtime::for_test();runtime.execute("var calls=0;function Target(){calls++;this.value=arguments.length;}",&mut NoHost).unwrap();runtime.limits.capacity.arguments=8;
 let error=runtime.execute("Reflect.construct(Target,{length:9});",&mut NoHost).unwrap_err();assert!(error.contains("argument limit"),"{error}");assert!(runtime.transient_registration_is_empty());runtime.begin_job();runtime.execute("if(calls||Reflect.construct(Target,{length:1,0:17}).value!==1||calls!==1)throw 'argument recovery';",&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn reflect_construct_unimplemented_alternate_native_new_target_stays_guarded(){
 let mut runtime=Runtime::for_test();runtime.execute("var reads=0,list={get length(){reads++;return 0;}};function Other(){}",&mut NoHost).unwrap();
 let error=runtime.execute("Reflect.construct(Date,list,Other);",&mut NoHost).unwrap_err();assert!(error.contains("alternate newTarget"),"{error}");assert!(runtime.transient_registration_is_empty());runtime.begin_job();runtime.execute("if(reads||Reflect.construct(Date,[0]).getTime()!==0)throw 'native refusal recovery';",&mut NoHost).unwrap();
}
