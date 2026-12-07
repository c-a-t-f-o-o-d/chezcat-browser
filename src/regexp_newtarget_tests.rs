//! Original RegExp newTarget prototype selection and ownership witnesses.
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
fn regexp_newtarget_subclass_reflect_bound_and_proxy_keep_native_brand(){
 succeeds(r#"
class Child extends RegExp{}var child=new Child('a','g');if(!(child instanceof Child)||!(child instanceof RegExp)||child.source!=='a'||!child.test('a'))throw 'subclass';
function Other(){throw 'newTarget body must not run';}
for(var proto of [{},function(){}]){Other.prototype=proto;var re=Reflect.construct(RegExp,['a','g'],Other);if(Object.getPrototypeOf(re)!==proto||re instanceof RegExp||!RegExp.prototype.test.call(re,'a')||re.lastIndex!==1)throw 'alternate native brand';}
var bound=RegExp.bind(null,'b'),re=Reflect.construct(bound,['g'],Other);if(Object.getPrototypeOf(re)!==Other.prototype||!RegExp.prototype.test.call(re,'b'))throw 'bound';
var reads=0,proto=new Proxy({},{}),target=(function(){}).bind(null);Object.defineProperty(target,'prototype',{get:function(){reads++;return proto;}});re=Reflect.construct(RegExp,['a'],target);if(reads!==1||Object.getPrototypeOf(re)!==proto||!RegExp.prototype.test.call(re,'a'))throw 'proxy prototype';
"#);
}
#[test]
fn regexp_newtarget_prototype_get_follows_selection_and_precedes_conversion(){
 succeeds(r#"
var trace='',proto={},target=(function(){}).bind(null);Object.defineProperty(target,'prototype',{configurable:true,get:function(){trace+='N';return proto;}});
var p={get [Symbol.match](){trace+='M';return true;},get constructor(){throw 'new must not read constructor';},get source(){trace+='S';return {toString:function(){trace+='P';return 'a';}};},get flags(){trace+='F';return {toString:function(){trace+='Q';return 'i';}};}};
var re=Reflect.construct(RegExp,[p],target);if(trace!=='MSFNPQ'||Object.getPrototypeOf(re)!==proto||!RegExp.prototype.test.call(re,'A'))throw 'prototype phase';
trace='';re=Reflect.construct(RegExp,[p,{toString:function(){trace+='E';return 'g';}}],target);if(trace!=='MSNPE'||Object.getPrototypeOf(re)!==proto)throw 'explicit flags phase';
var before={},after={};function Target(){}Target.prototype=before;re=Reflect.construct(RegExp,[{toString:function(){Target.prototype=after;return 'a';}}],Target);if(Object.getPrototypeOf(re)!==before||Target.prototype!==after)throw 'captured prototype';
var marker={},caught;trace='';Object.defineProperty(target,'prototype',{get:function(){trace+='N';throw marker;}});try{Reflect.construct(RegExp,[p],target);}catch(e){caught=e;}if(caught!==marker||trace!=='MSFN')throw 'prototype abrupt skips coercion';
"#);
}
#[test]
fn regexp_newtarget_intrinsic_realms_fallback_to_actual_newtarget_realm(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let(c,target)=r.with_intrinsic_realm(Some(realm),|r|{r.execute("function ForeignTarget(){}ForeignTarget.prototype=1;",&mut NoHost).map_err(Fault::new)?;Ok((r.binding_value(r.global_environment,"RegExp")?,r.binding_value(r.global_environment,"ForeignTarget")?))}).unwrap();r.define_global("ChildRegExp",c).unwrap();r.define_global("ForeignTarget",target).unwrap();
 r.execute("function LocalTarget(){}LocalTarget.prototype=1;var local=Reflect.construct(ChildRegExp,['a'],LocalTarget),foreign=Reflect.construct(RegExp,['b'],ForeignTarget);if(Object.getPrototypeOf(local)!==RegExp.prototype||Object.getPrototypeOf(foreign)!==ChildRegExp.prototype||!RegExp.prototype.test.call(local,'a')||!ChildRegExp.prototype.test.call(foreign,'b'))throw 'newTarget realm';if(Object.getPrototypeOf(new ChildRegExp('c'))!==ChildRegExp.prototype||Object.getPrototypeOf(RegExp('d'))!==RegExp.prototype)throw 'callee/caller restore';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_newtarget_own_last_index_ignores_inherited_setter_and_preserves_descriptor(){
 succeeds(r#"
var calls=0,proto={};Object.defineProperty(proto,'lastIndex',{get:function(){throw 'inherited read';},set:function(){calls++;throw 'inherited write';}});function Target(){}Target.prototype=proto;
var original=/a/g;original.lastIndex=7;for(var p of ['a',original]){var re=Reflect.construct(RegExp,[p],Target),d=Object.getOwnPropertyDescriptor(re,'lastIndex');if(calls||!d||d.value!==0||!d.writable||d.enumerable||d.configurable||Object.getPrototypeOf(re)!==proto)throw 'own descriptor';if(!RegExp.prototype.test.call(re,'a')||re.lastIndex!==(p===original?1:0))throw 'native matcher';}if(original.lastIndex!==7)throw 'original state';
"#);
}
#[test]
fn regexp_newtarget_native_prototype_refusal_skips_conversion_and_recovers(){
 let mut r=Runtime::for_capacity_test();r.define_global("nativePrototype",Value::Host(77)).unwrap();r.execute("var effects=0;function Target(){}Target.prototype=nativePrototype;var p={toString:function(){effects++;return 'a';}};",&mut NoHost).unwrap();let error=r.execute("Reflect.construct(RegExp,[p],Target);",&mut NoHost).unwrap_err();assert!(error.contains("Native host object class prototypes are not implemented"),"{error}");clean(&r);r.begin_job();r.execute("if(effects)throw 'native refusal before conversion';Target.prototype={};var re=Reflect.construct(RegExp,[p],Target);if(effects!==1||Object.getPrototypeOf(re)!==Target.prototype||!RegExp.prototype.test.call(re,'a'))throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_newtarget_displaced_snapshot_refunds_on_getter_and_initialization_failure(){
 fn setup(throwing:bool)->(Runtime,Value,usize){let mut r=Runtime::for_capacity_test();let p=r.execute(&format!("var original=new RegExp('a','g'),published=0,marker={{}},throwing={throwing},target=(function(){{}}).bind(null);Object.defineProperty(target,'prototype',{{get:function(){{published++;original.compile('later','i');if(throwing)throw marker;return {{}};}}}});RegExp(original);original.compile;original;"),&mut NoHost).unwrap();let Value::Object(id)=p else{panic!("regexp")};assert_eq!(Rc::strong_count(r.object(id).unwrap().regexp.as_ref().unwrap()),1);let Value::Function(target)=r.binding_value(r.global_environment,"target").unwrap()else{panic!("newTarget")};r.begin_job();(r,p,target)}
 for mode in ["abrupt","properties","success"]{let(mut r,p,t)=setup(mode=="abrupt");let(mut control,_,ct)=setup(mode=="abrupt");let original_bytes=match p{Value::Object(id)=>r.object(id).unwrap().regexp.as_ref().unwrap().retained_bytes,_=>unreachable!()};let properties=r.limits.heap.properties;if mode=="properties"{r.limits.heap.properties=r.properties;control.limits.heap.properties=control.properties;}
  let expected=control.get_ordinary_property_with_host(Ordinary::Function(ct),"prototype",&mut NoHost);let result=r.regexp_construct_target(&[p],Some(t),&mut NoHost);
  if mode=="success"{let Value::Object(id)=result.unwrap()else{panic!("regexp")};assert_eq!(r.retained_regexp,control.retained_regexp+original_bytes);assert!(matches!(r.regexp_metadata("source",Value::Object(id)).unwrap(),Value::String(s) if s=="a"));assert!(expected.is_ok());}
  else{let error=result.unwrap_err();if mode=="abrupt"{assert!(error.exception.is_some()&&expected.unwrap_err().exception.is_some());}else{assert!(error.exception.is_none()&&error.message.contains("Object property limit"));assert!(expected.is_ok(),"matched callback control: {:?}",expected.err().map(|e|e.message));}assert_eq!(r.retained_regexp,control.retained_regexp);assert_eq!(r.value_bytes,control.value_bytes);assert_eq!(r.objects.len(),control.objects.len());assert_eq!(r.properties,control.properties);}
  clean(&r);clean(&control);r.limits.heap.properties=properties;r.begin_job();r.execute("if(published!==1||original.source!=='later'||original.flags!=='i'||!original.test('LATER'))throw 'author effect';if(new RegExp('z').source!=='z')throw 'recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
