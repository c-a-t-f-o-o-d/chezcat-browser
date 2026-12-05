//! Original boxed primitive join, ordering and recovery witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn array_join_primitive_utf16_indices_separators_and_empty_sources(){
 check(r#"var f=Array.prototype.join;if(f.call('A😀\ud800','|')!=='A|\ud83d|\ude00|\ud800'||f.call('A😀\ud800','')!=='A😀\ud800'||f.call('ab')!=='a,b'||f.call('ab',undefined)!=='a,b'||f.call('ab',null)!=='anullb'||f.call('ab','\ud800')!=='a\ud800b')throw 'units/separators';for(var value of [7,true,BigInt(9),Symbol(),'']){var calls=0;if(f.call(value,{toString:function(){calls++;return ',';}})!==''||calls!==1)throw 'empty still converts';}if(f.call('x',{toString:function(){return 'ignored separator';}},Symbol())!=='x')throw 'extra';"#);
}
#[test]
fn array_join_primitive_nullish_precedes_separator_and_symbol_separator_throws(){
 check(r#"var f=Array.prototype.join,calls=0,sep={toString:function(){calls++;throw 'separator';}};for(var value of [null,undefined]){var caught=undefined;try{f.call(value,sep);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'nullish';}for(var value of ['',false,'abc']){var caught=undefined;try{f.call(value,Symbol());}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'symbol separator';}var marker={},caught;try{f.call('',{toString:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'identity';"#);
}
#[test]
fn array_join_primitive_length_before_separator_captured_length_live_values(){
 check(r#"var f=Array.prototype.join,box,log='';Object.defineProperty(Number.prototype,'length',{configurable:true,get:function(){'use strict';box=this;log+='length;';if(this.valueOf()!==7)throw 'box';return {valueOf:function(){log+='number;';return 2;}};}});Object.defineProperty(Number.prototype,'0',{configurable:true,get:function(){'use strict';if(this!==box)throw 'receiver';log+='zero;';box[1]='C\ud800';return 'A';}});Object.defineProperty(Number.prototype,'1',{configurable:true,get:function(){throw 'stale value';}});var result=f.call(7,{toString:function(){log+='separator;';Object.defineProperty(box,'length',{value:99});Object.defineProperty(box,'1',{value:'B',writable:true,configurable:true});return '-';}});if(result!=='A-C\ud800'||log!=='length;number;separator;zero;')throw 'order/captured/live';delete Number.prototype.length;delete Number.prototype[0];delete Number.prototype[1];"#);
}
#[test]
fn array_join_primitive_abrupt_index_reentry_and_fresh_box_identity(){
 check(r#"var f=Array.prototype.join,prior,box,marker={},caught,log='';Object.defineProperty(Boolean.prototype,'length',{configurable:true,get:function(){'use strict';box=this;if(this===prior)throw 'reused box';prior=this;return 2;}});Object.defineProperty(Boolean.prototype,'0',{configurable:true,get:function(){'use strict';if(this!==box)throw 'receiver';log+='zero;';return 'A\ud800';}});Object.defineProperty(Boolean.prototype,'1',{configurable:true,get:function(){throw marker;}});try{f.call(true,'-');}catch(e){caught=e;}if(caught!==marker||log!=='zero;')throw 'late abrupt';delete Boolean.prototype[1];if(f.call(true,{toString:function(){if(f.call('xy','')!=='xy')throw 'reentry';return '-';}})!=='A\ud800-')throw 'recover';delete Boolean.prototype.length;delete Boolean.prototype[0];"#);
}
#[test]
fn array_join_primitive_copy_refusal_fatal_conversion_publication_and_microtasks(){
 let mut r=Runtime::for_test();r.begin_job();r.copy_bytes=0;assert!(r.array_join_primitive_receiver(Value::StringUnits(vec![0xd800;128]),&[],&mut NoHost).is_err());assert!(r.transient_registration_is_empty());r.begin_job();r.execute("var published,sep={toString:function(){published={kept:7};while(true){}}};",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("Array.prototype.join.call('A\\ud800',sep);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==7)throw 'publication';var answer,tail=0;Promise.resolve().then(function(){answer=Array.prototype.join.call('A\\ud800','');});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();r.execute("if(answer!=='A\\ud800'||tail!==1)throw 'queue';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn array_join_primitive_callee_wrapper_and_error_realm_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let f=r.with_intrinsic_realm(Some(realm),|r|{let array=r.binding_value(r.global_environment,"Array")?;let proto=r.read_property(&array,"prototype",&mut NoHost)?;r.read_property(&proto,"join",&mut NoHost)}).unwrap();r.define_global("ChildJoin",f).unwrap();for name in ["Number","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}r.execute(r#"Object.defineProperty(ChildNumber.prototype,'length',{get:function(){'use strict';if(Object.getPrototypeOf(this)!==ChildNumber.prototype)throw 'wrapper realm';return 1;}});ChildNumber.prototype[0]='raw\ud800';if(ChildJoin.call(7,'')!=='raw\ud800')throw 'result';var caught=undefined;try{ChildJoin.call(null);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'realm';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert!(r.transient_registration_is_empty());
}
