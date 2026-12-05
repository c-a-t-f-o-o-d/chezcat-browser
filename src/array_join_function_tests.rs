//! Original Function join receiver, ordered getter and recovery witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn array_join_function_arity_holes_raw_units_and_inherited_receiver(){
 check(r#"var j=Array.prototype.join,f=function(a,b){};if(j.call(f)!==','||j.call(function(){})!=='')throw 'arity holes';f[0]='A\ud800';f[1]='B';if(j.call(f,'\udfff')!=='A\ud800\udfffB'||j.call(f,'')!=='A\ud800B'||j.call(f,undefined)!=='A\ud800,B')throw 'units';delete f[0];var gets=0;Object.defineProperty(Function.prototype,'0',{configurable:true,get:function(){'use strict';gets++;if(this!==f)throw 'getter receiver';return 'inherited';}});if(j.call(f,'-')!=='inherited-B'||gets!==1)throw 'inheritance';delete Function.prototype[0];f[0]=null;f[1]=undefined;if(j.call(f)!==',')throw 'nullish elements';"#);
}
#[test]
fn array_join_function_length_number_before_separator_captured_and_live(){
 check(r#"var j=Array.prototype.join,log='',f=function(){};Object.defineProperty(f,'length',{configurable:true,get:function(){'use strict';if(this!==f)throw 'length receiver';log+='length;';return {valueOf:function(){log+='number;';return 2;}};}});Object.defineProperty(f,'0',{get:function(){'use strict';if(this!==f)throw 'index receiver';log+='zero;';f[1]='C\ud800';return 'A';}});f[1]='B';var output=j.call(f,{toString:function(){log+='separator;';Object.defineProperty(f,'length',{value:99});f[1]='changed';return '-';}},Symbol());if(output!=='A-C\ud800'||log!=='length;number;separator;zero;')throw 'order/captured/live';"#);
}
#[test]
fn array_join_function_zero_length_separator_and_abrupt_length_separator_index(){
 check(r#"var j=Array.prototype.join,calls=0,f=function(){};if(j.call(f,{toString:function(){calls++;return ',';}})!==''||calls!==1)throw 'zero converts';var marker={};for(var phase of ['length','number','separator','index']){var log='',caught=undefined,source=function(){};Object.defineProperty(source,'length',{get:function(){log+='length;';if(phase==='length')throw marker;return {valueOf:function(){log+='number;';if(phase==='number')throw marker;return 1;}};}});Object.defineProperty(source,'0',{get:function(){log+='index;';throw marker;}});try{j.call(source,{toString:function(){log+='separator;';if(phase==='separator')throw marker;return ',';}});}catch(e){caught=e;}var expected=phase==='length'?'length;':phase==='number'?'length;number;':phase==='separator'?'length;number;separator;':'length;number;separator;index;';if(caught!==marker||log!==expected)throw 'abrupt order';}var caught=undefined;try{j.call(function(){},Symbol());}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'Symbol separator';"#);
}
#[test]
fn array_join_function_reentry_author_publication_roots_and_microtasks(){
 let mut r=Runtime::for_test();r.execute("var published,source=function(a){},sep={toString:function(){published={kept:7};while(true){}}};source[0]='raw\\ud800';",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("Array.prototype.join.call(source,sep);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==7)throw 'publication';var result,tail=0;Promise.resolve().then(function(){result=Array.prototype.join.call(source,{toString:function(){if(Array.prototype.join.call(source,'')!=='raw\\ud800')throw 'nested';return '-';}});});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();r.execute("if(result!=='raw\\ud800'||tail!==1)throw 'queue';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn array_join_function_length_guard_copy_refusal_and_recovery(){
 let mut r=Runtime::for_test();r.execute("var calls=0,large=function(){},source=function(a){};source[0]='raw\\ud800';Object.defineProperty(large,'length',{value:9007199254740991});var sep={toString:function(){calls++;return '-';}};",&mut NoHost).unwrap();let source=r.binding_value(r.global_environment,"source").unwrap();let large=r.binding_value(r.global_environment,"large").unwrap();let sep=r.binding_value(r.global_environment,"sep").unwrap();r.begin_job();let fault=r.array_join_function_receiver(large,&[sep],&mut NoHost).unwrap_err();assert!(fault.message.contains("Array-like length limit"),"{}",fault.message);assert_eq!(r.binding_value(r.global_environment,"calls").unwrap().to_text(),"0");assert!(r.transient_registration_is_empty());r.begin_job();r.copy_bytes=0;assert!(r.array_join_function_receiver(source,&[Value::String("-".into())],&mut NoHost).is_err());assert!(r.transient_registration_is_empty());r.begin_job();r.execute("if(Array.prototype.join.call(source,'')!=='raw\\ud800')throw 'recover';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn array_join_function_callee_error_and_function_getter_realm_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let f=r.with_intrinsic_realm(Some(realm),|r|{let array=r.binding_value(r.global_environment,"Array")?;let proto=r.read_property(&array,"prototype",&mut NoHost)?;r.read_property(&proto,"join",&mut NoHost)}).unwrap();r.define_global("ChildJoin",f).unwrap();let error=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"TypeError")).unwrap();r.define_global("ChildTypeError",error).unwrap();r.execute(r#"var source=function(a){},gets=0;Object.defineProperty(source,'0',{get:function(){'use strict';gets++;if(this!==source||Object.getPrototypeOf(this)!==Function.prototype)throw 'function identity';return 'raw\ud800';}});if(ChildJoin.call(source,'')!=='raw\ud800'||gets!==1)throw 'result';var caught=undefined;try{ChildJoin.call(source,Symbol());}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'realm';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert!(r.transient_registration_is_empty());
}
