//! Original observable native RegExp lastIndex conversion witnesses.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn succeeds(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}
#[test]
fn regexp_last_index_conversion_follows_input_and_exec_lookup_once(){
 succeeds(r#"
var trace='',re=/a/g,exec=re.exec,input={toString:function(){trace+='S';return 'ba';}},index={};index[Symbol.toPrimitive]=function(h){if(h!=='number'||this!==index||arguments.length!==1)throw 'index hint';trace+='N';return 1;};Object.defineProperty(re,'exec',{get:function(){trace+='G';return exec;}});
re.lastIndex=index;if(!re.test(input)||trace!=='SGN'||re.lastIndex!==2)throw 'test order';trace='';re.lastIndex=index;var match=RegExp.prototype.exec.call(re,input);if(trace!=='SN'||match.index!==1||match[0]!=='a'||match.input!=='ba'||re.lastIndex!==2)throw 'exec order';
"#);
}
#[test]
fn regexp_last_index_nonstateful_patterns_still_convert_with_number_hint(){
 succeeds(r#"
for(var operation of ['exec','test']){var trace='',re=/a/,index={valueOf:function(){trace+='V';return {};},toString:function(){trace+='T';return '999';}};re.lastIndex=index;var result=re[operation]('a');if(!result||trace!=='VT'||re.lastIndex!==index)throw 'nonstateful conversion';}
"#);
}
#[test]
fn regexp_last_index_abrupt_identity_symbols_bigints_skip_matcher_writes(){
 succeeds(r#"
for(var flags of ['','g','y']){for(var operation of ['exec','test']){var re=new RegExp('a',flags),marker={},calls=0,index={};Object.defineProperty(index,Symbol.toPrimitive,{get:function(){calls++;throw marker;}});re.lastIndex=index;var caught;try{re[operation]('a');}catch(e){caught=e;}if(caught!==marker||calls!==1||re.lastIndex!==index)throw 'getter abrupt';
index={valueOf:function(){calls++;throw marker;}};re.lastIndex=index;caught=undefined;try{re[operation]('a');}catch(e){caught=e;}if(caught!==marker||calls!==2||re.lastIndex!==index)throw 'method abrupt';
for(var value of [1n,Symbol('index')]){for(var wrapped of [false,true]){index=wrapped?{valueOf:function(){return value;}}:value;re.lastIndex=index;var caught=false;try{re[operation]('a');}catch(e){caught=e instanceof TypeError;}if(!caught||re.lastIndex!==index)throw 'ToNumber TypeError';}}
}}
"#);
}
#[test]
fn regexp_last_index_to_length_global_sticky_nonfinite_and_utf16_starts(){
 succeeds(r#"
for(var pair of [[NaN,0],[-Infinity,0],[-1,0],[1.9,1],['1.9',1],[true,1],[null,0],[undefined,0]]){var re=/a/g;re.lastIndex={valueOf:function(){return pair[0];}};var result=re.exec('aa');if(result.index!==pair[1]||re.lastIndex!==pair[1]+1)throw 'ToLength start';}
for(var value of [Infinity,9007199254740991,9007199254740992]){var re=/a/g;re.lastIndex={valueOf:function(){return value;}};if(re.test('aa')||re.lastIndex!==0)throw 'past-end reset';}
var re=/a/y;re.lastIndex={valueOf:function(){return 0;}};if(re.test('ba')||re.lastIndex!==0)throw 'sticky miss';re.lastIndex={valueOf:function(){return 1.9;}};if(!re.test('ba')||re.lastIndex!==2)throw 'sticky hit';
var re=/[\s\S]/g;re.lastIndex={valueOf:function(){return 1;}};var result=re.exec('😀x');if(result.index!==1||result[0].length!==1||result[0].charCodeAt(0)!==56832||re.lastIndex!==2)throw 'UTF16 index';
"#);
}
#[test]
fn regexp_last_index_reentrant_compile_selects_live_matcher_and_flags(){
 succeeds(r#"
for(var operation of ['exec','test']){var re=new RegExp('old','g'),calls=0;re.lastIndex={valueOf:function(){calls++;re.compile('new','i');return 1;}};var result=re[operation]('NEW');if(!result||calls!==1||re.source!=='new'||re.flags!=='i'||re.lastIndex!==0)throw 'new nonstateful matcher';
re=new RegExp('old');re.lastIndex={valueOf:function(){re.compile('a','g');return 1;}};var result=re[operation]('ba');if(!result||re.lastIndex!==2||re.source!=='a'||re.flags!=='g')throw 'new stateful matcher';
var marker={},caught;re.lastIndex={valueOf:function(){re.compile('published','g');throw marker;}};try{re[operation]('published');}catch(e){caught=e;}if(caught!==marker||re.source!=='published'||re.flags!=='g'||re.lastIndex!==0)throw 'compile effect survives abrupt';}
"#);
}
#[test]
fn regexp_last_index_readonly_state_preserves_conversion_and_strict_writes(){
 succeeds(r#"
for(var operation of ['exec','test']){for(var flags of ['','g','y']){var calls=0,re=new RegExp('a',flags),index={valueOf:function(){calls++;return 1;}};Object.defineProperty(re,'lastIndex',{value:index,writable:false});var caught=false,result;try{result=re[operation]('ba');}catch(e){caught=e instanceof TypeError;}if(calls!==1||re.lastIndex!==index||caught!==(flags!==''))throw 'strict write boundary';if(flags===''&&!result)throw 'nonstateful readonly success';}}
"#);
}
#[test]
fn regexp_last_index_native_permission_and_matcher_refusal_refund_and_recover(){
 let mut r=Runtime::for_capacity_test();r.define_global("opaque",Value::Host(42)).unwrap();let Value::Object(id)=r.execute("var re=new RegExp('a','g');re.lastIndex=opaque;re;",&mut NoHost).unwrap()else{panic!("regexp")};r.begin_job();let before=r.value_bytes;let error=r.regexp_method(id,"test",&[Value::String("a".into())],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("Native host object property-key conversion"),"{}",error.message);assert_eq!(r.value_bytes,before);clean(&r);r.begin_job();r.execute("re.lastIndex=0;if(!re.test('a'))throw 'native denial recovery';",&mut NoHost).unwrap();clean(&r);
 fn setup()->(Runtime,usize,Value){let mut r=Runtime::for_capacity_test();let Value::Object(id)=r.execute("var re=new RegExp('a','g'),published=0,index={valueOf:function(){published++;re.lastIndex=5;return 0;}};re.lastIndex=index;re;",&mut NoHost).unwrap()else{panic!("regexp")};let index=r.binding_value(r.global_environment,"index").unwrap();r.begin_job();(r,id,index)}
 let(mut r,id,_)=setup();let(mut control,_,index)=setup();control.primitive_with_hint(index,false,&mut NoHost).unwrap();r.regexp_work=0;let error=r.regexp_method(id,"test",&[Value::String("a".into())],&mut NoHost).unwrap_err();assert!(error.exception.is_none(),"{}",error.message);assert!(error.message.contains("Regular expression work limit"),"{}",error.message);assert_eq!(r.value_bytes,control.value_bytes);assert_eq!(r.retained_regexp,control.retained_regexp);assert_eq!(r.objects.len(),control.objects.len());assert_eq!(r.properties,control.properties);clean(&r);clean(&control);r.begin_job();r.execute("if(published!==1||re.lastIndex!==5)throw 'conversion effects survive matcher refusal';re.lastIndex=0;if(!re.test('a'))throw 'matcher recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_last_index_intrinsic_realms_use_actual_exec_error_realm(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["RegExp","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("var re=new ChildRegExp('a','g');for(var operation of ['exec','test']){re.lastIndex=1n;var caught;try{re[operation]('a');}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==ChildTypeError.prototype)throw 'child exec conversion realm';}re.exec=RegExp.prototype.exec;var caught;try{ChildRegExp.prototype.test.call(re,'a');}catch(e){caught=e;}if(!caught||Object.getPrototypeOf(caught)!==TypeError.prototype)throw 'borrowed exec conversion realm';re.lastIndex=0;if(!re.test('a')||Object.getPrototypeOf([])!==Array.prototype)throw 'realm recovery';",&mut NoHost).unwrap();clean(&r);
}
